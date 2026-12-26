<div align="center">

<img src="dist/icon.png" alt="The Comics icon" width="160">

# Comics

**A minimal, fast comic reader for Linux tablets.**

[![CI](https://github.com/LuisAyuso/comics/actions/workflows/ci.yml/badge.svg)](https://github.com/LuisAyuso/comics/actions/workflows/ci.yml)
[![Flatpak](https://github.com/LuisAyuso/comics/actions/workflows/flatpak.yml/badge.svg)](https://github.com/LuisAyuso/comics/actions/workflows/flatpak.yml)
[![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-blue.svg)](LICENSE)
[![Platform: Linux](https://img.shields.io/badge/platform-Linux-informational.svg)](docs/building.md)
[![Rust 2024](https://img.shields.io/badge/rust-2024-orange.svg)](https://www.rust-lang.org)
[![dfui](https://img.shields.io/badge/built%20with-dfui-e0a030.svg)](https://github.com/LuisAyuso/dfui)

</div>

Comics fills the screen with the page and stays out of the way. Hold the
tablet in portrait for one page at a time, or turn it to landscape for two
side by side. Tap or swipe to turn the page.

## Why Comics

- **Minimal.** Your folders are your collections, shown by their covers.
  Nothing to import, no account. While you read, there is only the page.
- **Fast.** Pages render in the background and the next ones are ready
  before you get there, so turns are usually instant. Covers are cached, so
  the library shows at once.
- **Made for touch.** Tap, swipe, pinch and long press do everything. A
  keyboard and mouse work too.

## Features

- Reads **PDF, EPUB, CBZ and CBR**
- One page in portrait, two-page spreads in landscape
- Fit to width or height, remembered for each orientation
- Pinch to zoom up to 4×
- Crops the white margins around the pages
- Remembers your place in every book

## Install

As a flatpak, with everything it needs included:

```sh
git clone https://github.com/LuisAyuso/comics && cd comics
flatpak install flathub org.flatpak.Builder
./dist/flatpak/build.sh
```

Or straight from source with Rust and clang:

```sh
./dist/linux/install.sh
```

Both add **Comics** to your application menu. Open **Settings** (the gear)
and add the folder your comics are in. [Building and
installing](docs/building.md) has the requirements and options.

## The basics

| | |
|---|---|
| Tap, or swipe left | Next page |
| Swipe right | Previous page |
| Pinch | Look closer; tap to zoom back out |
| Long press | Open the toolbar |

## Documentation

- [Using Comics](docs/usage.md): all controls, the library, cropping, and where files are kept
- [Building and installing](docs/building.md): requirements, the installer, the flatpak
- [Development](docs/development.md): how it works, source layout, tests and CI

## License

[AGPL-3.0-or-later](LICENSE), as required by [MuPDF](https://mupdf.com),
which renders the pages. The [Lucide](https://lucide.dev) icons are under
the [ISC license](assets/lucide/LICENSE).
