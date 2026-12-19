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
- A cover grid that fits its column count to the window.
- **Portrait and landscape.** When the desktop rotates the screen, the
  window just gets a new size. Landscape shows two pages side by side
  (optional).
- Fit to height or to width. Drag to move around a page bigger than the
  screen.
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
| Drag | Move around the page when it's larger than the screen |
| Long press | Open the toolbar at the bottom |
| → ↓ PageDown Space / ← ↑ PageUp | Next / previous page |
| Home / End | First / last page |
| Escape | Back to the library |

The toolbar stays open until you tap its **×**. It has Prev and Next, fit
width or height, Library and Close app. In landscape it adds one or two
pages, and in two-page mode a switch for which pages pair up (the cover
alone, or paired with the next page). Entries that can't be used in the
current orientation are hidden.

In the library, tap a cover to open it. Tap the **✕** beside a progress bar,
or the **✓** of a book you've finished, to mark the book unread again. The gear button opens **Settings**,
where you add folders (type a path such as `~/Comics` and press Enter or
**Add**) or remove them with the bin icon. The library rescans at once. The
power button, or Escape, quits.

## Build and run

You need Rust 1.90 or newer, and clang/libclang: the `mupdf` crate builds
MuPDF from source, so the first build takes a few minutes.

```sh
# Arch Linux
sudo pacman -S clang libarchive   # libarchive provides bsdtar, for CBR files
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
| `COMICS_SCALE` | Physical pixels per logical pixel, for sharp pages (default `2`). |
| `COMICS_TRACE=1` | Print each page render and how long it took. |
| `~/.config/comics/folders.txt` | The folders from Settings, one per line. Before it exists, `~/Dokumente/comics`. |
| `~/.config/comics/progress.txt` | The last page read in each book. |
| `~/.cache/comics/` | Cover thumbnails, and CBR files unpacked with `bsdtar` (MuPDF reads no RAR). |

## Tests

```sh
cargo test                                  # unit tests, as CI runs them
cargo test --release -- --ignored           # screenshots in target/shots/; needs a GPU and comics
COMICS_SHOTS_ROOT=~/Comics COMICS_SHOTS_TILE=600,530 cargo test --release -- --ignored
```

The ignored tests drive the real app without a window through dfui's
`Bench`. They tap through the library and the reader in portrait and
landscape, check that taps on the toolbar never reach the page, and add a
folder through Settings.

## Layout

| File | |
|---|---|
| `src/render.rs` | The MuPDF worker thread: page counts, pages and covers, an LRU cache. |
| `src/library.rs` | Folder scan, natural sort, the cover grid. |
| `src/shelf.rs` | The chosen folders, saved to disk, and the books found in them. |
| `src/settings.rs` | The settings screen. |
| `src/reader.rs` | The page view (drag, tap, long press) and the toolbar. |
| `src/progress.rs` | Last page per book. |
| `src/icons.rs` | [Lucide](https://lucide.dev) icons, converted with dfui's `svg2path`. |
| `dist/` | The app icon, the desktop entry and the installer. |

## License

[AGPL-3.0-or-later](LICENSE), as required by MuPDF, which is AGPL. The
Lucide icons in `assets/` are under the ISC license
([`assets/lucide/LICENSE`](assets/lucide/LICENSE)).
