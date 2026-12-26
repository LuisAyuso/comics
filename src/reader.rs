//! The reader: drag moves the page, a tap turns to the next one, a swipe
//! turns either way, a long press opens a floating menu with everything else.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use dfui::taffy::{AlignItems, JustifyContent, LengthPercentageAuto, Size, Style};
use dfui::widgets::{
    Styled, block_pointer, button, column, container, icon, icon_button, on_back, on_key, row,
    spinner, text, watch,
};
use dfui::{
    Bitmap, Color, Element, Event, EventCx, Instant, Key, PaintCx, Rect, Role, Shadow, Shape,
    Widget,
};

use crate::icons::Icons;
use crate::library::Book;
use crate::progress::Progress;
use crate::render::Renderer;

/// The most the crop zooms in: a sixth of each edge cut away.
pub const MAX_ZOOM: f32 = 1.5;
/// The most a pinch zooms in to look at details, on top of the crop.
const MAX_PEEK: f32 = 4.0;

/// Pages rendered ahead of the ones on screen.
const READ_AHEAD: u32 = 3;
const LONG_PRESS: Duration = Duration::from_millis(500);
const SLOP: f32 = 10.0;
/// How far two fingers spread or close before they pinch: less is a
/// two-finger tap, whose fingers never hold quite still.
const PINCH_SLOP: f32 = 0.08;
/// How far sideways a finger ends from where it came down to turn the page.
const SWIPE: f32 = 60.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Fit {
    Height,
    Width,
}

/// Reader state that outlives rebuilds and books: the app keeps one.
pub struct Ui {
    pub page: u32,
    /// How pages fit the screen, in portrait and in landscape.
    pub fit: [Fit; 2],
    /// Two pages side by side, when the screen is landscape.
    pub two: bool,
    /// Pairs pages 0–1, 2–3… instead of the cover alone, then 1–2, 3–4…
    pub offset: bool,
    pub menu: bool,
    /// The crop bar is open above the menu, and a pinch or a drag sets the
    /// crop instead of zooming in or moving around.
    pub crop: bool,
    /// How far each page is zoomed to cut its margins away, in portrait and
    /// in landscape: 1 shows the whole page.
    pub zoom: [f32; 2],
    /// How far each zoomed page is moved off its centre, in portrait and in
    /// landscape, as a share of the page's size: at most half the zoom
    /// past 1 either way, so the page still covers its place.
    pub shift: [(f32, f32); 2],
    /// Where the zoom is kept; none keeps it in memory only.
    zoom_file: Option<PathBuf>,
    landscape: bool,
}

impl Ui {
    /// Reads how pages show in portrait and in landscape from `file` and
    /// keeps them there from now on. Lines are a crop zoom, its shift and
    /// the fit, `portrait 1.12 0.01 -0.03 width`; what a line leaves out
    /// stays centred and fitted to the height.
    pub fn load_zoom(&mut self, file: PathBuf) {
        for line in std::fs::read_to_string(&file).unwrap_or_default().lines() {
            let words: Vec<&str> = line.split_whitespace().collect();
            let i = match words.first() {
                Some(&"portrait") => 0,
                Some(&"landscape") => 1,
                _ => continue,
            };
            let num = |n: usize| words.get(n).and_then(|w| w.parse::<f32>().ok());
            let Some(z) = num(1) else {
                continue;
            };
            self.zoom[i] = z.clamp(1.0, MAX_ZOOM);
            let (x, y) = (num(2).unwrap_or(0.0), num(3).unwrap_or(0.0));
            self.shift[i] = clamp_shift((x, y), self.zoom[i]);
            self.fit[i] = match words.get(4) {
                Some(&"width") => Fit::Width,
                _ => Fit::Height,
            };
        }
        self.zoom_file = Some(file);
    }

    /// The fit for the screen's current shape.
    pub fn current_fit(&self) -> Fit {
        self.fit[self.landscape as usize]
    }

    /// Fits the pages for the current shape only, and keeps it.
    fn set_fit(&mut self, fit: Fit) {
        self.fit[self.landscape as usize] = fit;
        self.save();
    }

    /// The zoom for the screen's current shape.
    pub fn current_zoom(&self) -> f32 {
        self.zoom[self.landscape as usize]
    }

    /// The shift for the screen's current shape.
    pub fn current_shift(&self) -> (f32, f32) {
        self.shift[self.landscape as usize]
    }

    /// Zooms the current shape's crop; [`Ui::save`] keeps it.
    fn set_zoom(&mut self, z: f32) {
        let i = self.landscape as usize;
        self.zoom[i] = z.clamp(1.0, MAX_ZOOM);
        // Zooming out leaves less room to move the page.
        self.shift[i] = clamp_shift(self.shift[i], self.zoom[i]);
    }

    /// Moves the current shape's crop by a share of the page's size;
    /// [`Ui::save`] keeps it.
    fn move_crop(&mut self, by: (f32, f32)) {
        let i = self.landscape as usize;
        let (x, y) = self.shift[i];
        self.shift[i] = clamp_shift((x + by.0, y + by.1), self.zoom[i]);
    }

    /// Back to the whole page, for the current shape.
    fn reset_crop(&mut self) {
        let i = self.landscape as usize;
        self.zoom[i] = 1.0;
        self.shift[i] = (0.0, 0.0);
        self.save();
    }

    /// Writes the fits and crops down; a crop once its gesture ends rather
    /// than on each step.
    fn save(&mut self) {
        // As precise as the file keeps them, so a restart changes nothing.
        let round = |v: f32| (v * 1000.0).round() / 1000.0;
        for i in 0..2 {
            self.zoom[i] = round(self.zoom[i]);
            self.shift[i] = (round(self.shift[i].0), round(self.shift[i].1));
        }
        let Some(f) = &self.zoom_file else {
            return;
        };
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let line = |k: &str, i: usize| {
            let (z, (x, y)) = (self.zoom[i], self.shift[i]);
            let fit = match self.fit[i] {
                Fit::Height => "height",
                Fit::Width => "width",
            };
            format!("{k} {z:.3} {x:.3} {y:.3} {fit}\n")
        };
        let _ = std::fs::write(f, line("portrait", 0) + &line("landscape", 1));
    }
}

/// A shift that keeps a page zoomed by `z` covering its place.
fn clamp_shift((x, y): (f32, f32), z: f32) -> (f32, f32) {
    let m = (z - 1.0) / 2.0;
    (x.clamp(-m, m), y.clamp(-m, m))
}

impl Default for Ui {
    fn default() -> Self {
        Ui {
            page: 0,
            fit: [Fit::Height; 2],
            two: true,
            offset: false,
            menu: false,
            crop: false,
            zoom: [1.0; 2],
            shift: [(0.0, 0.0); 2],
            zoom_file: None,
            landscape: false,
        }
    }
}

pub type SharedUi = Rc<RefCell<Ui>>;

/// What the reader's widgets share for one build.
#[derive(Clone)]
struct Ctx {
    r: Renderer,
    path: Rc<PathBuf>,
    count: u32,
    ui: SharedUi,
    progress: Progress,
    icons: Rc<Icons>,
    back: Rc<dyn Fn(&mut EventCx)>,
}

impl Ctx {
    fn two(&self) -> bool {
        let u = self.ui.borrow();
        u.two && u.landscape && self.count > 1
    }

    /// The first page that pairs with the next one.
    fn first_pair(&self) -> u32 {
        if self.ui.borrow().offset { 0 } else { 1 }
    }

    /// The first page of the spread showing `p`.
    fn start(&self, p: u32) -> u32 {
        let off = self.first_pair();
        if !self.two() || p < off {
            p
        } else {
            p - (p - off) % 2
        }
    }

    fn shown(&self, start: u32) -> u32 {
        if self.two() && start >= self.first_pair() && start + 1 < self.count {
            2
        } else {
            1
        }
    }

    fn next(&self, p: u32) -> u32 {
        let s = self.start(p);
        (s + self.shown(s)).min(self.count - 1)
    }

    fn prev(&self, p: u32) -> u32 {
        let s = self.start(p);
        if s == 0 { 0 } else { self.start(s - 1) }
    }

    fn page(&self) -> u32 {
        self.ui.borrow().page.min(self.count - 1)
    }

    fn set(&self, f: impl FnOnce(&mut Ui)) {
        f(&mut self.ui.borrow_mut());
        self.r.notifier.notify();
    }

    fn go(&self, page: u32) {
        let page = page.min(self.count - 1);
        // The last page on screen, so the final spread counts as read.
        let s = self.start(page);
        let seen = (s + self.shown(s) - 1).max(page);
        self.progress.set(&self.path, seen, self.count);
        self.set(|u| u.page = page);
    }
}

pub fn view(
    book: &Book,
    r: Renderer,
    progress: Progress,
    ui: SharedUi,
    icons: Rc<Icons>,
    back: Rc<dyn Fn(&mut EventCx)>,
) -> Element {
    let path = Rc::new(book.path.clone());
    let notifier = r.notifier.clone();
    watch(&notifier, move || -> Element {
        let count = match r.count(&path) {
            None => return centered(spinner().size(48.0).into()),
            Some(Err(e)) => {
                let b = back.clone();
                return centered(
                    column([
                        text(format!("Can't open: {e}")).color(Role::Ink).into(),
                        item(&icons.library, "Library", move |cx| b(cx)),
                    ])
                    .gap(16.0)
                    .into(),
                );
            }
            Some(Ok(n)) => n.max(1),
        };
        reader(Ctx {
            r: r.clone(),
            path: path.clone(),
            count,
            ui: ui.clone(),
            progress: progress.clone(),
            icons: icons.clone(),
            back: back.clone(),
        })
    })
    .fill()
    .into()
}

fn centered(e: Element) -> Element {
    column([e])
        .fill()
        .align(AlignItems::CENTER)
        .justify(JustifyContent::CENTER)
        .into()
}

fn reader(c: Ctx) -> Element {
    let b = c.back.clone();
    let keys = c.clone();
    let mut items: Vec<Element> = vec![
        on_back(move |cx| b(cx)).into(),
        on_key(move |ecx, k| {
            let page = keys.page();
            let to = match k {
                Key::Right | Key::Down | Key::PageDown | Key::Char(' ') => keys.next(page),
                Key::Left | Key::Up | Key::PageUp => keys.prev(page),
                Key::Home => 0,
                Key::End => keys.count - 1,
                _ => return,
            };
            keys.go(to);
            ecx.stop();
        })
        .into(),
        Element::new(PageView { cx: c.clone() }).key(1),
    ];
    if c.ui.borrow().menu {
        items.push(menu(&c));
    }
    column(items).fill().into()
}

/// One menu entry: an icon and what it does.
fn item(shape: &Shape, label: impl Into<String>, f: impl Fn(&mut EventCx) + 'static) -> Element {
    button(
        row([
            icon(shape).color(Role::Ink).into(),
            text(label).size(16.0).color(Role::Ink).into(),
        ])
        .gap(8.0)
        .align(AlignItems::CENTER),
    )
    .color(Role::Surface)
    .flat()
    .padding_xy(12.0, 10.0)
    .on_click(move |cx| f(cx))
    .into()
}

/// A toolbar at the bottom centre, always in the same place. Its entries
/// sit in a row and wrap to more lines when the screen is too narrow.
fn menu(c: &Ctx) -> Element {
    let (page, fit, two_on, landscape, crop_on) = {
        let u = c.ui.borrow();
        (u.page, u.current_fit(), u.two, u.landscape, u.crop)
    };
    let ic = &c.icons;
    let s = c.start(page.min(c.count - 1));
    let status = if c.shown(s) == 2 {
        format!("{}–{} / {}", s + 1, s + 2, c.count)
    } else {
        format!("{} / {}", s + 1, c.count)
    };

    let fit_item = {
        let c = c.clone();
        match fit {
            Fit::Height => item(&ic.fit_width, "Fit width", move |_| {
                c.set(|u| u.set_fit(Fit::Width))
            }),
            Fit::Width => item(&ic.fit_height, "Fit height", move |_| {
                c.set(|u| u.set_fit(Fit::Height))
            }),
        }
    };
    let (hide, prev, next, shift, lib, two) = (
        c.clone(),
        c.clone(),
        c.clone(),
        c.clone(),
        c.clone(),
        c.clone(),
    );
    let mut items = vec![
        text(status)
            .size(16.0)
            .color(Role::Muted)
            .padding_xy(12.0, 0.0)
            .into(),
        item(&ic.prev, "Prev", move |_| prev.go(prev.prev(prev.page()))),
        item(&ic.next, "Next", move |_| next.go(next.next(next.page()))),
        fit_item,
        {
            let c = c.clone();
            item(&ic.crop, "Crop", move |_| c.set(|u| u.crop = !u.crop))
        },
    ];
    // Entries that can't act here are left out rather than greyed.
    if landscape {
        let (shape, label) = if two_on {
            (&ic.one_page, "One page")
        } else {
            (&ic.two_pages, "Two pages")
        };
        items.push(item(shape, label, move |_| two.set(|u| u.two = !u.two)));
        if two_on {
            items.push(item(&ic.shift, "Shift pairs", move |_| {
                shift.set(|u| u.offset = !u.offset)
            }));
        }
    }
    items.extend([
        item(&ic.library, "Library", move |cx| {
            lib.set(|u| u.menu = false);
            (lib.back)(cx)
        }),
        icon_button(&ic.close)
            .color(Role::Ink)
            .on_click(move |_| {
                hide.set(|u| {
                    u.menu = false;
                    u.crop = false;
                })
            })
            .into(),
    ]);
    let body = row(items)
        .wrap()
        .gap(4.0)
        .align(AlignItems::CENTER)
        .justify(JustifyContent::CENTER);

    let mut panels = Vec::new();
    if crop_on {
        panels.push(floating(crop_bar(c), Some(520.0)));
    }
    panels.push(floating(body, None));
    // Spans the bottom to centre the panels; only the panels stop touches.
    column(panels)
        .gap(10.0)
        .align(AlignItems::CENTER)
        .padding_xy(16.0, 0.0)
        .absolute()
        .inset_left(0.0)
        .inset_right(0.0)
        .inset_bottom(16.0)
        .into()
}

/// A floating panel, bounded by the screen so its row wraps instead of
/// running off it; block_pointer keeps a tap on it from turning the page.
fn floating(body: impl Into<Element>, width: Option<f32>) -> Element {
    let mut panel = container(body)
        .bg(Role::Surface)
        .radius(14.0)
        .padding(8.0)
        .shadow(Shadow {
            color: Color::BLACK.alpha(0.6),
            offset: (0.0, 4.0),
            blur: 16.0,
        });
    if let Some(w) = width {
        panel = panel.width(w);
    }
    block_pointer(panel.max_fill_width())
        .max_fill_width()
        .into()
}

/// The second bar, while pinching sets the crop: how far the pages are
/// zoomed in to cut their margins away, kept apart for portrait and
/// landscape.
fn crop_bar(c: &Ctx) -> Element {
    let (z, landscape) = {
        let u = c.ui.borrow();
        (u.current_zoom(), u.landscape)
    };
    let reset = c.clone();
    row([
        icon(&c.icons.crop)
            .color(Role::Ink)
            .padding_xy(8.0, 0.0)
            .into(),
        text("Pinch to zoom, drag to move")
            .size(16.0)
            .color(Role::Ink)
            .grow(1.0)
            .shrink(1.0)
            .min_width(0.0)
            .into(),
        text(format!("{:.0}%", z * 100.0))
            .size(16.0)
            .color(Role::Ink)
            .width(52.0)
            .into(),
        text(if landscape { "Landscape" } else { "Portrait" })
            .size(14.0)
            .color(Role::Muted)
            .into(),
        button(text("Reset").size(14.0).color(Role::Ink))
            .color(Role::Surface)
            .flat()
            .padding_xy(10.0, 8.0)
            .on_click(move |_| reset.set(|u| u.reset_crop()))
            .into(),
    ])
    .gap(8.0)
    .align(AlignItems::CENTER)
    .fill_width()
    .into()
}

struct ViewState {
    /// The spread whose scroll position `pan` is.
    start: Option<u32>,
    /// Top-left of the pages relative to the view, ≤ 0 where they overflow.
    pan: (f32, f32),
    /// The pages' size at the last paint, before `peek`.
    size: (f32, f32),
    /// A pinch's zoom on top of the crop, to look at details: 1 is none.
    /// It lasts, dragged around, until a tap or a turn of the page.
    peek: f32,
    /// Where `pan` was before the pinch, to go back to after it.
    before_peek: Option<(f32, f32)>,
    /// The first page's place at the last paint, to turn a drag that moves
    /// the crop into a share of the page.
    slot: (f32, f32),
    press: Option<Press>,
}

impl Default for ViewState {
    fn default() -> Self {
        ViewState {
            start: None,
            pan: (0.0, 0.0),
            size: (0.0, 0.0),
            peek: 1.0,
            before_peek: None,
            slot: (1.0, 1.0),
            press: None,
        }
    }
}

struct Press {
    at: (f32, f32),
    last: (f32, f32),
    t0: Instant,
    moved: bool,
    /// The long press already opened the menu.
    fired: bool,
    /// A second finger came down: the press sent pinches.
    two: bool,
    /// How far the fingers spread since the second one came down, until
    /// they pass [`PINCH_SLOP`] and pinch.
    spread: f32,
    pinching: bool,
    /// The pages' left and right edges were on screen as the finger came
    /// down, so a swipe that way has nothing left to uncover.
    edges: (bool, bool),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Turn {
    Next,
    Prev,
}

impl Press {
    /// The turn a finger lifted now asks for: left for the next page, right
    /// for the previous one. A mostly vertical drag, one that pinched, or
    /// one that had more of the page to uncover is no swipe.
    fn swipe(&self) -> Option<Turn> {
        let (dx, dy) = (self.last.0 - self.at.0, self.last.1 - self.at.1);
        if self.two || self.fired || dx.abs() < SWIPE || dx.abs() < dy.abs() * 1.5 {
            return None;
        }
        match self.edges {
            (_, true) if dx < 0.0 => Some(Turn::Next),
            (true, _) if dx > 0.0 => Some(Turn::Prev),
            _ => None,
        }
    }
}

impl ViewState {
    fn sync(&mut self, start: u32) {
        if self.start != Some(start) {
            self.start = Some(start);
            self.pan = (0.0, 0.0);
            self.peek = 1.0;
            self.before_peek = None;
        }
    }

    /// The pages' size as they show, pinch included.
    fn shown(&self) -> (f32, f32) {
        (self.size.0 * self.peek, self.size.1 * self.peek)
    }

    fn clamp(&mut self, view: Rect) {
        let (w, h) = self.shown();
        let lo = ((view.w - w).min(0.0), (view.h - h).min(0.0));
        self.pan = (self.pan.0.clamp(lo.0, 0.0), self.pan.1.clamp(lo.1, 0.0));
    }

    /// Top-left of the pages relative to the view: centred along a side
    /// they fit in, panned along one they overflow.
    fn origin(&self, view: Rect) -> (f32, f32) {
        let (w, h) = self.shown();
        (
            if w <= view.w {
                (view.w - w) / 2.0
            } else {
                self.pan.0
            },
            if h <= view.h {
                (view.h - h) / 2.0
            } else {
                self.pan.1
            },
        )
    }

    /// Whether the pages' left and right edges are on screen.
    fn edges(&self, view: Rect) -> (bool, bool) {
        let x = self.origin(view).0;
        (x >= -0.5, x + self.shown().0 <= view.w + 0.5)
    }

    /// Zooms in or out by `scale` about `at`, relative to the view, keeping
    /// the point under the fingers where it is.
    fn pinch(&mut self, view: Rect, at: (f32, f32), scale: f32) {
        let peek = (self.peek * scale).clamp(1.0, MAX_PEEK);
        let k = peek / self.peek;
        let o = self.origin(view);
        self.before_peek.get_or_insert(self.pan);
        self.peek = peek;
        self.pan = (at.0 - (at.0 - o.0) * k, at.1 - (at.1 - o.1) * k);
        self.clamp(view);
    }

    /// Back to the crop and to where the pages were before the pinch.
    fn end_peek(&mut self, view: Rect) {
        self.peek = 1.0;
        if let Some(p) = self.before_peek.take() {
            self.pan = p;
        }
        self.clamp(view);
    }
}

/// The current page or spread, fitted to whatever box the window gives it.
/// Portrait or landscape is read from that box as it paints, so a screen
/// rotation is just another resize.
struct PageView {
    cx: Ctx,
}

impl Widget for PageView {
    fn style(&self) -> Style {
        Style {
            flex_grow: 1.0,
            flex_shrink: 1.0,
            min_size: Size {
                width: LengthPercentageAuto::length(0.0),
                height: LengthPercentageAuto::length(0.0),
            },
            ..Style::default()
        }
    }

    fn paint(&self, pcx: &mut PaintCx) {
        let view = pcx.rect;
        let c = &self.cx;
        let landscape = view.w > view.h;
        let turned = {
            let mut u = c.ui.borrow_mut();
            std::mem::replace(&mut u.landscape, landscape) != landscape
        };
        if turned {
            // The spread and the menu depend on it.
            c.r.notifier.notify();
        }

        let s = c.start(c.page());
        let n = c.shown(s);
        let (fit, zoom, shift, cropping) = {
            let u = c.ui.borrow();
            (u.current_fit(), u.current_zoom(), u.current_shift(), u.crop)
        };
        let peek = pcx.with_state(|st: &mut ViewState, _| {
            st.sync(s);
            // The crop is chosen on the pages as they are cropped.
            if cropping && st.peek > 1.0 {
                st.end_peek(view);
            }
            st.peek
        });
        // Rendered as large as they show, zoomed, so the crop stays sharp.
        // A pinch only lasts a moment: well into one, the pages are drawn
        // twice as sharp, and nothing is read ahead at that size.
        let detail = if peek >= 1.5 { 2.0 } else { 1.0 };
        let k = pcx.scale() * zoom * detail;
        let (want_w, want_h) = match fit {
            Fit::Height => (f32::MAX, view.h * k),
            Fit::Width => (view.w / n as f32 * k, f32::MAX),
        };
        // On screen first, then the next three pages, then the previous
        // spread, so turning either way usually finds its pages ready.
        let visible: Vec<u32> = (s..s + n).collect();
        let mut ahead: Vec<u32> = Vec::new();
        if detail == 1.0 {
            ahead.extend(s + n..(s + n + READ_AHEAD).min(c.count));
            ahead.extend(c.prev(s)..s);
        }
        let pages: Vec<Option<Bitmap>> = c.r.pages(&c.path, &visible, &ahead, want_w, want_h);

        let aspects: Vec<f32> = pages
            .iter()
            .map(|p| {
                p.as_ref()
                    .map_or(0.66, |b| b.width() as f32 / b.height().max(1) as f32)
            })
            .collect();
        let total: f32 = aspects.iter().sum();
        let (cw, ch) = match fit {
            Fit::Height => (view.h * total, view.h),
            Fit::Width => (view.w, view.w / total),
        };
        let (o, ch) = pcx.with_state(|st: &mut ViewState, _| {
            st.size = (cw, ch);
            st.clamp(view);
            let ch = st.shown().1;
            st.slot = (ch * aspects.first().copied().unwrap_or(0.66), ch);
            (st.origin(view), ch)
        });
        let mut x = view.x + o.0;
        let y = view.y + o.1;
        pcx.with_clip(view, |pcx| {
            for (p, a) in pages.iter().zip(&aspects) {
                let r = Rect::new(x, y, ch * a, ch);
                // Each page grows inside its own slot, about its centre moved
                // by the shift, so a spread loses its margins at the spine too.
                let big = Rect::new(
                    r.x - r.w * ((zoom - 1.0) / 2.0 - shift.0),
                    r.y - r.h * ((zoom - 1.0) / 2.0 - shift.1),
                    r.w * zoom,
                    r.h * zoom,
                );
                pcx.with_clip(r, |pcx| match p {
                    Some(b) => pcx.image(big, b, 0.0, Color::WHITE),
                    None => pcx.fill(r, 0.0, Color::hex(0x202020)),
                });
                x += r.w;
            }
        });
        if pages.iter().any(Option::is_none) {
            pcx.request_frame();
        }

        // A press held still long enough opens the menu.
        let long = pcx.with_state(|st: &mut ViewState, pcx| {
            let p = st.press.as_mut().filter(|p| !p.moved && !p.fired)?;
            let due = p.t0 + LONG_PRESS;
            if pcx.now >= due {
                p.fired = true;
                Some(())
            } else {
                pcx.request_frame_at(due);
                None
            }
        });
        if long.is_some() {
            c.set(|u| u.menu = true);
        }
    }

    fn event(&self, ev: &Event, ecx: &mut EventCx) {
        if crate::render::trace() {
            match ev {
                Event::PointerMove { .. } => {}
                ev => eprintln!("input {ev:?}"),
            }
        }
        let view = ecx.rect;
        let c = self.cx.clone();
        enum Act {
            None,
            Tap,
            /// Swiped sideways, not zoomed in by a pinch.
            Swipe(Turn),
            Menu,
            /// Pinched while cropping: the zoom it sets, and whether the
            /// gesture is over (ctrl+wheel has no fingers to lift).
            Zoom(f32, bool),
            /// Dragged while cropping: the page moves by this share of it.
            Move((f32, f32)),
            /// A drag or pinch setting the crop ended.
            Save,
            /// A right click or a two-finger tap: the menu opens or closes.
            ToggleMenu,
        }
        let cropping = c.ui.borrow().crop;
        let act = ecx.with_state(|st: &mut ViewState, ecx| match *ev {
            Event::PointerDown { x, y } if ecx.hit(x, y) => {
                ecx.capture();
                st.press = Some(Press {
                    at: (x, y),
                    last: (x, y),
                    t0: ecx.now,
                    moved: false,
                    fired: false,
                    two: false,
                    spread: 1.0,
                    pinching: false,
                    edges: st.edges(view),
                });
                // Paints when the press turns long, to open the menu.
                ecx.request_frame_at(ecx.now + LONG_PRESS);
                Act::None
            }
            Event::PointerMove { x, y } => {
                let Some(p) = &mut st.press else {
                    return Act::None;
                };
                p.moved |= (x - p.at.0).hypot(y - p.at.1) > SLOP;
                let step = (x - p.last.0, y - p.last.1);
                p.last = (x, y);
                if !p.moved || p.fired {
                    Act::None
                } else if cropping {
                    // The page follows the finger inside its place.
                    Act::Move((step.0 / st.slot.0, step.1 / st.slot.1))
                } else {
                    st.pan.0 += step.0;
                    st.pan.1 += step.1;
                    st.clamp(view);
                    ecx.request_redraw();
                    Act::None
                }
            }
            Event::ContextMenu { x, y } if ecx.hit(x, y) => Act::ToggleMenu,
            Event::Pinch { x, y, scale } => {
                if st.press.is_none() && !ecx.hit(x, y) {
                    return Act::None;
                }
                let mut scale = scale;
                if let Some(p) = &mut st.press {
                    p.two = true;
                    if !p.pinching {
                        // Held back until the fingers clearly spread or
                        // close, then applied all at once.
                        p.spread *= scale;
                        if (p.spread - 1.0).abs() < PINCH_SLOP {
                            return Act::None;
                        }
                        p.pinching = true;
                        scale = p.spread;
                    }
                    // Lifting after a pinch is no tap.
                    p.moved = true;
                }
                if cropping {
                    let z = c.ui.borrow().current_zoom() * scale;
                    Act::Zoom(z, st.press.is_none())
                } else {
                    st.pinch(view, (x - view.x, y - view.y), scale);
                    ecx.request_redraw();
                    Act::None
                }
            }
            Event::PointerUp { .. } => match st.press.take() {
                // Two fingers down and up again, not moved, nor held long.
                Some(p) if p.two && !p.moved && !p.fired => {
                    if ecx.now < p.t0 + LONG_PRESS {
                        Act::ToggleMenu
                    } else {
                        Act::Menu
                    }
                }
                Some(p) if !p.moved && !p.fired => {
                    if ecx.now < p.t0 + LONG_PRESS && st.peek > 1.0 {
                        // Zoomed in, a tap only zooms back out.
                        st.end_peek(view);
                        ecx.request_redraw();
                        Act::None
                    } else if ecx.now < p.t0 + LONG_PRESS {
                        Act::Tap
                    } else {
                        Act::Menu
                    }
                }
                Some(p) if cropping && p.moved => Act::Save,
                // Zoomed in by a pinch, a drag only looks around.
                Some(p) if p.moved && st.peek <= 1.0 => p.swipe().map_or(Act::None, Act::Swipe),
                _ => Act::None,
            },
            Event::Cancel => match st.press.take() {
                Some(p) if cropping && p.moved => Act::Save,
                _ => Act::None,
            },
            _ => Act::None,
        });
        match act {
            Act::None => {}
            Act::Tap | Act::Swipe(Turn::Next) => c.go(c.next(c.page())),
            Act::Swipe(Turn::Prev) => c.go(c.prev(c.page())),
            Act::Menu => c.set(|u| u.menu = true),
            Act::Zoom(z, done) => c.set(|u| {
                u.set_zoom(z);
                if done {
                    u.save();
                }
            }),
            // Only the pages change, not the bars: no rebuild.
            Act::Move(by) => {
                c.ui.borrow_mut().move_crop(by);
                ecx.request_redraw();
            }
            Act::Save => c.set(|u| u.save()),
            Act::ToggleMenu => c.set(|u| {
                // Closing it closes the crop bar too, as its × does.
                u.crop &= !u.menu;
                u.menu = !u.menu;
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinch_keeps_the_point_under_the_fingers_and_springs_back() {
        let view = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let mut st = ViewState {
            size: (1000.0, 2000.0),
            pan: (0.0, -300.0),
            ..ViewState::default()
        };
        // The content point under (250, 400) before and after doubling.
        let at = (250.0, 400.0);
        let o = st.origin(view);
        let under = ((at.0 - o.0) / st.peek, (at.1 - o.1) / st.peek);
        st.pinch(view, at, 2.0);
        let o = st.origin(view);
        let now = ((at.0 - o.0) / st.peek, (at.1 - o.1) / st.peek);
        assert_eq!(st.peek, 2.0);
        assert!((under.0 - now.0).abs() < 1e-3 && (under.1 - now.1).abs() < 1e-3);

        // Never past the most, nor below the crop.
        st.pinch(view, at, 10.0);
        assert_eq!(st.peek, MAX_PEEK);
        st.pinch(view, at, 0.01);
        assert_eq!(st.peek, 1.0);

        st.pinch(view, at, 1.5);
        st.end_peek(view);
        assert_eq!((st.peek, st.pan), (1.0, (0.0, -300.0)));
    }

    fn near(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5
    }

    #[test]
    fn crops_move_only_as_far_as_the_zoom_allows_and_are_kept() {
        let file = std::env::temp_dir().join(format!("comics-shift-{}.txt", std::process::id()));
        std::fs::write(&file, "portrait 1.2\nlandscape 1.4 0.5 -0.05 width\n").unwrap();
        let mut u = Ui::default();
        u.load_zoom(file.clone());
        // An old line has no shift; one past the zoom's room is held in.
        assert!(near(u.shift[0], (0.0, 0.0)) && near(u.shift[1], (0.2, -0.05)));
        assert!(u.fit == [Fit::Height, Fit::Width]);

        u.landscape = true;
        u.move_crop((-0.3, -0.2));
        assert!(near(u.current_shift(), (-0.1, -0.2)), "{:?}", u.shift);
        // Zooming out pulls the page back into its place.
        u.set_zoom(1.1);
        u.save();
        assert!(near(u.current_shift(), (-0.05, -0.05)), "{:?}", u.shift);
        assert_eq!(u.shift[0], (0.0, 0.0), "portrait not moved");

        let mut again = Ui::default();
        again.load_zoom(file.clone());
        assert_eq!((again.zoom, again.shift), (u.zoom, u.shift));
        assert!(again.fit == u.fit);
        // Fitting in portrait leaves landscape alone, and is kept too.
        again.landscape = false;
        again.set_fit(Fit::Width);
        again.landscape = true;
        again.set_fit(Fit::Height);
        let mut third = Ui::default();
        third.load_zoom(file.clone());
        assert!(third.fit == [Fit::Width, Fit::Height]);
        again.landscape = true;
        again.reset_crop();
        assert_eq!(
            (again.current_zoom(), again.current_shift()),
            (1.0, (0.0, 0.0))
        );
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn swipes_turn_unless_the_page_has_more_to_uncover() {
        let view = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let drag = |st: &ViewState, dx: f32, dy: f32| Press {
            at: (500.0, 400.0),
            last: (500.0 + dx, 400.0 + dy),
            t0: Instant::now(),
            moved: true,
            fired: false,
            two: false,
            spread: 1.0,
            pinching: false,
            edges: st.edges(view),
        };
        let mut st = ViewState {
            size: (600.0, 800.0),
            ..ViewState::default()
        };
        assert_eq!(drag(&st, -100.0, 20.0).swipe(), Some(Turn::Next));
        assert_eq!(drag(&st, 100.0, -20.0).swipe(), Some(Turn::Prev));
        assert_eq!(drag(&st, -30.0, 0.0).swipe(), None, "too short");
        assert_eq!(drag(&st, -100.0, 90.0).swipe(), None, "too steep");
        let pinched = Press {
            two: true,
            ..drag(&st, -100.0, 0.0)
        };
        assert_eq!(pinched.swipe(), None);

        // Wider than the screen: at its left edge, then moved to its right.
        st.size.0 = 1500.0;
        assert_eq!(drag(&st, -100.0, 0.0).swipe(), None);
        assert_eq!(drag(&st, 100.0, 0.0).swipe(), Some(Turn::Prev));
        st.pan.0 = -500.0;
        assert_eq!(drag(&st, -100.0, 0.0).swipe(), Some(Turn::Next));
        assert_eq!(drag(&st, 100.0, 0.0).swipe(), None);
    }

    #[test]
    fn a_new_page_drops_the_pinch() {
        let view = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let mut st = ViewState {
            size: (500.0, 800.0),
            ..ViewState::default()
        };
        st.sync(0);
        st.pinch(view, (500.0, 400.0), 3.0);
        st.sync(2);
        assert_eq!((st.peek, st.before_peek), (1.0, None));
    }
}
