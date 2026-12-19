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

/// `COMICS_TRACE=1` prints each page render and its time.
fn trace() -> bool {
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
/// start shows them without opening any comic.
fn cover(docs: &mut Vec<(PathBuf, Doc)>, path: &Path) -> Result<Bitmap, String> {
    let file = cache_dir()
        .join("covers")
        .join(format!("{:016x}.rgba", file_hash(path)));
    if let Ok(data) = std::fs::read(&file)
        && data.len() > 8
    {
        let w = u32::from_le_bytes(data[0..4].try_into().unwrap());
        let h = u32::from_le_bytes(data[4..8].try_into().unwrap());
        if data.len() as u64 == 8 + w as u64 * h as u64 * 4 {
            return Ok(Bitmap::from_rgba8(w, h, data[8..].to_vec()));
        }
    }
    let (w, h, rgba) = match open(docs, path)? {
        Doc::Mupdf(d) => render_rgba(d, 0, COVER_WIDTH)?,
        Doc::Images(v) => render_rgba(
            &Document::open(v[0].as_path()).map_err(|e| e.to_string())?,
            0,
            COVER_WIDTH,
        )?,
    };
    let _ = std::fs::create_dir_all(file.parent().unwrap());
    let mut out = Vec::with_capacity(8 + rgba.len());
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.extend_from_slice(&rgba);
    let _ = std::fs::write(&file, out);
    Ok(Bitmap::from_rgba8(w, h, rgba))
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
    let done = dir.join(".done");
    if !done.exists() {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let status = std::process::Command::new("bsdtar")
            .arg("-xf")
            .arg(path)
            .arg("-C")
            .arg(&dir)
            .status()
            .map_err(|e| format!("bsdtar: {e}"))?;
        if !status.success() {
            return Err(format!("bsdtar failed: {status}"));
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

fn collect_images(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_images(&p, out);
        } else if ["jpg", "jpeg", "png", "gif", "webp", "bmp", "tif", "tiff"]
            .iter()
            .any(|x| has_ext(&p, x))
        {
            out.push(p);
        }
    }
}
