#!/usr/bin/env bash
# The phone's own location and iOS's back swipe, driven through the system's
# UI on the demo (./dev itest android location, ./dev itest ios location|back|phone|lock|start):
#
#   android location   on emulator 2 (sg_pixel2, emulator-5556; started and stopped
#                      as ./dev itest does), through adb and uiautomator: sharing with
#                      Ada asks step by step (our question, Android's while-in-use,
#                      our background disclosure, "Allow all the time" in Settings),
#                      our pin goes to the emulator's location and follows it, the
#                      location foreground service starts, fixes keep coming with the
#                      app in the background, an On My Way trip arrives with the app in
#                      the background ("You've arrived"), turning the map off stops
#                      the service and every location request, and after an update
#                      by itself the service it starts again stops, the map being off
#   ios location       on a simulator of its own ("sigcord location", made on the first
#                      run and erased before each, so nothing is allowed yet), by the
#                      XCUITest bundle in mobile/app/ios/DeviceUITests (LocationUITests)
#   ios back [TEST...] the same simulator: a swipe from the left edge closes screens and
#                      the member list, and after the quick switcher or a notification
#                      returns once to the chat we were in (BackSwipeUITests; TEST:
#                      its test names, default all)
#   ios phone [TEST...] the same simulator: the icon's badge, several photos (PHPicker)
#                      and files (documents picker) waiting and sent, Paste image (also
#                      in a thread and into an edit), the viewer's Save into Photos and
#                      its share-sheet fallback; someone from iOS's own contacts
#                      list for a contact card (PhoneUITests)
#   ios lock [TEST...] the same simulator, a face enrolled: App lock turned on, at a
#                      start, come back to, in the app switcher, from a notification
#                      and with a call ringing (LockUITests)
#   ios start          the same simulator, the app linked as a release is (what nothing
#                      calls stripped, no test exports), with no SG_AUTODEMO: both of the
#                      first screen's buttons open what they say (StartUITests). It asks
#                      Signal for a link code, which nobody scans. For each release: the
#                      simulator can't run a release build, and only debug ones keep all
#
# Locations are faked in San Francisco's Marina, where the demo's recorded map
# tiles are (crates/guild-map/tests/fixtures): the map never goes online. On
# Android `emu geo fix` moves GPS, and test providers (cmd location providers,
# removed after) stand in for the fused and network providers, which the
# emulator's own never feed from it; on iOS, simctl and XCUIDevice.location.
# The app is a profile (Android) or debug (iOS) build with SG_AUTODEMO.
# Screenshots: build/out/devchecks/. Logs: build/logs/device-*.log.
# SG_DEVICE_REUSE=1 skips the build and takes the last one (SG_DEVICE_APP: that Runner.app).
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=env.sh
source "$root/scripts/env.sh"
app="$root/mobile/app"
out="$root/build/out/devchecks"
logs="$root/build/logs"
work="$root/build/device-itest"
mkdir -p "$out" "$logs" "$work"

# The demo puts You by the Palace of Fine Arts' lagoon (37.80195, -122.44770).
# START is 220 m east of it, NORTH 300 m north of START, AWAY 400 m east of NORTH.
start=(37.80200 -122.44520) north=(37.80470 -122.44520) away=(37.80470 -122.44065)

# run LABEL LOG CMD...: CMD into LOG, saying how it went.
run() {
  local label="$1" log="$2" t0=$SECONDS; shift 2
  echo "… $label (log: $log)"
  if "$@" > "$log" 2>&1; then echo "✓ $label ($((SECONDS - t0))s)"; return 0; fi
  echo "✗ $label ($((SECONDS - t0))s). From $log:"
  grep -E 'error:|Error:|FAILURE|BUILD FAILED|failed' "$log" | tail -20 || tail -20 "$log"
  return 1
}

# --------------------------------------------------------------------- iOS

# For PhoneUITests: three pictures in Photos (the PHPicker's), and a text
# file and a picture in Files' On My iPhone (the documents picker's).
phone_media() {
  local udid="$1" dir="$work/phone-media" e i=0 storage meta
  rm -rf "$dir"; mkdir -p "$dir"
  for e in 1f989 1f319 2b50; do
    i=$((i + 1))
    sips -z 480 480 "$root/assets/twemoji/72x72/$e.png" --out "$dir/itest-photo-$i.png" >/dev/null
  done
  xcrun simctl addmedia "$udid" "$dir"/itest-photo-*.png
  for meta in "$HOME/Library/Developer/CoreSimulator/Devices/$udid/data/Containers/Shared/AppGroup"/*/.com.apple.mobile_container_manager.metadata.plist; do
    if [ "$(plutil -extract MCMMetadataIdentifier raw "$meta" 2>/dev/null)" = group.com.apple.FileProvider.LocalStorage ]; then
      storage="$(dirname "$meta")/File Provider Storage"
    fi
  done
  [ -n "${storage:-}" ] || { echo "no On My iPhone folder on $udid" >&2; exit 1; }
  mkdir -p "$storage"
  printf 'night owls: notes from the 2am build\n' > "$storage/itest-notes.txt"
  /bin/cp "$dir/itest-photo-1.png" "$storage/itest-owl.png"
  echo "  three pictures in Photos; itest-notes.txt and itest-owl.png in On My iPhone"
}

ios() {
  local what="${1:-}"; shift || true
  local class build=(--dart-define=SG_AUTODEMO=true) appdir="$app/build/ios/iphonesimulator/Runner.app"
  case "$what" in
    location) class=LocationUITests ;;
    back) class=BackSwipeUITests ;;
    phone) class=PhoneUITests ;;
    lock) class=LockUITests ;;
    start) class=StartUITests build=()
      # As the release's link: Flutter hands these to Xcode.
      export FLUTTER_XCODE_DEAD_CODE_STRIPPING=YES FLUTTER_XCODE_ENABLE_TESTABILITY=NO FLUTTER_XCODE_ENABLE_DEBUG_DYLIB=NO ;;
    *) echo "usage: ./dev itest ios location|back|phone|lock|start [TEST...]" >&2; exit 2 ;;
  esac
  if [ -z "${SG_DEVICE_REUSE:-}" ]; then
    "$root/scripts/mobile.sh" ios-libs iphonesimulator
    run "iOS simulator build (${build[*]:-linked as a release})" "$logs/device-ios-build.log" \
      bash -c "cd '$app' && flutter build ios --simulator ${build[*]:-}"
  fi
  local name="${SG_DEVICE_SIM:-sigcord location}" udid
  udid="$(SG_SIM_DEVICE="$name" "$root/scripts/mobile.sh" sim-udid)"
  if [ -z "$udid" ]; then
    local type runtime
    type="$(xcrun simctl list devicetypes | sed -n "s/^${SG_SIM_DEVICE:-iPhone 17} (\(.*\))$/\1/p" | head -1)"
    runtime="$(xcrun simctl list runtimes | sed -n "s/^${SG_SIM_RUNTIME:-iOS 26.3} .* - \(com\.apple\.[^ ]*\)$/\1/p" | head -1)"
    [ -n "$type" ] && [ -n "$runtime" ] || { echo "no device type ${SG_SIM_DEVICE:-iPhone 17} or runtime ${SG_SIM_RUNTIME:-iOS 26.3}" >&2; exit 1; }
    udid="$(xcrun simctl create "$name" "$type" "$runtime")"
    echo "✓ made the simulator \"$name\" ($udid)"
  fi
  # Erased: location and notifications not yet asked for.
  xcrun simctl shutdown "$udid" 2>/dev/null || true
  xcrun simctl erase "$udid"
  xcrun simctl boot "$udid"
  trap "xcrun simctl shutdown '$udid' 2>/dev/null && echo '✓ shut the simulator down'" EXIT
  xcrun simctl bootstatus "$udid" -b >/dev/null
  xcrun simctl install "$udid" "${SG_DEVICE_APP:-$appdir}"
  xcrun simctl location "$udid" set "${start[0]},${start[1]}"
  [ "$what" != phone ] || phone_media "$udid"
  [ "$what" != lock ] || xcrun simctl spawn "$udid" notifyutil -s com.apple.BiometricKit.enrollmentChanged 1 -p com.apple.BiometricKit.enrollmentChanged
  rm -f "$out"/itest-ios-"$what"-*.png
  local only=() t
  for t in "$@"; do only+=("-only-testing:DeviceUITests/$class/$t"); done
  [ ${#only[@]} -gt 0 ] || only=("-only-testing:DeviceUITests/$class")
  local log="$logs/device-ios-$what.log" rc=0
  echo "… $class on \"$name\" ($udid; log: $log)"
  (cd "$app/ios/DeviceUITests" && TEST_RUNNER_SG_SHOTS="$out" xcodebuild -project DeviceUITests.xcodeproj -scheme DeviceUITests \
     -destination "id=$udid" -derivedDataPath "$root/build/device-uitests" test "${only[@]}") > "$log" 2>&1 || rc=$?
  grep -E "^Test Case .*(passed|failed)|error: -\[|SGLOC|SGITEST (shot|link)" "$log" | sed -e 's/^SGITEST shot /  shot /' -e 's/^/  /' | cut -c1-240 || true
  [ $rc -eq 0 ] || { echo "✗ $what on iOS (see $log)"; exit 1; }
  echo "✓ $what on iOS"
}

# ----------------------------------------------------------------- Android

# Emulator 2, unless the integrator, whose emulator 1 is, says SG_EMU=1.
serial=emulator-$((5552 + 2 * ${SG_EMU:-2}))
adb() { "$SG_ADB" -s "$serial" "$@"; }
ui() { "$root/scripts/ui.sh" "$serial" "$@"; }
shot() { adb exec-out screencap -p > "$out/itest-android-location-$1.png"; echo "  shot $out/itest-android-location-$1.png"; }
# (What's on screen says whose app it is: emulator 2 may be someone else's too.)
fail() { { echo "✗ $*"; echo "  on screen: $(adb shell dumpsys activity activities | tr -d '\r' | sed -n 's/.*topResumedActivity=.* u0 \([^ ]*\) .*/\1/p' | head -1)"; shot failed; ui dump | sed 's/^/    /' | head -40; } >&2; exit 1; }
ok() { echo "  ✓ $*"; }

# put LAT LON: the emulator is there, for GPS and the test providers alike.
# A test provider gives a fix only when told one, so waits go on telling
# (feed), as a real provider keeps finding where it is.
put() {
  cur=("$1" "$2")
  feed
}
feed() {
  adb emu geo fix "${cur[1]}" "${cur[0]}" >/dev/null
  local p
  for p in fused network; do adb shell cmd location providers set-test-provider-location "$p" --location "${cur[0]},${cur[1]}" --accuracy 10; done
}

# Our pin's centre on screen ("x,y"), or nothing.
# (awk reads to the end: an early exit would fail the dump's pipe.)
label_at() { { ui dump 2>/dev/null || true; } | awk -F'\t' -v re="$1" '$2 ~ re && !n++ { print $'"${2:-1}"' }'; }
# By its identifier, not its words: near a friend it's "You and Ada".
pin() {
  ui dump >/dev/null 2>&1 || return 0
  adb exec-out cat /data/local/tmp/sg-ui.xml | python3 -I -c '
import re, sys
n = re.search(r"<node[^>]*resource-id=\"map-me\"[^>]*>", sys.stdin.read())
b = n and re.search(r"bounds=\"\[(-?\d+),(-?\d+)\]\[(-?\d+),(-?\d+)\]", n.group())
if b:
    l, t, r, e = map(int, b.groups())
    print(f"{(l + r) // 2},{(t + e) // 2}")'
}

# pin_moves FROM SECS: waits until the pin is 20 px or more from FROM; prints where.
pin_moves() {
  local from="$1" secs="$2" t0=$SECONDS at
  while (( SECONDS - t0 < secs )); do
    feed
    at="$(pin)"
    if [ -n "$at" ] && [ "$at" != "$from" ]; then
      local dx=$(( ${at%,*} - ${from%,*} )) dy=$(( ${at#*,} - ${from#*,} ))
      if (( dx * dx + dy * dy >= 400 )); then echo "$at"; return 0; fi
    fi
    sleep 3
  done
  echo "${at:-}"
  return 1
}

# Location requests the app holds ("fused", "gps", ...), from dumpsys.
requests() { adb shell dumpsys location | tr -d '\r' | awk -v pkg="/$pkg/" '/^    [a-z]+ provider/ { p = $1 } index($0, pkg) && /^        [0-9]/ { print p }' | sort -u | tr '\n' ' '; }
# (By class: with SG_APP_ID=com.noblejury.sigcord the package isn't the classes'.)
service_up() { adb shell dumpsys activity services "$pkg" | tr -d '\r' | grep -q "[/.]LocationShareService"; }
service_type() { adb shell dumpsys activity services "$pkg" | tr -d '\r' | sed -n 's/.*isForeground=true .* types=\([0-9a-f]*\).*/\1/p' | head -1; }
notified() { adb shell dumpsys notification --noredact | tr -d '\r' | grep -c "android.title=String ($1" || true; }
# When the newest "delivered location" to the app in dumpsys's event log
# was, in ms ("12-20 01:28:05.075:" from the day of the month). The log
# works its times out afresh on each dump, so one delivery's can differ by
# a millisecond or so: a new one is some seconds later.
delivered() { { adb shell dumpsys location | tr -d '\r' | grep "delivered location.* to [0-9]*/$pkg/" || true; } | awk '{ split($1, d, "-"); split($2, t, /[:.]/); ms = (((d[2] * 24 + t[1]) * 60 + t[2]) * 60 + t[3]) * 1000 + t[4]; if (ms > m) m = ms } END { if (m) printf "%d\n", m }'; }
package_of() { "${bt}aapt" dump badging "$1" 2>/dev/null | sed -n "s/^package: name='\([^']*\)'.*/\1/p"; }

android() {
  [ "${1:-}" = location ] || { echo "usage: ./dev itest android location" >&2; exit 2; }
  bt="$(ls -d "$ANDROID_HOME"/build-tools/*/ | sort -V | tail -1)"
  local apk="$work/sigcord-location.apk"
  if [ -z "${SG_DEVICE_REUSE:-}" ] || [ ! -f "$apk" ]; then
    "$root/scripts/mobile.sh" android-lib
    run "APK (profile, SG_AUTODEMO)" "$logs/device-android-build.log" \
      bash -c "cd '$app' && flutter build apk --profile --flavor direct --split-per-abi --target-platform android-arm64 --dart-define=SG_AUTODEMO=true"
    /bin/cp -c "$app/build/app/outputs/flutter-apk/app-arm64-v8a-direct-profile.apk" "$apk"
  fi
  pkg="$(package_of "$apk")"
  [ -n "$pkg" ] || { echo "✗ can't read the package of $apk" >&2; exit 1; }
  started=0
  if ! "$SG_ADB" devices | grep -q "^$serial[[:space:]]"; then
    "$root/scripts/emu.sh" "${SG_EMU:-2}" start
    started=1
  fi
  # Leave the emulator as found: test providers gone, mock locations
  # refused again, and stopped if this started it.
  cleanup() {
    local p
    for p in fused network; do adb shell cmd location providers remove-test-provider "$p" >/dev/null 2>&1 || true; done
    adb shell appops set com.android.shell android:mock_location deny >/dev/null 2>&1 || true
    [ $started = 0 ] || "$root/scripts/emu.sh" "${SG_EMU:-2}" stop
  }
  trap cleanup EXIT
  rm -f "$out"/itest-android-location-*.png
  # Fresh: nothing allowed yet.
  adb uninstall "$pkg" >/dev/null 2>&1 || true
  adb install -r "$apk" | tail -1
  adb shell settings put global heads_up_notifications_enabled 0
  adb shell pm grant "$pkg" android.permission.POST_NOTIFICATIONS
  adb shell cmd location set-location-enabled true
  adb shell appops set com.android.shell android:mock_location allow
  local p
  for p in fused network; do
    adb shell cmd location providers add-test-provider "$p" --supportsSpeed --supportsBearing
    adb shell cmd location providers set-test-provider-enabled "$p" true
  done
  put "${start[@]}"
  ok "emulator at ${start[*]} (GPS and test fused/network providers); $pkg installed fresh"

  local activity
  activity="$(adb shell cmd package resolve-activity --brief "$pkg" | tail -1 | tr -d '\r')"
  ui start -n "$activity" --es sg_open friend-map || fail "the app didn't start"
  ui wait 'Sharing' 120 >/dev/null || fail "no friend map"
  local you; you="$(pin)"
  [ -n "$you" ] || fail "no pin of our own (the demo's You)"
  [ -z "$(requests)" ] || fail "the demo asks for a location before it's allowed: $(requests)"
  service_up && fail "the location service runs before anything is allowed"
  ok "the map is up (the demo's recorded tiles); our pin at $you is the demo's You; no location asked for yet"
  shot before
  # Told again now: the demo made up its You as it started, and core takes
  # no fix older than the one it has (friend_map/mod.rs, fix), so the fix
  # the app first gets must be newer than that.
  feed

  # Sharing with Ada again: asked one step at a time.
  ui tap 'Sharing' >/dev/null; sleep 2
  ui tap 'Ada .*Precise' >/dev/null; sleep 2
  ui tap 'Stop sharing' >/dev/null; sleep 2
  ui tap 'Sharing' >/dev/null; sleep 2
  ui tap 'Share with someone' >/dev/null; sleep 2
  ui tap 'Ada [+]1' >/dev/null; sleep 2
  ui tap 'Precise' >/dev/null; sleep 1
  ui tap 'Share precisely with Ada' >/dev/null
  ui wait 'Your location, while you use the app' 10 >/dev/null || fail "no explanation first"
  shot ask-ours
  ui tap 'Continue' >/dev/null
  ui wait 'While using the app' 10 >/dev/null || fail "Android didn't ask"
  shot ask-android
  ui tap 'While using the app' >/dev/null
  ui wait 'Location in the background' 10 >/dev/null || fail "no background disclosure"
  shot disclosure
  ui tap 'Continue' >/dev/null
  ui wait 'Allow all the time' 15 >/dev/null || fail "no Settings page for all the time"
  shot settings
  ui tap 'Allow all the time' >/dev/null; sleep 1
  adb shell input keyevent KEYCODE_BACK
  ui wait 'Where I am' 10 >/dev/null || fail "not back on the map"
  adb shell dumpsys package "$pkg" | tr -d '\r' | grep -q "ACCESS_BACKGROUND_LOCATION: granted=true" || fail "background location not granted"
  ok "asked in order: ours, Android's while-in-use, the disclosure, Allow all the time (granted)"

  # Our pin goes to the emulator's location: east of the demo's You.
  local here t0
  here="$(pin_moves "$you" 30)" || fail "our pin stayed at the demo's You ($you); requests: $(requests)"
  (( ${here%,*} - ${you%,*} > 60 )) || fail "our pin went to $here, not east of $you"
  # Started now, and in the foreground (with its notification) a moment later.
  t0=$SECONDS
  until [ "$(service_type)" = 00000008 ] && [ "$(notified 'Sharing your location')" -ge 1 ]; do
    (( SECONDS - t0 < 15 )) || fail "no location foreground service with its notification: service $(service_up && echo up || echo down), type $(service_type), notified $(notified 'Sharing your location')"
    sleep 1
  done
  ok "our pin went to the phone's location ($you -> $here); requests: $(requests); the location foreground service is up, with its notification"
  shot pin-phone

  # It follows the phone north (a fix a minute at most, sharing as it is).
  put "${north[@]}"
  local up
  up="$(pin_moves "$here" 90)" || fail "our pin didn't follow the phone north (still $here)"
  (( ${here#*,} - ${up#*,} > 100 )) || fail "our pin went to $up, not north of $here"
  ok "it followed the phone north ($here -> $up)"
  shot pin-moved

  # The app in the background: fixes still come, and the service stays.
  adb shell input keyevent KEYCODE_HOME
  sleep 2
  # (A reading that failed is no delivery: the request is a fix a minute.)
  local before now; before="$(delivered)"
  [ -n "$before" ] || fail "no delivery to the app in dumpsys's history, though the pin moved"
  put "${away[@]}"
  t0=$SECONDS
  until now="$(delivered)"; [ -n "$now" ] && (( now - before > 2000 )); do
    (( SECONDS - t0 < 90 )) || fail "no fix delivered with the app in the background; requests: $(requests)"
    sleep 3
    feed
  done
  local took=$((SECONDS - t0))
  service_up || fail "the location service stopped in the background"
  # Back, telling the phone nothing new: what moves the pin now is the fix
  # it had in the background (the map may take a moment to redraw).
  adb shell am start -n "$activity" >/dev/null 2>&1
  ui wait 'Sharing' 15 >/dev/null || fail "the map isn't there on return"
  local back=""; t0=$SECONDS
  until back="$(pin)"; [ -n "$back" ] && (( ${back%,*} - ${up%,*} > 100 )); do
    (( SECONDS - t0 < 10 )) || fail "the pin is at $back on return, not east of $up: the fix in the background didn't reach the map"
    sleep 2
  done
  ok "in the background a fix came (${took}s) and reached the map ($up -> $back); the service stayed"
  shot background

  # On My Way to a spot about 1.2 km off, then the app in the background
  # while the phone walks there (GPS, every 2 s).
  local w h
  read -r w h < <(adb shell wm size | tr -d '\r' | sed -n 's/.*: \([0-9]*\)x\([0-9]*\)/\1 \2/p' | tail -1)
  adb shell input swipe $((w / 5)) $((h / 4)) $((w / 5)) $((h / 4)) 1200
  local card
  card="$(label_at '^-?[0-9]+[.][0-9]+, -?[0-9]+[.][0-9]+$' 2)"
  [ -n "$card" ] || fail "no card for the spot pressed"
  local to_lat="${card%%,*}" to_lon="${card##*, }"
  ui tap 'On My Way Here' >/dev/null; sleep 2
  # More people than the list has room for: she's searched for.
  ui tap '[(]text field[)]' >/dev/null; sleep 1
  adb shell input text Ada; sleep 2
  ui tap 'Ada [+]1' >/dev/null; sleep 1
  ui tap 'Start' >/dev/null
  ui wait 'On my way to a spot on the map' 10 >/dev/null || fail "the trip didn't start"
  local trip; trip="$(label_at '^On my way to a spot' 2)"
  [[ "$(requests)" == *gps* ]] || fail "a trip doesn't use GPS: $(requests)"
  ok "trip to $to_lat, $to_lon: \"$trip\"; requests: $(requests)"
  shot trip
  adb shell input keyevent KEYCODE_HOME
  sleep 2
  local i n=12
  for i in $(seq 1 $n); do
    put "$(awk -v i=$i -v n=$n -v a="${away[0]}" -v b="$to_lat" 'BEGIN{printf "%.6f", a + i*(b-a)/n}')" \
        "$(awk -v i=$i -v n=$n -v a="${away[1]}" -v b="$to_lon" 'BEGIN{printf "%.6f", a + i*(b-a)/n}')"
    sleep 2
  done
  t0=$SECONDS
  until [ "$(notified "You've arrived")" -ge 1 ]; do
    (( SECONDS - t0 < 60 )) || fail "no \"You've arrived\" with the app in the background"
    sleep 3
    feed
  done
  adb shell cmd statusbar expand-notifications; sleep 2
  shot arrived
  adb shell cmd statusbar collapse
  ok "\"You've arrived\" came with the app in the background"

  # Off: the service and every request stop.
  adb shell am start -n "$activity" >/dev/null 2>&1
  ui wait 'Sharing' 15 >/dev/null || fail "the map isn't there on return"
  ui tap 'Sharing' >/dev/null; sleep 2
  ui tap 'Turn Off the Friend Map' >/dev/null
  ui wait 'See where your friends are' 10 >/dev/null || fail "the map didn't turn off"
  t0=$SECONDS
  while service_up || [ -n "$(requests)" ]; do
    (( SECONDS - t0 < 20 )) || fail "still running with the map off: service $(service_up && echo up || echo down), requests $(requests)"
    sleep 2
  done
  [ "$(notified 'Sharing your location')" = 0 ] || fail "\"Sharing your location\" is still shown"
  ok "the map off: no service, no notification, no location requests"
  shot off

  # Updated by itself while sharing (AutoUpdate.kt): the new version starts
  # the service again before Dart has said a word, and if sharing ended
  # meanwhile (here: the map is off), Dart's first word, "off", stops it.
  # As if this version had been noted before installing itself: the note
  # in its preferences, then the same APK installed over it.
  local code prefs
  code="$(adb shell dumpsys package "$pkg" | tr -d '\r' | sed -n 's/.*versionCode=\([0-9]*\).*/\1/p' | head -1)"
  prefs="$(adb exec-out run-as "$pkg" cat shared_prefs/updates.xml 2>/dev/null || true)"
  case "$prefs" in *'</map>'*) ;; *) prefs="<?xml version='1.0' encoding='utf-8' standalone='yes' ?>"$'\n<map>\n</map>' ;; esac
  printf '%s\n' "$prefs" \
    | awk -v c="$code" '/name="location_for_code"/ { next } /<\/map>/ { print "    <long name=\"location_for_code\" value=\"" c "\" />" } { print }' \
    | adb exec-in "run-as $pkg sh -c 'mkdir -p shared_prefs; cat > shared_prefs/updates.xml'"
  adb install -r "$apk" | tail -1
  t0=$SECONDS
  until service_up; do
    (( SECONDS - t0 < 20 )) || fail "after the update the service didn't start again (AutoUpdate.kt, replaced)"
    sleep 0.5
  done
  # The demo starts only once a frame is drawn (main.dart, afterFrame),
  # which a start without a window never has, so it's opened here; an
  # account's _resume doesn't wait. Its friend map's first word is "off",
  # with the map off as here (or, in a demo started afresh, location not
  # allowed yet), and with "off" already Location.kt's own mode.
  adb shell am start -n "$activity" >/dev/null 2>&1
  t0=$SECONDS
  while service_up; do
    (( SECONDS - t0 < 30 )) || fail "the service the update started again stays, with the map off"
    sleep 1
  done
  [ "$(notified 'Sharing your location')" = 0 ] || fail "\"Sharing your location\" is still shown after the update"
  ok "updated by itself with the map off since: the service it started again stopped ($((SECONDS - t0))s)"
  echo "✓ location on Android"
}

plat="${1:-}"; shift || true
case "$plat" in
  ios) ios "$@" ;;
  android) android "$@" ;;
  *) sed -n '2,30p' "$0" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac
