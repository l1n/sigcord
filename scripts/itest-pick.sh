#!/usr/bin/env bash
# The system's photo picker, for an on-device Flutter test that opened it
# (./dev itest; scripts/itest.sh runs this when the test prints the line):
#
#   scripts/itest-pick.sh ios|android DEVICE media        ("SGITEST media")
#       a picture (JPEG) and a video (MP4, 4 s, silent) put in the
#       simulator's Photos or the emulator's MediaStore, the newest there;
#       then sg-itest-media in the app's temp folder says they're in
#   scripts/itest-pick.sh ios|android DEVICE pick photo|video   ("SGITEST pick photo")
#       the newest picture or video chosen in the picker showing
#
# Flutter's tests run inside the app and can't reach the picker, another
# process's UI: on iOS XCUITest picks (ios/DeviceUITests/PickUITests.swift),
# on Android uiautomator (scripts/ui.sh). DEVICE: the simulator's UDID or
# adb's serial (emulators only).
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=env.sh
source "$root/scripts/env.sh"
plat="${1:?usage: itest-pick.sh ios|android DEVICE media|pick photo|video}"
device="${2:?no device}"
verb="${3:?media or pick}"
work="$root/build/itest-pick"
logs="$root/build/logs"
mkdir -p "$work" "$logs"

# The picture: an owl on a blue ground, as a camera's JPEG (no alpha); the
# video: the demo's own clip.
media_files() {
  local png="$work/owl-480.png"
  sips -z 480 480 "$root/assets/twemoji/72x72/1f989.png" --out "$png" >/dev/null
  sips --padToHeightWidth 720 720 --padColor 2E5C8A -s format jpeg -s formatOptions 90 "$png" --out "$work/sg-itest-owl.jpg" >/dev/null
  /bin/cp "$root/crates/guild-core/assets/demo/owl-flight.mp4" "$work/sg-itest-owl.mp4"
  # Taken now, as a phone's new clip: the pickers sort by when a video was
  # taken, which is the MP4's own creation time (moov's mvhd, tkhd, mdhd).
  python3 -I - "$work/sg-itest-owl.mp4" <<'PY'
import struct, sys, time
p = sys.argv[1]
b = bytearray(open(p, "rb").read())
now = int(time.time()) + 2082844800  # seconds since 1904
m = b.find(b"moov")
end = m - 4 + struct.unpack(">I", b[m - 4:m])[0]
for box in (b"mvhd", b"tkhd", b"mdhd"):
    i = b.find(box, m, end)
    while i >= 0:
        struct.pack_into(">II" if b[i + 4] == 0 else ">QQ", b, i + 8, now, now)
        i = b.find(box, i + 4, end)
open(p, "wb").write(b)
PY
}

case "$plat:$verb" in
  ios:media)
    media_files
    xcrun simctl addmedia "$device" "$work/sg-itest-owl.jpg" "$work/sg-itest-owl.mp4"
    # Done: the test waits for this file (media_pick_test.dart, putMedia).
    touch "$(xcrun simctl get_app_container "$device" app.sigcord data)/tmp/sg-itest-media"
    echo "added sg-itest-owl.jpg and sg-itest-owl.mp4 to Photos on $device" ;;
  android:media)
    [[ "$device" == emulator-* ]] || { echo "emulators only, not $device" >&2; exit 2; }
    media_files
    adb() { "$SG_ADB" -s "$device" "$@"; }
    adb push "$work/sg-itest-owl.jpg" /sdcard/Pictures/sg-itest-owl.jpg >/dev/null
    adb push "$work/sg-itest-owl.mp4" /sdcard/Movies/sg-itest-owl.mp4 >/dev/null
    # Newest in the picker, then into MediaStore.
    adb shell touch /sdcard/Pictures/sg-itest-owl.jpg /sdcard/Movies/sg-itest-owl.mp4
    for f in Pictures/sg-itest-owl.jpg Movies/sg-itest-owl.mp4; do
      adb shell am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE -d "file:///sdcard/$f" >/dev/null
    done
    for t in images video; do
      for _ in $(seq 1 20); do
        adb shell content query --uri "content://media/external/$t/media" --projection _display_name 2>/dev/null | grep -q sg-itest-owl && break
        sleep 0.5
      done
    done
    # In its temp folder; the debug build's package is the old one unless
    # SG_APP_ID says otherwise (app/build.gradle).
    adb shell run-as "${SG_APP_ID:-org.signalguilds.signal_guilds}" touch code_cache/sg-itest-media
    echo "pushed sg-itest-owl.jpg and sg-itest-owl.mp4 to $device's MediaStore" ;;
  ios:pick)
    what="${4:?photo or video}"
    log="$logs/itest-pick-ios.log"
    (cd "$root/mobile/app/ios/DeviceUITests" && TEST_RUNNER_SG_PICK="$what" xcodebuild -project DeviceUITests.xcodeproj -scheme DeviceUITests \
       -destination "id=$device" -derivedDataPath "$root/build/device-uitests" test -only-testing:DeviceUITests/PickUITests/testPick) > "$log" 2>&1 ||
      { echo "✗ the $what wasn't picked (see $log)" >&2; grep -E "error: -\[|SGPICK" "$log" | cut -c1-300 >&2; exit 1; }
    grep SGPICK "$log" | cut -c1-200 || true
    echo "picked the newest $what" ;;
  android:pick)
    what="${4:?photo or video}"
    ui() { "$root/scripts/ui.sh" "$device" "$@"; }
    # Google's photo picker: "Photo taken on …" / "Video taken on …", newest first.
    label="Photo taken"
    [ "$what" = video ] && label="Video taken"
    # None: say what shows, and close the picker, so the next test starts clean.
    ui wait "$label" 60 >/dev/null || {
      echo "✗ no photo picker with a $what on $device:" >&2
      ui dump >&2
      "$SG_ADB" -s "$device" shell input keyevent KEYCODE_BACK
      exit 1
    }
    sleep 1
    ui tap "$label"
    echo "picked the newest $what" ;;
  *) sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac
