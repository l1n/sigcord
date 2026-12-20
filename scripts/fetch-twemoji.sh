#!/usr/bin/env bash
# Fetch the Twemoji artwork (what Discord draws standard emoji with) into
# assets/twemoji. Graphics: CC-BY 4.0 (c) Twitter, Inc and other contributors;
# code: MIT. Source: https://github.com/jdecked/twemoji
set -euo pipefail
VERSION="${TWEMOJI_VERSION:-17.0.3}"
SHA256="${TWEMOJI_SHA256:-a0855654b633045ae2337537e77f1bb4361162f7fcd910e613eaab1d6d9c5fca}"
root="$(cd "$(dirname "$0")/.." && pwd)"
dest="$root/assets/twemoji"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
curl -fsSL -o "$work/twemoji.tar.gz" "https://codeload.github.com/jdecked/twemoji/tar.gz/refs/tags/v$VERSION"
sum="$(shasum -a 256 "$work/twemoji.tar.gz" | cut -d' ' -f1)"
if [ -n "$SHA256" ] && [ "$sum" != "$SHA256" ]; then
  echo "checksum mismatch: got $sum" >&2; exit 1
fi
mkdir -p "$work/x"
tar -xzf "$work/twemoji.tar.gz" -C "$work/x" --strip-components=1 "twemoji-$VERSION/assets/72x72" "twemoji-$VERSION/LICENSE-GRAPHICS" "twemoji-$VERSION/LICENSE"
rm -rf "$dest"
mkdir -p "$dest"
mv "$work/x/assets/72x72" "$dest/72x72"
cp "$work/x/LICENSE-GRAPHICS" "$dest/LICENSE-GRAPHICS"
cp "$work/x/LICENSE" "$dest/LICENSE"
echo "$VERSION $sum" > "$dest/VERSION"
echo "twemoji $VERSION: $(ls "$dest/72x72" | wc -l | tr -d ' ') images, sha256 $sum"
