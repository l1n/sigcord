#!/usr/bin/env bash
# Build the Rust FFI library for the Flutter app and put it where the
# Android and iOS builds pick it up.
#
#   mobile/build.sh android        # arm64-v8a + x86_64 .so into android/app/src/main/jniLibs
#   mobile/build.sh ios            # staticlibs into app/ios/rust/{iphoneos,iphonesimulator},
#                                  # and RingRTC for iOS (third_party/ringrtc-ios/build.sh)
#   mobile/build.sh ringrtc-ios    # only that: WebRTC + RingRTC xcframeworks into
#                                  # app/ios/SignalRingRTC/Frameworks (WebRTC
#                                  # prebuilt by Signal, pinned; RingRTC from our copy)
#   mobile/build.sh all
#   mobile/build.sh assets         # Twemoji PNGs into app/assets (android/ios do this too)
#   mobile/build.sh ios-sim-app    # Runner.app for the simulator without storyboards; see below
#
# Env:
#   PROFILE=release|debug          (default debug)
#   FEATURES=presage               (real Signal via presage; default: demo only).
#                                  Takes cmake + protoc from the repo's nix flake
#                                  (libsignal's build scripts need them), through
#                                  scripts/env.sh, which also clears a nix shell's
#                                  compiler and SDK variables.
#   ANDROID_ABIS="x86_64 arm64-v8a" which Android ABIs to build, in order
#   IOS_SDKS="iphonesimulator"     which iOS SDKs to build (iphoneos, iphonesimulator)
#   ANDROID_HOME, ANDROID_NDK_HOME (defaults: ~/Library/Android/sdk, its ndk/27.2.12479018)
#
# Then build the app, e.g. `./dev apk profile` or `./dev ios-sim`, which
# run this when the Rust sources changed and then Flutter (see ./dev help).
# By hand: source scripts/env.sh first (inside a nix shell, nix's LD and
# SDKROOT break the Xcode link), then
#   cd mobile/app && flutter build apk --debug --flavor direct
#   cd mobile/app && flutter build ios --simulator --debug
#
# ios-sim-app is for an Xcode that lacks its matching iOS platform component
# (Xcode 26.2 without "iOS 26.2" installed lists no simulator destinations,
# and ibtool/actool refuse to compile storyboards and asset catalogs). It
# builds the Runner target directly for an installed older simulator runtime,
# leaving out the storyboards and asset catalog (AppDelegate then creates the
# window itself). FLUTTER_ARGS passes extra flags such as --dart-define=...
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
RUST="$HERE/rust"
APP="$HERE/app"
PROFILE="${PROFILE:-debug}"
FEATURES="${FEATURES:-}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$RUST/target-ffi}"

cargo_flags=(-p guild-ffi --lib)
[[ "$PROFILE" == release ]] && cargo_flags+=(--release)
[[ -n "$FEATURES" ]] && cargo_flags+=(--features "$FEATURES")

# libsignal (via presage) runs prost-build (protoc) and builds BoringSSL with
# cmake. Both run on the host, so the flake's macOS binaries serve the
# cross builds too (as in apps/desktop/build.sh). env.sh puts them on PATH
# and sets PROTOC and CMAKE_POLICY_VERSION_MINIMUM.
# shellcheck source=../scripts/env.sh
source "$ROOT/scripts/env.sh"
if [[ "$FEATURES" == *presage* && -z "${SG_TOOLS:-}" ]]; then
  echo "FEATURES=presage needs cmake and protoc from the repo's flake (scripts/env.sh)" >&2
  exit 1
fi

# Twemoji (Discord's emoji artwork, CC-BY 4.0) lives once in <repo>/assets;
# the app bundles a copy made here (git-ignored).
assets() {
  if [ ! -d "$ROOT/assets/twemoji/72x72" ]; then
    "$ROOT/scripts/fetch-twemoji.sh"
  fi
  mkdir -p "$APP/assets/twemoji"
  rsync -a --delete "$ROOT/assets/twemoji/72x72/" "$APP/assets/twemoji/72x72/"
  cp "$ROOT/assets/twemoji/LICENSE-GRAPHICS" "$APP/assets/twemoji/LICENSE-GRAPHICS"
  # Remove background's model and its notice (DESIGN.md, Making sticker
  # packs), from the checked cache (scripts/cutout-model.sh).
  "$ROOT/scripts/cutout-model.sh" sync
}

android() {
  assets
  export ANDROID_HOME="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
  export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/27.2.12479018}"
  local host tc api=24
  case "$(uname -s)" in
    Darwin) host=darwin-x86_64 ;;   # the NDK ships universal binaries under this name
    Linux) host=linux-x86_64 ;;
  esac
  tc="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/$host/bin"
  for abi in ${ANDROID_ABIS:-arm64-v8a x86_64}; do
    local triple
    case "$abi" in
      arm64-v8a) triple=aarch64-linux-android ;;
      x86_64) triple=x86_64-linux-android ;;
      *) echo "unsupported ABI $abi" >&2; exit 2 ;;
    esac
    local up; up="$(echo "$triple" | tr 'a-z-' 'A-Z_')"
    local lo; lo="$(echo "$triple" | tr '-' '_')"
    echo "== $triple ($abi)"
    env "CARGO_TARGET_${up}_LINKER=$tc/${triple}${api}-clang" \
        "CC_${lo}=$tc/${triple}${api}-clang" \
        "CXX_${lo}=$tc/${triple}${api}-clang++" \
        "AR_${lo}=$tc/llvm-ar" \
        "RANLIB_${lo}=$tc/llvm-ranlib" \
        "ANDROID_NDK_HOME=$ANDROID_NDK_HOME" \
      cargo rustc "${cargo_flags[@]}" --target "$triple" --manifest-path "$RUST/Cargo.toml" \
        -- -C link-arg=-Wl,-z,max-page-size=16384
    # That link flag: 16 KB pages. NDK 27's clang links for 4 KB, and a
    # library whose segments are 4 KB aligned won't load on a 16 KB-page
    # phone; Google Play refuses apps targeting 35+ that have one. As
    # RingRTC's own build does (build-aar.py). `cargo rustc` hands it to our
    # crate's link only, so the dependencies' builds stay as they are.
    mkdir -p "$APP/android/app/src/main/jniLibs/$abi"
    cp "$CARGO_TARGET_DIR/$triple/$PROFILE/libguild_ffi.so" "$APP/android/app/src/main/jniLibs/$abi/"
    # Release: symbols too (the exported ones stay in .dynsym). 53 → 39 MB.
    if [ "$PROFILE" = release ]; then strip=--strip-all; else strip=--strip-debug; fi
    "$tc/llvm-strip" $strip "$APP/android/app/src/main/jniLibs/$abi/libguild_ffi.so" || true
  done
}

ios() {
  assets
  ringrtc_ios
  export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
  # The nix-provided xcrun can't find the iOS SDKs; use Apple's.
  export PATH="/usr/bin:$PATH"
  export IPHONEOS_DEPLOYMENT_TARGET=13.0
  for sdk in ${IOS_SDKS:-iphoneos iphonesimulator}; do
    local triple
    case "$sdk" in
      iphoneos) triple=aarch64-apple-ios ;;
      iphonesimulator) triple=aarch64-apple-ios-sim ;;
      *) echo "unsupported SDK $sdk" >&2; exit 2 ;;
    esac
    echo "== $triple ($sdk)"
    local up lo
    up="$(echo "$triple" | tr 'a-z-' 'A-Z_')"
    lo="$(echo "$triple" | tr '-' '_')"
    # Only the staticlib: the cdylib would need linking, and the nix clang
    # wrapper on PATH can't link for iOS. Use Apple's toolchain for any C.
    env "SDKROOT=$(/usr/bin/xcrun --sdk "$sdk" --show-sdk-path)" \
        "CARGO_TARGET_${up}_LINKER=/usr/bin/clang" \
        "CC_${lo}=/usr/bin/clang" "CXX_${lo}=/usr/bin/clang++" "AR_${lo}=/usr/bin/ar" \
      cargo rustc "${cargo_flags[@]}" --crate-type staticlib --target "$triple" --manifest-path "$RUST/Cargo.toml"
    mkdir -p "$APP/ios/rust/$sdk"
    cp "$CARGO_TARGET_DIR/$triple/$PROFILE/libguild_ffi.a" "$APP/ios/rust/$sdk/libguild_ffi.a"
  done
}

# Calls on iOS: SignalRingRTC (app/ios/SignalRingRTC, a local Swift package
# the Runner target links) needs Signal's prebuilt WebRTC, and RingRTC's Rust
# built from our patched copy (each does nothing when it's current).
ringrtc_ios() {
  "$HERE/fetch-ringrtc-ios.sh"
  "$ROOT/third_party/ringrtc-ios/build.sh"
}

ios_sim_app() {
  local dev="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
  local out="$APP/build/ios"
  mkdir -p "$out"
  # /usr/bin first: Flutter needs Apple's xcrun/xcodebuild, not a nix one.
  (cd "$APP" && PATH="/usr/bin:$PATH" DEVELOPER_DIR="$dev" flutter build ios --config-only --simulator --debug ${FLUTTER_ARGS:-})
  cp "$APP/ios/Runner/Info.plist" "$out/Info-nostoryboard.plist"
  /usr/libexec/PlistBuddy -c "Delete :UIMainStoryboardFile" -c "Delete :UILaunchStoryboardName" \
    -c "Add :UILaunchScreen dict" "$out/Info-nostoryboard.plist"
  # A clean environment: a nix shell's SDKROOT/LD/CC break xcodebuild.
  (cd "$APP/ios" && env -i HOME="$HOME" USER="$USER" LANG=en_US.UTF-8 PATH=/usr/bin:/bin:/usr/sbin:/sbin \
    DEVELOPER_DIR="$dev" /usr/bin/xcodebuild -project Runner.xcodeproj -target Runner -configuration Debug \
    -sdk iphonesimulator ARCHS=arm64 ONLY_ACTIVE_ARCH=YES SYMROOT="$out/sym" OBJROOT="$out/obj" \
    "EXCLUDED_SOURCE_FILE_NAMES=Main.storyboard LaunchScreen.storyboard Assets.xcassets" \
    ASSETCATALOG_COMPILER_APPICON_NAME= INFOPLIST_FILE="$out/Info-nostoryboard.plist" build >"$out/xcodebuild.log" 2>&1) \
    || { tail -30 "$out/xcodebuild.log" >&2; exit 1; }
  echo "built $out/sym/Debug-iphonesimulator/Runner.app (log: $out/xcodebuild.log)"
}

# The standard Flutter iOS build, without the nix shell's SDKROOT/LD/CC.
ios_app() {
  local dev="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
  local flutter_bin
  flutter_bin="$(dirname "$(command -v flutter)")"
  (cd "$APP" && env -i HOME="$HOME" USER="$USER" LANG=en_US.UTF-8 TERM=dumb \
    PATH="$flutter_bin:/usr/bin:/bin:/usr/sbin:/sbin" DEVELOPER_DIR="$dev" \
    flutter build ios ${IOS_APP_ARGS:---simulator --debug} ${FLUTTER_ARGS:-})
}

case "${1:-all}" in
  assets) assets ;;
  android) android ;;
  ios) ios ;;
  ringrtc-ios) ringrtc_ios ;;
  ios-app) ios_app ;;
  ios-sim-app) ios_sim_app ;;
  all) android; ios ;;
  *) echo "usage: $0 [android|ios|all|assets|ringrtc-ios|ios-app|ios-sim-app]" >&2; exit 2 ;;
esac
