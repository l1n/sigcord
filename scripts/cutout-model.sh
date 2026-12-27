#!/usr/bin/env bash
# Remove background's model (DESIGN.md, Making sticker packs, The model).
# It isn't in git: it's fetched once from its pinned release into a cache
# that every checkout shares, and its SHA-256 is checked before it's used.
#
#   scripts/cutout-model.sh path         the checked model's path (fetched if missing)
#   scripts/cutout-model.sh sync         also put it (an APFS clone, no extra disk) in
#                                        assets/cutout for cargo run and the tests, and
#                                        in the Flutter app's assets with its notice
#   scripts/cutout-model.sh seed FILE    put FILE in the cache if its hash is right
#
# Env: SG_BUILD_CACHE (default ~/Library/Caches/sigcord-build).
set -euo pipefail
NAME=silueta.onnx
URL=https://github.com/danielgatis/rembg/releases/download/v0.0.0/silueta.onnx
SHA256=75da6c8d2f8096ec743d071951be73b4a8bc7b3e51d9a6625d63644f90ffeedb
root="$(cd "$(dirname "$0")/.." && pwd)"
cache="${SG_BUILD_CACHE:-$HOME/Library/Caches/sigcord-build}/cutout"
file="$cache/silueta-${SHA256:0:12}.onnx"

sum() { shasum -a 256 "$1" | cut -d' ' -f1; }
# Size and time of a file already checked: hashed again only if they change.
if /usr/bin/stat --version >/dev/null 2>&1; then # GNU, as on Linux
  stamp() { /usr/bin/stat -c '%s %Y' "$1"; }
  clone() { /bin/cp --reflink=auto "$@"; }
else
  stamp() { /usr/bin/stat -f '%z %m' "$1"; }
  clone() { /bin/cp -c "$@"; }
fi

refuse() { echo "cutout-model: refusing $1: its SHA-256 isn't $SHA256${2:+ ($2)}" >&2; exit 1; }

ensure() {
  if [ -f "$file" ]; then
    if [ "$(cat "$file.ok" 2>/dev/null)" != "$(stamp "$file")" ]; then
      [ "$(sum "$file")" = "$SHA256" ] || refuse "$file" "delete it to fetch it again"
      stamp "$file" >"$file.ok"
    fi
    return
  fi
  mkdir -p "$cache"
  part="$file.part.$$"
  trap 'rm -f "$part"' EXIT
  echo "fetching Remove background's model (44 MB, once) from $URL" >&2
  curl -fsSL -o "$part" "$URL"
  [ "$(sum "$part")" = "$SHA256" ] || refuse "the download"
  mv "$part" "$file"
  stamp "$file" >"$file.ok"
}

# A clone of the model at $1 (keeping its time, so a build sees no
# change), unless it's there already.
place() {
  mkdir -p "$(dirname "$1")"
  if [ ! -f "$1" ] || [ "$(stamp "$1")" != "$(stamp "$file")" ]; then
    rm -f "$1"
    clone -p "$file" "$1"
  fi
}

case "${1:-path}" in
  path) ensure; echo "$file" ;;
  sync)
    ensure
    place "$root/assets/cutout/$NAME"
    app="$root/mobile/app/assets/cutout"
    mkdir -p "$app"
    cp -p "$root/assets/cutout/NOTICE" "$root/assets/cutout/LICENSE-APACHE-2.0" "$app/"
    place "$app/$NAME"
    ;;
  seed)
    [ -f "${2:-}" ] || { echo "usage: $0 seed FILE" >&2; exit 2; }
    [ "$(sum "$2")" = "$SHA256" ] || refuse "$2"
    mkdir -p "$cache"
    [ -f "$file" ] || clone "$2" "$file"
    ensure
    echo "$file"
    ;;
  *) sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac
