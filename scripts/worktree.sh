#!/usr/bin/env bash
# Parallel work in git worktrees, with warm build caches.
#
#   ./dev worktree add <name> [core|desktop|signal|mobile|all]...
#       New worktree at ../sg-wt/<name> (SG_WORKTREES overrides) on branch
#       wt/<name>, from the current HEAD. Copies in the git-ignored inputs a
#       build needs (Twemoji, the mobile Rust libraries and ./dev's records of
#       what they were built from, RingRTC's Android Maven repo, the iOS
#       frameworks, Gradle's wrapper, the flake's tools in .tools) and, per set
#       named, the build caches:
#         core     target/                      (root workspace)
#         desktop  apps/desktop/target/         (demo build, tests, shots)
#         signal   apps/desktop/target-signal/  (presage build, ./dev install)
#         mobile   mobile/rust/target*, mobile/app/{.dart_tool,build,android/.gradle}
#       Copies are APFS clones (cp -c): they take no space until a file
#       changes, so a worktree rebuilds only our own crates (their paths
#       differ), never the registry and git dependencies.
#   ./dev worktree rm <name>     remove the worktree and its caches; deletes
#                                branch wt/<name> only if it's merged
#   ./dev worktree ls            list worktrees
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
git() { env -u DEVELOPER_DIR -u SDKROOT /usr/bin/git -C "$root" "$@"; }
base="${SG_WORKTREES:-$(dirname "$root")/sg-wt}"

# Ignored, but needed to build at all.
always=(
  .tools
  build/stamps
  assets/twemoji
  mobile/app/assets/twemoji
  mobile/app/android/app/src/main/jniLibs
  mobile/app/android/gradle/wrapper/gradle-wrapper.jar
  mobile/app/android/gradlew
  mobile/app/android/gradlew.bat
  mobile/app/android/local.properties
  mobile/app/ios/rust
  mobile/app/ios/SignalRingRTC/Frameworks
  third_party/ringrtc-android/out
)
set_paths() {
  case "$1" in
    core)    echo target ;;
    desktop) echo apps/desktop/target ;;
    signal)  echo apps/desktop/target-signal ;;
    mobile)  echo mobile/rust/target-ffi mobile/rust/target-presage mobile/rust/target \
                  mobile/app/.dart_tool mobile/app/build mobile/app/android/.gradle \
                  mobile/app/ios/ScreenShare/.build ;;
    all)     for s in core desktop signal mobile; do set_paths "$s"; done ;;
    *)       echo "unknown cache set: $1 (core, desktop, signal, mobile, all)" >&2; return 1 ;;
  esac
}

clone() {
  local src="$root/$1" dst="$wt/$1"
  [ -e "$src" ] || return 0
  [ -e "$dst" ] && return 0
  mkdir -p "$(dirname "$dst")"
  /bin/cp -c -R "$src" "$dst"
}

cmd="${1:-ls}"; shift || true
case "$cmd" in
  add)
    name="${1:?usage: ./dev worktree add <name> [sets...]}"; shift
    [[ "$name" =~ ^[A-Za-z0-9._-]+$ ]] || { echo "name: letters, digits, . _ - only" >&2; exit 1; }
    wt="$base/$name"
    [ -e "$wt" ] && { echo "$wt already exists" >&2; exit 1; }
    mkdir -p "$base"
    git worktree add -q -b "wt/$name" "$wt" HEAD
    for p in "${always[@]}"; do clone "$p"; done
    for s in "$@"; do for p in $(set_paths "$s"); do t0=$SECONDS; clone "$p"; echo "  cloned $p ($((SECONDS - t0))s)"; done; done
    echo "✓ $wt on branch wt/$name" ;;
  rm)
    name="${1:?usage: ./dev worktree rm <name>}"
    wt="$base/$name"
    git worktree remove --force "$wt"
    git branch -d "wt/$name" 2>/dev/null && echo "  deleted merged branch wt/$name" || echo "  kept branch wt/$name (not merged)"
    echo "✓ removed $wt"
    # Its clones held main's old build copies too: now they can go.
    "$root/dev" prune | tail -2 ;;
  ls) git worktree list ;;
  *) sed -n '2,20p' "$0"; exit 1 ;;
esac
