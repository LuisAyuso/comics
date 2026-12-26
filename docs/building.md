# Building and installing

## From source

You need Rust 1.90 or newer, and clang/libclang: the `mupdf` crate builds
MuPDF from source, so the first build takes a few minutes. CBR files need
`unrar`, or `bsdtar` from libarchive, when the app runs.

```sh
# Arch Linux
sudo pacman -S clang libarchive unrar
# Ubuntu, Debian
sudo apt install clang libclang-dev libwayland-dev libxkbcommon-dev libudev-dev libarchive-tools
```

Run it without installing:

```sh
cargo run --release                      # the folders chosen in Settings
cargo run --release -- ~/Comics ~/Manga  # these folders, for this run only
```

Install it for your user:

```sh
./dist/linux/install.sh              # build, then install
./dist/linux/install.sh --uninstall  # remove it again
```

The installer puts the binary in `~/.local/bin/comics`, adds **Comics** to
the application menu and installs its icon. Uninstalling keeps your settings
and reading progress.

## Flatpak

You need `flatpak`, Python 3.11 or newer, and `flatpak-builder`, from your
distribution or from Flathub:

```sh
flatpak install flathub org.flatpak.Builder

./dist/flatpak/build.sh              # build, then install for your user
./dist/flatpak/build.sh --bundle     # or write target/flatpak/comics.flatpak to share
flatpak run io.github.LuisAyuso.comics
```

The first build downloads the runtime and SDK from Flathub, a few GB, and
every build compiles the app from scratch, about ten minutes on a tablet.
CI also builds the bundle: it is attached to each run of the
[Flatpak workflow](https://github.com/LuisAyuso/comics/actions/workflows/flatpak.yml).

The flatpak brings its own `unrar`. It may read your files, but not change
them. Its settings are [kept apart](usage.md#where-files-are-kept) from a
normal install's.

| File in `dist/flatpak/` | |
|---|---|
| `io.github.LuisAyuso.comics.yml` | The build recipe and the sandbox permissions. |
| `io.github.LuisAyuso.comics.metainfo.xml` | The description app stores show. |
| `cargo-sources.py` | Lists the crates in `Cargo.lock` for download, since the build itself has no network. |
| `build.sh` | Runs it all. |
