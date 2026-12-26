//! Screenshots of the library and the reader in portrait and landscape,
//! written to `target/shots/` to look at. Needs a GPU and the comics folder:
//! `cargo test --release -- --ignored`.

use std::path::Path;
use std::time::Duration;

use dfui::{Bench, Event, Key, Pixels};
use mupdf::{Colorspace, ImageFormat, Pixmap};

/// The render thread runs in real time, the bench on a virtual clock: give
/// the thread time, then let the bench pick up what it finished.
fn pump(b: &mut Bench<comics::Comics>, rounds: u32) {
    for _ in 0..rounds {
        std::thread::sleep(Duration::from_millis(150));
        b.advance(Duration::from_millis(20));
    }
}

fn save(p: &Pixels, name: &str) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/shots");
    std::fs::create_dir_all(&dir).unwrap();
    let mut pix = Pixmap::new_with_w_h(
        &Colorspace::device_rgb(),
        p.width as i32,
        p.height as i32,
        true,
    )
    .unwrap();
    pix.samples_mut().copy_from_slice(&p.rgba);
    pix.save_as(dir.join(name).to_str().unwrap(), ImageFormat::PNG)
        .unwrap();
}

/// A folder of books without subfolders, so the library opens on a grid of
/// books as these tests expect; `COMICS_SHOTS_ROOT` picks another.
fn flat_root() -> std::path::PathBuf {
    std::env::var_os("COMICS_SHOTS_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| comics::library::default_root().join("hellboy"))
}

fn tap(b: &mut Bench<comics::Comics>, x: f32, y: f32) {
    b.event(Event::PointerDown { x, y });
    b.event(Event::PointerUp { x, y });
}

#[test]
#[ignore]
fn shots() {
    let config = std::env::temp_dir().join(format!("comics-shots-{}", std::process::id()));
    // SAFETY: set before any other thread starts.
    unsafe { std::env::set_var("XDG_CONFIG_HOME", &config) };
    // Which cover to open: x, y in the library grid.
    let tile = std::env::var("COMICS_SHOTS_TILE")
        .ok()
        .and_then(|s| {
            let (x, y) = s.split_once(',')?;
            Some((x.parse().ok()?, y.parse().ok()?))
        })
        .unwrap_or((180.0, 200.0));
    let root = flat_root();

    for (name, size) in [
        ("portrait", (800.0, 1200.0)),
        ("landscape", (1200.0, 800.0)),
    ] {
        let mut b = Bench::new(
            comics::Comics::new(comics::shelf::Shelf::temporary(vec![root.clone()])),
            size,
        );
        pump(&mut b, 20);
        save(&b.shot(1.0), &format!("library_{name}.png"));

        let (w, h) = size;
        let (tx, ty) = tile;
        tap(&mut b, tx, ty);
        pump(&mut b, 20);
        save(&b.shot(1.0), &format!("reader_{name}_first.png"));

        tap(&mut b, w / 2.0, h / 2.0);
        pump(&mut b, 20);
        save(&b.shot(1.0), &format!("reader_{name}_tapped.png"));

        // Held still past the long-press time: the menu opens where it is.
        b.event(Event::PointerDown {
            x: w * 0.3,
            y: h * 0.3,
        });
        b.advance(Duration::from_millis(600));
        b.event(Event::PointerUp {
            x: w * 0.3,
            y: h * 0.3,
        });
        pump(&mut b, 2);
        save(&b.shot(1.0), &format!("reader_{name}_menu.png"));

        b.update(|a| {
            let mut u = a.ui.borrow_mut();
            u.fit = [comics::reader::Fit::Width; 2];
            u.menu = false;
        });
        pump(&mut b, 20);
        save(&b.shot(1.0), &format!("reader_{name}_fitwidth.png"));
        b.update(|a| a.ui.borrow_mut().fit = [comics::reader::Fit::Height; 2]);

        b.event(Event::Key(Key::Right));
        pump(&mut b, 20);
        save(&b.shot(1.0), &format!("reader_{name}_key.png"));
    }
    let _ = std::fs::remove_dir_all(config);
}

/// Taps on the menu act on the menu only, never on the page below it.
#[test]
#[ignore]
fn menu_taps_stay_in_menu() {
    let config = std::env::temp_dir().join(format!("comics-menu-{}", std::process::id()));
    // SAFETY: set before any other thread starts.
    unsafe { std::env::set_var("XDG_CONFIG_HOME", &config) };
    let root = flat_root();
    let mut b = Bench::new(
        comics::Comics::new(comics::shelf::Shelf::temporary(vec![root.clone()])),
        (800.0, 1200.0),
    );
    pump(&mut b, 10);
    tap(&mut b, 180.0, 200.0);
    pump(&mut b, 10);

    let state = |b: &mut Bench<comics::Comics>| {
        let mut out = None;
        b.update(|a| {
            let u = a.ui.borrow();
            out = Some((
                u.page,
                u.current_fit() == comics::reader::Fit::Width,
                u.menu,
            ));
        });
        out.unwrap()
    };

    // The menu always opens as a toolbar along the bottom.
    b.event(Event::PointerDown { x: 240.0, y: 360.0 });
    // Held on the bench's clock: the long press asks for its own frame.
    b.advance(Duration::from_millis(600));
    assert!(state(&mut b).2, "menu opens while still held");
    b.event(Event::PointerUp { x: 240.0, y: 360.0 });
    pump(&mut b, 2);
    assert_eq!(state(&mut b), (0, false, true), "menu opened");

    tap(&mut b, 410.0, 1154.0); // Fit width
    pump(&mut b, 2);
    assert_eq!(state(&mut b), (0, true, true), "fit changed, page kept");

    tap(&mut b, 95.0, 1154.0); // the page count, not a button
    pump(&mut b, 2);
    assert_eq!(state(&mut b), (0, true, true), "background tap ignored");

    tap(&mut b, 300.0, 1154.0); // Next
    pump(&mut b, 2);
    assert_eq!(state(&mut b), (1, true, true), "next turns one page");

    tap(&mut b, 400.0, 500.0); // the page, above the menu
    pump(&mut b, 2);
    assert_eq!(state(&mut b), (2, true, true), "page tap still turns");

    // A right click, or two fingers that tap without spreading, toggle it.
    b.event(Event::ContextMenu { x: 400.0, y: 500.0 });
    pump(&mut b, 2);
    assert_eq!(state(&mut b), (2, true, false), "right click closes");
    let two_finger_tap = |b: &mut Bench<comics::Comics>| {
        b.event(Event::PointerDown { x: 400.0, y: 500.0 });
        for scale in [1.01, 0.98, 1.02] {
            b.event(Event::Pinch {
                x: 400.0,
                y: 500.0,
                scale,
            });
        }
        b.advance(Duration::from_millis(100));
        b.event(Event::PointerUp { x: 400.0, y: 500.0 });
        pump(b, 2);
    };
    two_finger_tap(&mut b);
    assert_eq!(state(&mut b), (2, true, true), "two fingers open");
    two_finger_tap(&mut b);
    assert_eq!(state(&mut b), (2, true, false), "two fingers close");
    b.event(Event::ContextMenu { x: 400.0, y: 500.0 });
    pump(&mut b, 2);
    assert_eq!(state(&mut b), (2, true, true), "right click opens");

    let _ = std::fs::remove_dir_all(config);
}

/// Swipes turn pages both ways, with a crop too, but not while zoomed in
/// by a pinch or setting the crop.
#[test]
#[ignore]
fn swipes_turn_pages() {
    let app = comics::Comics::with_progress(
        comics::shelf::Shelf::temporary(vec![flat_root()]),
        comics::progress::Progress::load_from(
            std::env::temp_dir().join(format!("comics-swipe-{}.txt", std::process::id())),
        ),
    );
    // Its own zoom file: `pinch` with the crop bar open would save it.
    let zoom = std::env::temp_dir().join(format!("comics-swipe-zoom-{}.txt", std::process::id()));
    app.ui.borrow_mut().load_zoom(zoom.clone());
    let mut b = Bench::new(app, (1200.0, 800.0));
    pump(&mut b, 10);
    tap(&mut b, 180.0, 200.0);
    pump(&mut b, 20);
    b.update(|a| a.ui.borrow_mut().two = false);
    pump(&mut b, 10);
    let swipe = |b: &mut Bench<comics::Comics>, dx: f32| {
        b.event(Event::PointerDown { x: 600.0, y: 400.0 });
        for i in 1..=10 {
            b.event(Event::PointerMove {
                x: 600.0 + dx * i as f32 / 10.0,
                y: 400.0,
            });
            b.advance(Duration::from_millis(16));
        }
        b.event(Event::PointerUp {
            x: 600.0 + dx,
            y: 400.0,
        });
        pump(b, 10);
        let mut page = 0;
        b.update(|a| page = a.ui.borrow().page);
        page
    };
    assert_eq!(swipe(&mut b, -200.0), 1, "left is next");
    assert_eq!(swipe(&mut b, -200.0), 2);
    assert_eq!(swipe(&mut b, 200.0), 1, "right is previous");

    b.update(|a| a.ui.borrow_mut().zoom[1] = 1.2);
    pump(&mut b, 10);
    assert_eq!(swipe(&mut b, -200.0), 2, "a crop doesn't stop it");

    pinch(&mut b, 2.0);
    assert_eq!(swipe(&mut b, -200.0), 2, "zoomed in, it looks around");
    tap(&mut b, 600.0, 400.0); // zooms back out
    pump(&mut b, 2);
    assert_eq!(swipe(&mut b, -200.0), 3, "zoomed out, it turns again");

    b.update(|a| {
        let mut u = a.ui.borrow_mut();
        u.menu = true;
        u.crop = true;
    });
    pump(&mut b, 2);
    assert_eq!(swipe(&mut b, -200.0), 3, "it moves the crop");
    let _ = std::fs::remove_file(&zoom);
    let _ = std::fs::remove_file(
        zoom.with_file_name(format!("comics-swipe-{}.txt", std::process::id())),
    );
}

/// Settings opens from the library and adds a typed folder.
#[test]
#[ignore]
fn settings_adds_folder() {
    let tmp = std::env::temp_dir().join(format!("comics-settings-{}", std::process::id()));
    let (one, two) = (tmp.join("one"), tmp.join("two"));
    std::fs::create_dir_all(&one).unwrap();
    std::fs::create_dir_all(&two).unwrap();
    std::fs::write(two.join("x.pdf"), b"").unwrap();
    let shelf = comics::shelf::Shelf::temporary(vec![one.clone()]);
    let mut b = Bench::new(comics::Comics::new(shelf), (800.0, 1200.0));
    pump(&mut b, 2);
    save(&b.shot(1.0), "library_empty.png");

    tap(&mut b, 718.0, 30.0); // the settings button
    pump(&mut b, 2);
    save(&b.shot(1.0), "settings.png");

    let pos: Vec<f32> = std::env::var("COMICS_SHOTS_FIELD")
        .unwrap_or("300,222".into())
        .split(',')
        .map(|v| v.parse().unwrap())
        .collect();
    tap(&mut b, pos[0], pos[1]);
    b.event(Event::Text(two.to_string_lossy().into()));
    b.event(Event::Key(Key::Enter));
    pump(&mut b, 2);
    save(&b.shot(1.0), "settings_added.png");

    let mut folders = 0;
    b.update(|a| folders = a.shelf().folders().len());
    assert_eq!(folders, 2, "folder added");
    let _ = std::fs::remove_dir_all(tmp);
}

/// Tiles show a read mark or a progress bar, and their buttons reset them.
#[test]
#[ignore]
fn reset_progress_from_library() {
    let config = std::env::temp_dir().join(format!("comics-reset-{}", std::process::id()));
    std::fs::create_dir_all(config.join("comics")).unwrap();
    let root = flat_root();
    let shelf = comics::shelf::Shelf::temporary(vec![root]);
    let (read, half) = {
        let (top, books) = (shelf.top(), shelf.books());
        (
            books[top.books[0]].path.clone(),
            books[top.books[1]].path.clone(),
        )
    };
    let file = config.join("comics/progress.txt");
    std::fs::write(
        &file,
        format!("9\t10\t{}\n4\t10\t{}\n", read.display(), half.display()),
    )
    .unwrap();

    let progress = comics::progress::Progress::load_from(file.clone());
    let app = comics::Comics::with_progress(shelf, progress);
    let mut b = Bench::new(app, (800.0, 1200.0));
    pump(&mut b, 10);
    save(&b.shot(1.0), "library_progress.png");

    let pos = |var: &str, default: &str| -> (f32, f32) {
        let s = std::env::var(var).unwrap_or(default.into());
        let (x, y) = s.split_once(',').unwrap();
        (x.parse().unwrap(), y.parse().unwrap())
    };
    let (x, y) = pos("COMICS_SHOTS_CROSS", "453,315");
    tap(&mut b, x, y);
    pump(&mut b, 2);
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(
        !saved.contains(half.to_str().unwrap()),
        "half-read book reset"
    );
    assert!(saved.contains(read.to_str().unwrap()), "read book kept");

    let (x, y) = pos("COMICS_SHOTS_TICK", "247,315");
    tap(&mut b, x, y);
    pump(&mut b, 2);
    save(&b.shot(1.0), "library_reset.png");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "",
        "read book reset"
    );
    let _ = std::fs::remove_dir_all(config);
}

/// Folder tiles open folders, Escape goes back up, and the sidebar (in
/// landscape) or the drawer (in portrait) jumps between them.
#[test]
#[ignore]
fn folders_navigate() {
    let root = comics::library::default_root();
    let shelf = comics::shelf::Shelf::temporary(vec![root.clone()]);
    let first = shelf.top().folders[0].path.clone();
    let mut b = Bench::new(comics::Comics::new(shelf), (1200.0, 800.0));
    let at = |b: &mut Bench<comics::Comics>| {
        let mut out = None;
        b.update(|a| out = Some(a.nav().at()));
        out.unwrap()
    };
    pump(&mut b, 10);
    tap(&mut b, 430.0, 200.0); // the first folder's covers
    pump(&mut b, 6);
    assert_eq!(at(&mut b), first, "folder tile opens it");
    save(&b.shot(1.0), "folder_landscape.png");
    b.event(Event::Back);
    pump(&mut b, 1);
    assert_eq!(at(&mut b), root, "Escape goes up");
    tap(&mut b, 140.0, 287.0); // "Mike Mignola" in the sidebar
    pump(&mut b, 6);
    assert_eq!(at(&mut b), root.join("Mike Mignola"));
    save(&b.shot(1.0), "folder_sidebar.png");

    b.resize((800.0, 1200.0));
    pump(&mut b, 2);
    tap(&mut b, 34.0, 30.0); // ☰
    b.advance(Duration::from_millis(600)); // slides in
    pump(&mut b, 2);
    save(&b.shot(1.0), "folder_drawer.png");
    tap(&mut b, 140.0, 51.0); // "All comics"
    pump(&mut b, 4);
    assert_eq!(at(&mut b), root, "drawer row opens it");
    save(&b.shot(1.0), "folder_drawer_closed.png");
}

/// Refresh picks up files added since the library was read.
#[test]
#[ignore]
fn refresh_finds_new_books() {
    let dir = std::env::temp_dir().join(format!("comics-refresh-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("series")).unwrap();
    let src = flat_root().join("bprd_1948.pdf");
    for f in ["series/a.pdf", "series/b.pdf"] {
        std::fs::copy(&src, dir.join(f)).unwrap();
    }
    let shelf = comics::shelf::Shelf::temporary(vec![dir.clone()]);
    let mut b = Bench::new(comics::Comics::new(shelf), (1200.0, 800.0));
    pump(&mut b, 2);
    let count = |b: &mut Bench<comics::Comics>| {
        let mut n = 0;
        b.update(|a| n = a.shelf().top().count);
        n
    };
    assert_eq!(count(&mut b), 2);
    std::fs::copy(&src, dir.join("series/c.pdf")).unwrap();
    assert_eq!(count(&mut b), 2, "not before refresh");
    tap(&mut b, 1070.0, 30.0); // refresh
    pump(&mut b, 2);
    assert_eq!(count(&mut b), 3);
    let _ = std::fs::remove_dir_all(dir);
}

/// A blank first page gets a title card instead; an EPUB shows the cover its
/// metadata names. `COMICS_SHOTS_EPUBS` is a folder of EPUBs to add.
#[test]
#[ignore]
fn covers_and_title_cards() {
    let dir = std::env::temp_dir().join(format!("comics-covers-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(
        flat_root().join("bprd_1948.pdf"),
        dir.join("A comic with a cover.pdf"),
    )
    .unwrap();
    // One white page: no cover to show.
    std::fs::write(dir.join("A book without a cover.pdf"), BLANK_PDF).unwrap();
    let epubs = std::env::var_os("COMICS_SHOTS_EPUBS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| comics::library::default_root().join("da secret /Da Secret Things 13"));
    for e in std::fs::read_dir(&epubs).into_iter().flatten().flatten() {
        if e.path().extension().is_some_and(|x| x == "epub") {
            std::fs::copy(e.path(), dir.join(e.file_name())).unwrap();
        }
    }
    let shelf = comics::shelf::Shelf::temporary(vec![dir.clone()]);
    let mut b = Bench::new(comics::Comics::new(shelf), (800.0, 1200.0));
    pump(&mut b, 12);
    save(&b.shot(1.0), "covers.png");
    let _ = std::fs::remove_dir_all(dir);
}

const BLANK_PDF: &[u8] = b"%PDF-1.4
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj
3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 400 600] >> endobj
trailer << /Root 1 0 R >>
%%EOF
";

/// Cropping zooms the pages to cut their margins: with the crop bar open a
/// pinch sets the zoom and a drag moves the page, for the screen's shape
/// only, and both are kept on disk.
/// Without it a pinch zooms in until the next tap.
#[test]
#[ignore]
fn crop_zooms_and_is_remembered() {
    // Its own zoom file: other tests change XDG_CONFIG_HOME as they run.
    let file = std::env::temp_dir().join(format!("comics-crop-{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let app = comics::Comics::with_progress(
        comics::shelf::Shelf::temporary(vec![flat_root()]),
        comics::progress::Progress::load_from(file.with_extension("progress")),
    );
    app.ui.borrow_mut().load_zoom(file.clone());
    let mut b = Bench::new(app, (1200.0, 800.0));
    pump(&mut b, 10);
    tap(&mut b, 180.0, 200.0);
    pump(&mut b, 20);
    save(&b.shot(1.0), "crop_before.png");
    b.update(|a| {
        let mut u = a.ui.borrow_mut();
        u.menu = true;
        u.crop = true;
    });
    pump(&mut b, 2);
    save(&b.shot(1.0), "crop_bar.png");

    // Spread two fingers on the page: a press, then pinches about its middle.
    pinch(&mut b, 1.25);
    pump(&mut b, 20);
    // Then drag the page up and left inside its place.
    b.event(Event::PointerDown { x: 600.0, y: 400.0 });
    for i in 1..=10 {
        b.event(Event::PointerMove {
            x: 600.0 - i as f32 * 4.0,
            y: 400.0 - i as f32 * 4.0,
        });
        b.advance(Duration::from_millis(16));
    }
    b.event(Event::PointerUp { x: 560.0, y: 360.0 });
    pump(&mut b, 20);
    save(&b.shot(1.0), "crop_moved.png");
    let (mut zoom, mut shift) = ([0.0; 2], [(0.0, 0.0); 2]);
    b.update(|a| {
        zoom = a.ui.borrow().zoom;
        shift = a.ui.borrow().shift;
    });
    assert!(zoom[1] > 1.1, "landscape zoomed: {zoom:?}");
    assert_eq!(zoom[0], 1.0, "portrait untouched");
    assert!(shift[1].0 < 0.0 && shift[1].1 < 0.0, "moved: {shift:?}");
    assert_eq!(shift[0], (0.0, 0.0), "portrait not moved");

    b.update(|a| {
        let mut u = a.ui.borrow_mut();
        u.menu = false;
        u.crop = false;
    });
    pump(&mut b, 20);
    save(&b.shot(1.0), "crop_after.png");

    // Out of the crop bar a pinch looks closer for a moment.
    b.event(Event::PointerDown { x: 600.0, y: 400.0 });
    for _ in 0..10 {
        b.event(Event::Pinch {
            x: 600.0,
            y: 400.0,
            scale: 1.1,
        });
        b.advance(Duration::from_millis(16));
    }
    pump(&mut b, 20);
    save(&b.shot(1.0), "peek.png");
    b.event(Event::PointerUp { x: 600.0, y: 400.0 });
    // Still zoomed in after the fingers lift and drag it around.
    b.event(Event::PointerDown { x: 600.0, y: 400.0 });
    for i in 1..=10 {
        b.event(Event::PointerMove {
            x: 600.0 + i as f32 * 20.0,
            y: 400.0 + i as f32 * 10.0,
        });
        b.advance(Duration::from_millis(16));
    }
    b.event(Event::PointerUp { x: 800.0, y: 500.0 });
    pump(&mut b, 2);
    save(&b.shot(1.0), "peek_dragged.png");
    // A tap zooms back out and stays on the page.
    let mut page = 0;
    b.update(|a| page = a.ui.borrow().page);
    tap(&mut b, 600.0, 400.0);
    pump(&mut b, 2);
    save(&b.shot(1.0), "peek_tapped.png");
    let (mut after, mut now) = ([0.0; 2], 0);
    b.update(|a| {
        after = a.ui.borrow().zoom;
        now = a.ui.borrow().page;
    });
    assert_eq!(after, zoom, "a peek leaves the crop alone");
    assert_eq!(now, page, "the tap that zooms out turns no page");

    // A spread: both pages lose their margins, at the spine too.
    b.update(|a| a.ui.borrow_mut().page = 9);
    pump(&mut b, 20);
    save(&b.shot(1.0), "crop_spread.png");
    b.update(|a| a.ui.borrow_mut().zoom[1] = 1.0);
    pump(&mut b, 20);
    save(&b.shot(1.0), "crop_spread_uncropped.png");

    // A new start reads it back.
    let mut again = comics::reader::Ui::default();
    again.load_zoom(file.clone());
    assert_eq!((again.zoom, again.shift), (zoom, shift));
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_file(file.with_extension("progress"));
}

/// Two fingers spread on the middle of a 1200×800 screen until the pages
/// are `by` times as large, then lifted.
fn pinch(b: &mut Bench<comics::Comics>, by: f32) {
    let (x, y) = (600.0, 400.0);
    b.event(Event::PointerDown { x, y });
    let step = by.powf(0.1);
    for _ in 0..10 {
        b.event(Event::Pinch { x, y, scale: step });
        b.advance(Duration::from_millis(16));
    }
    b.event(Event::PointerUp { x, y });
}
