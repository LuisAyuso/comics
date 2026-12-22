//! Lucide icons (https://lucide.dev, ISC), converted with dfui's svg2path from
//! `assets/lucide/` into `assets/icons/`.

use dfui::Shape;

macro_rules! load {
    ($name:literal) => {
        Shape::from_bytes(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/icons/",
            $name,
            ".path"
        )))
        .expect($name)
    };
}

pub struct Icons {
    pub prev: Shape,
    pub next: Shape,
    pub power: Shape,
    pub close: Shape,
    pub library: Shape,
    pub fit_width: Shape,
    pub fit_height: Shape,
    pub two_pages: Shape,
    pub one_page: Shape,
    pub shift: Shape,
    pub settings: Shape,
    pub remove: Shape,
    pub add_folder: Shape,
    pub read: Shape,
    pub menu: Shape,
    pub refresh: Shape,
    pub folder: Shape,
    pub expanded: Shape,
    pub crop: Shape,
    pub maximize: Shape,
    pub minimize: Shape,
}

impl Icons {
    pub fn load() -> Self {
        Icons {
            prev: load!("chevron-left"),
            next: load!("chevron-right"),
            power: load!("power"),
            close: load!("x"),
            library: load!("library-big"),
            fit_width: load!("move-horizontal"),
            fit_height: load!("move-vertical"),
            two_pages: load!("book-open"),
            one_page: load!("file"),
            shift: load!("arrow-right-left"),
            settings: load!("settings"),
            remove: load!("trash-2"),
            add_folder: load!("folder-plus"),
            read: load!("circle-check"),
            menu: load!("menu"),
            refresh: load!("refresh-cw"),
            folder: load!("folder"),
            expanded: load!("chevron-down"),
            crop: load!("crop"),
            maximize: load!("maximize"),
            minimize: load!("minimize"),
        }
    }
}
