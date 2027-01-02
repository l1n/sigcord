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
#         mobile   mobile/rust/target{,-ffi}, mobile/app/{.dart_tool,build,android/.gradle}
#       Copies are APFS clones (cp -c): they take no space until a file
#       changes. Files the worktree has just as the cache's checkout has
#       them get that checkout's mtimes, so cargo rebuilds only what
#       differs, not every one of our own crates. So what's cloned has main's path in
#       it where it was built with env!("CARGO_MANIFEST_DIR"): a test or a tool that
#       reads other files than its crate's sources asks std::env::var for it as it
#       runs, or it would read main's. A clone keeps what it was cloned from
#       alive once main deletes or rewrites it, so profiles nothing has
#       built in for days stay behind (scripts/disk.py clone), and the
#       sweeps clear superseded copies and idle worktrees' caches
#       (docs/design/build-disk.md). A cache this checkout lacks comes
#       from the worktree that built it last, so a second worktree starts
#       warm from the first (SG_CLONE_FROM=<checkout>: from that one).
#   ./dev worktree rm <name>     remove the worktree and its caches; deletes
#                                branch wt/<name> only if it's merged
#   ./dev worktree ls            list worktrees
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
git() { env -u DEVELOPER_DIR -u SDKROOT /usr/bin/git -C "$root" "$@"; }
# Beside main, also when run from a worktree (not ../sg-wt/sg-wt).
maindir="$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")"
base="${SG_WORKTREES:-$(dirname "$maindir")/sg-wt}"
froms=()   # checkouts the cargo caches came from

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
  third_party/ringrtc-ios/out
)
set_paths() {
  case "$1" in
    core)    echo target ;;
    desktop) echo apps/desktop/target ;;
    signal)  echo apps/desktop/target-signal ;;
    mobile)  echo mobile/rust/target-ffi mobile/rust/target \
                  mobile/app/.dart_tool mobile/app/build mobile/app/android/.gradle \
                  mobile/app/ios/ScreenShare/.build ;;
    all)     for s in core desktop signal mobile; do set_paths "$s"; done ;;
    *)       echo "unknown cache set: $1 (core, desktop, signal, mobile, all)" >&2; return 1 ;;
  esac
}

clone() {
  local src="$root/$1" dst="$wt/$1"
  [ -e "$dst" ] && return 0
  case "$1" in
    target|*/target|*/target-*|mobile/app/.dart_tool|mobile/app/build|mobile/app/android/.gradle|mobile/app/ios/ScreenShare/.build)
      # A build cache: this checkout's, else the one that built it last.
      local from; from="$(python3 -I "$root/scripts/disk.py" source "$1" "$root")"
      if [ -z "$from" ]; then echo "  no copy of $1 anywhere: its first build compiles everything"; return 0; fi
      [ "$from" = "$root" ] || echo "  $1 from $(basename "$from")"
      src="$from/$1"
      mkdir -p "$(dirname "$dst")"
      case "$1" in
        mobile/app/*) /bin/cp -c -R "$src" "$dst" ;;
        *) python3 -I "$root/scripts/disk.py" clone "$src" "$dst"
           case " ${froms[*]:-} " in *" $from "*) ;; *) froms+=("$from") ;; esac ;;
      esac ;;
    *)
      [ -e "$src" ] || return 0
      mkdir -p "$(dirname "$dst")"
      /bin/cp -c -R "$src" "$dst" ;;
  esac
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
    # git just wrote every file: give the unchanged ones the times cargo
    # built them at, else the first build redoes all our own crates.
    [ ${#froms[@]} -eq 0 ] || python3 -I "$root/scripts/disk.py" mtimes "$wt" "${froms[@]}"
    echo "✓ $wt on branch wt/$name" ;;
  rm)
    name="${1:?usage: ./dev worktree rm <name>}"
    wt="$base/$name"
    # Its app builds share the installed app's bundle id. Unregister them
    # first: macOS keeps a dead path registered and may take its icon for
    # sigcord's notifications (an old build had Flutter's icon).
    lsr=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
    if [ -x "$lsr" ] && [ -d "$wt" ]; then
      # Only the folders it has: find fails on a missing one (a worktree
      # without the mobile set), and pipefail would end the rm there,
      # silently, with nothing removed.
      for d in "$wt/apps/desktop" "$wt/mobile/app/build"; do
        [ -d "$d" ] || continue
        find "$d" -maxdepth 6 -type d -name '*.app' -prune 2>/dev/null || true
      done | while IFS= read -r a; do "$lsr" -u "$a" 2>/dev/null || true; done
    fi
    git worktree remove --force "$wt"
    git branch -d "wt/$name" 2>/dev/null && echo "  deleted merged branch wt/$name" || echo "  kept branch wt/$name (not merged)"
    echo "✓ removed $wt"
    # Its clones held main's old build copies too: now they can go.
    "$root/dev" prune --quiet | sed 's/^/  /' ;;
  ls) git worktree list ;;
  *) sed -n '2,20p' "$0"; exit 1 ;;
esac
