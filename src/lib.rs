mod icons;
pub mod library;
pub mod progress;
pub mod reader;
pub mod render;
mod settings;
pub mod shelf;

use std::cell::Cell;
use std::rc::Rc;

use dfui::widgets::{Styled, stateful};
use dfui::{App, Color, Element, EventCx, Theme};

use icons::Icons;
use progress::Progress;
use reader::SharedUi;
use render::Renderer;
use shelf::Shelf;

#[derive(Clone, Copy, Default, PartialEq)]
enum Screen {
    #[default]
    Library,
    Reader(usize),
    Settings,
}

/// The app: the library, the reader and the settings.
pub struct Comics {
    shelf: Shelf,
    renderer: Renderer,
    progress: Progress,
    icons: Rc<Icons>,
    nav: library::Nav,
    /// Whether the window is fullscreen; the library's button flips it.
    full: Rc<Cell<bool>>,
    /// Reader page and settings, kept across rebuilds and books.
    pub ui: SharedUi,
}

impl Comics {
    pub fn new(shelf: Shelf) -> Self {
        let app = Self::with_progress(shelf, Progress::load());
        app.ui
            .borrow_mut()
            .load_zoom(library::config_dir().join("zoom.txt"));
        app
    }

    /// With reading progress from somewhere else than the config directory.
    pub fn with_progress(shelf: Shelf, progress: Progress) -> Self {
        eprintln!(
            "{} comics in {} folders",
            shelf.books().len(),
            shelf.folders().len()
        );
        Comics {
            shelf,
            renderer: Renderer::start(),
            progress,
            icons: Rc::new(Icons::load()),
            nav: library::Nav::default(),
            full: Rc::new(Cell::new(true)),
            ui: SharedUi::default(),
        }
    }

    pub fn nav(&self) -> &library::Nav {
        &self.nav
    }

    pub fn shelf(&self) -> &Shelf {
        &self.shelf
    }
}

impl App for Comics {
    fn view(&self) -> Element {
        let (shelf, r, progress) = (
            self.shelf.clone(),
            self.renderer.clone(),
            self.progress.clone(),
        );
        let (icons, ui, nav) = (self.icons.clone(), self.ui.clone(), self.nav.clone());
        let full = self.full.clone();
        stateful(move |screen: &Screen, h| -> Element {
            let to_library: Rc<dyn Fn(&mut EventCx)> =
                Rc::new(move |cx| cx.update(h, |s: &mut Screen| *s = Screen::Library));
            match *screen {
                Screen::Library => {
                    let (shelf2, progress2, ui) = (shelf.clone(), progress.clone(), ui.clone());
                    library::view(
                        shelf.clone(),
                        r.clone(),
                        progress.clone(),
                        icons.clone(),
                        nav.clone(),
                        full.clone(),
                        move |cx, i| {
                            let mut u = ui.borrow_mut();
                            u.page = progress2.page(&shelf2.books()[i].path);
                            u.menu = false;
                            cx.update(h, move |s: &mut Screen| *s = Screen::Reader(i))
                        },
                        move |cx| cx.update(h, |s: &mut Screen| *s = Screen::Settings),
                    )
                }
                Screen::Reader(i) => match shelf.books().get(i) {
                    Some(book) => reader::view(
                        book,
                        r.clone(),
                        progress.clone(),
                        ui.clone(),
                        icons.clone(),
                        to_library,
                    ),
                    None => dfui::widgets::text("Book not found").into(),
                },
                Screen::Settings => settings::view(shelf.clone(), icons.clone(), to_library),
            }
        })
        .fill()
        .into()
    }

    fn theme(&self) -> Theme {
        Theme {
            background: Color::hex(0x121214),
            surface: Color::hex(0x24242a),
            ink: Color::hex(0xe8e8ec),
            muted: Color::hex(0x9a9aa4),
            accent: Color::hex(0xe0a030),
            on_accent: Color::hex(0x121214),
            selected: Color::hex(0x34343c),
            track: Color::hex(0x3a3a42),
            outline: Color::hex(0x6a6a74),
            divider: Color::hex(0x2e2e34),
            inverse: Color::hex(0xe8e8ec),
            on_inverse: Color::hex(0x121214),
            ..Theme::dark()
        }
    }

    fn fullscreen(&self) -> bool {
        self.full.get()
    }

    fn title(&self) -> String {
        "Comics".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dfui::{Bench, Event};

    #[test]
    fn the_corners_button_toggles_fullscreen() {
        let app = Comics::with_progress(Shelf::temporary(vec![]), Progress::default());
        let mut b = Bench::new(app, (1200.0, 800.0));
        for want in [false, true] {
            // Left of refresh, settings and power.
            let (x, y) = (1200.0 - 178.0, 30.0);
            b.event(Event::PointerDown { x, y });
            b.event(Event::PointerUp { x, y });
            b.update(|a| assert_eq!(a.fullscreen(), want));
        }
    }
}
