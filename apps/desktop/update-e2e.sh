#!/usr/bin/env bash
# The desktop's self-update end to end on Linux, or Windows under Wine:
# real packages of a real build, signed with a test key made here, posted
# in the update demo's group (src/updates/demo.rs), installed and restarted
# by the app itself. `./dev linux update` and `./dev windows update`
# (scripts/desktop-port.sh) run it on the build server, under Xvfb. Never
# the real update key, never a real account: the demo's mock network.
#
#   apps/desktop/update-e2e.sh linux|windows APP SIGNER WORK
#
# APP: a `screenshot` build of guild-desktop (the update demo is in those
# only); SIGNER: sigcord-update-sign for this machine; WORK: a folder of
# its own, emptied first. Packages of APP as builds 1 to 5 differ only in
# their manifests and an `e2e/build` file. Build 1 is unzipped and dragged
# out of its folder into a Downloads of the person's own things (a file, a
# folder, and a file inside the package's `e2e/`): every update below
# must leave those where they were. It checks:
#
#  1. Build 1 refuses a bad signature (5), another app (4) and a package
#     older than its post says (3); takes 2, swaps itself for it and
#     restarts into it; 2 says it was just installed, and after its first
#     minute the old copy goes, the person's things all still there.
#  2. Build 2 takes 3, which dies on its first start: 3 is started once
#     more, finds the crash and puts 2 back; 2 runs again, says 3 didn't
#     start, and doesn't try 3 by itself again; after its minute the
#     failed copy goes. The person's things stay through all of it.
#  3. (Linux) Build 2 in a folder it can't write gets 4 ready but leaves
#     the folder alone (the banner offers the zip instead).
set -euo pipefail
os="$1" app_exe="$2" signer="$3" work="$4"
case "$os" in linux) exe=guild-desktop ;; windows) exe=guild-desktop.exe ;; *) echo "linux or windows" >&2; exit 2 ;; esac
app_id=org.signalguilds.desktop

rm -rf "$work"; mkdir -p "$work"/{key,other-key,pkg,logs,cache,data}
home="$work/home"
app="$home/Downloads"
log="$work/logs/sigcord.log"

# Paths as the app sees them: Wine's Z: is the Linux root.
wp() { if [ "$os" = windows ]; then printf 'Z:%s' "$1"; else printf '%s' "$1"; fi; }

say() { echo "  $*"; }
fail() {
  echo "✗ $*"
  echo "--- the app's log (updates)"; grep -aE 'updates:|panicked' "$log" 2>/dev/null | tail -40 | sed 's/^/    /'
  stop; exit 1
}

# The test key; and another, standing for anyone else.
public="$(SIGCORD_UPDATE_KEY="$work/key/update-ed25519" "$signer" --public | sed -n 's/^public=//p')"
[ -n "$public" ] || fail "no test key"
SIGCORD_UPDATE_KEY="$work/other-key/update-ed25519" "$signer" --public >/dev/null

# package BUILD NAME [ID]: a folder as the package's, and its zip.
package() {
  local d="$work/pkg/$1/sigcord"
  mkdir -p "$d/e2e"
  cp "$app_exe" "$d/$exe"
  printf '{"id": "%s", "name": "%s", "build": "%s", "exe": "%s"}\n' "${3:-$app_id}" "$2" "$1" "$exe" > "$d/sigcord-build.json"
  echo "$1" > "$d/e2e/build"
  "$signer" pack "$d" "$exe" "$work/pkg/$1.zip"
}
# unpack ZIP DIR: as a person unzips it, modes kept.
unpack() {
  if command -v unzip >/dev/null; then unzip -q "$1" -d "$2"; return; fi
  python3 -I -c 'import os, sys, zipfile
z = zipfile.ZipFile(sys.argv[1])
for i in z.infolist():
    p, m = z.extract(i, sys.argv[2]), i.external_attr >> 16
    if m and not i.is_dir(): os.chmod(p, m & 0o777)' "$1" "$2"
}
# sig ZIP [KEYDIR]
sig() { SIGCORD_UPDATE_KEY="$work/${2:-key}/update-ed25519" "$signer" "$1" | sed -n 's/^sig=//p'; }
# post DEMO N LINE_NAME LINE_BUILD ZIP SIG: the publisher's post N.
post() {
  mkdir -p "$1/posts"
  printf 'sigcord update %s %s (%s)\nsig=%s\n' "$os" "$3" "$4" "$6" > "$1/posts/$2.txt"
  cp "$5" "$1/posts/$2.zip"
}
# demo NAME: a demo folder trusting the test key, nobody at the computer.
demo() {
  local d="$work/$1"
  mkdir -p "$d/posts"; echo "$public" > "$d/key.pub"; touch "$d/away"
  echo "$d"
}

start() {  # start DEMO: the installed app, on the demo, in the background
  local d="$1"
  (
    cd "$work"
    export RUST_LOG=info GUILDS_NO_SYSTEM_NOTIFY=1 SIGCORD_UPDATE_DEMO="$(wp "$d")" SG_LOG_DIR="$(wp "$work/logs")" \
      XDG_CACHE_HOME="$work/cache" XDG_DATA_HOME="$work/data"
    if [ "$os" = windows ]; then
      exec wine "$app/$exe" --demo
    else
      exec "$app/$exe" --demo
    fi
  ) >> "$work/stdout.log" 2>&1 &
}
stop() {
  if [ "$os" = windows ]; then
    wineserver -k 2>/dev/null || true
  else
    pkill -f -- "$home/" 2>/dev/null || true
    for _ in $(seq 50); do pgrep -f -- "$home/" >/dev/null || break; sleep 0.2; done
  fi
}
# The update cache: Linux's XDG cache; Wine's own %LOCALAPPDATA%.
cache() {
  if [ "$os" = windows ]; then
    ls -d "$WINEPREFIX"/drive_c/users/*/AppData/Local/signal-guilds/cache/updates 2>/dev/null | head -1
  else
    echo "$work/cache/signal-guilds/updates"
  fi
}

# expect TEXT SECONDS [NTH]: the log has TEXT (its NTH time) within SECONDS.
expect() {
  local n="${3:-1}"
  for _ in $(seq "$(( $2 * 2 ))"); do
    [ "$(grep -acF -- "$1" "$log" 2>/dev/null || echo 0)" -ge "$n" ] && { say "✓ log: $1"; return 0; }
    sleep 0.5
  done
  fail "no \"$1\" in the log within $2 s"
}
build_of() { sed -n 's/.*"build": *"\([^"]*\)".*/\1/p' "$1/sigcord-build.json" 2>/dev/null; }
check_build() {  # check_build FOLDER BUILD
  [ "$(build_of "$1")" = "$2" ] && [ "$(cat "$1/e2e/build" 2>/dev/null)" = "$2" ] || fail "${1#"$work"/} isn't build $2 (manifest $(build_of "$1"), files $(cat "$1/e2e/build" 2>/dev/null))"
  say "✓ ${1#"$work"/} is build $2"
}
# The person's own things, among the app's and in its e2e/ folder.
mine=(notes.txt photos/cat.txt e2e/mine.txt)
yours_ok() {  # yours_ok WHEN
  for f in "${mine[@]}"; do
    [ "$(cat "$app/$f" 2>/dev/null)" = "yours: $f" ] || fail "the person's $f isn't where it was ($1)"
  done
  say "✓ the person's own things are where they were ($1)"
}
# gone FOLDER SECONDS: it goes within SECONDS.
gone() {
  for _ in $(seq "$(( $2 * 2 ))"); do [ -e "$1" ] || { say "✓ ${1#"$work"/} has gone"; return 0; }; sleep 0.5; done
  fail "${1#"$work"/} is still there after $2 s: $(cd "$1" && find . | head -20 | tr '\n' ' ')"
}

echo "== packages (builds 1 to 5) and the test key"
package 1 0.1.0
package 2 0.2.0
package 3 0.3.0
package 4 0.4.0 com.example.other
package 5 0.5.0
# 3's post: a newer build, but its package holds an older one.
mkdir -p "$work/pkg/old"; cp -R "$work/pkg/1/sigcord" "$work/pkg/old/"
printf '{"id": "%s", "name": "0.0.5", "build": "0.5", "exe": "%s"}\n' "$app_id" "$exe" > "$work/pkg/old/sigcord/sigcord-build.json"
"$signer" pack "$work/pkg/old/sigcord" "$exe" "$work/pkg/old.zip"
ls -la "$work/pkg/"*.zip | awk '{ print "  " $5, $NF }'

if [ "$os" = windows ]; then
  rm -rf "$WINEPREFIX"/drive_c/users/*/AppData/Local/signal-guilds/cache/updates
fi
# Build 1 as a person installs it: unzipped, and its entries dragged out
# of sigcord/ into Downloads, among their own things.
mkdir -p "$app" "$work/unzipped"
unpack "$work/pkg/1.zip" "$work/unzipped"
mv "$work/unzipped/sigcord/"* "$app/"
for f in "${mine[@]}"; do mkdir -p "$app/$(dirname "$f")"; echo "yours: $f" > "$app/$f"; done

echo "== 1. build 1 refuses three posts and updates itself to 2"
d1="$(demo one)"
post "$d1" 01 0.2.0 2 "$work/pkg/2.zip" "$(sig "$work/pkg/2.zip")"
post "$d1" 02 0.3.0 3 "$work/pkg/old.zip" "$(sig "$work/pkg/old.zip")"
post "$d1" 03 0.4.0 4 "$work/pkg/4.zip" "$(sig "$work/pkg/4.zip")"
post "$d1" 04 0.5.0 5 "$work/pkg/5.zip" "$(sig "$work/pkg/5.zip" other-key)"
start "$d1"
expect "the update demo posted 4 in its update group" 120
expect "not installing 0.5.0 (5): its signature doesn't match sigcord's update key" 120
expect "not installing 0.4.0 (4): it's com.example.other, not sigcord" 60
expect "not installing 0.3.0 (3): it's build 0.5, not newer than ours (1)" 60
expect "sigcord 0.2.0 (2) is ready" 60
expect "nobody's using sigcord: restarting into 0.2.0 (2)" 60
expect "installed sigcord 0.2.0 (2); reopening" 30
expect "this is sigcord 0.2.0 (2), just installed (auto)" 120
check_build "$app" 2
check_build "$home/Downloads.backup" 1
yours_ok "after the swap"
for f in "${mine[@]}"; do [ ! -e "$home/Downloads.backup/$f" ] || fail "the backup has the person's $f"; done
say "✓ only the package's files went aside"
expect "sigcord 0.2.0 (2) has run a minute; the old copy goes" 100
gone "$home/Downloads.backup" 10
yours_ok "after the old copy's removal"
stop

echo "== 2. build 2 takes 3, which dies on its first start, and goes back"
d2="$(demo two)"
echo 3 > "$d2/crash"
post "$d2" 01 0.3.0 3 "$work/pkg/3.zip" "$(sig "$work/pkg/3.zip")"
start "$d2"
expect "nobody's using sigcord: restarting into 0.3.0 (3)" 180
expect "the update demo stops build 3 dead, as a crash on its first start" 120
expect "sigcord 0.3.0 (3) didn't get through its first start, so the old app is back" 120
expect "sigcord 0.3.0 (3) didn't start, so this is 2 again" 120
check_build "$app" 2
check_build "$home/Downloads.failed" 3
yours_ok "after the way back"
c="$(cache)"
[ "$(cat "$c/auto-tried" 2>/dev/null)" = 3 ] || fail "3 isn't marked tried (cache $c)"
say "✓ 3 is marked tried"
expect "0.3.0 (3) doesn't install by itself yet" 90
sleep 35  # a look for its moment (every 30 s): still not
[ "$(grep -acF "restarting into 0.3.0 (3)" "$log")" = 1 ] || fail "3 was tried by itself again"
say "✓ not tried by itself again"
gone "$home/Downloads.failed" 60
yours_ok "after the failed copy's removal"
stop
check_build "$app" 2

if [ "$os" = linux ] && [ "$(id -u)" != 0 ]; then
  echo "== 3. build 2 in a folder it can't write leaves it alone"
  d3="$(demo three)"
  post "$d3" 01 0.5.0 5 "$work/pkg/5.zip" "$(sig "$work/pkg/5.zip")"
  chmod a-w "$home"
  start "$d3"
  expect "sigcord 0.5.0 (5) is ready" 180
  expect "0.5.0 (5) doesn't install by itself yet: its folder can't be written" 60
  sleep 5
  stop
  chmod u+w "$home"
  check_build "$app" 2
  [ "$(ls -A "$home")" = Downloads ] || fail "something new beside the app: $(ls -A "$home")"
  say "✓ nothing written beside the app"
  yours_ok "at the end"
fi

echo "✓ the update end to end passed ($os)"
