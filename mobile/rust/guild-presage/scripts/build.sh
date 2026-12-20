#!/usr/bin/env bash
# Build guild-presage (or any crate in mobile/rust) for one target.
#   scripts/build.sh <rust-target> [extra cargo args...]
# Targets: aarch64-apple-darwin, aarch64-apple-ios, aarch64-apple-ios-sim,
#          aarch64-linux-android, x86_64-linux-android
#
# cmake and protoc come from the repo's nix flake; C compilers come from
# Xcode (Apple targets) or the Android NDK, never from nix's cc-wrapper,
# which injects -mmacos-version-min and breaks iOS/Android builds.
set -euo pipefail
TARGET=${1:?usage: build.sh <rust-target> [cargo args]}; shift || true
HERE=$(cd "$(dirname "$0")/.." && pwd)
WS=$(cd "$HERE/.." && pwd)
REPO=$(cd "$WS/../.." && pwd)

TOOLS=$(nix develop "$REPO" --command bash -c 'echo "$(dirname "$(command -v cmake)"):$(dirname "$(command -v protoc)")"' 2>/dev/null | tail -1)
export PROTOC=$(echo "$TOOLS" | cut -d: -f2)/protoc
export CMAKE_POLICY_VERSION_MINIMUM=3.5
# DEVELOPER_DIR from a nix shell points at nix's apple-sdk, which has no clang.
XCODE=${XCODE_DIR:-/Applications/Xcode.app/Contents/Developer}
export DEVELOPER_DIR=$XCODE
XTC=$XCODE/Toolchains/XcodeDefault.xctoolchain/usr/bin
# Apple's tools first; nix only for cmake/protoc.
export PATH="/usr/bin:/bin:/usr/sbin:/sbin:$XTC:$TOOLS:$HOME/.cargo/bin"
unset NIX_CFLAGS_COMPILE NIX_LDFLAGS NIX_CC SDKROOT CC CXX AR LD MACOSX_DEPLOYMENT_TARGET || true
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$WS/target-presage}

t=${TARGET//-/_}
case "$TARGET" in
  *-apple-ios|*-apple-ios-sim)
    export IPHONEOS_DEPLOYMENT_TARGET=${IPHONEOS_DEPLOYMENT_TARGET:-15.0}
    export "CC_$t=$XTC/clang" "CXX_$t=$XTC/clang++" "AR_$t=$XTC/ar"
    # host build scripts
    export CC_aarch64_apple_darwin=$XTC/clang CXX_aarch64_apple_darwin=$XTC/clang++
    export MACOSX_DEPLOYMENT_TARGET=11.0
    ;;
  *-apple-darwin)
    export MACOSX_DEPLOYMENT_TARGET=${MACOSX_DEPLOYMENT_TARGET:-11.0}
    export "CC_$t=$XTC/clang" "CXX_$t=$XTC/clang++" "AR_$t=$XTC/ar"
    ;;
  *-linux-android)
    NDK=${ANDROID_NDK_HOME:-$(ls -d "$HOME"/Library/Android/sdk/ndk/* | sort -V | tail -1)}
    export ANDROID_NDK_HOME=$NDK ANDROID_NDK_ROOT=$NDK ANDROID_NDK=$NDK
    API=${ANDROID_API:-24}
    NTC=$NDK/toolchains/llvm/prebuilt/darwin-x86_64/bin
    ARCH=${TARGET%%-*}
    export "CC_$t=$NTC/$ARCH-linux-android$API-clang" "CXX_$t=$NTC/$ARCH-linux-android$API-clang++" "AR_$t=$NTC/llvm-ar" "RANLIB_$t=$NTC/llvm-ranlib"
    T_UP=$(echo "$t" | tr a-z A-Z)
    export "CARGO_TARGET_${T_UP}_LINKER=$NTC/$ARCH-linux-android$API-clang"
    export CC_aarch64_apple_darwin=$XTC/clang CXX_aarch64_apple_darwin=$XTC/clang++
    export MACOSX_DEPLOYMENT_TARGET=11.0
    export PATH="$NTC:$PATH"
    ;;
esac
cd "$WS"
# CARGO_CMD=test (or clippy, run, ...) for other subcommands.
exec cargo "${CARGO_CMD:-build}" --target "$TARGET" "$@"
