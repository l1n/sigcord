#!/usr/bin/env bash
# ./dev linux and ./dev windows: the desktop app for Linux and Windows,
# built on a Linux build server (docs/design/desktop-platforms.md).
#
#   ./dev linux build [--presage] [--release]  the demo build (with the `screenshot`
#                   feature, like ./dev ui); --presage: real Signal and calls too,
#                   built only, never run there. Its first build fetches Signal's
#                   prebuilt WebRTC (RingRTC's build.rs, checksummed) and
#                   needs cmake and protoc on the server
#   ./dev linux|windows shots [--only GLOB[,GLOB...]] [--out DIR]
#                   render UI states on the demo under Xvfb, with Mesa's CPU Vulkan
#                   (lavapipe) or Wine -> build/out/linux-shots/, windows-shots/ (or DIR)
#   ./dev linux test [TEST ARGS]   the desktop tests ./dev test-all runs (guild-desktop,
#                   guild-map, guild-keystore), under Xvfb
#   ./dev linux run [ARGS]         the demo under Xvfb for ~20 s, then its log (a smoke test)
#   ./dev windows build [--presage] [--release]  cross-compile guild-desktop.exe with clang-cl
#                   (scripts/windows-msvc.sh) -> build/out/windows/; --presage: real Signal, calls
#   ./dev windows run [SECONDS|--link]  the demo under Wine on Xvfb for SECONDS (60), then a
#                   picture -> build/out/windows/demo.png; --link: real Signal to its link screen
#   ./dev windows test [--presage|--calls] [TEST ARGS]  the same desktop tests, built for Windows
#                   and run under Wine on Xvfb; --presage: guild-presage's instead (its store
#                   too); --calls: guild-calls' loopback calls
#   ./dev linux|windows check [--presage]  cargo check (the demo build; --presage
#                   checks the real-Signal build too)
#   ./dev linux|windows update     the self-update end to end: real packages, a test key
#                   and the update demo (apps/desktop/update-e2e.sh), under Xvfb or Wine
#   ./dev linux|windows package    the build to publish (presage, release) in its folder,
#                   with the working copy's update.json -> build/out/linux-package/sigcord/
#                   (windows-package/); apps/desktop/publish-update-desktop.sh signs it
#   ./dev windows names BUILD LOG  a Windows crash log's places (sigcord+0x…) as functions,
#                   with what `windows package` kept in build/out/windows-symbols/BUILD/
#   ./dev linux|windows status     the server's load, memory, disk, and who holds it
#
# Each sends the working tree (git archive of what's tracked or new, not
# ignored; Twemoji and Remove background's model rsync'd beside it) to
# ~/sigcord/desktop-port on the server, then builds there with nice -n 10.
# Only files that changed are rewritten, so cargo rebuilds only those.
#
# One at a time: from the send to the last fetch each holds the server's
# lock (flock on ~/sigcord/desktop-port/lock), and a second waits, saying
# whose run it waits for. At the end each checks that the server's source
# is still the tree it sent, and fails if not.
#
# The server's Rust is our own rustup in ~/sigcord/rustup and ~/sigcord/cargo,
# pinned to rust-toolchain.toml, never the system's and never ~/.cargo or
# ~/.rustup. Builds wait while the server is busy, may take 10 GB of its
# memory and no more (a systemd scope), and stop if it runs low all the same,
# since other services live there. Without systemd-run nothing is built.
#
# Never runs a real account there: the app runs only with --demo, or (`run
# --link`) unlinked, its link code shown to nobody, and tests use the mock
# network.
#
# Settings (.dev.local): SG_BUILD_REMOTE=user@host (default: SG_BOT_REMOTE),
# SG_BUILD_JOBS (default and most: 6).
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
git() { env -u DEVELOPER_DIR -u SDKROOT /usr/bin/git -C "$root" "$@"; }
main="$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")"
for conf in "$root/.dev.local" "$main/.dev.local"; do
  # shellcheck disable=SC1090
  [ -f "$conf" ] && { source "$conf"; break; }
done
remote="${SG_BUILD_REMOTE:-${SG_BOT_REMOTE:-}}"
[ -n "$remote" ] || { echo "✗ set SG_BUILD_REMOTE=user@host in .dev.local (the Linux build server)" >&2; exit 1; }
jobs="${SG_BUILD_JOBS:-6}"
[ "$jobs" -le 6 ] || jobs=6
channel="$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$root/rust-toolchain.toml")"
logs="$root/build/logs"
mkdir -p "$logs"

die() { echo "$*" >&2; exit 1; }
usage() { awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "$0" | sed -n '1,31p'; exit 2; }

# The server refuses a 6th new ssh connection in 30 s, and others share
# it, so each one waits for room (a stamp per connection, in main's
# build/logs: every checkout here counts against the same limit). Once a
# command holds the server, everything goes through its lock's
# connection, so a whole command is one new connection.
stamps="$main/build/logs/.port-ssh"
mkdir -p "$main/build/logs"
room() {
  if [ -n "${lock_pid:-}" ]; then return 0; fi
  local now; now=$(date +%s)
  touch "$stamps"
  while :; do
    now=$(date +%s)
    local recent; recent=$(awk -v t="$now" '$1 > t - 30' "$stamps" | wc -l | tr -d ' ')
    [ "$recent" -lt 4 ] && break
    sleep 2
  done
  local new; new="$(mktemp "$stamps.XXXXXX")"
  awk -v t="$now" '$1 > t - 60' "$stamps" > "$new" && mv "$new" "$stamps"
  echo "$now" >> "$stamps"
}
ssh_opts=(-o ControlPath=none -o ConnectTimeout=15 -o ServerAliveInterval=30 -o BatchMode=yes)
rsh() { room; ssh "${ssh_opts[@]}" "$remote" "$@"; }
# sq STR: STR in single quotes, for the server's login shell (any POSIX-ish one).
sq() { printf "'%s'" "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")"; }
# rbash SCRIPT: SCRIPT run by bash on the server; stdin passes through.
rbash() { rsh "bash -c $(sq "$1")"; }

# The server is ours alone from the send to the last fetch: source, target,
# Wine prefix, HOME, pictures and logs are one set there, and a send or a
# `wineserver -k` mid-run would spoil another's run. An ssh session takes
# the server's lock (flock) and holds it while its stdin is open, which is
# as long as this script lives, so the lock goes when we do, however we
# end. `holder` says who has it, for those waiting and for `status`. That
# session's connection is an ssh master the rest of the command shares:
# one connection, and if it drops, the run and the lock go together.
lock_script='
base="$HOME/sigcord/desktop-port"; mkdir -p "$base"
exec 9>>"$base/lock"
said="" next=0 waited=""
while ! flock -n 9; do
  read -r p h 2>/dev/null < "$base/holder" || h="another ./dev"
  if [ "$h" != "$said" ] || [ $SECONDS -ge $next ]; then
    m=$(( ($(date +%s) - $(stat -c %Y "$base/holder" 2>/dev/null || date +%s)) / 60 ))
    echo "… waiting for $h on the build server (it has had it $m min)" >&2
    said=$h next=$((SECONDS + 300))
  fi
  waited=1
  echo waiting  # fails once the Mac is gone, which ends this wait
  flock -w 15 9 && break
done
[ -z "$waited" ] || echo "  the build server is free: going ahead" >&2
echo "$$ $who" > "$base/holder"
echo locked
cat >/dev/null
rm -f "$base/holder"'
hold_server() {  # hold_server TREE
  local name; name="$(basename "$root")"
  if [ "$root" = "$main" ]; then name=main; fi
  lockdir="$(mktemp -d "${TMPDIR:-/tmp}/sg-port-lock.XXXXXX")"
  mkfifo "$lockdir/in"
  ssh_opts[1]="ControlPath=$lockdir/ssh"
  local shared=("${ssh_opts[@]}")
  ssh_opts+=(-o ControlMaster=yes)
  rbash "who=$(sq "$os $cmd from $name (pid $$, tree ${1:0:10})")$lock_script" < "$lockdir/in" > "$lockdir/out" &
  lock_pid=$!
  ssh_opts=("${shared[@]}")
  exec 8> "$lockdir/in"
  until grep -qx locked "$lockdir/out" 2>/dev/null; do
    kill -0 "$lock_pid" 2>/dev/null || die "✗ couldn't take the build server's lock"
    sleep 1
  done
}
release_server() {
  [ -n "${lock_pid:-}" ] || return 0
  exec 8>&-
  for _ in 1 2 3 4 5 6 7 8 9 10; do kill -0 "$lock_pid" 2>/dev/null || break; sleep 1; done
  kill "$lock_pid" 2>/dev/null || true
  rm -rf "$lockdir"; lock_pid=""
}
# After the run and its fetches, still holding the lock: is the server's
# source still the tree this run sent (its id in src/.tree)? Only a send
# that skipped the lock (an older copy of this script) could have changed
# it, and then this run's result is another tree's: fail, never pass.
finish() {
  local rc=$? now
  if [ -n "${sent_id:-}" ]; then
    if now="$(rsh 'cat sigcord/desktop-port/src/.tree' 2>/dev/null)"; then
      if [ "$now" = "$sent_id" ]; then
        echo "  tree ${sent_id:0:10}: still the server's source at the end, so this result is from it"
      else
        echo "✗ the server's source changed during this run: sent ${sent_id%% *}, now ${now:-nothing}." \
             "Another ./dev replaced it, so this result is not this tree's" >&2
        rc=3
      fi
    else
      echo "! couldn't reach the build server to check that its source is still ${sent_id:0:10}" >&2
    fi
  fi
  release_server
  exit $rc
}
trap finish EXIT

# The working tree as one tree object: tracked and new files, not ignored
# ones, without touching the real index. A copy of the index keeps its
# skip-worktree marks (update.json's local invite link stays out).
tree_of_worktree() {
  local idx; idx="$(mktemp "${TMPDIR:-/tmp}/sg-port-index.XXXXXX")"
  cp "$(git rev-parse --git-path index)" "$idx"
  GIT_INDEX_FILE="$idx" git add -A -- . >/dev/null 2>&1
  GIT_INDEX_FILE="$idx" git write-tree
  rm -f "$idx"
}

# What the desktop workspace builds from (apps/desktop's path dependencies,
# their workspaces' manifests, and the files its tests read).
paths=(Cargo.toml Cargo.lock rust-toolchain.toml apps/desktop crates third_party/ringrtc third_party/presage third_party/libsqlite3-sys third_party/gpui-pre-windows third_party/gpui-pre-linux third_party/gpui-pre third_party/gpui-component
       mobile/rust/Cargo.toml mobile/rust/Cargo.lock mobile/rust/guild-presage mobile/rust/guild-ffi
       mobile/app/lib mobile/app/assets/update.json mobile/app/assets/brand mobile/app/assets/entry assets docs words)

send() {
  local tree; tree="$(tree_of_worktree)"
  hold_server "$tree"
  # src/.tree: the tree, and which send put it there (finish checks it).
  local id; id="$tree $(date +%s).$$"
  echo "→ sending the working tree (${tree:0:10}) to $remote:~/sigcord/desktop-port"
  git archive --format=tar "$tree" -- "${paths[@]}" | gzip -1 | rbash '
set -e
base="$HOME/sigcord/desktop-port"
rm -rf "$base/stage"; mkdir -p "$base/stage" "$base/src"
tar -xzf - -C "$base/stage"
# Unchanged files keep their times, so cargo rebuilds only what changed.
rsync -rlc --delete --exclude /assets/twemoji/ --exclude "/assets/cutout/*.onnx" --exclude /.tree "$base/stage/" "$base/src/"
echo '"$(sq "$id")"' > "$base/src/.tree"'
  sent_id="$id"
  # Ignored, fetched once on the Mac (scripts/fetch-twemoji.sh, cutout-model.sh).
  local have=()
  [ -d "$root/assets/twemoji/72x72" ] && have+=(assets/twemoji)
  compgen -G "$root/assets/cutout/*.onnx" >/dev/null && have+=(assets/cutout)
  if [ ${#have[@]} -gt 0 ]; then
    room
    (cd "$root" && rsync -a --relative -e "ssh ${ssh_opts[*]}" "${have[@]}" "$remote:sigcord/desktop-port/src/")
  fi
}

# The server-side preamble: our toolchain, our folders, a quiet machine.
preamble() {
  cat <<EOF
set -euo pipefail
base="\$HOME/sigcord/desktop-port"
export RUSTUP_HOME="\$HOME/sigcord/rustup" CARGO_HOME="\$HOME/sigcord/cargo"
export PATH="\$CARGO_HOME/bin:/usr/bin:/bin"
export RUSTUP_TOOLCHAIN="$channel"
export CARGO_TARGET_DIR="\$base/target" CARGO_TERM_COLOR=never
# Each run is another worktree's tree: incremental caches grew to 14 GB there
# and seldom helped.
export CARGO_INCREMENTAL=0
jobs=$jobs
# What builds, tests and demos put in the temporary folder: on the disk, for
# the server's /tmp is in its memory. What the last run left goes now.
export TMPDIR="\$HOME/.cache/sigcord/tmp"
rm -rf "\$TMPDIR"; mkdir -p "\$TMPDIR"
cd "\$base/src/apps/desktop"
# What a build may take of the server's 31 GB: a build without a limit left
# the services there 2.8 GB. It's slowed down over 8 GB and ended at 10.
limit=(systemd-run --user --scope --quiet -p MemoryHigh=8G -p MemoryMax=10G -p MemorySwapMax=0)
"\${limit[@]}" true || { echo "✗ systemd-run gives no scope with a memory limit here, and nothing is built without one"; exit 1; }
mem_gb() { awk '/MemAvailable/ { printf "%d", \$2 / 1048576 }' /proc/meminfo; }
load1() { awk '{ printf "%d", \$1 }' /proc/loadavg; }
health() { echo "  [\$(date +%H:%M:%S)] load \$(cut -d' ' -f1-3 /proc/loadavg), \$(mem_gb) GB available"; }
# died LOG: a run for pictures that stopped: the log's end, the last picture
# it saved and the one it was asked for next.
died() {
  local log last next
  log="\$(tr -d '\r' < "\$1" | sed 's/\x1b\[[0-9;]*m//g')"
  last="\$(sed -n 's|.* saved .*[\\/]\([^\\/]*\)\.png\$|\1|p' <<<"\$log" | tail -1)"
  next="\$(sed -n 's/.* rendering [0-9]* state(s): //p' <<<"\$log" | tr ' ' '\n' | awk -v last="\$last" 'last == "" || on { print; exit } \$0 == last { on = 1 }')"
  tail -40 <<<"\$log"
  echo "✗ the app died \${last:+after \$last, }drawing \${next:-a picture}"
}
quiet() {
  local waited=0
  # (Its 10 GB, and 4 for everyone else.)
  while [ "\$(load1)" -ge 24 ] || [ "\$(mem_gb)" -lt 14 ]; do
    [ \$waited = 0 ] && echo "  server busy, waiting:" && health
    waited=1; sleep 20
  done
  health
}
# guard PID: every minute, the server's health; stops PID's group if memory
# runs low, so a build never squeezes what else runs there.
guard() {
  local pid=\$1
  while kill -0 "\$pid" 2>/dev/null; do
    sleep 60
    kill -0 "\$pid" 2>/dev/null || break
    health
    if [ "\$(mem_gb)" -lt 3 ]; then
      echo "  ✗ memory low: stopping the build"; kill -TERM -- -"\$pid" 2>/dev/null || kill -TERM "\$pid"
    fi
  done
}
# niced CMD...: CMD at nice 10, under the limit, in its own process group,
# watched by guard. (setsid and systemd-run --scope both become the command
# they run: the group is still \$pid's.)
niced() {
  set +e
  setsid "\${limit[@]}" nice -n 10 "\$@" &
  local pid=\$!
  guard \$pid &
  local g=\$!
  wait \$pid; local rc=\$?
  kill \$g 2>/dev/null; wait \$g 2>/dev/null
  set -e
  return \$rc
}
# A display of our own (Xvfb), Mesa's CPU Vulkan, a private D-Bus and HOME:
# nothing of the server's sessions is used, and nothing is left behind.
# -noreset, or the X server starts afresh whenever its last client leaves,
# and throws out one that's just arriving.
# Use as: niced "\${headless[@]}" CMD...
home="\$base/home"
rm -rf "\$home"; mkdir -p "\$home/.local/share" "\$home/.config" "\$home/.cache" "\$home/run"
chmod 700 "\$home/run"
# No sound server starts by itself (libpulse would spawn one, the server
# having pulseaudio); shots run their own (apps/desktop/sound-sink.sh).
mkdir -p "\$home/.config/pulse"; echo 'autospawn = no' > "\$home/.config/pulse/client.conf"
headless=(env -u WAYLAND_DISPLAY -u DISPLAY -u DBUS_SESSION_BUS_ADDRESS -u XDG_SESSION_TYPE
  HOME="\$home" XDG_DATA_HOME="\$home/.local/share" XDG_CONFIG_HOME="\$home/.config"
  XDG_CACHE_HOME="\$home/.cache" XDG_RUNTIME_DIR="\$home/run"
  VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json LIBGL_ALWAYS_SOFTWARE=1
  dbus-run-session -- xvfb-run -a -s "-screen 0 \${SG_SCREEN:-1320x868x24} -nolisten tcp -noreset")
echo "  rustc \$(rustc --version | cut -d' ' -f2), cargo -j \$jobs, nice 10"
EOF
}

# run_remote LOGNAME SCRIPT: the preamble and SCRIPT on the server, its
# output here and in build/logs/LOGNAME.log.
run_remote() {
  local name="$1" body="$2" log="$logs/$1.log"
  local rc=0
  rbash "$(preamble; printf '%s\n' "$body")" </dev/null 2>&1 | tee "$log" || rc="${PIPESTATUS[0]}"
  tidy
  return "$rc"
}

# The server's build files, kept under a cap by the Mac's own sweep
# (disk.py), while we still hold its lock: cargo never deletes a build, and
# they had filled its disk to 96% (docs/design/build-disk.md, The build
# server). What it can't do never fails the run.
cap_gb="${SG_BUILD_CAP_GB:-12}"
tidy() {
  room
  rbash 'python3 -I - sweep-target "$HOME/sigcord/desktop-port/target" --cap-gb '"$(sq "$cap_gb")" < "$root/scripts/disk.py" || echo "  (its build files weren't swept)" >&2
}

fetch() {  # fetch REMOTE_PATH LOCAL_DIR
  mkdir -p "$2"
  room
  rsync -a -e "ssh ${ssh_opts[*]}" "$remote:$1" "$2/"
}

os="${1:-}"; shift || true
cmd="${1:-build}"; shift || true
case "$os" in linux|windows) ;; *) usage ;; esac

presage="" profile=debug release=""
features_for() { echo "screenshot${presage:+,presage}"; }

# The Windows cross-build's setting, on the server (scripts/windows-msvc.sh),
# and GPUI's Direct3D shaders, from vkd3d. gpui-pre-d3d11's build.rs
# compiles them with fxc.exe, which runs only on Windows, and otherwise
# puts in empty ones (debug) or stops (release); `shaders` makes the same
# objects (its entry points and shader model 4.1) for GPUI_SHADERS_DIR.
wenv="$(cat "$root/scripts/windows-msvc.sh")"'
shaders() {
  command -v vkd3d-compiler >/dev/null || { echo "! no vkd3d-compiler: its shaders are empty, so it cannot draw a window (docs/design/desktop-platforms.md)"; return 0; }
  local ver hlsl out m st
  ver=$(grep -A1 -x "name = \"gpui-pre-d3d11\"" Cargo.lock | sed -n "s/^version = \"\(.*\)\"/\1/p")
  hlsl=$(ls -d "$CARGO_HOME"/registry/src/*/gpui-pre-d3d11-"$ver"/src/shaders.hlsl 2>/dev/null | head -1)
  [ -n "$hlsl" ] || { nice -n 10 cargo fetch -q --target $t; hlsl=$(ls -d "$CARGO_HOME"/registry/src/*/gpui-pre-d3d11-"$ver"/src/shaders.hlsl | head -1); }
  out="$base/shaders/$ver"
  if [ ! -f "$out/done" ]; then
    rm -rf "$out"; mkdir -p "$out"
    for m in quad opaque_quad shadow path_tile underline monochrome_sprite subpixel_sprite polychrome_sprite; do
      for st in vertex:vs fragment:ps; do
        nice -n 10 vkd3d-compiler -x hlsl -b dxbc-tpf -p "${st#*:}_4_1" -e "${m}_${st%:*}" -o "$out/${m}_${st#*:}.cso" "$hlsl" || return 1
      done
    done
    touch "$out/done"
  fi
  export GPUI_SHADERS_DIR="$out"
  echo "  shaders: gpui-pre-d3d11 $ver by $(vkd3d-compiler --version | head -1)"
}
# Free fonts for a Wine prefix, and a .reg naming them (Wine'"'"'s DirectWrite
# finds system fonts by the registry, not the folder). They stand in for the
# Windows families the app names (Wine'"'"'s DirectWrite replacements), so
# code and keys are monospace as on Windows, where Consolas is.
wine_fonts() {
  local fonts="$WINEPREFIX/drive_c/windows/Fonts" f b
  mkdir -p "$fonts"
  cp -n /usr/share/fonts/TTF/DejaVuSans*.ttf /usr/share/fonts/liberation/Liberation*.ttf "$fonts/" 2>/dev/null || true
  { printf "REGEDIT4\n\n[HKEY_LOCAL_MACHINE\\\\Software\\\\Microsoft\\\\Windows NT\\\\CurrentVersion\\\\Fonts]\n"
    for f in "$fonts"/*.ttf; do b=${f##*/}; printf "\"%s (TrueType)\"=\"%s\"\n" "${b%.ttf}" "$b"; done
    printf "\n[HKEY_CURRENT_USER\\\\Software\\\\Wine\\\\Fonts\\\\Replacements]\n"
    printf "\"%s\"=\"%s\"\n" "Segoe UI" "DejaVu Sans" Consolas "DejaVu Sans Mono" Arial "Liberation Sans" "Courier New" "Liberation Mono"; } > "$WINEPREFIX/fonts.reg"
}'

case "$os:$cmd" in
  *:status)
    # Without the preamble, which empties the HOME a running command uses;
    # and without the lock: it only looks.
    rbash '
base="$HOME/sigcord/desktop-port"
uptime; free -h | sed -n 1,2p; df -h "$HOME" | tail -1
du -sh "$base"/target "$base"/src 2>/dev/null || true
if read -r p h 2>/dev/null < "$base/holder" && kill -0 "$p" 2>/dev/null; then
  echo "held by $h for $(( ($(date +%s) - $(stat -c %Y "$base/holder")) / 60 )) min"
else
  echo "free: no ./dev holds the lock"
fi
echo "source: $(cat "$base/src/.tree" 2>/dev/null || echo none)"' </dev/null 2>&1 | tee "$logs/port-status.log" ;;

  linux:build|linux:check|windows:build|windows:check)
    while [ $# -gt 0 ]; do
      case "$1" in
        --presage) presage=1 ;;
        --release) release=--release; profile=release ;;
        *) die "unknown option $1" ;;
      esac
      shift
    done
    send
    if [ "$os" = linux ]; then
      if [ "$cmd" = check ]; then
        body='quiet
echo "== cargo check (demo)"; niced cargo check -j $jobs -p guild-desktop --features screenshot --all-targets'''
        [ -z "$presage" ] || body="$body
echo '== cargo check (presage)'; niced cargo check -j \$jobs -p guild-desktop --features presage"
      else
        body="quiet
niced cargo build -j \$jobs -p guild-desktop $release --features $(features_for)
ls -la \"\$CARGO_TARGET_DIR/$profile/guild-desktop\""
      fi
    else
      # Windows: no `screenshot` (a demo tool; `windows shots` builds
      # with it), but the check looks at it too.
      if [ "$cmd" = check ]; then
        body="$wenv
quiet
echo '== cargo check (demo)'; niced cargo check -j \$jobs -p guild-desktop --target \$t
echo '== cargo check (screenshots)'; niced cargo check -j \$jobs -p guild-desktop --target \$t --features screenshot${presage:+
echo '== cargo check (presage)'; niced cargo check -j \$jobs -p guild-desktop --target \$t --features presage}"
      else
        body="$wenv
quiet
shaders
niced cargo build -j \$jobs -p guild-desktop --target \$t $release ${presage:+--features presage}${presage:+
one_crypto $profile}
exe=\"\$CARGO_TARGET_DIR/\$t/$profile/guild-desktop.exe\"
mkdir -p \"\$base/out/windows\"; cp \"\$exe\" \"\$base/out/windows/\"
ls -la \"\$exe\" \"\${exe%.exe}.pdb\" \"\$(dirname \"\$exe\")/guild_desktop.pdb\" 2>/dev/null || true
echo '== what it links (DLLs)'; llvm-objdump -p \"\$exe\" | sed -n 's/^ *DLL Name: /  /p' | sort -fu"
      fi
    fi
    run_remote "port-$os-$cmd" "$body"
    if [ "$os:$cmd" = windows:build ]; then
      fetch "sigcord/desktop-port/out/windows/guild-desktop.exe" "$root/build/out/windows"
      echo "✓ $root/build/out/windows/guild-desktop.exe"
    fi ;;

  linux:shots)
    only="" out="$root/build/out/linux-shots"
    while [ $# -gt 0 ]; do
      case "$1" in
        --only) only="${2:?--only needs a glob}"; shift 2 ;;
        --out) out="${2:?--out needs a folder}"; shift 2 ;;
        *) die "usage: ./dev linux shots [--only GLOB[,GLOB...]] [--out DIR]" ;;
      esac
    done
    send
    run_remote "port-linux-shots" "quiet
niced cargo build -j \$jobs -p guild-desktop --features screenshot
rm -rf \"\$base/shots\"; mkdir -p \"\$base/shots\"
echo '== screenshots${only:+ ($only)} under Xvfb + lavapipe'
# The server has no locale (POSIX, a 24-hour clock); the Mac's and
# Windows' shots show a 12-hour one, so the times match theirs.
SIGNAL_GUILDS_SHOTS_ONLY='$only' LC_TIME=en_US.UTF-8 RUST_LOG=info niced \"\${headless[@]}\" ./sound-sink.sh \"\$base/sound\" timeout 1200 \"\$CARGO_TARGET_DIR/debug/guild-desktop\" --demo --screenshot \"\$base/shots\" > \"\$base/shots.log\" 2>&1 || { died \"\$base/shots.log\"; exit 1; }
grep -c 'saved ' \"\$base/shots.log\" | sed 's/^/  saved: /'
grep -E ' (WARN|ERROR) ' \"\$base/shots.log\" | sort | uniq -c | sort -rn | head -20 || true
sed 's/^/  sound: /' \"\$base/sound.txt\" 2>/dev/null || true"
    rm -rf "$out.tmp"; fetch "sigcord/desktop-port/shots/" "$out.tmp"
    mkdir -p "$out"; cp "$out.tmp"/*.png "$out"/ 2>/dev/null || true; rm -rf "$out.tmp"
    fetch "sigcord/desktop-port/shots.log" "$logs/linux-shots"
    fetch "sigcord/desktop-port/sound.{wav,txt}" "$out" 2>/dev/null || true
    echo "✓ $(ls "$out"/*.png 2>/dev/null | wc -l | tr -d ' ') pictures in $out" ;;

  windows:shots)
    only="" out="$root/build/out/windows-shots"
    while [ $# -gt 0 ]; do
      case "$1" in
        --only) only="${2:?--only needs a glob}"; shift 2 ;;
        --out) out="${2:?--out needs a folder}"; shift 2 ;;
        *) die "usage: ./dev windows shots [--only GLOB[,GLOB...]] [--out DIR]" ;;
      esac
    done
    send
    # The Windows build with `screenshot`, under Wine on Xvfb in the build's
    # prefix (`windows run`'s): GPUI's Direct3D renderer draws each state off
    # screen, as the Mac's does, through Wine's wined3d on Mesa.
    # SG_WINEDEBUG=+winmm (say) traces those channels into winshots.txt.
    # Without Wine's debugger: it hangs on a stack overflow, until the timeout.
    run_remote "port-windows-shots" "$wenv
quiet
shaders
niced cargo build -j \$jobs -p guild-desktop --target \$t --features screenshot
exe=\"\$CARGO_TARGET_DIR/\$t/debug/guild-desktop.exe\"
llvm-objdump -p \"\$exe\" | sed -n 's/^ *SizeOfStackReserve[: ]*/  its stack: 0x/p'
export WINEPREFIX=\"\$base/wine\" WINEARCH=win64 WINEDEBUG='${SG_WINEDEBUG:--all}' WINEDLLOVERRIDES='mscoree,mshtml,winedbg.exe='
wine_fonts
niced \"\${headless[@]}\" sh -c 'wineboot -u >/dev/null 2>&1; wine regedit /S \"\$0\" >/dev/null 2>&1; wineserver -w' \"\$WINEPREFIX/fonts.reg\" || true
rm -rf \"\$base/winshots\"; mkdir -p \"\$base/winshots\"
echo '== screenshots${only:+ ($only)} under Wine (Xvfb, Mesa)'
SIGNAL_GUILDS_SHOTS_ONLY='$only' RUST_LOG=info niced \"\${headless[@]}\" ./sound-sink.sh \"\$base/sound\" sh -c 'timeout 1200 wine \"\$0\" --demo --screenshot \"Z:\$1\"; rc=\$?; wineserver -k; exit \$rc' \"\$exe\" \"\$base/winshots\" > \"\$base/winshots.log\" 2>&1 || { died \"\$base/winshots.log\"; exit 1; }
tr -d '\r' < \"\$base/winshots.log\" | sed 's/\x1b\[[0-9;]*m//g' > \"\$base/winshots.txt\"
grep -ac 'saved ' \"\$base/winshots.txt\" | sed 's/^/  saved: /'
grep -aE ' (WARN|ERROR) ' \"\$base/winshots.txt\" | sed 's/^[^ ]* *//' | sort | uniq -c | sort -rn | head -20 || true
sed 's/^/  sound: /' \"\$base/sound.txt\" 2>/dev/null || true"
    rm -rf "$out.tmp"; fetch "sigcord/desktop-port/winshots/" "$out.tmp"
    mkdir -p "$out"; cp "$out.tmp"/*.png "$out"/ 2>/dev/null || true; rm -rf "$out.tmp"
    fetch "sigcord/desktop-port/winshots.txt" "$logs/windows-shots"
    fetch "sigcord/desktop-port/sound.{wav,txt}" "$out" 2>/dev/null || true
    echo "✓ $(ls "$out"/*.png 2>/dev/null | wc -l | tr -d ' ') pictures in $out" ;;

  linux:test)
    send
    run_remote "port-linux-test" "quiet
echo '== desktop tests (guild-desktop, guild-map, guild-keystore) under Xvfb'
niced \"\${headless[@]}\" cargo test -j \$jobs --no-fail-fast -p guild-desktop -p guild-map -p guild-keystore $* 2>&1 | grep -vE '^test .* \\.\\.\\. ok\$' " ;;

  linux:run)
    send
    run_remote "port-linux-run" "quiet
niced cargo build -j \$jobs -p guild-desktop --features screenshot
echo '== the demo under Xvfb for 20 s'
RUST_LOG=info niced \"\${headless[@]}\" timeout -s INT 20 \"\$CARGO_TARGET_DIR/debug/guild-desktop\" --demo $* > \"\$base/run.log\" 2>&1 || true
grep -vE 'demo_bot|guild_core::demo' \"\$base/run.log\" | tail -40" ;;

  windows:run)
    if [ "${1:-}" = --link ]; then
      # The release build with real Signal, as people get it, unlinked:
      # started twice (the second on the store the first made) in an empty
      # account folder of the prefix, each time until it shows its link
      # code; then a picture, and out: by the window's X (what a click on it
      # sends), then by Ctrl+Q. It must end by itself, with 0. (A plain
      # `windows run` ends by `taskkill`.) The code is Signal's own, good
      # only while the app shows it: it's kept out of the log, and the
      # picture is fetched once the app has gone.
      [ $# -eq 1 ] || die "usage: ./dev windows run [SECONDS|--link]"
      send
      rc=0
      run_remote "port-windows-link" "$wenv
quiet
shaders
$(cat <<'EOF'
niced cargo build -j $jobs -p guild-desktop --target $t --release --features presage --bin guild-desktop
exe="$CARGO_TARGET_DIR/$t/release/guild-desktop.exe"
export WINEPREFIX="$base/wine" WINEARCH=win64 WINEDEBUG=-all WINEDLLOVERRIDES='mscoree,mshtml,winedbg.exe='
mkdir -p "$base/out/windows"; rm -f "$base/out/windows/"link-*.png
wine_fonts
niced "${headless[@]}" sh -c 'wineboot -u >/dev/null 2>&1; wine regedit /S "$0" >/dev/null 2>&1; wineserver -w' "$WINEPREFIX/fonts.reg" || true
forget() { rm -rf "$WINEPREFIX"/drive_c/users/*/AppData/Roaming/signal-guilds/presage; }
trap forget EXIT; forget
printf '#include <windows.h>\nint main(int c, char **v) { HWND h = FindWindowA(0, v[1]); return h && PostMessageA(h, WM_SYSCOMMAND, SC_CLOSE, 0) ? 0 : 1; }\n' > "$base/close.c"
x86_64-w64-mingw32-gcc -o "$base/close.exe" "$base/close.c"
cat > "$base/link-run.sh" <<'RUN'
exe=$1; base=$2; bad=0
for n in 1 2; do
  log="$base/link-$n.log"; : > "$log"
  wine "$exe" > "$log" 2>&1 &
  app=$!; s=0
  until grep -aq '^link URL' "$log" || [ $s -ge 90 ] || ! kill -0 $app 2>/dev/null; do sleep 1; s=$((s + 1)); done
  if grep -aq '^link URL' "$log"; then echo "  start $n: a link code from Signal after $s s"; else echo "  ✗ start $n: no link code in $s s"; bad=1; fi
  sleep 4  # drawn
  import -window root "$base/out/windows/link-$n.png"
  if [ $n = 1 ]; then how="its X"; wine "$base/close.exe" "Link sigcord" >/dev/null 2>&1 || bad=1
  else how="Ctrl+Q"; xdotool search --onlyvisible --name '^Link sigcord$' windowfocus --sync key ctrl+q || bad=1; fi
  s=0; while kill -0 $app 2>/dev/null && [ $s -lt 30 ]; do sleep 1; s=$((s + 1)); done
  if kill -0 $app 2>/dev/null; then echo "  ✗ start $n: still running $s s after $how"; bad=1; wineserver -k; fi
  wait $app; rc=$?
  echo "  start $n: ended with $rc, $s s after $how"; [ $rc = 0 ] || bad=1
done
wineserver -k; exit $bad
RUN
echo '== real Signal, unlinked, under Wine (Xvfb, Mesa)'
rc=0; niced "${headless[@]}" bash "$base/link-run.sh" "$exe" "$base" || rc=$?
tr -d '\r' < "$base/link-1.log" | sed 's/^\(link URL[^:]*\):.*/\1: (left out)/' | tail -30
rm -f "$base"/link-[12].log
exit $rc
EOF
)" || rc=$?
      fetch "sigcord/desktop-port/out/windows/link-*.png" "$root/build/out/windows" || true
      [ $rc = 0 ] && echo "✓ $root/build/out/windows/link-1.png, link-2.png"
      exit $rc
    fi
    secs="${1:-60}"
    case "$secs" in *[!0-9]*|"") die "usage: ./dev windows run [SECONDS|--link]" ;; esac
    send
    rc=0
    # Wine's own prefix beside the build (kept: making one takes a minute);
    # no Mono or Gecko asked for. A bare prefix has none of Windows' fonts,
    # and GPUI stops when none of its fallbacks is there, so the server's
    # free DejaVu and Liberation fonts go in (Windows itself has Segoe UI,
    # Arial and Consolas; `wine_fonts`). A picture of the whole screen,
    # which is the app's window and Wine's desktop. It draws there through
    # our patched GPUI (third_party/gpui-pre-windows/SIGCORD-PATCH.md).
    # Then it's asked to go as `taskkill` and installers ask, by WM_CLOSE to
    # each of its windows, GPUI's hidden one too, and must end by itself.
    run_remote "port-windows-run" "$wenv
quiet
shaders
niced cargo build -j \$jobs -p guild-desktop --target \$t
exe=\"\$CARGO_TARGET_DIR/\$t/debug/guild-desktop.exe\"
export WINEPREFIX=\"\$base/wine\" WINEARCH=win64 WINEDEBUG=-all WINEDLLOVERRIDES='mscoree,mshtml,winedbg.exe='
mkdir -p \"\$base/out/windows\"; rm -f \"\$base/out/windows/demo.png\"
wine_fonts
niced \"\${headless[@]}\" sh -c 'wineboot -u >/dev/null 2>&1; wine regedit /S \"\$0\" >/dev/null 2>&1; wineserver -w' \"\$WINEPREFIX/fonts.reg\" || true
echo '== the demo under Wine for $secs s (Xvfb, Mesa)'; rc=0
niced \"\${headless[@]}\" sh -c 'wine \"\$0\" --demo > \"\$1/windows-run.log\" 2>&1 & sleep $secs; import -window root \"\$1/out/windows/demo.png\"; wine taskkill /im guild-desktop.exe >/dev/null 2>&1; s=0; while kill -0 \$! 2>/dev/null && [ \$s -lt 30 ]; do sleep 1; s=\$((s + 1)); done; if kill -0 \$! 2>/dev/null; then echo \"  ✗ still running \$s s after taskkill\"; wineserver -k; exit 1; fi; echo \"  ended \$s s after taskkill\"; wineserver -k; exit 0' \"\$exe\" \"\$base\" || rc=1
grep -avE 'demo_bot|guild_core::demo' \"\$base/windows-run.log\" | tail -30
ls -la \"\$base/out/windows/demo.png\"; exit \$rc" || rc=$?
    fetch "sigcord/desktop-port/out/windows/demo.png" "$root/build/out/windows"
    fetch "sigcord/desktop-port/windows-run.log" "$logs/windows-run"
    [ $rc = 0 ] || exit $rc
    echo "✓ $root/build/out/windows/demo.png" ;;

  windows:test)
    # The tests `linux test` runs, built for Windows and run under Wine on
    # Xvfb in the build's prefix, with the fonts `windows run` gives it:
    # GPUI's test platform looks text up with DirectWrite on Windows.
    # --presage: guild-presage's offline tests instead, from its own
    # workspace, the encrypted store's among them. --tests: never its
    # example, which a plain `cargo test` builds too and which would ask
    # Signal for a link code.
    ws=apps/desktop pkgs="guild-desktop guild-map guild-keystore"
    # --calls: guild-calls' loopback tests, RingRTC and Signal's WebRTC in
    # them, with no microphone or speaker; then one with both, a sound
    # server's of its own (its tests/call-sound.sh).
    case "${1:-}" in
      --presage) ws=mobile/rust pkgs=guild-presage; shift ;;
      --calls) pkgs=guild-calls; shift ;;
    esac
    args=""; [ $# -gt 0 ] && args="$(printf '%q ' "$@")"
    send
    run_remote "port-windows-test" "$wenv
quiet
args=($args); pkgs=\"$pkgs\"; cd \"\$base/src/$ws\"
$(cat <<'EOF'
echo "== the tests of $pkgs, built for Windows"
p=(--tests); for x in $pkgs; do p+=(-p "$x"); done
niced cargo test -j $jobs --no-run --target $t "${p[@]}" 2>&1 | grep -vE '^ +(Compiling|Checking|Fresh) ' | tail -150
exes=$("${limit[@]}" cargo test -q --no-run --target $t "${p[@]}" --message-format=json 2>/dev/null | sed -n 's/.*"executable":"\([^"]*\.exe\)".*/\1/p')
[ -n "$exes" ] || { echo "✗ no test executables"; exit 1; }
export WINEPREFIX="$base/wine" WINEARCH=win64 WINEDEBUG=-all WINEDLLOVERRIDES='mscoree,mshtml,winedbg.exe='
wine_fonts
# The server has no sound card: ALSA's null device stands in, so Windows'
# sound output opens and plays (to nothing) as on a real machine.
printf 'pcm.!default { type null }\n' > "$home/.asoundrc"
niced "${headless[@]}" sh -c 'wineboot -u >/dev/null 2>&1; wine regedit /S "$0" >/dev/null 2>&1; wineserver -w' "$WINEPREFIX/fonts.reg" || true
rc=0
for exe in $exes; do
  echo "== ${exe##*/} under Wine"
  niced "${headless[@]}" timeout 1800 wine "$exe" "${args[@]}" > "$base/windows-test.log" 2>&1 || rc=1
  tr -d '\r' < "$base/windows-test.log" | grep -vE '^(test .* \.\.\. ok$|[0-9a-f]{4}:(fixme|err|warn|trace):|wine: )' || true
done
if [ "$pkgs" = guild-calls ]; then
  echo "== a call's sound, through Windows' own devices"
  exe=$(grep -m1 loopback <<<"$exes")
  niced "${headless[@]}" timeout 300 "$base/src/crates/guild-calls/tests/call-sound.sh" "$base/callsound" wine "$exe" --ignored --exact a_call_carries_sound > "$base/windows-test.log" 2>&1 || rc=1
  tr -d '\r' < "$base/windows-test.log" | grep -E '^(test |  heard|  [0-9]+ beep|✓|✗)|cubeb|speaker|panicked' || true
fi
wineserver -k 2>/dev/null || true
exit $rc
EOF
)" ;;

  linux:update)
    send
    run_remote "port-linux-update" "quiet
niced cargo build -j \$jobs -p guild-desktop --features screenshot --bins
echo '== the self-update end to end under Xvfb (apps/desktop/update-e2e.sh)'
niced \"\${headless[@]}\" ./update-e2e.sh linux \"\$CARGO_TARGET_DIR/debug/guild-desktop\" \"\$CARGO_TARGET_DIR/debug/sigcord-update-sign\" \"\$base/update-e2e\"
rm -rf \"\$base/update-e2e\"" ;;

  windows:update)
    # The Windows build under Wine in the build's prefix (`windows run`'s);
    # the signing tool is the server's own build.
    send
    run_remote "port-windows-update" "$wenv
quiet
shaders
niced cargo build -j \$jobs -p guild-desktop --target \$t --features screenshot --bin guild-desktop
niced cargo build -j \$jobs -p guild-desktop --features screenshot --bin sigcord-update-sign
export WINEPREFIX=\"\$base/wine\" WINEARCH=win64 WINEDEBUG=-all WINEDLLOVERRIDES='mscoree,mshtml,winedbg.exe='
wine_fonts
niced \"\${headless[@]}\" sh -c 'wineboot -u >/dev/null 2>&1; wine regedit /S \"\$0\" >/dev/null 2>&1; wineserver -w' \"\$WINEPREFIX/fonts.reg\" || true
echo '== the self-update end to end under Wine (apps/desktop/update-e2e.sh)'
niced \"\${headless[@]}\" ./update-e2e.sh windows \"\$CARGO_TARGET_DIR/\$t/debug/guild-desktop.exe\" \"\$CARGO_TARGET_DIR/debug/sigcord-update-sign\" \"\$base/update-e2e\"
rm -rf \"\$base/update-e2e\"" ;;

  windows:names)
    [ $# -eq 2 ] || die "usage: ./dev windows names BUILD LOG"
    kept="$root/build/out/windows-symbols/$1"
    [ -f "$kept/guild_desktop.pdb.gz" ] || die "no names kept for build $1 (in $root/build/out/windows-symbols)"
    places="$(grep -oE 'sigcord\+0x[0-9a-f]+' "$2" | sed 's/.*+//')" || die "no places (sigcord+0x…) in $2"
    # Only the places leave this Mac, never the log. Needs no lock: a
    # folder of its own, gone after.
    dir="$(rbash 'mkdir -p "$HOME/sigcord/tmp"; mktemp -d "$HOME/sigcord/tmp/names.XXXXXX"' </dev/null)"
    trap 'rbash "rm -rf $(sq "$dir")" </dev/null' EXIT
    rsync -a -e "ssh ${ssh_opts[*]}" "$kept/" "$remote:$dir/"
    printf '%s\n' "$places" | rbash "cd $(sq "$dir"); gunzip *.gz; llvm-symbolizer --obj=guild-desktop.exe --relative-address --demangle --pretty-print" | grep . ;;

  linux:package|windows:package)
    # What publish-update-desktop.sh signs: the release build with real
    # Signal, in the folder an update replaces (apps/desktop/src/updates/
    # folder.rs): the program, Twemoji, Remove background's model, and the
    # manifest. The send leaves update.json's local link out, so the working
    # copy's goes in for this build alone, and the sent one is put back.
    [ $# -eq 0 ] || die "usage: ./dev $os package"
    upd="$root/mobile/app/assets/update.json"
    name="$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/apps/desktop/Cargo.toml" | head -1)"
    stamp="$(date +%Y%m%d.%H%M)"
    send
    rbash 'cat > "$HOME/sigcord/desktop-port/update.json"' < "$upd"
    if [ "$os" = linux ]; then
      build="niced cargo build -j \$jobs -p guild-desktop --release --features presage --bin guild-desktop
exe=guild-desktop; bin=\"\$CARGO_TARGET_DIR/release/guild-desktop\""
    else
      build="$wenv
shaders
niced cargo build -j \$jobs -p guild-desktop --target \$t --release --features presage --bin guild-desktop
one_crypto release
exe=guild-desktop.exe; bin=\"\$CARGO_TARGET_DIR/\$t/release/guild-desktop.exe\""
    fi
    run_remote "port-$os-package" "quiet
u=\"\$base/src/mobile/app/assets/update.json\"
trap 'cp \"\$base/stage/mobile/app/assets/update.json\" \"\$u\"; rm -f \"\$base/update.json\"' EXIT
cp \"\$base/update.json\" \"\$u\"
$build
p=\"\$base/out/$os-package/sigcord\"
rm -rf \"\${p%/*}\"; mkdir -p \"\$p/twemoji\" \"\$p/cutout\"
cp \"\$bin\" \"\$p/\$exe\"
cp -R \"\$base/src/assets/twemoji/72x72\" \"\$p/twemoji/\"
cp \"\$base/src/assets/cutout/\"{silueta.onnx,NOTICE,LICENSE-APACHE-2.0} \"\$p/cutout/\"
printf '{\"id\": \"org.signalguilds.desktop\", \"name\": \"%s\", \"build\": \"%s\", \"exe\": \"%s\"}\\n' '$name' '$stamp' \"\$exe\" > \"\$p/sigcord-build.json\"
cat \"\$p/sigcord-build.json\"; du -sh \"\$p\"
if [ $os = windows ]; then
  s=\"\$base/out/windows-symbols/$stamp\"; rm -rf \"\${s%/*}\"; mkdir -p \"\$s\"
  gzip -c \"\$bin\" > \"\$s/guild-desktop.exe.gz\"; gzip -c \"\${bin%/*}/guild_desktop.pdb\" > \"\$s/guild_desktop.pdb.gz\"
fi"
    rm -rf "$root/build/out/$os-package"
    fetch "sigcord/desktop-port/out/$os-package/sigcord" "$root/build/out/$os-package"
    # The names a crash log from this build needs (`windows names`).
    [ "$os" = linux ] || fetch "sigcord/desktop-port/out/windows-symbols/$stamp" "$root/build/out/windows-symbols"
    rbash "rm -rf \"\$HOME/sigcord/desktop-port/out/$os-package\" \"\$HOME/sigcord/desktop-port/out/windows-symbols\"" </dev/null
    echo "✓ $root/build/out/$os-package/sigcord ($name, build $stamp)" ;;

  *) usage ;;
esac
