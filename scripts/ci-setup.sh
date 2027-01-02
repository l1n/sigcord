#!/usr/bin/env bash
# Readies one of GitHub's Ubuntu runners for a group of ./dev test-all, and
# its build for the cache (.github/workflows/tests.yml; docs/design/ci.md):
#
#   scripts/ci-setup.sh core|desktop|mobile|flutter [run]
#                       (`run`: only what running built tests needs)
#   scripts/ci-setup.sh key GROUP    the name its cache goes by
#   scripts/ci-setup.sh trim GROUP   what's left in the build is what to cache
#
# On a Mac the flake brings these tools; here they're the same versions, each
# checked by its SHA-256 before it's used. What later steps need goes to
# GITHUB_ENV and GITHUB_PATH.
set -euo pipefail
[ "${GITHUB_ACTIONS:-}" = true ] && [ "$(uname -s)" = Linux ] || { echo "only for GitHub's Linux runners: it installs into the system" >&2; exit 1; }
root="$(cd "$(dirname "$0")/.." && pwd)"
what=ready; case "${1:-}" in key|trim) what="$1"; shift ;; esac
group="${1:?which group}" only="${2:-}"
case "$group" in
  core)            dir=. ;;
  desktop)         dir=apps/desktop ;;
  mobile|flutter)  dir=mobile/rust ;;
  *) echo "unknown group $group" >&2; exit 2 ;;
esac

if [ "$what" = key ]; then
  # What the build of our dependencies hangs on, and nothing else: our own
  # version is in the lockfile too, and changes with every release. Flutter's
  # group builds what mobile's does.
  key="$({ grep -E '^(source|checksum) = ' "$root/$dir/Cargo.lock"
    cat "$root/$dir"/rust-toolchain*
    sed -n '/^\[profile/,/^$/p' "$root/$dir/Cargo.toml"
    env | grep '^CARGO_' | sort; } | sha256sum | cut -c1-16)"
  echo "key=${group/flutter/mobile}-$key" >> "$GITHUB_OUTPUT"
  exit 0
fi

if [ "$what" = trim ]; then
  # Only a build that finished is worth keeping: a cache is never written
  # twice. Our own crates go: a checkout's files are always newer than it.
  log="$root/build/logs/test-$group.log"
  if ! grep -qE '^ +Summary \[' "$log" && [ ! -f "${SG_TEST_ARCHIVE:-/none}" ]; then
    echo "nothing to keep: the tests weren't built"; exit 0
  fi
  cd "$root/$dir"
  names="$(cargo metadata --format-version 1 --offline --filter-platform "$(rustc --print host-tuple)" | python3 -I -c '
import json, sys
print("\n".join(sorted({p["name"] for p in json.load(sys.stdin)["packages"] if p["source"] is None})))')"
  ours=()
  while read -r c; do ours+=(-p "$c"); done <<< "$names"
  # (With no name, cargo would clean all of it: -p "" is an error.)
  cargo clean --offline "${ours[@]}"
  # (Core has nothing from git.)
  du -sh target "$HOME/.cargo/registry" "$HOME/.cargo/git" 2> /dev/null || true
  echo "keep=yes" >> "$GITHUB_OUTPUT"
  exit 0
fi

tools="$RUNNER_TEMP/tools"
mkdir -p "$tools/bin"

# get URL SHA256 FILE
get() {
  curl -fsSL --retry 3 -o "$3" "$1"
  echo "$2  $3" | sha256sum -c --quiet - || { echo "✗ $1 isn't the file it was" >&2; exit 1; }
}

# 14 GB is what GitHub promises. The phones' SDK and CodeQL, which nothing
# here uses, are twice that.
if [ "$only" != run ] && [ "$(df --output=avail -BG "$root" | tail -1 | tr -dc 0-9)" -lt 40 ]; then
  sudo rm -rf /usr/local/lib/android /opt/hostedtoolcache/CodeQL
fi

# The versions the flake's nixpkgs has (./dev's own on the Mac).
get https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-0.9.136/cargo-nextest-0.9.136-x86_64-unknown-linux-gnu.tar.gz \
  a098eed56f2dd88c7fdca1e554a6b99fa1ffbd2a7a1c41b865700112981f6f52 "$tools/nextest.tar.gz"
tar -xzf "$tools/nextest.tar.gz" -C "$tools/bin"
echo "$tools/bin" >> "$GITHUB_PATH"
if [ "$dir" = mobile/rust ]; then
  get https://github.com/protocolbuffers/protobuf/releases/download/v34.1/protoc-34.1-linux-x86_64.zip \
    af27ea66cd26938fe48587804ca7d4817457a08350021a1c6e23a27ccc8c6904 "$tools/protoc.zip"
  unzip -qo "$tools/protoc.zip" -d "$tools/protoc"
  # Some build scripts go by PROTOC, some look on PATH.
  echo "PROTOC=$tools/protoc/bin/protoc" >> "$GITHUB_ENV"
  echo "$tools/protoc/bin" >> "$GITHUB_PATH"
fi

# The workspace's own Rust, and no more (mobile's file also names the
# phones' targets).
channel="$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$root/$dir"/rust-toolchain*)"
rustup toolchain install "$channel" --profile minimal --no-self-update
echo "RUSTUP_TOOLCHAIN=$channel" >> "$GITHUB_ENV"

if [ "$group" = desktop ]; then
  # As ./dev linux test: a display of its own, Mesa's Vulkan on the CPU, and
  # no sound card but ALSA's null device. PipeWire and its headers are the
  # screen share tests', which build a desktop to share
  # (screen_share/stand_in.rs). The other headers only to build, and the
  # last four only for the demo's pictures (ci_shots.py): real keys, and a
  # sound server for what goes by its sound.
  packages=(pipewire libpipewire-0.3-dev xvfb xauth dbus-daemon mesa-vulkan-drivers libvulkan1 libasound2t64 libfontconfig1 libfreetype6 libwayland-client0 libxkbcommon0 libxkbcommon-x11-0 fonts-dejavu-core)
  [ "$only" = run ] || packages+=(libasound2-dev libfontconfig-dev libfreetype-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev xdotool pulseaudio pulseaudio-utils libasound2-plugins)
  # A slow mirror is given up on, and nothing already running is restarted.
  apt=(sudo NEEDRESTART_SUSPEND=1 apt-get -qq -o Acquire::Retries=3 -o Acquire::http::Timeout=20)
  "${apt[@]}" update
  "${apt[@]}" install -y --no-install-recommends "${packages[@]}" > /dev/null
  printf 'pcm.!default { type null }\n' > "$HOME/.asoundrc"
  { echo "VK_DRIVER_FILES=$(echo /usr/share/vulkan/icd.d/lvp_icd*.json)"; echo "LIBGL_ALWAYS_SOFTWARE=1"; } >> "$GITHUB_ENV"
fi

if [ "$group" = flutter ]; then
  # From Flutter's own list of releases, by its checksum there.
  get https://storage.googleapis.com/flutter_infra_release/releases/stable/linux/flutter_linux_3.50.3-stable.tar.xz \
    2e33e549e2dc61593bad95296ca55da2bae072c2d84e9c010d80a982037364ce "$tools/flutter.tar.xz"
  tar -xJf "$tools/flutter.tar.xz" -C "$tools"
  rm "$tools/flutter.tar.xz"
  echo "$tools/flutter/bin" >> "$GITHUB_PATH"
  "$tools/flutter/bin/flutter" --disable-analytics > /dev/null
fi

# What git doesn't hold and the tests read: Twemoji and Remove background's
# model, each checked against the checksum in its script.
"$root/scripts/fetch-twemoji.sh"
"$root/scripts/cutout-model.sh" sync
[ "$group" != flutter ] || "$root/mobile/build.sh" assets
