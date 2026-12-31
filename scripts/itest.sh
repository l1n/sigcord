#!/usr/bin/env bash
# On-device tests on the demo (mobile/app/integration_test/), for ./dev:
#
#   ./dev itest ios [FILE...]       on the iOS simulator (SG_SIM_DEVICE, SG_SIM_RUNTIME as
#                                   for ./dev ios-sim), booted for the run and shut down
#                                   after if this booted it
#   ./dev itest android [FILE...]   on emulator 1 (sg_pixel), started and stopped the same way;
#                                   SG_EMU=2: on emulator 2 (sg_pixel2), the agents' one
#
#   ./dev itest ios|android notify [TEST...]
#                                   a notification's Mark As Read and Reply, pressed in the
#                                   system's UI, the app in the background or killed
#                                   (scripts/notify-itest.sh)
#   ./dev itest android update      the in-app update installed for real: the update
#                                   group's offer, the checks, "Install unknown apps" and
#                                   Android's question (scripts/update-itest.sh)
#   ./dev itest ios|android location
#                                   the phone's location on the friend map: the questions,
#                                   our pin following it, the background, the service
#   ./dev itest ios back [TEST...]  iOS's edge swipe as Android's back
#   ./dev itest ios phone [TEST...] the icon's badge, the photo and document pickers, Paste
#                                   image and the viewer's Save, through iOS's own UI
#                                   (scripts/device-itest.sh)
#   ./dev itest ios lock [TEST...]  App lock with the simulator's Face ID
#   ./dev itest ios start           the app linked as a release is starts: the demo opens, and
#                                   linking gets a code (before each release for iPhones)
#
# FILE: test files in integration_test/ (default: every *_test.dart there).
# Each runs on its own `flutter test` (a debug build, signed ad hoc on the
# simulator as ./dev ios-sim's), with SG_AUTODEMO and the SG_OPEN it wants:
# blocked_test.dart files-blocked, the rest "itest", which opens nothing (and
# so asks for no notifications). Simulators take no taps from outside; the
# tests tap through the integration_test binding.
#
# A test prints "SGITEST shot NAME" at a moment worth seeing; this takes the
# screenshot from the host (simctl io, adb screencap) into
# build/out/itest-<platform>-NAME.png. Logs: build/logs/itest-<platform>-<file>.log.
# SG_LINK_PICTURES=1: one of every step of the way in (link_test.dart).
# Then sg-itest-shot in the app's temp folder says it's taken: the test holds
# still till then (itest.dart, shot), however far behind the log is read.
# "SGITEST mic" allows Android's microphone (then sg-itest-mic says so).
# "SGITEST location" allows Android's location, the rough one.
# "SGITEST media" and "SGITEST pick photo|video" have scripts/itest-pick.sh
# put a picture and a video in the photo library, and choose one in the
# system's picker the test opened.
# On iOS the app is allowed to add to Photos before each file (simulator
# only): the viewer's Save would otherwise ask. The app stays installed after
# (--no-uninstall): flutter test's uninstall would drop that grant.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=env.sh
source "$root/scripts/env.sh"
app="$root/mobile/app"
out="$root/build/out"
logs="$root/build/logs"
mkdir -p "$out" "$logs"

plat="${1:-}"; shift || true
case "$plat" in
  ios|android) ;;
  *) sed -n '2,35p' "$0" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac
# Flutter's tests can't press the system's notifications: XCUITest and adb can.
if [ "${1:-}" = notify ]; then shift; exec "$root/scripts/notify-itest.sh" "$plat" "$@"; fi
# Nor Settings' "Install unknown apps" and Android's installer.
if [ "${1:-}" = update ]; then shift; exec "$root/scripts/update-itest.sh" "$plat" "$@"; fi
# Nor the location's questions and Settings, or iOS's edge swipe.
case "${1:-}" in location|back|phone|lock|start) exec "$root/scripts/device-itest.sh" "$plat" "$@" ;; esac
# One `flutter test` at a time in a checkout: each writes the app's
# build/test/listener_0.dart, and one finishing took it from under the
# other (iOS and Android at once: "Error when reading
# 'build/test/listener_0.dart'"). A second run waits here for the first.
if [ -z "${SG_ITEST_HELD:-}" ]; then
  mkdir -p "$app/build"
  /usr/bin/lockf -s -k -t 0 "$app/build/.itest-lock" true || echo "… waiting for the other itest in this checkout"
  SG_ITEST_HELD=1 exec /usr/bin/lockf -k "$app/build/.itest-lock" "$0" "$plat" "$@"
fi
files=()
for f in "$@"; do files+=("$(basename "$f")"); done
if [ ${#files[@]} -eq 0 ]; then
  for f in "$app"/integration_test/*_test.dart; do files+=("$(basename "$f")"); done
fi

if [ "$plat" = ios ]; then
  "$root/scripts/mobile.sh" ios-libs iphonesimulator
  device="$("$root/scripts/mobile.sh" sim-udid)"
  [ -n "$device" ] || { echo "no simulator \"${SG_SIM_DEVICE:-iPhone 17}\" with ${SG_SIM_RUNTIME:-iOS 26.3}" >&2; exit 1; }
  if ! xcrun simctl list devices | grep -q "($device) (Booted)"; then
    xcrun simctl boot "$device"
    trap "xcrun simctl shutdown '$device' 2>/dev/null && echo '✓ shut the simulator down'" EXIT
  fi
  xcrun simctl bootstatus "$device" -b >/dev/null
  # Before each file: an uninstall (another run's) drops the grant.
  allow() { xcrun simctl privacy "$device" grant photos-add app.sigcord; }
  take_shot() { xcrun simctl io "$device" screenshot "$1" >/dev/null 2>&1; }
  # Tells the test the shot is taken: a file in its temp folder (itest.dart).
  shot_taken() { touch "$(xcrun simctl get_app_container "$device" app.sigcord data)/tmp/sg-itest-shot"; }
  flavour=()
  keep=(--no-uninstall)
else
  "$root/scripts/mobile.sh" android-lib
  # Emulator 1 is the integrator's: agents run with SG_EMU=2.
  case "${SG_EMU:-1}" in 1) emu=1 device=emulator-5554 ;; 2) emu=2 device=emulator-5556 ;; *) echo "SG_EMU is 1 or 2" >&2; exit 2 ;; esac
  if ! "$SG_ADB" devices | grep -q "^$device[[:space:]]"; then
    "$root/scripts/emu.sh" "$emu" start
    trap "'$root/scripts/emu.sh' $emu stop" EXIT
  fi
  allow() { :; }
  take_shot() { "$SG_ADB" -s "$device" exec-out screencap -p > "$1"; }
  shot_taken() { "$SG_ADB" -s "$device" shell run-as "${SG_APP_ID:-org.signalguilds.signal_guilds}" touch code_cache/sg-itest-shot; }
  # Android builds name a flavour (app/build.gradle); iOS has none.
  flavour=(--flavor direct)
  # flutter test takes its build off when a file is done. Left on, it holds
  # every later launch on Android's splash: its main waits for flutter test
  # to send the tests and never starts the app (./dev emu N demo says so).
  keep=()
fi

failed=()
for f in "${files[@]}"; do
  name="${f%.dart}"
  case "$name" in blocked_test) open=files-blocked ;; *) open=itest ;; esac
  log="$logs/itest-$plat-$name.log"
  echo "… $name on $plat ($device; log: $log)"
  : > "$log"
  allow
  # The results as they come (the reporter's lines), and the screenshots.
  if (cd "$app" && flutter test "integration_test/$f" -d "$device" ${flavour[@]+"${flavour[@]}"} --reporter expanded ${keep[@]+"${keep[@]}"} \
        --dart-define=SG_AUTODEMO=true "--dart-define=SG_OPEN=$open" --dart-define=SG_SHOT_TAKEN=true ${SG_LINK_PICTURES:+--dart-define=SG_LINK_PICTURES=true} 2>&1) |
     while IFS= read -r line; do
       printf '%s\n' "$line" >> "$log"
       case "$line" in
         # adb shell reads stdin, here the rest of the test's lines (a failure's
         # reason went missing): so none of these get it.
         *"SGITEST shot "*)
           shot="${line##*SGITEST shot }"; shot="${shot//[^A-Za-z0-9_-]/}"
           png="$out/itest-$plat-$shot.png"
           take_shot "$png" < /dev/null && echo "  shot $png"; shot_taken < /dev/null 2>> "$log" ;;
         # Android's microphone allowed for a call's test, which waits for
         # the file that says so (iOS's opens no microphone).
         *"SGITEST mic"*)
           pkg="${SG_APP_ID:-org.signalguilds.signal_guilds}"
           "$SG_ADB" -s "$device" shell "pm grant $pkg android.permission.RECORD_AUDIO && run-as $pkg touch code_cache/sg-itest-mic" < /dev/null >> "$log" 2>&1 && echo "  microphone allowed" ;;
         # Android's location allowed for held_service_test, which looks for itself.
         *"SGITEST location"*)
           "$SG_ADB" -s "$device" shell "pm grant ${SG_APP_ID:-org.signalguilds.signal_guilds} android.permission.ACCESS_COARSE_LOCATION" < /dev/null >> "$log" 2>&1 && echo "  location allowed" ;;
         # The system's photo picker, which the test can't reach (itest-pick.sh).
         *"SGITEST media"*|*"SGITEST pick "*)
           act="${line##*SGITEST }"; act="${act//[^a-z ]/}"
           # shellcheck disable=SC2086 # "pick photo": two words
           if "$root/scripts/itest-pick.sh" "$plat" "$device" $act < /dev/null >> "$log" 2>&1; then echo "  $act"; else echo "  ✗ $act (see $log)"; fi ;;
         [0-9][0-9]:[0-9][0-9]\ +*) echo "  $line" ;;
       esac
     done; then
    echo "✓ $name"
  else
    failed+=("$name")
    # Kept apart too, so a rerun's log doesn't take the failure's place.
    cp "$log" "$logs/itest-$plat-$name.failed.log"
    echo "✗ $name. From $log (kept as itest-$plat-$name.failed.log):"
    grep -E 'Expected:|Actual:|Which:|TestFailure|timed out|Exception|Error:|error:' "$log" | head -25 || true
  fi
done
[ ${#failed[@]} -eq 0 ] || { echo "failed on $plat: ${failed[*]}"; exit 1; }
echo "✓ every test passed on $plat"
