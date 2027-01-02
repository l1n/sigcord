#!/usr/bin/env bash
# A chat notification's Mark As Read and Reply, pressed in the system's own UI
# on the demo, with the app in the background and after the system killed
# it; and one that goes by itself as its chat is read on another device
# (./dev itest ios notify, ./dev itest android notify):
#
#   ios [TEST...]      on a simulator of its own ("sigcord notify", made on the first
#                      run from SG_SIM_DEVICE's type and SG_SIM_RUNTIME, and erased
#                      before each run, so notifications start allowed-to-ask and
#                      empty), by the XCUITest bundle in mobile/app/ios/NotifyUITests,
#                      which drives SpringBoard. TEST: its test names, e.g.
#                      testReplyAfterTerminated (default: all of them)
#   android [TEST...]  on emulator 1 (sg_pixel; SG_EMU=2: 2), started and stopped as ./dev itest
#                      does, through adb and uiautomator: the app is killed as Android
#                      kills a background app (am kill), then Reply or Mark As Read is
#                      pressed in the notification shade. TEST: away, wait, profile or
#                      killed (default: all)
#
# The app is a debug (iOS) or profile (Android) build with SG_AUTODEMO, opened
# with SG_OPEN=notify-actions (#announcements open, so #general notifies),
# notify-fail (the next text fails) or notify-away (the demo's phone reads
# Family, again and again: lib/notify_away_demo.dart) or notify-wait (it reads
# some messages within the seconds they wait) or notify-profile (a notification
# profile lets one chat through and not another). Screenshots: build/out/itest-<platform>-notify-*.png.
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
  # A simulator just erased works for minutes after it has "booted". An app
  # in the background gets no time at all then, misses the end of the
  # background task Flutter's debug engine holds, and is ended by iOS.
  local t0=$SECONDS
  until [ "$(sysctl -n vm.loadavg | awk '{ print int($2) }')" -lt $(( $(sysctl -n hw.ncpu) * 5 )) ]; do
    (( SECONDS - t0 < 1200 )) || { echo "✗ the Mac is still too busy for this after 20 min (load $(sysctl -n vm.loadavg)): run it again later"; exit 1; }
    sleep 5
  done
  echo "  settled after $((SECONDS - t0))s"
  xcrun simctl install "$udid" "$app/build/ios/iphonesimulator/Runner.app"
  local only=()
  for t in "$@"; do only+=("-only-testing:NotifyUITests/NotifyUITests/$t"); done
  local log="$logs/notify-ios.log" rc=0 since crashed
  since="$(date +%s)"
  echo "… XCUITest on \"$name\" ($udid; log: $log)"
  # Quiet: the app asks for notifications without sound (SG_NOTIFY_QUIET),
  # so the simulator doesn't beep through the Mac's speakers.
  (cd "$app/ios/NotifyUITests" && TEST_RUNNER_SG_SHOTS="$out" TEST_RUNNER_SG_NOTIFY_QUIET=1 xcodebuild -project NotifyUITests.xcodeproj -scheme NotifyUITests \
     -destination "id=$udid" -derivedDataPath "$root/build/notify-uitests" test ${only[@]+"${only[@]}"}) > "$log" 2>&1 || rc=$?
  grep -E "^Test Case .*(passed|failed)|error: -\[|SGNOTIFY|SGITEST shot" "$log" | sed -e 's/^SGITEST shot /  shot /' -e 's/^/  /' || true
  # The tests open the app again if it's gone in the background, whatever
  # ended it: so how often, and a crash fails the run though they passed.
  echo "  gone in the background and opened again: $(grep -c 'SGNOTIFY the app was ended' "$log" || true) times; suspended there: $(grep -c 'SGNOTIFY the app was suspended' "$log" || true)"
  crashed="$(crashes "$udid" "$since")"
  [ -z "$crashed" ] || { echo "✗ the app crashed:"; echo "$crashed"; rc=1; }
  [ $rc -eq 0 ] || { echo "✗ notifications on iOS (see $log)"; exit 1; }
  echo "✓ notifications on iOS"
}

# crashes UDID SINCE: our app's crash reports from that simulator, for
# crashes from SINCE (epoch seconds) on. macOS writes one some 20 s after
# the crash. iOS ending the app for its background time leaves none.
crashes() {
  python3 -I - "$1" "$2" <<'EOF'
import datetime, glob, json, os, sys, time
udid, since = sys.argv[1], float(sys.argv[2])
end, seen = time.time() + 45, {}
while time.time() < end and not any(seen.values()):
    for path in glob.glob(os.path.expanduser("~/Library/Logs/DiagnosticReports/*.ips")):
        try:
            if path in seen or os.path.getmtime(path) < since:
                continue
            head, body = open(path, errors="replace").read().split("\n", 1)
            if json.loads(head).get("bundleID") != "app.sigcord":
                seen[path] = None
                continue
            body = json.loads(body)
            at = datetime.datetime.strptime(body["captureTime"], "%Y-%m-%d %H:%M:%S.%f %z").timestamp()
        except (OSError, ValueError, KeyError):
            continue  # still being written: next time round
        why = body.get("termination", {}).get("indicator") or body.get("exception", {}).get("type")
        ours = udid in body.get("procPath", "") and at >= since
        seen[path] = f"{path}: {why} at {body['captureTime']}" if ours else None
    time.sleep(3)
print("\n".join(v for v in seen.values() if v))
EOF
}

# Android: adb on that emulator only, and uiautomator through scripts/ui.sh.
# Emulator 1 is the integrator's: agents run with SG_EMU=2.
case "${SG_EMU:-1}" in 1) emu=1 serial=emulator-5554 ;; 2) emu=2 serial=emulator-5556 ;; *) echo "SG_EMU is 1 or 2" >&2; exit 2 ;; esac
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
  ui start -n "$activity" --es sg_open "$1" || fail "the app didn't start"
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

# Wait at most $1 s for the press to be done: the app's own word (PressHold.kt)
# that Dart answered it, so the read is saved and told or the reply has gone.
# Logcat is cleared just before the press, so only that one counts.
press_done() {
  local t0=$SECONDS line
  until line="$(adb logcat -d | grep -oE 'SGNotify: press [0-9]+ (done|let go.*)' | tail -1)"; [ -n "$line" ]; do
    (( SECONDS - t0 < $1 )) || fail "the press wasn't done in $1 s"
    sleep 1
  done
  [[ "$line" =~ press\ [0-9]+\ done ]] || fail "${line#SGNotify: }"
  echo "  $(adb logcat -d | grep -oE 'press [0-9]+ held by .*' | tail -1); done in $((SECONDS - t0))s"
}

# Back in the app: the channel list's unread count for channel $1 (0: none shown).
unread_in_list() {
  ui start -n "$activity" || fail "the app didn't start"
  ui wait 'Open navigation menu' 30 >/dev/null || fail "the app didn't come back"
  ui tap 'Open navigation menu' >/dev/null
  local row
  # As a screen reader says it: "memes, 4 unread messages, text channel".
  ui wait "$1, " 10 >/dev/null || fail "no row for #$1"
  row="$(ui dump | grep -E $'\t'"$1, " | head -1 | cut -f2)"
  [ -n "$row" ] || fail "no row for #$1"
  echo "  #$1 in the list: $row" >&2
  local n=0; [[ ! "$row" =~ ([0-9]+)\ (unread\ message|mention) ]] || n="${BASH_REMATCH[1]}"
  echo "$n"
}

# Our notifications, from Android's own list, not the app's word, a line
# each: "ID loudly|quietly N TEXT". N: how many messages it lists (0: not a
# conversation); TEXT: the newest; quietly: posted to alert only if new
# (FLAG_ONLY_ALERT_ONCE).
posted() {
  adb shell dumpsys notification --noredact | tr -d '\r' | awk -v pkg="$pkg" '
    function tell() { if (ours && !seen[id]++) print id, how, n, text }
    /^ *NotificationRecord\(/ { tell(); ours = index($0, "pkg=" pkg " "); n = 0; text = ""; id = $0; sub(/.* id=/, "", id); sub(/ .*/, "", id) }
    ours && /^ *flags=0x/ { how = /[89a-f]$/ ? "quietly" : "loudly" }
    ours && /^ *android\.messages=/ { n = $0; sub(/.*\(/, "", n); sub(/\).*/, "", n) }
    ours && /^ *android\.text=/ { text = $0; sub(/^[^(]*\(/, "", text); sub(/\)$/, "", text) }
    END { tell() }'
}

# Wait at most $1 s until a line of posted matches $2 (up) or none does
# (gone), and print it. The demo's other chats always have some up, so an
# empty list is one that couldn't be read, not one that's gone.
till() {
  local t0=$SECONDS all at
  while true; do
    all="$(posted)"
    at="$(grep -E -m1 "$2" <<< "$all" || true)"
    case "$3" in up) [ -z "$at" ] || { echo "$at"; return 0; } ;; gone) [ -z "$all" ] || [ -n "$at" ] || return 0 ;; esac
    (( SECONDS - t0 < $1 )) || return 1
    sleep 1
  done
}

# A chat read on another device, the app in the background: its notification
# says what's left, then goes; so does one the app's last run would have left
# up. The rounds repeat, so a step missed on a slow machine comes again.
away() {
  echo "… a chat read on another device"
  open_app notify-away
  local whole part
  whole="$(till 120 'ly 2 or lunch' up)" || fail "Family's notification never came"
  till 120 'left from before' up >/dev/null || fail "the last run's isn't up"
  echo "  up: $whole"
  adb shell cmd statusbar expand-notifications; sleep 1; shot away-up; adb shell cmd statusbar collapse
  part="$(till 120 'ly 1 or lunch' up)" || fail "it never said what's left"
  echo "  read in part: $part"
  [ "${part%% *}" = "${whole%% *}" ] || fail "another notification, not the same one"
  [[ "$whole" = *" loudly "* && "$part" = *" quietly "* ]] || fail "what's left alerted again"
  till 120 'or lunch' gone || fail "still up, its chat read"
  till 30 'left from before' gone || fail "the last run's is still up, its chat read"
  adb shell cmd statusbar expand-notifications; sleep 1; shot away-gone; adb shell cmd statusbar collapse
  echo "✓ gone once read elsewhere; still up: $(posted | wc -l | tr -d ' ')"
  adb shell am force-stop "$pkg"
}

# With another device in use a message waits: read there meanwhile, Android
# is never even asked to post it (its event log says every time it is);
# not read, it comes, after five seconds. The phone is kept awake for it.
waits() {
  echo "… messages waiting for another device"
  adb logcat -b all -c
  open_app notify-wait
  local t0=$SECONDS log awake=""
  until log="$(adb logcat -b main -b events -d | tr -d '\r' | grep -E 'SGWAIT|notification_enqueue' || true)"; grep -qE 'slow 3 up|FAILED' <<< "$log"; do
    (( SECONDS - t0 < 240 )) || fail "three rounds didn't end in time"
    [ -n "$awake" ] || awake="$(adb shell dumpsys power | grep -m1 'PARTIAL_WAKE_LOCK.*sigcord:notification' || true)"
    sleep 1
  done
  grep -E 'SGWAIT' <<< "$log" | sed 's/.*SGWAIT/  /'
  ! grep -q FAILED <<< "$log" || fail "a message came when it shouldn't"
  awk '
    /SGWAIT quick .* sent/ { id = $0; sub(/.*\(/, "", id); sub(/\).*/, "", id); on = 1; n = 0 }
    /notification_enqueue/ && on && index($0, "," id ",") { n++ }
    /SGWAIT quick .* over$/ { rounds++; if (n) bad = 1; on = 0 }
    /SGWAIT slow .* sent/ { on = 1; n = 0 }
    /SGWAIT slow .* up/ { if (n != 1) { print "slow posted " n " times"; bad = 1 } on = 0 }
    END { print "  read in time, never posted: " rounds+0; exit bad || !rounds }' <<< "$log" || fail "Android's event log says otherwise"
  [ -n "$awake" ] || fail "no wake lock was held while one waited"
  adb shell am force-stop "$pkg"
  echo "✓ read elsewhere in time: never posted; not read: up after its wait"
}

# With a notification profile on, a chat that's not in it is never even
# posted (Android's event log), one that is comes; and with it off again the
# first one's next message comes, without the one held back.
profile() {
  echo "… a notification profile on"
  adb logcat -b all -c
  open_app notify-profile
  local t0=$SECONDS log shown=""
  until log="$(adb logcat -b main -b events -d | tr -d '\r' | grep -E 'SGPROFILE|notification_enqueue' || true)"; grep -qE '2 over|FAILED' <<< "$log"; do
    (( SECONDS - t0 < 240 )) || fail "two rounds didn't end in time"
    # Book Club's is up and Family's isn't, for the screenshot.
    if [ -z "$shown" ] && grep -q 'SGPROFILE 1 on' <<< "$log" && [ -n "$(till 5 'loud 1' up)" ]; then
      adb shell cmd statusbar expand-notifications; sleep 1; shot profile-on; adb shell cmd statusbar collapse
      shown=1
    fi
    sleep 1
  done
  grep -E 'SGPROFILE' <<< "$log" | sed 's/.*SGPROFILE/  /'
  ! grep -q FAILED <<< "$log" || fail "it held back the wrong ones"
  awk '
    /SGPROFILE .* on/ { f = b = $0; sub(/.*family /, "", f); sub(/,.*/, "", f); sub(/.*books /, "", b); sub(/\).*/, "", b); on = 1; quiet = loud = after = 0 }
    /notification_enqueue/ && f != "" { if (index($0, "," f ",")) { if (on) quiet++; else after++ } if (on && index($0, "," b ",")) loud++ }
    /SGPROFILE .* off/ { on = 0 }
    /SGPROFILE .* over/ { rounds++; if (quiet || !loud || !after) { print "  held back " quiet " posted, let through " loud ", after " after; bad = 1 } }
    END { print "  rounds, held back never posted: " rounds+0; exit bad || !rounds }' <<< "$log" || fail "Android's event log says otherwise"
  [ -n "$shown" ] || fail "Book Club's was never seen up"
  adb shell am force-stop "$pkg"
  echo "✓ silent while it was on, but for the chat it lets through"
}

# However the run went, nothing of it stays for the emulator's next use: the
# app goes, its notifications with it (a failed test leaves both up), and
# heads-up notifications are as they were.
tidy() {
  adb shell cmd statusbar collapse || true
  adb uninstall "$pkg" >/dev/null 2>&1 || true
  case "$heads_up" in
    0|1) adb shell settings put global heads_up_notifications_enabled "$heads_up" || true ;;
    *) adb shell settings delete global heads_up_notifications_enabled >/dev/null || true ;;
  esac
  [ -z "$started" ] || "$root/scripts/emu.sh" "$emu" stop
}

android() {
  local tests="${*:-away wait profile killed}"
  local apk="$out/sigcord-notify.apk"
  if [ -z "${SG_NOTIFY_REUSE:-}" ]; then
    "$root/scripts/mobile.sh" android-lib
    run "APK (profile, SG_AUTODEMO)" "$logs/notify-android-build.log" \
      bash -c "cd '$app' && flutter build apk --profile --flavor direct --split-per-abi --target-platform android-arm64 --dart-define=SG_AUTODEMO=true"
    /bin/cp -c "$app/build/app/outputs/flutter-apk/app-arm64-v8a-direct-profile.apk" "$apk"
  fi
  started=""
  if ! "$SG_ADB" devices | grep -q "^$serial[[:space:]]"; then
    "$root/scripts/emu.sh" "$emu" start
    started=1
  fi
  heads_up="$(adb shell settings get global heads_up_notifications_enabled | tr -d '\r')"
  trap tidy EXIT
  # A clean install: notifications allowed, no heads-up over the screen.
  adb uninstall "$pkg" >/dev/null 2>&1 || true
  adb install "$apk" | tail -1
  adb shell pm grant "$pkg" android.permission.POST_NOTIFICATIONS
  adb shell settings put global heads_up_notifications_enabled 0
  activity="$(adb shell cmd package resolve-activity --brief "$pkg" | tail -1 | tr -d '\r')"

  case " $tests " in *" away "*) away ;; esac
  case " $tests " in *" wait "*) waits ;; esac
  case " $tests " in *" profile "*) profile ;; esac
  case " $tests " in *" killed "*) ;; *) return 0 ;; esac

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
  adb logcat -c
  ui tap 'Send$' >/dev/null || fail "no Send in the reply field"
  local t0=$SECONDS
  until alive; do (( SECONDS - t0 < 10 )) || fail "Android didn't start the app for the press"; sleep 1; done
  echo "  started for the press"
  press_done 90
  shot killed-reply-after
  ! ui dump | grep -q 'send your reply' || fail "the reply failed"
  adb shell cmd statusbar collapse
  # The new world opened #general in the background, where it wasn't read
  # (GuildStore.inFront): it opens at its NEW line, the reply further down.
  ui start -n "$activity" || fail "the app didn't start"
  ui wait 'Anything goes' 30 >/dev/null || fail "#general didn't open"
  ui tap 'Jump To Present' >/dev/null 2>&1 || true
  ui wait "$text" 30 >/dev/null || fail "the reply isn't in #general"
  shot killed-reply-in-chat
  echo "✓ the reply went, after a kill"

  echo "… Mark As Read after Android killed the app"
  open_app notify-actions
  shade '#memes'
  adb shell cmd statusbar collapse
  kill_app
  shade '#memes'
  shot killed-shade-memes
  adb logcat -c
  tap_in '#memes · Night Owls$' '^Mark As Read$'
  t0=$SECONDS
  until alive; do (( SECONDS - t0 < 10 )) || fail "Android didn't start the app for the press"; sleep 1; done
  press_done 90
  adb shell cmd statusbar collapse
  local n; n="$(unread_in_list memes)"
  shot killed-read-list
  [ "$n" -le 1 ] || fail "#memes still has $n unread"
  echo "✓ Mark As Read read the chat, after a kill"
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
