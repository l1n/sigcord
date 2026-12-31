#!/usr/bin/env bash
# Google Play's listing pictures (docs/release/play-listing/), made again from
# the brand kit and the demo:
#
#   ./dev listing graphics       icon-512.png (512×512, from
#                                assets/brand/sigcord-icon.svg) and
#                                feature-graphic.png (1024×500, the logo)
#   ./dev listing screenshots [STATE...]
#                                phone screenshots of Google Play's build (play
#                                flavour, profile, SG_AUTODEMO) on emulator 1, at
#                                1080×1920 (9:16), as screenshots/<n>-<state>.png
#
# Play wants 24-bit PNGs (no alpha) or JPEGs; ffmpeg drops the alpha. STATE is
# one of home.dart's SG_OPEN screens (default: a set that shows servers,
# channels, threads, members, voice and the friend map); "chat" is the demo as
# it opens. The emulator's screen is set to 1080×1920 and its status bar to
# Android's demo mode (12:00, full signal and battery, no notifications) for
# the run, and put back after. Needs resvg and ffmpeg on PATH:
#   nix shell nixpkgs#resvg nixpkgs#ffmpeg -c ./dev listing graphics
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=env.sh
source "$root/scripts/env.sh"
dest="$root/docs/release/play-listing"
work="$root/build/play-listing"
logs="$root/build/logs"
app="$root/mobile/app"
pkg=com.noblejury.sigcord
serial=emulator-5554
mkdir -p "$work" "$logs"

need() { command -v "$1" >/dev/null || { echo "no $1 on PATH (nix shell nixpkgs#resvg nixpkgs#ffmpeg)" >&2; exit 1; }; }
# flat IN OUT: a 24-bit PNG, no alpha.
flat() { ffmpeg -loglevel error -y -i "$1" -pix_fmt rgb24 "$2"; }

graphics() {
  need resvg; need ffmpeg
  resvg -w 512 -h 512 "$root/assets/brand/sigcord-icon.svg" "$dest/icon-512.png"
  # The logo (mark and wordmark, ink) centred on coral, kept within Play's
  # middle area, where nothing is laid over it.
  local logo; logo="$(sed -e 's/^<svg[^>]*>//' -e 's#</svg>$##' "$root/assets/brand/sigcord-logo.svg")"
  cat > "$work/feature-graphic.svg" <<EOF
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 500" width="1024" height="500">
<rect width="1024" height="500" fill="#E8503A"/>
<g transform="translate(212 175) scale(0.775) translate(-16 -26)">$logo</g>
</svg>
EOF
  resvg -w 1024 -h 500 "$work/feature-graphic.svg" "$work/feature-graphic-rgba.png"
  flat "$work/feature-graphic-rgba.png" "$dest/feature-graphic.png"
  echo "✓ $dest/icon-512.png, $dest/feature-graphic.png"
}

adb() { "$SG_ADB" -s "$serial" "$@"; }
demo_bar() {
  adb shell settings put global sysui_demo_allowed 1
  local b="am broadcast -a com.android.systemui.demo -e command"
  adb shell "$b enter" >/dev/null
  # "fully": no "!" for a network without internet (the emulator has none).
  adb shell "$b network -e fully true" >/dev/null
  adb shell "$b clock -e hhmm 1200" >/dev/null
  adb shell "$b battery -e level 100 -e plugged false" >/dev/null
  adb shell "$b network -e wifi show -e level 4" >/dev/null
  adb shell "$b network -e mobile show -e datatype none -e level 4" >/dev/null
  adb shell "$b notifications -e visible false" >/dev/null
}
restore() {
  adb shell "am broadcast -a com.android.systemui.demo -e command exit" >/dev/null 2>&1 || true
  adb shell wm size reset >/dev/null 2>&1 || true
  adb shell settings put global heads_up_notifications_enabled 1 >/dev/null 2>&1 || true
}

screenshots() {
  need ffmpeg
  local states=("$@")
  [ ${#states[@]} -gt 0 ] || states=(drawer chat threads members voice-joined events friend-map discover)
  "$root/scripts/mobile.sh" android-lib
  echo "… APK (play, profile, SG_AUTODEMO) (log: $logs/play-listing-build.log)"
  (cd "$app" && flutter build apk --profile --flavor play --split-per-abi --target-platform android-arm64 \
     --dart-define=SG_AUTODEMO=true) > "$logs/play-listing-build.log" 2>&1 || { tail -20 "$logs/play-listing-build.log"; exit 1; }
  if ! "$SG_ADB" devices | grep -q "^$serial[[:space:]]"; then
    "$root/scripts/emu.sh" 1 start
    trap "restore; '$root/scripts/emu.sh' 1 stop" EXIT
  else
    trap restore EXIT
  fi
  adb uninstall "$pkg" >/dev/null 2>&1 || true
  adb install "$app/build/app/outputs/flutter-apk/app-arm64-v8a-play-profile.apk" | tail -1
  adb shell pm grant "$pkg" android.permission.POST_NOTIFICATIONS
  adb shell settings put global heads_up_notifications_enabled 0
  adb shell wm size 1080x1920
  demo_bar
  local activity n=0 s
  activity="$(adb shell cmd package resolve-activity --brief "$pkg" | tail -1 | tr -d '\r')"
  rm -f "$dest"/screenshots/*.png
  mkdir -p "$dest/screenshots"
  for s in "${states[@]}"; do
    n=$((n + 1))
    adb shell am force-stop "$pkg"
    if [ "$s" = chat ]; then
      adb shell am start -W -n "$activity" >/dev/null
    else
      adb shell am start -W -n "$activity" --es sg_open "$s" >/dev/null
    fi
    # The demo fills in, then home.dart opens the screen (some wait up to
    # 20 s for the demo's posts or a call) and it settles.
    if [ "$s" = chat ]; then "$root/scripts/ui.sh" "$serial" wait general 90 >/dev/null || true; fi
    sleep "${SG_LISTING_WAIT:-25}"
    adb exec-out screencap -p > "$work/raw-$s.png"
    flat "$work/raw-$s.png" "$dest/screenshots/$n-$s.png"
    echo "  $dest/screenshots/$n-$s.png"
  done
  adb shell am force-stop "$pkg"
  echo "✓ ${#states[@]} screenshots"
}

cmd="${1:-}"; shift || true
case "$cmd" in
  graphics) graphics ;;
  screenshots) screenshots "$@" ;;
  *) sed -n '2,19p' "$0" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac
