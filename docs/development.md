# Development

Comics is built on [dfui](https://github.com/LuisAyuso/dfui), which draws
the interface on the GPU, and [MuPDF](https://mupdf.com), which renders the
pages.

## How it stays fast

- MuPDF runs on its own thread, so the interface never waits for a page.
- The pages on screen render first, then the next three pages and the
  previous spread, so turning either way usually finds its pages ready.
- Rendered pages stay in an LRU cache.
- Covers are cached on disk, so the library shows at once on the next start.
- CBR files are unpacked once and kept, since MuPDF reads no RAR.

Set `COMICS_TRACE=1` to print each page render with how long it took, and
the touches the page gets.

## Source layout

| File | |
|---|---|
| `src/render.rs` | The MuPDF worker thread: page counts, pages and covers, an LRU cache. |
| `src/library.rs` | The folder tree, natural sort, and the library screen: path, sidebar or drawer, folder and book tiles. |
| `src/shelf.rs` | The chosen folders, saved to disk, and the tree of books read from them. |
| `src/settings.rs` | The settings screen. |
| `src/reader.rs` | The page view (drag, swipe, pinch, tap, long press) and the toolbar. |
| `src/progress.rs` | Last page per book. |
| `src/icons.rs` | [Lucide](https://lucide.dev) icons, converted with dfui's `svg2path`. |
| `dist/` | The app icon, the desktop entry and installer, and the [flatpak](building.md#flatpak). |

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
folder) in portrait and landscape, turn pages by swiping, check that taps on
the toolbar never reach the page, browse folders through tiles, Escape, the
sidebar and the drawer, refresh, reset progress, and add a folder through
Settings. `tests/fuzz.rs` taps, long-presses, rotates and presses Escape at
random, to catch panics no scripted test thought of.

## CI

| Workflow | Runs on | |
|---|---|---|
| `ci.yml` | Pushes to `main`, pull requests | Formatting, clippy, unit tests and a release build. |
| `flatpak.yml` | Pushes to `main` and pull requests that change the app or its packaging | Checks the app's metadata, builds the flatpak and attaches the bundle to the run. |
