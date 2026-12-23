//! A worker thread that owns every MuPDF document and renders pages and
//! covers into a shared cache; the UI asks for what it needs each frame and
//! rebuilds when the notifier fires.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

use dfui::{Bitmap, Notifier};
use mupdf::{Colorspace, Document, Matrix};

use crate::library::{cache_dir, natural_cmp};

/// Pages are rendered at widths rounded up to this many pixels, so small
/// resizes reuse what is cached.
const WIDTH_STEP: u32 = 256;
const COVER_WIDTH: u32 = 320;
/// A page is 13–24 MB at screen size: room for a spread, the pages read
/// ahead and the previous spread, plus copies at the size before a rotation.
const MAX_PAGES: usize = 12;
const MAX_DOCS: usize = 3;

#[derive(Clone, PartialEq, Eq, Hash)]
struct PageKey {
    path: PathBuf,
    idx: u32,
    width: u32,
}

enum Job {
    Count(PathBuf),
    Page(PageKey),
    Cover(PathBuf),
}

#[derive(Default)]
struct Store {
    counts_wanted: Vec<PathBuf>,
    /// The pages on screen, left to right; replaced on every paint.
    visible: VecDeque<PageKey>,
    /// Pages read ahead, nearest first; replaced on every paint.
    ahead: VecDeque<PageKey>,
    covers_wanted: Vec<PathBuf>,
    /// The page the worker is rendering, so it isn't queued again.
    busy: Option<PageKey>,
    pages: HashMap<PageKey, Bitmap>,
    lru: VecDeque<PageKey>,
    covers: HashMap<PathBuf, Option<Bitmap>>,
    counts: HashMap<PathBuf, Result<u32, String>>,
    failed: HashSet<PageKey>,
}

impl Store {
    /// Page counts, then the pages on screen, then those read ahead, then
    /// covers. Visible and ahead pages are taken in the order asked.
    fn pop(&mut self) -> Option<Job> {
        if let Some(p) = self.counts_wanted.pop() {
            return Some(Job::Count(p));
        }
        if let Some(k) = self.visible.pop_front().or_else(|| self.ahead.pop_front()) {
            self.busy = Some(k.clone());
            return Some(Job::Page(k));
        }
        self.covers_wanted.pop().map(Job::Cover)
    }

    fn insert_page(&mut self, key: PageKey, bmp: Bitmap) {
        self.pages.insert(key.clone(), bmp);
        self.touch(&key);
    }

    /// Marks `key` recently used; the least recently used go past the limit.
    fn touch(&mut self, key: &PageKey) {
        self.lru.retain(|k| k != key);
        self.lru.push_back(key.clone());
        while self.lru.len() > MAX_PAGES {
            if let Some(old) = self.lru.pop_front() {
                self.pages.remove(&old);
            }
        }
    }

    /// The key to render `idx` sharp in a `w`×`h` px box, and the same page
    /// at any size already cached.
    fn key(&self, path: &Path, idx: u32, w: f32, h: f32) -> (PageKey, Option<Bitmap>) {
        let fallback = self
            .pages
            .iter()
            .filter(|(k, _)| k.path == path && k.idx == idx)
            .max_by_key(|(k, _)| k.width)
            .map(|(_, b)| b.clone());
        // Comic pages are about 2:3 until the real shape is known.
        let aspect = fallback
            .as_ref()
            .map_or(0.66, |b| b.width() as f32 / b.height().max(1) as f32);
        let px = w.min(h * aspect).clamp(1.0, 8192.0) as u32;
        let key = PageKey {
            path: path.into(),
            idx,
            width: px.div_ceil(WIDTH_STEP) * WIDTH_STEP,
        };
        (key, fallback)
    }

    fn needs(&self, key: &PageKey) -> bool {
        !self.pages.contains_key(key)
            && !self.failed.contains(key)
            && self.busy.as_ref() != Some(key)
    }
}

struct Shared {
    store: Mutex<Store>,
    wake: Condvar,
}

/// Cheap to clone; every clone talks to the same worker.
#[derive(Clone)]
pub struct Renderer {
    shared: Arc<Shared>,
    pub notifier: Notifier,
}

impl Renderer {
    pub fn start() -> Self {
        let shared = Arc::new(Shared {
            store: Mutex::new(Store::default()),
            wake: Condvar::new(),
        });
        let notifier = Notifier::new();
        let (s, n) = (shared.clone(), notifier.clone());
        std::thread::Builder::new()
            .name("render".into())
            .spawn(move || worker(s, n))
            .expect("render thread");
        Renderer { shared, notifier }
    }

    fn with<R>(&self, f: impl FnOnce(&mut Store) -> R) -> R {
        let r = f(&mut self.shared.store.lock().unwrap());
        self.shared.wake.notify_one();
        r
    }

    /// Number of pages, once known.
    pub fn count(&self, path: &Path) -> Option<Result<u32, String>> {
        self.with(|s| {
            let c = s.counts.get(path).cloned();
            if c.is_none() && !s.counts_wanted.iter().any(|p| p == path) {
                s.counts_wanted.push(path.into());
            }
            c
        })
    }

    /// The `visible` pages, each sharp enough to fill a `w`×`h` px box, or
    /// until then the same page at another size, so a rotation shows
    /// something at once. Renders what's missing of `visible` first, then
    /// of `ahead`, in their order. Replaces the pages asked for before, so
    /// pages flipped past are never rendered.
    pub fn pages(
        &self,
        path: &Path,
        visible: &[u32],
        ahead: &[u32],
        w: f32,
        h: f32,
    ) -> Vec<Option<Bitmap>> {
        self.with(|s| {
            let mut shown = Vec::new();
            s.visible.clear();
            for &i in visible {
                let (key, fallback) = s.key(path, i, w, h);
                match s.pages.get(&key).cloned() {
                    Some(b) => {
                        s.touch(&key);
                        shown.push(Some(b));
                    }
                    None => {
                        if s.needs(&key) {
                            s.visible.push_back(key);
                        }
                        shown.push(fallback);
                    }
                }
            }
            s.ahead.clear();
            for &i in ahead {
                let (key, _) = s.key(path, i, w, h);
                if s.pages.contains_key(&key) {
                    s.touch(&key);
                } else if s.needs(&key) {
                    s.ahead.push_back(key);
                }
            }
            // Visible pages last, so they're the most recently used.
            for &i in visible {
                let (key, _) = s.key(path, i, w, h);
                if s.pages.contains_key(&key) {
                    s.touch(&key);
                }
            }
            shown
        })
    }

    /// The cover: `None` while loading, `Some(None)` if it can't be drawn.
    pub fn cover(&self, path: &Path) -> Option<Option<Bitmap>> {
        self.with(|s| {
            let c = s.covers.get(path).cloned();
            if c.is_none() && !s.covers_wanted.iter().any(|p| p == path) {
                s.covers_wanted.push(path.into());
            }
            c
        })
    }
}

/// `COMICS_TRACE=1` prints each page render and its time, and the touches
/// the page gets.
pub(crate) fn trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("COMICS_TRACE").is_some())
}

fn worker(shared: Arc<Shared>, notifier: Notifier) {
    let mut docs: Vec<(PathBuf, Doc)> = Vec::new();
    loop {
        let job = {
            let mut s = shared.store.lock().unwrap();
            loop {
                if let Some(j) = s.pop() {
                    break j;
                }
                s = shared.wake.wait(s).unwrap();
            }
        };
        match job {
            Job::Count(path) => {
                let n = open(&mut docs, &path).and_then(|d| d.count());
                shared.store.lock().unwrap().counts.insert(path, n);
            }
            Job::Page(key) => {
                let t = std::time::Instant::now();
                let bmp = open(&mut docs, &key.path).and_then(|d| d.render(key.idx, key.width));
                if trace() {
                    eprintln!(
                        "render page {} at {} px: {} ms",
                        key.idx + 1,
                        key.width,
                        t.elapsed().as_millis()
                    );
                }
                let mut s = shared.store.lock().unwrap();
                s.busy = None;
                match bmp {
                    Ok(b) => s.insert_page(key, b),
                    Err(e) => {
                        eprintln!("{}: page {}: {e}", key.path.display(), key.idx + 1);
                        s.failed.insert(key);
                    }
                }
            }
            Job::Cover(path) => {
                let bmp = cover(&mut docs, &path)
                    .inspect_err(|e| eprintln!("{}: cover: {e}", path.display()))
                    .ok();
                shared.store.lock().unwrap().covers.insert(path, bmp);
            }
        }
        notifier.notify();
    }
}

/// A comic as the worker holds it: MuPDF's own document, or the images
/// unpacked from a CBR, each a one-page MuPDF document.
enum Doc {
    Mupdf(Document),
    Images(Vec<PathBuf>),
}

impl Doc {
    fn count(&self) -> Result<u32, String> {
        match self {
            Doc::Mupdf(d) => d.page_count().map(|n| n as u32).map_err(|e| e.to_string()),
            Doc::Images(v) => Ok(v.len() as u32),
        }
    }

    fn render(&self, idx: u32, width: u32) -> Result<Bitmap, String> {
        match self {
            Doc::Mupdf(d) => render_page(d, idx as i32, width),
            Doc::Images(v) => {
                let p = v.get(idx as usize).ok_or("no such page")?;
                render_page(
                    &Document::open(p.as_path()).map_err(|e| e.to_string())?,
                    0,
                    width,
                )
            }
        }
    }
}

fn open<'a>(docs: &'a mut Vec<(PathBuf, Doc)>, path: &Path) -> Result<&'a Doc, String> {
    if let Some(i) = docs.iter().position(|(p, _)| p == path) {
        let d = docs.remove(i);
        docs.push(d);
    } else {
        let doc = if has_ext(path, "cbr") {
            Doc::Images(unpack_cbr(path)?)
        } else {
            Doc::Mupdf(Document::open(path).map_err(|e| e.to_string())?)
        };
        docs.push((path.into(), doc));
        if docs.len() > MAX_DOCS {
            docs.remove(0);
        }
    }
    Ok(&docs.last().unwrap().1)
}

fn render_page(doc: &Document, idx: i32, width: u32) -> Result<Bitmap, String> {
    let (w, h, rgba) = render_rgba(doc, idx, width)?;
    Ok(Bitmap::from_rgba8(w, h, rgba))
}

fn render_rgba(doc: &Document, idx: i32, width: u32) -> Result<(u32, u32, Vec<u8>), String> {
    let e = |e: mupdf::Error| e.to_string();
    let page = doc.load_page(idx).map_err(e)?;
    let b = page.bounds().map_err(e)?;
    let (bw, bh) = ((b.x1 - b.x0).max(1.0), (b.y1 - b.y0).max(1.0));
    // A tall strip would otherwise become a huge texture.
    let scale = (width as f32 / bw).min(4.0 * width as f32 / bh);
    let pix = page
        .to_pixmap(
            &Matrix::new_scale(scale, scale),
            &Colorspace::device_rgb(),
            false,
            true,
        )
        .map_err(e)?;
    let (w, h, n) = (pix.width(), pix.height(), pix.n() as usize);
    let stride = pix.stride() as usize;
    let samples = pix.samples();
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for row in 0..h as usize {
        let line = &samples[row * stride..row * stride + w as usize * n];
        for px in line.chunks_exact(n) {
            rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
        }
    }
    Ok((w, h, rgba))
}

fn file_hash(path: &Path) -> u64 {
    let mut h = DefaultHasher::new();
    path.hash(&mut h);
    if let Ok(m) = std::fs::metadata(path) {
        m.len().hash(&mut h);
        m.modified().ok().hash(&mut h);
    }
    h.finish()
}

/// Covers are kept on disk as raw RGBA behind a small header, so the next
/// start shows them without opening any comic. An EPUB's cover is the image
/// its metadata names, since its first page is often blank or a title page.
/// A cover that comes out blank is an error: the library shows the title.
fn cover(docs: &mut Vec<(PathBuf, Doc)>, path: &Path) -> Result<Bitmap, String> {
    // EPUB covers changed from the first page to the named image: a new
    // name renders them again.
    let tag = if has_ext(path, "epub") { "-epub2" } else { "" };
    let file = cache_dir()
        .join("covers")
        .join(format!("{:016x}{tag}.rgba", file_hash(path)));
    if let Ok(data) = std::fs::read(&file)
        && data.len() > 8
    {
        let w = u32::from_le_bytes(data[0..4].try_into().unwrap());
        let h = u32::from_le_bytes(data[4..8].try_into().unwrap());
        if data.len() as u64 == 8 + w as u64 * h as u64 * 4 {
            return checked(w, h, data[8..].to_vec());
        }
    }
    let named = has_ext(path, "epub")
        .then(|| epub_cover(path))
        .flatten()
        .and_then(|(bytes, name)| {
            let doc = Document::from_bytes(&bytes, &name).ok()?;
            render_rgba(&doc, 0, COVER_WIDTH).ok()
        });
    let (w, h, rgba) = match named {
        Some(c) => c,
        None => match open(docs, path)? {
            Doc::Mupdf(d) => render_rgba(d, 0, COVER_WIDTH)?,
            Doc::Images(v) => render_rgba(
                &Document::open(v[0].as_path()).map_err(|e| e.to_string())?,
                0,
                COVER_WIDTH,
            )?,
        },
    };
    let _ = std::fs::create_dir_all(file.parent().unwrap());
    let mut out = Vec::with_capacity(8 + rgba.len());
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.extend_from_slice(&rgba);
    let _ = std::fs::write(&file, out);
    checked(w, h, rgba)
}

fn checked(w: u32, h: u32, rgba: Vec<u8>) -> Result<Bitmap, String> {
    match blank(&rgba) {
        true => Err("the cover is blank".into()),
        false => Ok(Bitmap::from_rgba8(w, h, rgba)),
    }
}

/// Nearly all white: under half a percent of the pixels have any ink.
pub fn blank(rgba: &[u8]) -> bool {
    let px: Vec<&[u8; 4]> = rgba.as_chunks::<4>().0.iter().step_by(7).collect();
    let ink = px.iter().filter(|p| p[0].min(p[1]).min(p[2]) < 225).count();
    ink * 200 < px.len()
}

/// The cover image an EPUB's metadata names, and its name, which tells
/// MuPDF its format.
fn epub_cover(path: &Path) -> Option<(Vec<u8>, String)> {
    let read = |entry: &str| -> Option<Vec<u8>> {
        let out = std::process::Command::new("bsdtar")
            .arg("-xOf")
            .arg(path)
            .arg(entry)
            .output()
            .ok()?;
        (out.status.success() && !out.stdout.is_empty()).then_some(out.stdout)
    };
    let container = String::from_utf8(read("META-INF/container.xml")?).ok()?;
    let opf_path = attr(&container, "full-path")?.to_string();
    let opf = String::from_utf8_lossy(&read(&opf_path)?).into_owned();
    let href = cover_href(&opf)?;
    let dir = opf_path.rsplit_once('/').map_or("", |(d, _)| d);
    let entry = resolve(dir, &href);
    Some((read(&entry)?, entry))
}

/// The cover's path in the OPF: `<meta name="cover" content=ID>` names a
/// manifest item (EPUB 2), or an item has `properties="cover-image"` (EPUB 3).
pub fn cover_href(opf: &str) -> Option<String> {
    let tags = |name: &'static str| {
        opf.split('<')
            .filter(move |t| t.starts_with(name))
            .map(|t| t.split('>').next().unwrap_or(t))
    };
    let items: Vec<&str> = tags("item ").collect();
    let id = tags("meta ")
        .find(|t| attr(t, "name") == Some("cover"))
        .and_then(|t| attr(t, "content"));
    let image = |t: &&&str| attr(t, "media-type").is_some_and(|m| m.starts_with("image/"));
    let by_id = id.and_then(|id| {
        items
            .iter()
            .filter(image)
            .find(|t| attr(t, "id") == Some(id) || attr(t, "href").is_some_and(|h| h.ends_with(id)))
    });
    let by_prop = || {
        items.iter().find(|t| {
            attr(t, "properties").is_some_and(|p| p.split(' ').any(|p| p == "cover-image"))
        })
    };
    by_id
        .or_else(by_prop)
        .and_then(|t| attr(t, "href"))
        .map(String::from)
}

/// The value of `name="…"` (or single quotes) in a tag.
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = tag;
    while let Some(i) = rest.find(name) {
        let before = rest[..i].chars().last();
        let after = rest[i + name.len()..].trim_start();
        rest = &rest[i + name.len()..];
        if before.is_some_and(|c| !c.is_whitespace()) {
            continue;
        }
        let Some(after) = after.strip_prefix('=') else {
            continue;
        };
        let after = after.trim_start();
        let q = after.chars().next()?;
        if q != '"' && q != '\'' {
            continue;
        }
        return after[1..].split(q).next();
    }
    None
}

/// `href` relative to the folder `dir` inside the archive, with `..` resolved.
fn resolve(dir: &str, href: &str) -> String {
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for p in href.split('/') {
        match p {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            p => parts.push(p),
        }
    }
    parts.join("/")
}

pub fn has_ext(path: &Path, ext: &str) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// Unpacks a CBR once with bsdtar (MuPDF reads no RAR) and lists its images.
fn unpack_cbr(path: &Path) -> Result<Vec<PathBuf>, String> {
    let dir = cache_dir()
        .join("cbr")
        .join(format!("{:016x}", file_hash(path)));
    // Renamed when unpacking improves, so books unpacked badly before (old
    // RARs came out as garbage) unpack again.
    let done = dir.join(".done-unrar");
    if !done.exists() {
        // unrar reads RAR files that libarchive gets wrong (old ones come
        // out as garbage); bsdtar takes the rest, such as a ZIP named .cbr.
        let mut images = Vec::new();
        let mut errors = Vec::new();
        for tool in [unrar as fn(&Path, &Path) -> Result<(), String>, bsdtar] {
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            // A damaged end still leaves the images before it, so a failure
            // only counts when nothing came out.
            if let Err(e) = tool(path, &dir) {
                errors.push(e);
            }
            // Some archives store their images unreadable by their owner.
            readable(&dir);
            collect_images(&dir, &mut images);
            if !images.is_empty() {
                break;
            }
        }
        if images.is_empty() {
            return Err(format!("no images in archive ({})", errors.join("; ")));
        }
        let _ = std::fs::write(&done, b"");
    }
    let mut images = Vec::new();
    collect_images(&dir, &mut images);
    images.sort_by(|a, b| natural_cmp(&a.to_string_lossy(), &b.to_string_lossy()));
    if images.is_empty() {
        return Err("no images in archive".into());
    }
    Ok(images)
}

fn unrar(path: &Path, dir: &Path) -> Result<(), String> {
    let status = std::process::Command::new("unrar")
        .args(["x", "-inul", "-o+", "-y"])
        .arg(path)
        .arg(format!("{}/", dir.display()))
        .stdin(std::process::Stdio::null())
        .status()
        .map_err(|e| format!("unrar: {e}"))?;
    status
        .success()
        .then_some(())
        .ok_or(format!("unrar: {status}"))
}

fn bsdtar(path: &Path, dir: &Path) -> Result<(), String> {
    // Only the images: some archives also hold their folder as a file,
    // which stops the folder from being created.
    let mut cmd = std::process::Command::new("bsdtar");
    cmd.arg("-xf").arg(path).arg("-C").arg(dir);
    for x in IMAGE_EXTS {
        for x in [x.to_string(), x.to_uppercase()] {
            cmd.arg("--include").arg(format!("*.{x}"));
        }
    }
    let status = cmd
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|e| format!("bsdtar: {e}"))?;
    status
        .success()
        .then_some(())
        .ok_or(format!("bsdtar: {status}"))
}

const IMAGE_EXTS: [&str; 8] = ["jpg", "jpeg", "png", "gif", "webp", "bmp", "tif", "tiff"];

fn readable(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let mode = if p.is_dir() { 0o755 } else { 0o644 };
        let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode));
        if p.is_dir() {
            readable(&p);
        }
    }
}

fn collect_images(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_images(&p, out);
        } else if IMAGE_EXTS.iter().any(|x| has_ext(&p, x)) {
            out.push(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_cover_in_epub_2_and_3_metadata() {
        let v2 = r#"<package><metadata><meta content="Cover_A1.jpg" name="cover" />
            </metadata><manifest><item href="Text/cover.xhtml" id="cover" media-type="application/xhtml+xml"/>
            <item href="Images/Cover_A1.jpg" id="Cover_A1.jpg" media-type="image/jpeg"/></manifest>"#;
        assert_eq!(cover_href(v2).as_deref(), Some("Images/Cover_A1.jpg"));
        let v3 = r#"<item id="c" href='img/front.png' media-type="image/png" properties="cover-image"/>"#;
        assert_eq!(cover_href(v3).as_deref(), Some("img/front.png"));
        assert_eq!(cover_href("<item id='x' href='a.xhtml'/>"), None);
        assert_eq!(resolve("OEBPS", "../Images/a.jpg"), "Images/a.jpg");
        assert_eq!(resolve("", "OEBPS/a.jpg"), "OEBPS/a.jpg");
    }

    /// A stored ZIP of `(name, unix mode, data)` entries; bsdtar reads it
    /// whatever the extension.
    fn zip(entries: &[(&str, u32, &[u8])]) -> Vec<u8> {
        fn crc32(data: &[u8]) -> u32 {
            let mut c = !0u32;
            for &b in data {
                c ^= b as u32;
                for _ in 0..8 {
                    c = if c & 1 != 0 {
                        (c >> 1) ^ 0xedb8_8320
                    } else {
                        c >> 1
                    };
                }
            }
            !c
        }
        let (mut out, mut central) = (Vec::new(), Vec::new());
        for &(name, mode, data) in entries {
            let (offset, crc, len) = (out.len() as u32, crc32(data), data.len() as u32);
            let common = |v: &mut Vec<u8>| {
                v.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
                v.extend_from_slice(&crc.to_le_bytes());
                v.extend_from_slice(&len.to_le_bytes());
                v.extend_from_slice(&len.to_le_bytes());
                v.extend_from_slice(&(name.len() as u16).to_le_bytes());
                v.extend_from_slice(&[0, 0]);
            };
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            common(&mut out);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&[20, 3]); // made by Unix, for the mode
            common(&mut central);
            central.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
            central.extend_from_slice(&((0o100000 | mode) << 16).to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let (at, n) = (out.len() as u32, entries.len() as u16);
        let size = central.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&[0, 0, 0, 0]);
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&at.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out
    }

    #[test]
    fn unpacks_archives_that_hold_their_folder_as_a_file() {
        if std::process::Command::new("bsdtar")
            .arg("--version")
            .output()
            .is_err()
        {
            eprintln!("no bsdtar, skipped");
            return;
        }
        let dir = std::env::temp_dir().join(format!("comics-cbr-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: only this test reads the cache directory.
        unsafe { std::env::set_var("XDG_CACHE_HOME", dir.join("cache")) };
        let book = dir.join("book.cbr");
        // As in a real CBR: the folder as an empty file, then its images,
        // which the owner can't read.
        let archive = zip(&[
            ("Issue 01", 0o644, b""),
            ("Issue 01/p01.jpg", 0o040, b"x"),
            ("Issue 01/p02.jpg", 0o040, b"y"),
            ("Issue 01/notes.txt", 0o644, b"z"),
        ]);
        std::fs::write(&book, archive).unwrap();
        let pages = unpack_cbr(&book).unwrap();
        let names: Vec<String> = pages
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into())
            .collect();
        assert_eq!(names, ["p01.jpg", "p02.jpg"]);
        assert_eq!(std::fs::read(&pages[1]).unwrap(), b"y", "readable");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn white_pages_are_blank() {
        let white = [255u8; 4 * 1000];
        assert!(blank(&white));
        let mut page = white;
        for p in page.as_chunks_mut::<4>().0.iter_mut().step_by(3) {
            p[..3].copy_from_slice(&[20, 20, 20]);
        }
        assert!(!blank(&page));
    }
}
