#!/usr/bin/env bash
# Builds comics and installs it for the current user with a desktop entry
# and icon. Run with --uninstall to remove it again; settings and reading
# progress in ~/.config/comics and the cache in ~/.cache/comics are kept.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
bin_dir="$HOME/.local/bin"

bin="$bin_dir/comics"
desktop="$data/applications/comics.desktop"
icon="$data/icons/hicolor/512x512/apps/comics.png"

refresh() {
    update-desktop-database "$data/applications" 2>/dev/null || true
    gtk-update-icon-cache -q -t "$data/icons/hicolor" 2>/dev/null || true
}

if [[ "${1:-}" == "--uninstall" ]]; then
    rm -f "$bin" "$desktop" "$icon"
    refresh
    echo "comics uninstalled"
    exit 0
fi

# The mupdf crate builds MuPDF from source and needs libclang for bindgen.
command -v clang >/dev/null || echo "warning: clang not found; the build needs clang/libclang" >&2
# CBR files are unpacked with bsdtar, since MuPDF reads no RAR.
command -v bsdtar >/dev/null || echo "warning: bsdtar not found; CBR files won't open (install libarchive)" >&2

cargo build --release --locked --manifest-path "$root/Cargo.toml"

install -Dm755 "$root/target/release/comics" "$bin"
install -Dm644 "$root/dist/icon.png" "$icon"
mkdir -p "$(dirname "$desktop")"
sed "s|@BIN@|$bin|" "$root/dist/linux/comics.desktop" > "$desktop"
chmod 644 "$desktop"

refresh
echo "comics installed to $bin"
