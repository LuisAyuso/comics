//! The reader: drag moves the page, a tap turns to the next one, a long
//! press opens a floating menu with everything else.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use dfui::taffy::{AlignItems, JustifyContent, LengthPercentageAuto, Size, Style};
use dfui::widgets::{
    Styled, block_pointer, button, column, container, icon, icon_button, on_back, on_key, row,
    slider, spinner, text, watch,
};
use dfui::{
    Bitmap, Color, Element, Event, EventCx, Instant, Key, PaintCx, Rect, Role, Shadow, Shape,
    Widget,
};

use crate::icons::Icons;
use crate::library::Book;
use crate::progress::Progress;
use crate::render::Renderer;

/// The most the crop slider zooms in: a sixth of each edge cut away.
pub const MAX_ZOOM: f32 = 1.5;

/// Pages rendered ahead of the ones on screen.
const READ_AHEAD: u32 = 3;
const LONG_PRESS: Duration = Duration::from_millis(500);
const SLOP: f32 = 10.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Fit {
    Height,
    Width,
}

/// Reader state that outlives rebuilds and books: the app keeps one.
pub struct Ui {
    pub page: u32,
    pub fit: Fit,
    /// Two pages side by side, when the screen is landscape.
    pub two: bool,
    /// Pairs pages 0–1, 2–3… instead of the cover alone, then 1–2, 3–4…
    pub offset: bool,
    pub menu: bool,
    /// The crop bar is open above the menu.
    pub crop: bool,
    /// How far each page is zoomed about its centre to cut its margins
    /// away, in portrait and in landscape: 1 shows the whole page.
    pub zoom: [f32; 2],
    /// Where the zoom is kept; none keeps it in memory only.
    zoom_file: Option<PathBuf>,
    landscape: bool,
}

impl Ui {
    /// Reads the zooms from `file` and keeps them there from now on. Lines
    /// are `portrait 1.12` and `landscape 1.05`.
    pub fn load_zoom(&mut self, file: PathBuf) {
        for line in std::fs::read_to_string(&file).unwrap_or_default().lines() {
            let Some((k, v)) = line.split_once(' ') else {
                continue;
            };
            let Ok(v) = v.trim().parse::<f32>() else {
                continue;
            };
            let v = v.clamp(1.0, MAX_ZOOM);
            match k {
                "portrait" => self.zoom[0] = v,
                "landscape" => self.zoom[1] = v,
                _ => {}
            }
        }
        self.zoom_file = Some(file);
    }

    /// The zoom for the screen's current shape.
    pub fn current_zoom(&self) -> f32 {
        self.zoom[self.landscape as usize]
    }

    fn set_zoom(&mut self, z: f32) {
        // As precise as the file keeps it, so a restart changes nothing.
        let z = (z.clamp(1.0, MAX_ZOOM) * 1000.0).round() / 1000.0;
        self.zoom[self.landscape as usize] = z;
        if let Some(f) = &self.zoom_file {
            if let Some(dir) = f.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let text = format!(
                "portrait {:.3}\nlandscape {:.3}\n",
                self.zoom[0], self.zoom[1]
            );
            let _ = std::fs::write(f, text);
        }
    }
}

impl Default for Ui {
    fn default() -> Self {
        Ui {
            page: 0,
            fit: Fit::Height,
            two: true,
            offset: false,
            menu: false,
            crop: false,
            zoom: [1.0; 2],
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
        (u.page, u.fit, u.two, u.landscape, u.crop)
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
                c.set(|u| u.fit = Fit::Width)
            }),
            Fit::Width => item(&ic.fit_height, "Fit height", move |_| {
                c.set(|u| u.fit = Fit::Height)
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
        item(&ic.power, "Close app", |_| dfui::quit()),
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
        panels.push(floating(crop_bar(c), Some(460.0)));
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

/// The second bar: a slider that zooms the pages in to cut their margins
/// away, kept apart for portrait and landscape.
fn crop_bar(c: &Ctx) -> Element {
    let (z, landscape) = {
        let u = c.ui.borrow();
        (u.current_zoom(), u.landscape)
    };
    let (set, reset) = (c.clone(), c.clone());
    row([
        icon(&c.icons.crop)
            .color(Role::Ink)
            .padding_xy(8.0, 0.0)
            .into(),
        slider(z, 1.0..=MAX_ZOOM)
            .on_change(move |_, v| set.set(|u| u.set_zoom(v)))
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
            .on_click(move |_| reset.set(|u| u.set_zoom(1.0)))
            .into(),
    ])
    .gap(8.0)
    .align(AlignItems::CENTER)
    .fill_width()
    .into()
}

#[derive(Default)]
struct ViewState {
    /// The spread whose scroll position `pan` is.
    start: Option<u32>,
    /// Top-left of the pages relative to the view, ≤ 0 where they overflow.
    pan: (f32, f32),
    /// The pages' size at the last paint.
    size: (f32, f32),
    press: Option<Press>,
}

struct Press {
    at: (f32, f32),
    last: (f32, f32),
    t0: Instant,
    moved: bool,
    /// The long press already opened the menu.
    fired: bool,
}

impl ViewState {
    fn sync(&mut self, start: u32) {
        if self.start != Some(start) {
            self.start = Some(start);
            self.pan = (0.0, 0.0);
        }
    }

    fn clamp(&mut self, view: Rect) {
        let lo = (
            (view.w - self.size.0).min(0.0),
            (view.h - self.size.1).min(0.0),
        );
        self.pan = (self.pan.0.clamp(lo.0, 0.0), self.pan.1.clamp(lo.1, 0.0));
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
        let (fit, zoom) = {
            let u = c.ui.borrow();
            (u.fit, u.current_zoom())
        };
        // Rendered as large as they show, zoomed, so the crop stays sharp.
        let k = pcx.scale() * zoom;
        let (want_w, want_h) = match fit {
            Fit::Height => (f32::MAX, view.h * k),
            Fit::Width => (view.w / n as f32 * k, f32::MAX),
        };
        // On screen first, then the next three pages, then the previous
        // spread, so turning either way usually finds its pages ready.
        let visible: Vec<u32> = (s..s + n).collect();
        let mut ahead: Vec<u32> = (s + n..(s + n + READ_AHEAD).min(c.count)).collect();
        ahead.extend(c.prev(s)..s);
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
        let pan = pcx.with_state(|st: &mut ViewState, _| {
            st.sync(s);
            st.size = (cw, ch);
            st.clamp(view);
            st.pan
        });
        let mut x = if cw <= view.w {
            view.x + (view.w - cw) / 2.0
        } else {
            view.x + pan.0
        };
        let y = if ch <= view.h {
            view.y + (view.h - ch) / 2.0
        } else {
            view.y + pan.1
        };
        pcx.with_clip(view, |pcx| {
            for (p, a) in pages.iter().zip(&aspects) {
                let r = Rect::new(x, y, ch * a, ch);
                // Each page grows about its own centre inside its own slot,
                // so a spread loses its margins at the spine too.
                let big = Rect::new(
                    r.x - r.w * (zoom - 1.0) / 2.0,
                    r.y - r.h * (zoom - 1.0) / 2.0,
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
        let view = ecx.rect;
        let c = self.cx.clone();
        enum Act {
            None,
            Tap,
            Menu,
        }
        let act = ecx.with_state(|st: &mut ViewState, ecx| match *ev {
            Event::PointerDown { x, y } if ecx.hit(x, y) => {
                ecx.capture();
                st.press = Some(Press {
                    at: (x, y),
                    last: (x, y),
                    t0: ecx.now,
                    moved: false,
                    fired: false,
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
                if p.moved && !p.fired {
                    st.pan.0 += step.0;
                    st.pan.1 += step.1;
                    st.clamp(view);
                    ecx.request_redraw();
                }
                Act::None
            }
            Event::PointerUp { .. } => match st.press.take() {
                Some(p) if !p.moved && !p.fired => {
                    if ecx.now < p.t0 + LONG_PRESS {
                        Act::Tap
                    } else {
                        Act::Menu
                    }
                }
                _ => Act::None,
            },
            Event::Cancel => {
                st.press = None;
                Act::None
            }
            _ => Act::None,
        });
        match act {
            Act::None => {}
            Act::Tap => c.go(c.next(c.page())),
            Act::Menu => c.set(|u| u.menu = true),
        }
    }
}
