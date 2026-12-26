# comics

[![CI](https://github.com/LuisAyuso/comics/actions/workflows/ci.yml/badge.svg)](https://github.com/LuisAyuso/comics/actions/workflows/ci.yml)
[![license](https://img.shields.io/badge/license-AGPL--3.0-blue.svg)](LICENSE)
[![dfui](https://img.shields.io/crates/v/dfui.svg?label=dfui)](https://crates.io/crates/dfui)
[![rust](https://img.shields.io/badge/rust-2024-orange.svg)](https://www.rust-lang.org)

A fullscreen comic reader for Linux tablets, built on
[dfui](https://github.com/LuisAyuso/dfui) and [MuPDF](https://mupdf.com).
Made for a Surface tablet: hold it in portrait for one page at a time, turn
it to landscape for two pages side by side.

## Features

- Reads **PDF, EPUB, CBZ and CBR** from any number of folders and their
  subfolders, chosen in Settings.
- **Collections are your folders.** Subfolders nest as deep as they go, and
  each shows as a tile with four of its covers, its book count and how many
  are read. A folder holding a single book shows as just the book, and
  folders without comics are hidden.
- A folder tree beside the grid in landscape, in a drawer in portrait. The
  grid fits its column count to the window.
- **Covers only**, with no box or title. While you read a book, a bar
  floats along its cover's bottom edge, with ✕ to mark it unread; a read
  book shows a ✓ there instead. An EPUB shows the cover image its
  metadata names, since its first page is often blank. A book with no
  usable cover (it fails to render, or comes out blank) shows its title on
  white instead.
- **Portrait and landscape.** When the desktop rotates the screen, the
  window just gets a new size. Landscape shows two pages side by side
  (optional).
- Fit to height or to width, remembered for portrait and for landscape
  apart. Drag to move around a page bigger than the screen.
- Remembers the last page of every book. A book you've started shows a
  progress bar under its cover, and one read to the end shows a green tick.
- Pages render on a background thread: the pages on screen first, then the
  next three pages and the previous spread, so turns are usually instant.
  Covers are cached on disk, so the grid shows at once on the next start.

## Controls

In a book:

| Action | Result |
|---|---|
| Tap | Next page or spread |
| Swipe left / right | Next / previous page |
| Drag | Move around the page when it's larger than the screen |
| Pinch | Zoom in until the next tap; with Crop open, set the crop |
| Drag with Crop open | Move the cropped page |
| Long press | Open the toolbar at the bottom |
| Two-finger tap, right click | Open or close the toolbar |
| → ↓ PageDown Space / ← ↑ PageUp | Next / previous page |
| Home / End | First / last page |
| Escape | Back to the library |

The toolbar stays open until you tap its **×**, tap with two fingers or
right-click. It has Prev and Next, fit
width or height, Crop and Library. In landscape it adds one or two
pages, and in two-page mode a switch for which pages pair up (the cover
alone, or paired with the next page). Entries that can't be used in the
current orientation are hidden.

Pinch the page to look closer at a detail, up to 4×, and drag to look
around; it stays zoomed until you tap, which zooms back out without
turning the page.

Swiping turns pages whatever the crop, but not while you're zoomed in by a
pinch or the Crop bar is open: there a drag moves the page. On a page wider
than the screen, a drag first moves to its edge, and a swipe from there turns.

**Crop** opens a second bar, and while it is open pinching sets how far
the pages are zoomed in, up to 150%, to cut away the white margins around
them, and dragging moves the page to choose which part is kept (as far as
the zoom leaves room for); its **Reset** shows the whole page again. Tap **Crop** again to go
back to pinching for a closer look. Portrait and landscape each keep their
own setting, remembered across starts. In a two-page spread each page is
zoomed inside its own half, so the margins at the spine go too.

In the library, tap a folder to open it and a cover to read it. The path at
the top (`Comics › Mike Mignola › Abe Sapien`) takes you back up, and so does
Escape. The folder tree is on the left in landscape and behind **☰** in
portrait; the arrows beside folders show or hide their subfolders. To
reorganize, move files in your file manager, then tap **refresh** (the
circling arrows) to read the folders again.

Tap the **✕** beside a progress bar, or the **✓** of a book you've finished,
to mark the book unread again. The gear button opens **Settings**, where you
add folders (type a path such as `~/Comics` and press Enter or **Add**) or
remove them with the bin icon. With several folders, each is a collection at
the top. The corners button leaves fullscreen for a
window and back; the app always starts fullscreen. The power button, or
Escape at the top, quits.

## Build and run

You need Rust 1.90 or newer, and clang/libclang: the `mupdf` crate builds
MuPDF from source, so the first build takes a few minutes.

```sh
# Arch Linux
sudo pacman -S clang libarchive unrar   # unrar, or bsdtar from libarchive, for CBR files
cargo run --release                     # the folders chosen in Settings
cargo run --release -- ~/Comics ~/Manga  # these folders, for this run only
```

### Install

```sh
./dist/linux/install.sh              # build, then install for your user
./dist/linux/install.sh --uninstall  # remove it again
```

The installer puts the binary in `~/.local/bin/comics`, adds **Comics** to
the application menu and installs its icon. Uninstalling keeps your settings
and reading progress.

| | |
|---|---|
| `COMICS_TRACE=1` | Print each page render and how long it took. |
| `~/.config/comics/folders.txt` | The folders from Settings, one per line. Before it exists, `~/Dokumente/comics`. |
| `~/.config/comics/progress.txt` | The last page read in each book. |
| `~/.config/comics/zoom.txt` | Fit width or height, and the crop zoom and offset, for portrait and for landscape. |
| `~/.cache/comics/` | Cover thumbnails, and CBR files unpacked with `unrar`, or `bsdtar` without it (MuPDF reads no RAR). |

## Tests

```sh
cargo test                                  # unit tests, as CI runs them
cargo test --release -- --ignored           # needs a GPU and ~/Dokumente/comics
COMICS_SHOTS_ROOT=~/Comics/flat cargo test --release -- --ignored
SEED=7 cargo test --release --test fuzz -- --ignored   # replay one random run
```

The ignored tests drive the real app without a window through dfui's
`Bench`, saving screenshots to `target/shots/`. They open books in a folder
without subfolders (`COMICS_SHOTS_ROOT`, by default `hellboy` in the comics
folder) in portrait and landscape, check that taps on the toolbar never
reach the page, browse folders through tiles, Escape, the sidebar and the
drawer, refresh, reset progress, and add a folder through Settings.
`tests/fuzz.rs` taps, long-presses, rotates and presses Escape at random,
to catch panics no scripted test thought of.

## Layout

| File | |
|---|---|
| `src/render.rs` | The MuPDF worker thread: page counts, pages and covers, an LRU cache. |
| `src/library.rs` | The folder tree, natural sort, and the library screen: path, sidebar or drawer, folder and book tiles. |
| `src/shelf.rs` | The chosen folders, saved to disk, and the tree of books read from them. |
| `src/settings.rs` | The settings screen. |
| `src/reader.rs` | The page view (drag, swipe, pinch, tap, long press) and the toolbar. |
| `src/progress.rs` | Last page per book. |
| `src/icons.rs` | [Lucide](https://lucide.dev) icons, converted with dfui's `svg2path`. |
| `dist/` | The app icon, the desktop entry and the installer. |

## License

[AGPL-3.0-or-later](LICENSE), as required by MuPDF, which is AGPL. The
Lucide icons in `assets/` are under the ISC license
([`assets/lucide/LICENSE`](assets/lucide/LICENSE)).
