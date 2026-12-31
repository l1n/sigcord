#!/bin/bash
# Build/run with Apple's toolchain, outside any nix-shell compiler wrappers
# (GPUI compiles Metal shaders with xcrun and links Apple frameworks).
#
#   ./build.sh build [cargo args]            demo-only dev build (fast loop)
#   PRESAGE=1 ./build.sh build [cargo args]  with real Signal (libsignal):
#        adds --features presage, cmake + protoc from the nix flake (via
#        scripts/env.sh, cached), and a separate target dir (target-signal/)
#        so it never invalidates the dev build's incremental cache.
set -e
cd "$(dirname "$0")"
XCODE=/Applications/Xcode.app/Contents/Developer
XTC=$XCODE/Toolchains/XcodeDefault.xctoolchain/usr/bin
extra_path=""
extra_env=()
extra_args=()
if [ "${PRESAGE:-0}" = 1 ]; then
  # cmake, protoc and grealpath (RingRTC's WebRTC fetch wants GNU realpath
  # by its Homebrew name), from the repo's flake.
  # shellcheck source=../../scripts/env.sh
  source ../../scripts/env.sh
  [ -n "${SG_TOOLS:-}" ] || { echo "PRESAGE=1 needs cmake and protoc from the repo's flake (scripts/env.sh)" >&2; exit 1; }
  tools="$SG_TOOLS/bin"
  extra_path=":$XTC:$tools"
  extra_env=(PROTOC="$PROTOC" CMAKE_POLICY_VERSION_MINIMUM=3.5 MACOSX_DEPLOYMENT_TARGET=11.0
             CC_aarch64_apple_darwin="$XTC/clang" CXX_aarch64_apple_darwin="$XTC/clang++" AR_aarch64_apple_darwin="$XTC/ar"
             CARGO_TARGET_DIR="$PWD/target-signal"
             # Calls: RingRTC fetches Signal's prebuilt WebRTC (checksummed) here.
             OUTPUT_DIR="$PWD/target-signal/webrtc")
  cmd=$1; shift
  # `test-calls`: guild-calls' tests (RingRTC needs this same setup).
  if [ "$cmd" = test-calls ]; then extra_args=(test -p guild-calls); else extra_args=("$cmd" --features presage); fi
  set -- "$@"
else
  # The demo build's own settings, never the app people get (dev-loop.toml).
  extra_args=(--config dev-loop.toml)
fi
# The App Store build's update.json, without the update group
# (scripts/mac-store.sh).
[ -z "${SG_STORE_UPDATE_JSON:-}" ] || extra_env+=(SG_STORE_UPDATE_JSON="$SG_STORE_UPDATE_JSON")
exec env -i HOME="$HOME" USER="$USER" TERM="${TERM:-xterm}" \
  PATH="/usr/bin:/bin:/usr/sbin:/sbin:$HOME/.cargo/bin$extra_path" \
  DEVELOPER_DIR=$XCODE \
  RUST_LOG="${RUST_LOG:-info}" \
  "${extra_env[@]}" \
  cargo "${extra_args[@]}" "$@"
