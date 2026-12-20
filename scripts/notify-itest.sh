#!/usr/bin/env bash
# A chat notification's Mark read and Reply, pressed in the system's own UI
# on the demo, with the app in the background and after the system killed
# it (./dev itest ios notify, ./dev itest android notify):
#
#   ios [TEST...]      on a simulator of its own ("sigcord notify", made on the first
#                      run from SG_SIM_DEVICE's type and SG_SIM_RUNTIME, and erased
#                      before each run, so notifications start allowed-to-ask and
#                      empty), by the XCUITest bundle in mobile/app/ios/NotifyUITests,
#                      which drives SpringBoard. TEST: its test names, e.g.
#                      testReplyAfterTerminated (default: all of them)
#   android            on emulator 1 (sg_pixel), started and stopped as ./dev itest
#                      does, through adb and uiautomator: the app is killed as Android
#                      kills a background app (am kill), then Reply or Mark read is
#                      pressed in the notification shade
#
# The app is a debug (iOS) or profile (Android) build with SG_AUTODEMO, opened
# with SG_OPEN=notify-actions (#announcements open, so #general notifies) or
# notify-fail (the next text fails). Screenshots: build/out/itest-<platform>-notify-*.png.
# Logs: build/logs/notify-<platform>*.log. SG_NOTIFY_REUSE=1 skips the build and
# takes the last one (build/out/sigcord-notify.apk, the simulator's Runner.app).
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=env.sh
source "$root/scripts/env.sh"
app="$root/mobile/app"
out="$root/build/out"
logs="$root/build/logs"
mkdir -p "$out" "$logs"
# The direct build's id, as build.gradle picks it: the old package until
# the move flips that default (docs/design/updates.md, The move).
pkg="${SG_APP_ID:-org.signalguilds.signal_guilds}"

# run LABEL LOG CMD...: CMD into LOG, saying how it went.
run() {
  local label="$1" log="$2" t0=$SECONDS; shift 2
  echo "… $label (log: $log)"
  if "$@" > "$log" 2>&1; then echo "✓ $label ($((SECONDS - t0))s)"; return 0; fi
  echo "✗ $label ($((SECONDS - t0))s). From $log:"
  grep -E 'error:|Error:|FAILURE|BUILD FAILED|failed' "$log" | tail -20 || tail -20 "$log"
  return 1
}

ios() {
  if [ -z "${SG_NOTIFY_REUSE:-}" ]; then
    "$root/scripts/mobile.sh" ios-libs iphonesimulator
    run "iOS simulator build (SG_AUTODEMO)" "$logs/notify-ios-build.log" \
      bash -c "cd '$app' && flutter build ios --simulator --dart-define=SG_AUTODEMO=true"
  fi
  local name="${SG_NOTIFY_SIM:-sigcord notify}" udid
  udid="$(SG_SIM_DEVICE="$name" "$root/scripts/mobile.sh" sim-udid)"
  if [ -z "$udid" ]; then
    local type runtime
    type="$(xcrun simctl list devicetypes | sed -n "s/^${SG_SIM_DEVICE:-iPhone 17} (\(.*\))$/\1/p" | head -1)"
    runtime="$(xcrun simctl list runtimes | sed -n "s/^${SG_SIM_RUNTIME:-iOS 26.3} .* - \(com\.apple\.[^ ]*\)$/\1/p" | head -1)"
    [ -n "$type" ] && [ -n "$runtime" ] || { echo "no device type ${SG_SIM_DEVICE:-iPhone 17} or runtime ${SG_SIM_RUNTIME:-iOS 26.3}" >&2; exit 1; }
    udid="$(xcrun simctl create "$name" "$type" "$runtime")"
    echo "✓ made the simulator \"$name\" ($udid)"
  fi
  xcrun simctl shutdown "$udid" 2>/dev/null || true
  xcrun simctl erase "$udid"
  xcrun simctl boot "$udid"
  trap "xcrun simctl shutdown '$udid' 2>/dev/null && echo '✓ shut the simulator down'" EXIT
  xcrun simctl bootstatus "$udid" -b >/dev/null
  xcrun simctl install "$udid" "$app/build/ios/iphonesimulator/Runner.app"
  local only=()
  for t in "$@"; do only+=("-only-testing:NotifyUITests/NotifyUITests/$t"); done
  local log="$logs/notify-ios.log" rc=0
  echo "… XCUITest on \"$name\" ($udid; log: $log)"
  (cd "$app/ios/NotifyUITests" && TEST_RUNNER_SG_SHOTS="$out" xcodebuild -project NotifyUITests.xcodeproj -scheme NotifyUITests \
     -destination "id=$udid" -derivedDataPath "$root/build/notify-uitests" test ${only[@]+"${only[@]}"}) > "$log" 2>&1 || rc=$?
  grep -E "^Test Case .*(passed|failed)|error: -\[|SGNOTIFY|SGITEST shot" "$log" | sed -e 's/^SGITEST shot /  shot /' -e 's/^/  /' || true
  [ $rc -eq 0 ] || { echo "✗ notifications on iOS (see $log)"; exit 1; }
  echo "✓ notifications on iOS"
}

# Android: adb on emulator 1 only, and uiautomator through scripts/ui.sh.
serial=emulator-5554
adb() { "$SG_ADB" -s "$serial" "$@"; }
ui() { "$root/scripts/ui.sh" "$serial" "$@"; }
alive() { [ -n "$(adb shell pidof "$pkg" | tr -d '\r')" ]; }
shot() { adb exec-out screencap -p > "$out/itest-android-notify-$1.png"; echo "  shot $out/itest-android-notify-$1.png"; }
fail() { echo "✗ $*"; shot failed; ui dump | sed 's/^/    /' | head -40; exit 1; }
token() { echo "$1-$((RANDOM * 7 % 100000))"; }

# Fresh: the app opened with SG_OPEN=$1, then Home.
open_app() {
  adb shell am force-stop "$pkg"
  adb shell cmd statusbar collapse
  adb shell am start -W -n "$activity" --es sg_open "$1" >/dev/null
  ui wait 'Welcome to #announcements' 60 >/dev/null || fail "the demo didn't open on #announcements"
  adb shell input keyevent KEYCODE_HOME
}

# The shade, open on a notification of ours whose text matches $1, with its buttons.
shade() {
  local re="$1" t0=$SECONDS
  adb shell cmd statusbar expand-notifications
  until ui dump | grep -qE "$re"; do
    (( SECONDS - t0 < 90 )) || fail "no notification matching $re"
    sleep 3
  done
}

# In the shade, tap the button labelled $2 (a regex) on the notification
# titled $1 (a regex), expanding it first if it's folded.
tap_in() {
  local title="$1" label="$2" i hit
  for i in 1 2 3; do
    hit="$(ui dump | awk -F'\t' -v t="$title" -v l="$label" '
      !inside && $2 ~ t { inside = 1; next }
      inside && $2 ~ l { print $1; exit }
      inside && $2 == "Expand" { print "expand " $1; exit }
      inside && $2 ~ /· Night Owls$/ { exit }')"
    case "$hit" in
      "") break ;;
      expand\ *) xy="${hit#expand }"; adb shell input tap "${xy%,*}" "${xy#*,}"; sleep 1 ;;
      *) adb shell input tap "${hit%,*}" "${hit#*,}"; return 0 ;;
    esac
  done
  fail "no $label on the notification $title"
}

# Kill the app as Android does a background one (not force-stop).
kill_app() {
  adb shell am kill "$pkg"
  sleep 1
  ! alive || fail "am kill left the app running"
  echo "  killed (am kill): no process"
}

# Back in the app: the channel list's unread count for channel $1 (0: none shown).
unread_in_list() {
  adb shell am start -W -n "$activity" >/dev/null
  ui wait 'Open navigation menu' 30 >/dev/null || fail "the app didn't come back"
  ui tap 'Open navigation menu' >/dev/null
  local row
  row="$(ui dump | grep -E $'\t'"$1( [0-9]+)?\$" | head -1 | cut -f2)"
  [ -n "$row" ] || fail "no row for #$1"
  echo "  #$1 in the list: $row" >&2
  local n="${row##* }"; [[ "$n" =~ ^[0-9]+$ ]] || n=0
  echo "$n"
}

android() {
  local apk="$out/sigcord-notify.apk"
  if [ -z "${SG_NOTIFY_REUSE:-}" ]; then
    "$root/scripts/mobile.sh" android-lib
    run "APK (profile, SG_AUTODEMO)" "$logs/notify-android-build.log" \
      bash -c "cd '$app' && flutter build apk --profile --flavor direct --split-per-abi --target-platform android-arm64 --dart-define=SG_AUTODEMO=true"
    /bin/cp -c "$app/build/app/outputs/flutter-apk/app-arm64-v8a-direct-profile.apk" "$apk"
  fi
  if ! "$SG_ADB" devices | grep -q "^$serial[[:space:]]"; then
    "$root/scripts/emu.sh" 1 start
    trap "'$root/scripts/emu.sh' 1 stop" EXIT
  fi
  # A clean install: notifications allowed, no heads-up over the screen.
  adb uninstall "$pkg" >/dev/null 2>&1 || true
  adb install "$apk" | tail -1
  adb shell pm grant "$pkg" android.permission.POST_NOTIFICATIONS
  adb shell settings put global heads_up_notifications_enabled 0
  activity="$(adb shell cmd package resolve-activity --brief "$pkg" | tail -1 | tr -d '\r')"

  echo "… Reply after Android killed the app"
  open_app notify-actions
  shade '#general'
  adb shell cmd statusbar collapse
  kill_app
  shade '#general'
  shot killed-shade
  tap_in '#general · Night Owls$' '^Reply$'
  local text; text="$(token killed-reply)"
  sleep 1
  adb shell input text "$text"
  shot killed-reply-typed
  ui tap 'Send$' >/dev/null || fail "no Send in the reply field"
  local t0=$SECONDS
  until alive; do (( SECONDS - t0 < 10 )) || fail "Android didn't start the app for the press"; sleep 1; done
  echo "  started for the press"
  sleep 12
  shot killed-reply-after
  ! ui dump | grep -q 'send your reply' || fail "the reply failed"
  adb shell cmd statusbar collapse
  # The new world opened #general in the background, where it wasn't read
  # (GuildStore.inFront): it opens at its NEW line, the reply further down.
  adb shell am start -W -n "$activity" >/dev/null
  ui wait 'Anything goes' 30 >/dev/null || fail "#general didn't open"
  ui tap 'Jump to present' >/dev/null 2>&1 || true
  ui wait "$text" 30 >/dev/null || fail "the reply isn't in #general"
  shot killed-reply-in-chat
  echo "✓ the reply went, after a kill"

  echo "… Mark read after Android killed the app"
  open_app notify-actions
  shade '#memes'
  adb shell cmd statusbar collapse
  kill_app
  shade '#memes'
  shot killed-shade-memes
  tap_in '#memes · Night Owls$' '^Mark read$'
  t0=$SECONDS
  until alive; do (( SECONDS - t0 < 10 )) || fail "Android didn't start the app for the press"; sleep 1; done
  sleep 10
  adb shell cmd statusbar collapse
  local n; n="$(unread_in_list memes)"
  shot killed-read-list
  [ "$n" -le 1 ] || fail "#memes still has $n unread"
  echo "✓ Mark read read the chat, after a kill"
  adb shell am force-stop "$pkg"
  echo "✓ notifications on Android"
}

plat="${1:-}"; shift || true
# This run's screenshots only.
case "$plat" in ios|android) rm -f "$out"/itest-"$plat"-notify-*.png ;; esac
case "$plat" in
  ios) ios "$@" ;;
  android) android "$@" ;;
  *) sed -n '2,23p' "$0" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac
