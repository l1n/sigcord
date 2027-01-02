#!/usr/bin/env bash
# Build RingRTC's Rust for iOS from source (see BUILDING-SIGCORD.md) into the
# app's SignalRingRTC package: mobile/app/ios/SignalRingRTC/Frameworks/
# LibRingRTCFfi.xcframework (arm64 iPhone and arm64 simulator). Does nothing
# when it's already there from these sources.
#
#   third_party/ringrtc-ios/build.sh          (mobile/build.sh ringrtc-ios runs it)
#   FORCE=1 third_party/ringrtc-ios/build.sh  build again
#
# Sources: RingRTC as released (third_party/ringrtc-android/src, never
# edited), with src/rust, mrp and protobuf from third_party/ringrtc, our
# patched copy, as Android's build.sh does. The Swift API (src/ios there) is
# compiled by Xcode, from the package. WebRTC is Signal's prebuilt
# WebRTC.xcframework (mobile/fetch-ringrtc-ios.sh): only the app links it.
#
# Env: RINGRTC_RUST_TOOLCHAIN (default: the one RingRTC pins).
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
SRC="$ROOT/third_party/ringrtc-android/src"
PATCHED="$ROOT/third_party/ringrtc"
OUT="$HERE/out"
TREE="$OUT/tree"
DEST="$ROOT/mobile/app/ios/SignalRingRTC/Frameworks"
XCODE=/Applications/Xcode.app/Contents/Developer
TARGETS=(aarch64-apple-ios aarch64-apple-ios-sim)
start=$SECONDS

# What it's built from, by content.
sum="$(cd "$ROOT" && find third_party/ringrtc/src/rust third_party/ringrtc/mrp third_party/ringrtc/protobuf \
    third_party/ringrtc-android/src/Cargo.lock third_party/ringrtc-android/src/Cargo.toml \
    third_party/ringrtc-android/src/config third_party/ringrtc-android/src/rust-toolchain \
    third_party/ringrtc-ios/build.sh -type f -print0 | LC_ALL=C sort -z | xargs -0 shasum -a 256 | shasum -a 256 | cut -d' ' -f1)"
if [ -z "${FORCE:-}" ] && [ -f "$DEST/LibRingRTCFfi.xcframework/Info.plist" ] &&
   [ "$(cat "$DEST/.ringrtc-built" 2>/dev/null)" = "$sum" ]; then
  exit 0
fi
frameworks="${DEST#"$ROOT"/}"
if [ -z "${FORCE:-}" ] && "$ROOT/scripts/from-another.sh" "$frameworks/.ringrtc-built" "$sum" "$frameworks/LibRingRTCFfi.xcframework"; then exit 0; fi

# protoc (PROTOC) from the repo's flake: RingRTC's protobuf crate runs it.
# shellcheck source=../../scripts/env.sh
source "$ROOT/scripts/env.sh"
[ -x "${PROTOC:-}" ] || { echo "no protoc (set PROTOC, or see scripts/env.sh)" >&2; exit 1; }

# The tree to build, copied by content (as Android's build.sh): a file that
# changes gets a new time, so Cargo rebuilds it.
mkdir -p "$OUT" "$DEST"
excludes=()
for d in src/rust mrp protobuf; do excludes+=(--exclude="/$d/"); done
rsync -rlpc --delete "${excludes[@]}" "$SRC/" "$TREE/"
for d in src/rust mrp protobuf; do rsync -rlpc --delete "$PATCHED/$d/" "$TREE/$d/"; done

toolchain="${RINGRTC_RUST_TOOLCHAIN:-$(tr -d '[:space:]' < "$TREE/rust-toolchain")}"
installed="$(rustup target list --toolchain "$toolchain" --installed 2>/dev/null || true)"
for t in "${TARGETS[@]}"; do
  grep -qx "$t" <<< "$installed" || {
    echo "Rust $toolchain can't build for $t. Once:" >&2
    echo "  rustup toolchain install $toolchain --profile minimal --target aarch64-apple-ios --target aarch64-apple-ios-sim" >&2
    exit 1
  }
done
# The crates Android's build already downloaded are the same ones.
[ -d "$OUT/cargo-home" ] || [ ! -d "$ROOT/third_party/ringrtc-android/out/cargo-home" ] ||
  /bin/cp -Rc "$ROOT/third_party/ringrtc-android/out/cargo-home" "$OUT/cargo-home"

# As RingRTC's bin/build-ios does: a staticlib each, then the xcframework.
libs=()
for t in "${TARGETS[@]}"; do
  echo "== RingRTC's Rust for $t"
  (cd "$TREE/src/rust" && env -i HOME="$HOME" USER="$USER" TERM="${TERM:-xterm}" LANG=en_US.UTF-8 \
    PATH="/usr/bin:/bin:/usr/sbin:/sbin:$HOME/.cargo/bin" DEVELOPER_DIR="$XCODE" \
    RUSTUP_TOOLCHAIN="$toolchain" CARGO_HOME="$OUT/cargo-home" CARGO_TARGET_DIR="$OUT/build" \
    PROTOC="$PROTOC" IPHONEOS_DEPLOYMENT_TARGET=14.0 \
    cargo rustc --target "$t" --release --lib --crate-type staticlib)
  libs+=(-library "$OUT/build/$t/release/libringrtc.a")
done
new="$OUT/LibRingRTCFfi.xcframework"
rm -rf "$new" "$DEST/.ringrtc-built"
env -i HOME="$HOME" PATH=/usr/bin:/bin DEVELOPER_DIR="$XCODE" \
  xcodebuild -create-xcframework "${libs[@]}" -output "$new" >/dev/null
rm -rf "$DEST/LibRingRTCFfi.xcframework"
/bin/cp -Rc "$new" "$DEST/"
echo "$sum" > "$DEST/.ringrtc-built"
echo "== built $DEST/LibRingRTCFfi.xcframework ($(( SECONDS - start ))s)"
