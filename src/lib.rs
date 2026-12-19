mod icons;
pub mod library;
pub mod progress;
pub mod reader;
pub mod render;

use std::path::Path;
use std::rc::Rc;

use dfui::widgets::{Styled, stateful};
use dfui::{App, Color, Element, Theme};

use icons::Icons;
use library::Book;
use progress::Progress;
use reader::SharedUi;
use render::Renderer;

#[derive(Clone, Copy, Default, PartialEq)]
enum Screen {
    #[default]
    Library,
    Reader(usize),
}

/// The app: a library screen and a reader screen.
pub struct Comics {
    books: Rc<Vec<Book>>,
    renderer: Renderer,
    progress: Progress,
    icons: Rc<Icons>,
    /// Reader page and settings, kept across rebuilds and books.
    pub ui: SharedUi,
}

impl Comics {
    pub fn new(root: &Path) -> Self {
        let books = library::scan(root);
        eprintln!("{} comics in {}", books.len(), root.display());
        Comics {
            books: Rc::new(books),
            renderer: Renderer::start(),
            progress: Progress::load(),
            icons: Rc::new(Icons::load()),
            ui: SharedUi::default(),
        }
    }
}

impl App for Comics {
    fn view(&self) -> Element {
        let (books, r, progress) = (
            self.books.clone(),
            self.renderer.clone(),
            self.progress.clone(),
        );
        let (icons, ui) = (self.icons.clone(), self.ui.clone());
        stateful(move |screen: &Screen, h| -> Element {
            match *screen {
                Screen::Library => {
                    let (books2, progress2, ui) = (books.clone(), progress.clone(), ui.clone());
                    library::view(
                        books.clone(),
                        r.clone(),
                        progress.clone(),
                        icons.clone(),
                        move |cx, i| {
                            let mut u = ui.borrow_mut();
                            u.page = progress2.page(&books2[i].path);
                            u.menu = false;
                            cx.update(h, move |s: &mut Screen| *s = Screen::Reader(i))
                        },
                    )
                }
                Screen::Reader(i) => reader::view(
                    &books[i],
                    r.clone(),
                    progress.clone(),
                    ui.clone(),
                    icons.clone(),
                    Rc::new(move |cx| cx.update(h, |s: &mut Screen| *s = Screen::Library)),
                ),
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
        }
    }

    fn fullscreen(&self) -> bool {
        true
    }

    fn title(&self) -> String {
        "Comics".into()
    }
}
