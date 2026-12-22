use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use dfui::taffy::{AlignItems, JustifyContent, LengthPercentageAuto, Position, Style};
use dfui::widgets::{
    Overlays, Shown, Styled, block_pointer, button, column, container, drawer, icon_button,
    on_back, overlays, progress, row, scroll, spacer, text, watch,
};
use dfui::{Color, Element, EventCx, Handle, Notifier, PaintCx, Role, Widget};

use crate::icons::Icons;
use crate::progress::{Progress, Status};
use crate::render::{Renderer, has_ext};
use crate::shelf::Shelf;

const EXTS: [&str; 4] = ["pdf", "epub", "cbz", "cbr"];
const TILE: f32 = 170.0;
const COVER_H: f32 = 250.0;
/// The row under the title: the progress bar or the read mark, with its button.
const STATUS_H: f32 = 40.0;
const READ: Color = Color::hex(0x5cb85c);
const SIDEBAR: f32 = 280.0;
/// The progress pill floating over a cover's bottom edge.
const PILL_H: f32 = 30.0;

pub struct Book {
    pub path: PathBuf,
    pub title: String,
}

/// A folder holding comics, directly or further down. Folders without any
/// are left out, and one holding a single book shows as just that book.
pub struct Folder {
    pub path: PathBuf,
    pub name: String,
    pub folders: Vec<Folder>,
    /// Indexes into the shelf's books, sorted by title.
    pub books: Vec<usize>,
    /// Books here and in every folder below.
    pub count: usize,
}

impl Folder {
    /// Every book here and below, folders first, as the grid lists them.
    pub fn all(&self) -> Vec<usize> {
        let mut out: Vec<usize> = self.folders.iter().flat_map(Folder::all).collect();
        out.extend(&self.books);
        out
    }

    /// Up to `n` books to show on this folder's tile: the first of each
    /// subfolder and book in turn, so a folder of series shows each series.
    pub fn preview(&self, n: usize) -> Vec<usize> {
        let lanes: Vec<Vec<usize>> = self
            .folders
            .iter()
            .map(|f| f.preview(n))
            .chain(self.books.iter().map(|&b| vec![b]))
            .collect();
        let mut out = Vec::new();
        for round in 0..n {
            for lane in &lanes {
                if out.len() == n {
                    return out;
                }
                if let Some(&b) = lane.get(round) {
                    out.push(b);
                }
            }
        }
        out
    }

    pub fn find(&self, path: &Path) -> Option<&Folder> {
        if self.path == path {
            return Some(self);
        }
        self.folders.iter().find_map(|f| f.find(path))
    }

    /// The folders from this one down to `path`, both included.
    pub fn trail(&self, path: &Path) -> Option<Vec<&Folder>> {
        if self.path == path {
            return Some(vec![self]);
        }
        self.folders.iter().find_map(|f| {
            let mut t = f.trail(path)?;
            t.insert(0, self);
            Some(t)
        })
    }
}

/// `dir` as a folder, adding the books found to `books`; `None` if it holds
/// none. `seen` keeps a book under two chosen folders from showing twice.
pub fn build(
    dir: &Path,
    books: &mut Vec<Book>,
    seen: &mut std::collections::HashSet<PathBuf>,
) -> Option<Folder> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .collect();
    entries.sort();
    let mut folders = Vec::new();
    let mut own = Vec::new();
    for p in entries {
        if p.is_dir() {
            match build(&p, books, seen) {
                Some(f) if f.count == 1 => own.extend(f.books),
                Some(f) => folders.push(f),
                None => {}
            }
        } else if EXTS.iter().any(|x| has_ext(&p, x)) && seen.insert(p.clone()) {
            own.push(books.len());
            books.push(book(p));
        }
    }
    let key = |s: &str| s.to_lowercase();
    folders.sort_by(|a: &Folder, b: &Folder| natural_cmp(&key(&a.name), &key(&b.name)));
    own.sort_by(|&a, &b| natural_cmp(&key(&books[a].title), &key(&books[b].title)));
    let count = own.len() + folders.iter().map(|f| f.count).sum::<usize>();
    (count > 0).then(|| Folder {
        name: dir
            .file_name()
            .map_or_else(|| dir.display().to_string(), |n| n.to_string_lossy().into()),
        path: dir.to_path_buf(),
        folders,
        books: own,
        count,
    })
}

fn book(path: PathBuf) -> Book {
    let title = path
        .file_stem()
        .map(|s| s.to_string_lossy().replace('_', " "))
        .unwrap_or_default();
    Book { path, title }
}

/// Compares runs of digits by value, so "Book 2" sorts before "Book 10".
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let num = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        s.push(c);
                        it.next();
                    }
                    s.trim_start_matches('0').to_string()
                };
                let (na, nb) = (num(&mut a), num(&mut b));
                let o = na.len().cmp(&nb.len()).then(na.cmp(&nb));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
                a.next();
                b.next();
            }
        }
    }
}

pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| ".".into())
}

pub fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache"))
        .join("comics")
}

pub fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
        .join("comics")
}

pub fn default_root() -> PathBuf {
    home().join("Dokumente").join("comics")
}

/// Where the library is: the open folder, the sidebar's expanded folders,
/// and the window's shape. Kept while a book is open, so closing it returns
/// to the same folder.
#[derive(Clone, Default)]
pub struct Nav(Rc<RefCell<NavState>>, Notifier);

#[derive(Default)]
struct NavState {
    /// The open folder; the top when it's no longer in the tree.
    at: PathBuf,
    open: HashSet<PathBuf>,
    landscape: bool,
}

impl Nav {
    /// The open folder's path.
    pub fn at(&self) -> PathBuf {
        self.0.borrow().at.clone()
    }

    fn landscape(&self) -> bool {
        self.0.borrow().landscape
    }

    fn is_open(&self, path: &Path) -> bool {
        self.0.borrow().open.contains(path)
    }

    /// Opens `path` and expands the sidebar down to it.
    fn go(&self, shelf: &Shelf, path: &Path) {
        let top = shelf.top();
        let mut s = self.0.borrow_mut();
        for f in top.trail(path).unwrap_or_default() {
            s.open.insert(f.path.clone());
        }
        s.at = path.to_path_buf();
        drop(s);
        self.1.notify();
    }

    fn toggle(&self, path: &Path) {
        let mut s = self.0.borrow_mut();
        if !s.open.remove(path) {
            s.open.insert(path.to_path_buf());
        }
        drop(s);
        self.1.notify();
    }
}

/// The header with the open folder's path, the folder tree beside the grid
/// in landscape or in a drawer in portrait, and the grid of the folder's
/// subfolders and books. Rows wrap, so the column count follows the width.
#[allow(clippy::too_many_arguments)]
pub fn view(
    shelf: Shelf,
    r: Renderer,
    progress: Progress,
    icons: Rc<Icons>,
    nav: Nav,
    full: Rc<Cell<bool>>,
    open: impl Fn(&mut EventCx, usize) + Clone + 'static,
    settings: impl Fn(&mut EventCx) + Clone + 'static,
) -> Element {
    overlays(move |ov| {
        let full = full.clone();
        let (shelf, r, progress, icons, nav, open, settings) = (
            shelf.clone(),
            r.clone(),
            progress.clone(),
            icons.clone(),
            nav.clone(),
            open.clone(),
            settings.clone(),
        );
        let n = nav.1.clone();
        watch(&n, move || {
            screen(
                &shelf,
                &r,
                &progress,
                &icons,
                &nav,
                &full,
                ov,
                open.clone(),
                settings.clone(),
            )
        })
        .fill()
    })
    .fill()
    .into()
}

#[allow(clippy::too_many_arguments)]
fn screen(
    shelf: &Shelf,
    r: &Renderer,
    progress: &Progress,
    icons: &Rc<Icons>,
    nav: &Nav,
    full: &Rc<Cell<bool>>,
    ov: Handle<Overlays>,
    open: impl Fn(&mut EventCx, usize) + Clone + 'static,
    settings: impl Fn(&mut EventCx) + Clone + 'static,
) -> Element {
    let landscape = nav.landscape();
    let top = shelf.top();
    let cur = top.find(&nav.at()).unwrap_or(&top);
    let trail = top.trail(&cur.path).unwrap_or_else(|| vec![&top]);
    let up = (trail.len() > 1).then(|| trail[trail.len() - 2].path.clone());

    let mut head: Vec<Element> = Vec::new();
    if !landscape && !top.folders.is_empty() {
        let (shelf, icons2, nav) = (shelf.clone(), icons.clone(), nav.clone());
        head.push(
            icon_button(&icons.menu)
                .color(Role::Ink)
                .on_click(move |cx| {
                    let (shelf, icons, nav) = (shelf.clone(), icons2.clone(), nav.clone());
                    ov.show(cx, move |me| {
                        let (shelf, icons, nav) = (shelf.clone(), icons.clone(), nav.clone());
                        let n = nav.1.clone();
                        drawer(watch(&n, move || sidebar(&shelf, &icons, &nav, Some(me))).fill())
                    })
                })
                .into(),
        );
    }
    head.push(crumbs(shelf, nav, &trail));
    let (shelf2, nav2, r2) = (shelf.clone(), nav.clone(), r.clone());
    let settings2 = settings.clone();
    let (full2, nav3) = (full.clone(), nav.clone());
    head.extend([
        icon_button(match full.get() {
            true => &icons.minimize,
            false => &icons.maximize,
        })
        .color(Role::Ink)
        .on_click(move |_| {
            full2.set(!full2.get());
            nav3.1.notify();
        })
        .into(),
        icon_button(&icons.refresh)
            .color(Role::Ink)
            .on_click(move |_| {
                shelf2.rescan();
                nav2.1.notify();
                r2.notifier.notify();
            })
            .into(),
        icon_button(&icons.settings)
            .color(Role::Ink)
            .on_click(move |cx| settings2(cx))
            .into(),
        icon_button(&icons.power)
            .color(Role::Ink)
            .on_click(|_| dfui::quit())
            .into(),
    ]);

    let body: Element = if top.count == 0 {
        empty_state(icons, settings.clone())
    } else {
        let (shelf, r, progress, icons, nav) = (
            shelf.clone(),
            r.clone(),
            progress.clone(),
            icons.clone(),
            nav.clone(),
        );
        let grid = watch(&r.notifier.clone(), move || {
            grid(&shelf, &r, &progress, &icons, &nav, open.clone())
        });
        scroll(grid).fill().into()
    };
    let body: Element = if landscape && !top.folders.is_empty() {
        row([
            container(sidebar(shelf, icons, nav, None))
                .width(SIDEBAR)
                .bg(Role::Surface)
                .into(),
            body,
        ])
        .fill()
        .into()
    } else {
        body
    };

    let (shelf3, nav3) = (shelf.clone(), nav.clone());
    column([
        // Escape goes up a folder; at the top it quits. In the reader it
        // returns here.
        on_back(move |_| match &up {
            Some(p) => nav3.go(&shelf3, p),
            None => dfui::quit(),
        })
        .into(),
        Element::new(Probe(nav.clone())),
        row(head)
            .gap(4.0)
            .align(AlignItems::CENTER)
            .padding_xy(12.0, 8.0)
            .into(),
        body,
    ])
    .fill()
    .into()
}

fn empty_state(icons: &Icons, settings: impl Fn(&mut EventCx) + 'static) -> Element {
    column([
        text("No comics found in the folders you chose.")
            .size(18.0)
            .color(Role::Ink)
            .into(),
        button(
            row([
                dfui::widgets::icon(&icons.settings).color(Role::Ink).into(),
                text("Choose folders").color(Role::Ink).into(),
            ])
            .gap(8.0)
            .align(AlignItems::CENTER),
        )
        .color(Role::Surface)
        .on_click(move |cx| settings(cx))
        .into(),
    ])
    .gap(16.0)
    .fill()
    .align(AlignItems::CENTER)
    .justify(JustifyContent::CENTER)
    .into()
}

/// "Comics › Mike Mignola › Abe Sapien", each part a way back up.
fn crumbs(shelf: &Shelf, nav: &Nav, trail: &[&Folder]) -> Element {
    let last = trail.len() - 1;
    let mut parts: Vec<Element> = Vec::new();
    for (k, f) in trail.iter().enumerate() {
        if k > 0 {
            parts.push(text("›").size(22.0).color(Role::Muted).into());
        }
        let name = if k == 0 { "Comics" } else { f.name.as_str() };
        let label = text(name)
            .size(if k == last { 22.0 } else { 18.0 })
            .color(if k == last { Role::Ink } else { Role::Muted })
            .max_lines(1);
        let part: Element = if k == last {
            label.into()
        } else {
            let (shelf, nav, path) = (shelf.clone(), nav.clone(), f.path.clone());
            button(label)
                .color(Role::Background)
                .flat()
                .padding_xy(4.0, 4.0)
                .on_click(move |_| nav.go(&shelf, &path))
                .into()
        };
        parts.push(part);
    }
    row(parts)
        .wrap()
        .gap(6.0)
        .align(AlignItems::CENTER)
        .grow(1.0)
        .shrink(1.0)
        .min_width(0.0)
        .padding_xy(4.0, 0.0)
        .into()
}

/// The folder tree, the open folder highlighted. `drawer` is set when it's
/// shown in a drawer, which a choice closes.
fn sidebar(shelf: &Shelf, icons: &Icons, nav: &Nav, drawer: Option<Shown>) -> Element {
    let top = shelf.top();
    let at = nav.at();
    let at = top.find(&at).map_or(top.path.clone(), |f| f.path.clone());
    let side = Side {
        shelf,
        icons,
        nav,
        at: &at,
        drawer,
    };
    let mut rows = vec![side.row(&top, "All comics", 0, false)];
    side.walk(&top, 0, &mut rows);
    scroll(column(rows).padding_xy(4.0, 8.0)).fill().into()
}

struct Side<'a> {
    shelf: &'a Shelf,
    icons: &'a Icons,
    nav: &'a Nav,
    at: &'a Path,
    drawer: Option<Shown>,
}

impl Side<'_> {
    fn walk(&self, f: &Folder, depth: usize, rows: &mut Vec<Element>) {
        for sub in &f.folders {
            rows.push(self.row(sub, &sub.name, depth, !sub.folders.is_empty()));
            if self.nav.is_open(&sub.path) {
                self.walk(sub, depth + 1, rows);
            }
        }
    }

    /// One folder: an arrow that shows or hides its subfolders, then its
    /// name and book count, which open it.
    fn row(&self, f: &Folder, name: &str, depth: usize, expands: bool) -> Element {
        let toggle: Element = if expands {
            let (nav, path) = (self.nav.clone(), f.path.clone());
            let shape = if nav.is_open(&f.path) {
                &self.icons.expanded
            } else {
                &self.icons.next
            };
            icon_button(shape)
                .size(18.0)
                .color(Role::Muted)
                .on_click(move |_| nav.toggle(&path))
                .width(36.0)
                .shrink(0.0)
                .into()
        } else {
            spacer().width(36.0).shrink(0.0).into()
        };
        let here = f.path == self.at;
        let (shelf, nav, path, drawer) = (
            self.shelf.clone(),
            self.nav.clone(),
            f.path.clone(),
            self.drawer,
        );
        let label = button(
            row([
                text(name)
                    .size(15.0)
                    .color(if here { Role::Ink } else { Role::Muted })
                    .max_lines(1)
                    .grow(1.0)
                    .shrink(1.0)
                    .min_width(0.0)
                    .into(),
                text(f.count.to_string())
                    .size(13.0)
                    .color(Role::Muted)
                    .into(),
            ])
            .gap(8.0)
            .fill_width()
            .align(AlignItems::CENTER),
        )
        .color(if here { Role::Selected } else { Role::Surface })
        .flat()
        .padding_xy(8.0, 6.0)
        .on_click(move |cx| {
            nav.go(&shelf, &path);
            if let Some(me) = drawer {
                me.close(cx);
            }
        })
        .grow(1.0)
        .shrink(1.0)
        .min_width(0.0);
        row([toggle, label.into()])
            .align(AlignItems::CENTER)
            .padding_left(depth as f32 * 14.0)
            .into()
    }
}

/// The open folder's subfolders, then its books.
fn grid(
    shelf: &Shelf,
    r: &Renderer,
    progress: &Progress,
    icons: &Icons,
    nav: &Nav,
    open: impl Fn(&mut EventCx, usize) + Clone + 'static,
) -> Element {
    let top = shelf.top();
    let books = shelf.books();
    let cur = top.find(&nav.at()).unwrap_or(&top);
    let mut tiles: Vec<Element> = cur
        .folders
        .iter()
        .map(|f| folder_tile(f, &books, r, progress, icons, shelf, nav))
        .collect();
    tiles.extend(
        cur.books
            .iter()
            .map(|&i| tile(&books[i], r, progress, icons, i, open.clone())),
    );
    row(tiles)
        .wrap()
        .gap(16.0)
        .padding(16.0)
        .justify(JustifyContent::CENTER)
        .into()
}

/// A folder as the covers of four of its books in a 2×2 grid, with its name,
/// and how many books it holds and how many are read.
fn folder_tile(
    f: &Folder,
    books: &[Book],
    r: &Renderer,
    progress: &Progress,
    icons: &Icons,
    shelf: &Shelf,
    nav: &Nav,
) -> Element {
    const GAP: f32 = 6.0;
    let (cw, ch) = ((TILE - GAP) / 2.0, (COVER_H - GAP) / 2.0);
    let shown = f.preview(4);
    let cell = |k: usize| -> Element {
        let inner: Element = match shown.get(k).map(|&i| (i, r.cover(&books[i].path))) {
            Some((_, Some(Some(bmp)))) => {
                let w = (ch * bmp.width() as f32 / bmp.height().max(1) as f32).min(cw);
                dfui::widgets::image(bmp).width(w).radius(4.0).into()
            }
            Some((i, Some(None))) => title_card(&books[i].title, cw * 0.7, ch, 9.0, 8),
            _ => spacer().into(),
        };
        container(inner)
            .width(cw)
            .height(ch)
            .radius(4.0)
            .bg(Role::Selected)
            .align(AlignItems::CENTER)
            .justify(JustifyContent::CENTER)
            .into()
    };
    let covers = column([
        row([cell(0), cell(1)]).gap(GAP).into(),
        row([cell(2), cell(3)]).gap(GAP).into(),
    ])
    .gap(GAP);
    let (shelf, nav, path) = (shelf.clone(), nav.clone(), f.path.clone());
    let folder = button(
        column([
            container(covers).width(TILE).height(COVER_H).into(),
            text(&f.name)
                .size(14.0)
                .color(Role::Ink)
                .max_lines(2)
                .width(TILE)
                .into(),
        ])
        .gap(6.0),
    )
    .color(Role::Surface)
    .padding(0.0)
    .flat()
    .on_click(move |_| nav.go(&shelf, &path));
    let read = f
        .all()
        .iter()
        .filter(|&&i| progress.status(&books[i].path) == Status::Read)
        .count();
    let books_word = if f.count == 1 { "book" } else { "books" };
    let status = row([
        dfui::widgets::icon(&icons.folder)
            .size(18.0)
            .color(Role::Muted)
            .into(),
        text(match read {
            0 => format!("{} {books_word}", f.count),
            _ => format!("{} {books_word} · {read} read", f.count),
        })
        .size(14.0)
        .color(Role::Muted)
        .into(),
    ])
    .gap(6.0)
    .align(AlignItems::CENTER);
    column([folder.into(), container(status).height(STATUS_H).into()])
        .gap(4.0)
        .padding_xy(10.0, 10.0)
        .width(TILE + 20.0)
        .bg(Role::Surface)
        .radius(8.0)
        .into()
}

/// Tells the library whether the window is landscape, which decides between
/// the sidebar and the drawer; dfui gives `view` no window size.
struct Probe(Nav);

impl Widget for Probe {
    fn style(&self) -> Style {
        Style {
            position: Position::Absolute,
            inset: dfui::taffy::Rect::length(0.0),
            ..Style::default()
        }
    }

    fn paint(&self, cx: &mut PaintCx) {
        let landscape = cx.rect.w > cx.rect.h;
        let mut s = self.0.0.borrow_mut();
        if s.landscape != landscape {
            s.landscape = landscape;
            drop(s);
            self.0.1.notify();
        }
    }
}

/// A book: its cover alone, no box around it. Progress floats in a pill
/// along the cover's bottom edge: the bar and a ✕ while reading, a ✓ once
/// read; either button marks the book unread.
fn tile(
    b: &Book,
    r: &Renderer,
    progress: &Progress,
    icons: &Icons,
    i: usize,
    open: impl Fn(&mut EventCx, usize) + 'static,
) -> Element {
    let (w, face): (f32, Element) = match r.cover(&b.path) {
        Some(Some(bmp)) => {
            let w = (COVER_H * bmp.width() as f32 / bmp.height().max(1) as f32).min(TILE);
            (w, dfui::widgets::image(bmp).width(w).radius(6.0).into())
        }
        // No cover, or a blank one: the title is all there is to go by.
        Some(None) => (
            TILE * 0.7,
            title_card(&b.title, TILE * 0.7, COVER_H, 17.0, 10),
        ),
        None => (
            TILE * 0.7,
            container(text("…").size(28.0))
                .width(TILE * 0.7)
                .height(COVER_H)
                .radius(6.0)
                .bg(Role::Selected)
                .align(AlignItems::CENTER)
                .justify(JustifyContent::CENTER)
                .into(),
        ),
    };

    let reset = |shape: &dfui::Shape, color: Color| -> Element {
        let (p, path, n) = (progress.clone(), b.path.clone(), r.notifier.clone());
        icon_button(shape)
            .size(18.0)
            .color(color)
            .on_click(move |_| {
                p.reset(&path);
                n.notify();
            })
            .into()
    };
    let pill: Option<Element> = match progress.status(&b.path) {
        Status::Unread => None,
        Status::Reading(frac) => Some(
            row([
                container(progress_bar(frac))
                    .grow(1.0)
                    .shrink(1.0)
                    .min_width(0.0)
                    .padding_left(6.0)
                    .into(),
                reset(&icons.close, Color::hex(0xe8e8ec)),
            ])
            .gap(2.0)
            .fill_width()
            .align(AlignItems::CENTER)
            .into(),
        ),
        Status::Read => Some(
            row([spacer().grow(1.0).into(), reset(&icons.read, READ)])
                .fill_width()
                .align(AlignItems::CENTER)
                .into(),
        ),
    };
    let book = button(face)
        .color(Color::TRANSPARENT)
        .padding(0.0)
        .flat()
        .on_click(move |cx| open(cx, i));
    let mut layers: Vec<Element> = vec![book.into()];
    if let Some(pill) = pill {
        // Pulled up over the cover's bottom edge by a negative margin: an
        // absolute box inside the wrapping grid lands in the wrong place.
        let mut pill = block_pointer(
            container(pill)
                .bg(Color::BLACK.alpha(0.62))
                .radius(10.0)
                .padding(2.0)
                .height(PILL_H)
                .justify(JustifyContent::CENTER),
        );
        let st = pill.style_mut();
        st.margin = dfui::taffy::Rect {
            left: LengthPercentageAuto::length(6.0),
            right: LengthPercentageAuto::length(6.0),
            top: LengthPercentageAuto::length(-(PILL_H + 6.0)),
            bottom: LengthPercentageAuto::length(6.0),
        };
        layers.push(pill.into());
    }
    // Stops taps on the pill's buttons from also opening the book.
    let book = column(layers).width(w);
    // As wide as a folder tile, with its cover at the same height.
    container(book)
        .width(TILE + 20.0)
        .padding_xy(0.0, 10.0)
        .align(AlignItems::CENTER)
        .into()
}

/// A stand-in cover: the title in dark text on white, like a plain book.
fn title_card(title: &str, w: f32, h: f32, size: f32, lines: usize) -> Element {
    container(
        text(title)
            .size(size)
            .color(Color::hex(0x202024))
            .max_lines(lines),
    )
    .width(w)
    .height(h)
    .padding(w * 0.08)
    .radius(6.0)
    .bg(Color::WHITE)
    .align(AlignItems::CENTER)
    .justify(JustifyContent::CENTER)
    .into()
}

fn progress_bar(frac: f32) -> Element {
    progress(frac)
        .accent(Color::hex(0xe0a030))
        .fill_width()
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_sort_by_value() {
        let mut v = ["Book 10", "Book 2", "book 1", "Book 02a", "Book"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["Book", "Book 2", "Book 02a", "Book 10", "book 1"]);
    }

    #[test]
    fn one_book_folders_collapse_and_previews_take_turns() {
        let dir = std::env::temp_dir().join(format!("comics-tree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for f in [
            "s1/i1/x.cbz",
            "s1/i2/y.cbz",
            "s1/i2/y2.cbz",
            "s2/p.pdf",
            "s2/q.pdf",
            "empty/notes.txt",
        ] {
            let p = dir.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"").unwrap();
        }
        let mut books = Vec::new();
        let top = build(&dir, &mut books, &mut Default::default()).unwrap();
        let names: Vec<&str> = top.folders.iter().map(|f| &*f.name).collect();
        assert_eq!(names, ["s1", "s2"], "empty left out");
        let s1 = &top.folders[0];
        // i1 held one book, so it shows as that book; i2 stays a folder.
        assert_eq!(s1.folders.len(), 1);
        assert_eq!(books[s1.books[0]].title, "x");
        assert_eq!(s1.count, 3);
        let title =
            |v: Vec<usize>| -> Vec<String> { v.iter().map(|&i| books[i].title.clone()).collect() };
        assert_eq!(title(top.preview(4)), ["y", "p", "x", "q"]);
        let trail: Vec<&str> = top
            .trail(&dir.join("s1/i2"))
            .unwrap()
            .iter()
            .map(|f| &*f.name)
            .collect();
        assert_eq!(&trail[1..], ["s1", "i2"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_keeps_comics_and_skips_hidden_folders() {
        let dir = std::env::temp_dir().join(format!("comics-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for f in [
            "a/vol_10.pdf",
            "a/vol_2.CBZ",
            "b.epub",
            "c.cbr",
            "notes.txt",
            ".cache/x.pdf",
        ] {
            let p = dir.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"").unwrap();
        }
        let mut books = Vec::new();
        let top = build(&dir, &mut books, &mut Default::default()).unwrap();
        let titles: Vec<&str> = top.all().iter().map(|&i| &*books[i].title).collect();
        assert_eq!(titles, ["vol 2", "vol 10", "b", "c"]);
        assert_eq!(top.folders.len(), 1, "a, with two books; .cache skipped");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
