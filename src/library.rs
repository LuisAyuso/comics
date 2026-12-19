use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use dfui::taffy::{AlignItems, JustifyContent};
use dfui::widgets::{
    Styled, button, column, container, icon_button, on_back, progress, row, scroll, spacer, text,
    watch,
};
use dfui::{Color, Element, EventCx, Role};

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

pub struct Book {
    pub path: PathBuf,
    pub title: String,
}

pub fn scan(root: &Path) -> Vec<Book> {
    let mut paths = Vec::new();
    walk(root, &mut paths);
    let mut books: Vec<Book> = paths
        .into_iter()
        .map(|path| {
            let title = path
                .file_stem()
                .map(|s| s.to_string_lossy().replace('_', " "))
                .unwrap_or_default();
            Book { path, title }
        })
        .collect();
    books.sort_by(|a, b| natural_cmp(&a.title.to_lowercase(), &b.title.to_lowercase()));
    books
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if e.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        if p.is_dir() {
            walk(&p, out);
        } else if EXTS.iter().any(|x| has_ext(&p, x)) {
            out.push(p);
        }
    }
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

/// A grid of covers. Rows wrap, so the column count follows the window
/// width: portrait and landscape need no special case.
pub fn view(
    shelf: Shelf,
    r: Renderer,
    progress: Progress,
    icons: Rc<Icons>,
    open: impl Fn(&mut EventCx, usize) + Clone + 'static,
    settings: impl Fn(&mut EventCx) + Clone + 'static,
) -> Element {
    let notifier = r.notifier.clone();
    let body: Element = if shelf.books().is_empty() {
        let go = settings.clone();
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
            .on_click(move |cx| go(cx))
            .into(),
        ])
        .gap(16.0)
        .fill()
        .align(AlignItems::CENTER)
        .justify(JustifyContent::CENTER)
        .into()
    } else {
        let icons2 = icons.clone();
        let grid = watch(&notifier, move || {
            let books = shelf.books();
            let tiles: Vec<Element> = books
                .iter()
                .enumerate()
                .map(|(i, b)| tile(b, &r, &progress, &icons2, i, open.clone()))
                .collect();
            row(tiles)
                .wrap()
                .gap(16.0)
                .padding(16.0)
                .justify(JustifyContent::CENTER)
        });
        scroll(grid).fill().into()
    };
    column([
        // Escape here quits; in the reader it returns to this screen.
        on_back(|_| std::process::exit(0)).into(),
        row([
            text("Comics").size(26.0).color(Role::Ink).into(),
            spacer().grow(1.0).into(),
            icon_button(&icons.settings)
                .color(Role::Ink)
                .on_click(move |cx| settings(cx))
                .into(),
            icon_button(&icons.power)
                .color(Role::Ink)
                .on_click(|_| std::process::exit(0))
                .into(),
        ])
        .align(AlignItems::CENTER)
        .padding_xy(16.0, 8.0)
        .into(),
        body,
    ])
    .fill()
    .into()
}

fn tile(
    b: &Book,
    r: &Renderer,
    progress: &Progress,
    icons: &Icons,
    i: usize,
    open: impl Fn(&mut EventCx, usize) + 'static,
) -> Element {
    let cover: Element = match r.cover(&b.path) {
        Some(Some(bmp)) => {
            let w = (COVER_H * bmp.width() as f32 / bmp.height().max(1) as f32).min(TILE);
            dfui::widgets::image(bmp).width(w).radius(6.0).into()
        }
        other => container(text(if other.is_some() { "?" } else { "…" }).size(28.0))
            .width(TILE * 0.68)
            .height(COVER_H)
            .radius(6.0)
            .bg(Role::Surface)
            .align(AlignItems::CENTER)
            .justify(JustifyContent::CENTER)
            .into(),
    };
    let book = button(
        column([
            container(cover)
                .width(TILE)
                .height(COVER_H)
                .align(AlignItems::CENTER)
                .justify(JustifyContent::CENTER)
                .into(),
            text(&b.title)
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
    .on_click(move |cx| open(cx, i));

    // Outside the cover's button, so resetting doesn't also open the book.
    let reset = |shape: &dfui::Shape, color: Color| -> Element {
        let (p, path, n) = (progress.clone(), b.path.clone(), r.notifier.clone());
        icon_button(shape)
            .size(20.0)
            .color(color)
            .on_click(move |_| {
                p.reset(&path);
                n.notify();
            })
            .into()
    };
    let status: Element = match progress.status(&b.path) {
        Status::Unread => spacer().into(),
        Status::Reading(frac) => row([
            container(progress_bar(frac))
                .grow(1.0)
                .shrink(1.0)
                .min_width(0.0)
                .into(),
            reset(&icons.close, Color::hex(0x9a9aa4)),
        ])
        .gap(4.0)
        .align(AlignItems::CENTER)
        .into(),
        Status::Read => row([
            text("Read").size(14.0).color(Role::Muted).into(),
            spacer().grow(1.0).into(),
            reset(&icons.read, READ),
        ])
        .align(AlignItems::CENTER)
        .into(),
    };
    column([book.into(), container(status).height(STATUS_H).into()])
        .gap(4.0)
        .padding_xy(10.0, 10.0)
        .width(TILE + 20.0)
        .bg(Role::Surface)
        .radius(8.0)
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
        let titles: Vec<String> = scan(&dir).into_iter().map(|b| b.title).collect();
        assert_eq!(titles, ["b", "c", "vol 2", "vol 10"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
