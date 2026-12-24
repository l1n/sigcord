#!/usr/bin/env bash
# Headless Android emulators, two side by side:
#
#   ./dev emu [1|2] start           boot it with no window, audio, cameras or snapshot
#                                   saving, and wait until Android has finished booting
#   ./dev emu [1|2] stop
#   ./dev emu [1|2] install [APK]   adb install -r (default build/out/sigcord-profile.apk)
#   ./dev emu [1|2] demo            open sigcord, tap "Try the demo server", wait for the
#                                   demo to fill in (needs a debug or profile build)
#   ./dev emu [1|2] shot [PNG]      screenshot (default build/out/emu<N>.png)
#   ./dev emu [1|2] ui ARGS...      scripts/ui.sh on it: dump | tap REGEX | wait REGEX [SECS]
#   ./dev emu ls                    the running emulators
#
# 1 is the AVD sg_pixel (emulator-5554, the default), 2 is sg_pixel2
# (emulator-5556), made on its first start with sg_pixel's system image and
# device. Only ever emulators: every adb call names one of these two serials.
# Env: SG_EMU_BOOT_TIMEOUT (seconds, default 300), SG_DEMO_READY (a regex for
# a label that shows once the demo has filled in).
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=env.sh
source "$root/scripts/env.sh"
out="$root/build/out"
logs="$root/build/logs"
mkdir -p "$out" "$logs"
# The direct build's id, as build.gradle picks it: the old package until
# the move flips that default (docs/design/updates.md, The move).
pkg="${SG_APP_ID:-org.signalguilds.signal_guilds}"
avd_home="${ANDROID_AVD_HOME:-$HOME/.android/avd}"
adb=("$SG_ADB")

n=1
case "${1:-}" in 1|2) n="$1"; shift ;; esac
case "$n" in
  1) avd=sg_pixel; port=5554 ;;
  2) avd=sg_pixel2; port=5556 ;;
esac
serial="emulator-$port"
adb+=(-s "$serial")

running() { "$SG_ADB" devices | grep -q "^$serial[[:space:]]"; }
booted() { [ "$("${adb[@]}" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = 1 ]; }
need_booted() { booted || { echo "$serial isn't running: ./dev emu $n start" >&2; exit 1; }; }

# sg_pixel2: the same system image and device as sg_pixel, nothing else changed.
create_avd() {
  local cfg="$avd_home/sg_pixel.avd/config.ini" sysdir device
  [ -f "$cfg" ] || { echo "no $cfg to copy the system image and device from" >&2; exit 1; }
  sysdir="$(sed -n 's/^image\.sysdir\.1 *= *//p' "$cfg")"
  device="$(sed -n 's/^hw\.device\.name *= *//p' "$cfg")"
  local image; image="$(echo "${sysdir%/}" | tr '/' ';')"
  echo "… creating AVD $avd ($image, $device)"
  local jbr="/Applications/Android Studio.app/Contents/jbr/Contents/Home"
  echo no | JAVA_HOME="${JAVA_HOME:-$jbr}" ANDROID_SDK_ROOT="$ANDROID_HOME" \
    "$ANDROID_HOME/cmdline-tools/latest/bin/avdmanager" -s create avd -n "$avd" -k "$image" -d "$device" >/dev/null
  echo "✓ created $avd_home/$avd.avd"
}

start() {
  local pid=""
  if running; then
    echo "$serial is already running"
  else
    [ -d "$avd_home/$avd.avd" ] || { [ "$n" = 2 ] && create_avd; } || { echo "no AVD $avd" >&2; exit 1; }
    nohup "$ANDROID_HOME/emulator/emulator" -avd "$avd" -no-audio -no-window -gpu host \
      -camera-back none -camera-front none -no-snapshot-save -no-boot-anim -port "$port" \
      > "$logs/emu$n.log" 2>&1 < /dev/null &
    pid=$!
    disown "$pid" 2>/dev/null || true
    echo "… booting $avd as $serial (pid $pid, log $logs/emu$n.log)"
  fi
  local t0=$SECONDS limit="${SG_EMU_BOOT_TIMEOUT:-300}"
  until booted; do
    if [ -n "$pid" ] && ! kill -0 "$pid" 2>/dev/null; then
      echo "✗ the emulator exited:" >&2; tail -20 "$logs/emu$n.log" >&2; exit 1
    fi
    (( SECONDS - t0 < limit )) || { echo "✗ $serial didn't finish booting in ${limit}s" >&2; exit 1; }
    sleep 3
  done
  echo "✓ $serial booted ($((SECONDS - t0))s)"
}

stop() {
  running || { echo "$serial isn't running"; return 0; }
  "${adb[@]}" emu kill >/dev/null 2>&1 || true
  local t0=$SECONDS
  while running; do
    (( SECONDS - t0 < 60 )) || { echo "✗ $serial is still there after 60s" >&2; exit 1; }
    sleep 1
  done
  echo "✓ stopped $serial"
}

install() {
  need_booted
  local apk="${1:-$out/sigcord-profile.apk}"
  [ -f "$apk" ] || { echo "no APK at $apk (./dev apk profile)" >&2; exit 1; }
  local said
  said="$("${adb[@]}" install -r "$apk" 2>&1)" || true
  if ! grep -q "^Success" <<<"$said" && grep -q INSTALL_FAILED_VERSION_DOWNGRADE <<<"$said"; then
    # Another worktree left a newer build here. An emulator is a test
    # bench: going back is fine, and -d keeps the app's data.
    said="$("${adb[@]}" install -r -d "$apk" 2>&1)" || true
  fi
  # adb can say Failure and still exit 0: only "Success" counts.
  grep -q "^Success" <<<"$said" || { echo "✗ couldn't install $(basename "$apk") on $serial:" >&2; tail -3 <<<"$said" >&2; exit 1; }
  echo "✓ installed $(basename "$apk") on $serial"
}

# Android's splash for sigcord is still up: the app never drew a frame. A
# build flutter test left (./dev itest stopped short; versionCode 1) does
# that for good, since its main waits for flutter test to send the tests.
never_drawn() {
  local windows code
  windows="$("${adb[@]}" shell dumpsys window windows | tr -d '\r')"
  [[ "$windows" == *"Splash Screen $pkg}"* ]] || return 0
  code="$("${adb[@]}" shell dumpsys package "$pkg" | tr -d '\r' | sed -n 's/.*versionCode=\([0-9]*\).*/\1/p')"
  code="${code%%$'\n'*}"
  echo "✗ sigcord never drew on $serial: Android's splash is still up (versionCode $code)." >&2
  [ "$code" != 1 ] || echo "  That's likely flutter test's build, which waits for flutter test and never starts the app." >&2
  echo "  Install a real build: ./dev emu $n install [APK]" >&2
  exit 1
}

demo() {
  need_booted
  # Demo notifications would drop over the screen and take the taps, and
  # Android 13's "Allow notifications?" dialog would hide the app from
  # uiautomator: no heads-up notifications, and the permission up front.
  "${adb[@]}" shell settings put global heads_up_notifications_enabled 0
  "${adb[@]}" shell pm grant "$pkg" android.permission.POST_NOTIFICATIONS 2>/dev/null || true
  local activity
  activity="$("${adb[@]}" shell cmd package resolve-activity --brief "$pkg" 2>/dev/null | tail -1 | tr -d '\r' || true)"
  [[ "$activity" == */* ]] || { echo "sigcord isn't installed on $serial: ./dev emu $n install" >&2; exit 1; }
  "${adb[@]}" shell am start -W -n "$activity" >/dev/null
  local ui=("$root/scripts/ui.sh" "$serial")
  if "${ui[@]}" wait 'Try the demo server' 30 >/dev/null; then
    "${ui[@]}" tap 'Try the demo server'
  else
    never_drawn
    echo "no \"Try the demo server\" on screen (a release build, or past the start screen already)"
  fi
  "${ui[@]}" wait "${SG_DEMO_READY:-general}" 120
  echo "✓ the demo is up on $serial"
}

shot() {
  need_booted
  local png="${1:-$out/emu$n.png}"
  "${adb[@]}" exec-out screencap -p > "$png"
  echo "✓ $png"
}

cmd="${1:-}"; shift || true
case "$cmd" in
  start) start ;;
  stop) stop ;;
  install) install "$@" ;;
  demo) demo ;;
  shot) shot "$@" ;;
  ui) need_booted; exec "$root/scripts/ui.sh" "$serial" "$@" ;;
  ls) "$SG_ADB" devices -l | grep '^emulator-' || echo "no emulators running" ;;
  *) sed -n '2,20p' "$0" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac
