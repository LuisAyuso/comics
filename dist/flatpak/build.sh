#!/usr/bin/env bash
# Builds comics as a flatpak and installs it for the current user. With
# --bundle, writes target/flatpak/comics.flatpak instead, a single file to
# install elsewhere with `flatpak install`.
# Needs flatpak, python3, and flatpak-builder or org.flatpak.Builder.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
here="$root/dist/flatpak"
out="$root/target/flatpak"
id=io.github.LuisAyuso.comics
flathub=https://dl.flathub.org/repo/flathub.flatpakrepo

case "${1:-}" in
    "" | --bundle) ;;
    *) echo "usage: build.sh [--bundle]" >&2; exit 2 ;;
esac

if command -v flatpak-builder >/dev/null; then
    builder=(flatpak-builder)
elif flatpak info org.flatpak.Builder >/dev/null 2>&1; then
    builder=(flatpak run org.flatpak.Builder)
else
    echo "flatpak-builder not found; install it, or run: flatpak install flathub org.flatpak.Builder" >&2
    exit 1
fi

mkdir -p "$out"
python3 "$here/cargo-sources.py" "$root/Cargo.lock" "$here/cargo-sources.json"

# The runtime and SDK come from Flathub, for this user.
flatpak remote-add --user --if-not-exists flathub "$flathub"
"${builder[@]}" --user --install-deps-from=flathub --force-clean \
    --state-dir="$out/state" --repo="$out/repo" "$out/build" "$here/$id.yml"

flatpak build-bundle --runtime-repo="$flathub" "$out/repo" "$out/comics.flatpak" "$id"
if [[ "${1:-}" == "--bundle" ]]; then
    echo "wrote $out/comics.flatpak"
else
    flatpak install --user -y --noninteractive --reinstall "$out/comics.flatpak"
    echo "installed; run it with: flatpak run $id"
fi
