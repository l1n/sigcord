#!/usr/bin/env bash
# Android's in-app update for real, on emulator 1 (sg_pixel; SG_EMU=2: 2) and the demo
# (./dev itest android update): build A installed, newer builds posted in the
# demo's update group (mobile/app/lib/update_demo.dart), and Android's own
# screens driven with adb and uiautomator, as scripts/notify-itest.sh does.
#
#   refused before Android is asked, by itself with Install updates
#     automatically on (the default: checked as soon as it's posted; the
#     banner says why; no install session, the version unchanged): B signed
#     with another key (a throwaway key made in build/update-itest/ each run),
#     another app's APK (same key, newer), and A posted as a newer version
#     than it is
#   not offered: posts naming a versionCode at or below the installed one
#   installed, the setting off: the banner and the notification, Install, the
#     download and the checks, "Install unknown apps" allowed in Settings,
#     Cancel on Android's question (and Install again from the notification),
#     then Update: Android ends the app, B says "sigcord updated to 1.0.1" in
#     a notification whose tap opens it, with its data (a file in its private
#     storage, its update settings) and its first install time
#   installed by itself (docs/design/updates.md, Installing by itself): C
#     (1.0.2) offered to B, which its own install session installed, with the
#     setting on and Stay connected on: downloaded and checked at once, then
#     nothing while the app stays on screen; once it has left the screen, C
#     installs with no question from Android (no installer window, one install
#     session), says "sigcord updated to 1.0.2", and stays connected again (a
#     new process, its service in the foreground), its data kept
#   not said: an adb install over it (only our own install session's success
#     says it updated)
#   asks anyway: B installed by adb with its updates owned by another
#     installer (--update-ownership; a plain adb install still updates by
#     itself): Android wants the person, so the session is dropped with
#     nothing put in front of the home screen; then as before: the
#     notification and the banner's Install, Android's question, updated
#   refused too: B signed with the app signing key (a throwaway "new release
#     key", made in build/update-itest/ and baked into every build as
#     app-signing-cert.sha256 would be), over A signed with the debug key:
#     that key only ever comes with the move
#   the move (docs/design/updates.md, The move): OLD, the old package
#     (org.signalguilds.signal_guilds, debug key, knowing the new key: the
#     bridge), refuses com.noblejury.sigcord signed with a stranger's key or with its
#     own debug key, and the old package signed with another key, no install
#     session made for any. Offered com.noblejury.sigcord signed with the new key, it
#     shows the move: Install (one install session, for com.noblejury.sigcord,
#     which Android installs beside OLD, signed with the new key), then Open
#     the new sigcord. That's linked first: to OLD's demo account, on a
#     stand-in for Signal of its own (guild-ffi's move_demo.rs), as no test
#     can link a real one. Linked, it asks before it starts; Bring everything
#     over opens OLD, which makes its copy behind a screen of its own and
#     hands it over, and it goes in by itself (the real copy and the real
#     restore). Killed when it has restored and OLD hasn't heard yet (OLD
#     held still), its next start tells OLD, which stops for good: "sigcord
#     moved", after a restart too, its account never opened again, with Open
#     App info (Uninstall) and Open the new sigcord. Then the person's part,
#     by adb: uninstall OLD; the new app still opens
#   the move to the sigcord from Google Play: PLAY, the play flavour (no
#     updater) signed with a key that stands for Google's. A post of it in
#     the group is refused as any stranger's is: Google's key never installs.
#     One signed by a stranger, or an old package that is, is offered nothing
#     in either app. Installed as the Play Store installs, while OLD is open:
#     OLD offers the move with no post in any group; Later puts the banner off
#     for a day (Settings still has it). PLAY's first screen offers it too.
#     PLAY set up already, or linked to another account: OLD says so, and
#     nothing goes. Asked by a stranger (adb's shell), neither app says or
#     does anything. Then the move, with PLAY really killed at each step:
#     linked and not answered (it asks again, and also when Android started
#     it in the background with Stay connected on: nothing opened); while OLD makes the
#     copy (it arrives all the same); and again and again with the copy
#     here, a little later each time, until a start finds it restored: until
#     then it asks again each time, with no copy left, and OLD gives another.
#     Messages sent in OLD before PLAY was linked and between that and the
#     copy are there once. The recovery key is in no file of either, nor in
#     the log. OLD stops, PLAY offers to uninstall it, no install session
#     made. PLAY uninstalled: OLD can be used again
#
# A, B and C are profile builds of the direct flavour with SG_AUTODEMO,
# versionCodes 2001 (1.0.0), 2002 (1.0.1) and 2003 (1.0.2), signed with the same debug key
# as every debug and profile build; OLD is A built as the old package
# (SG_APP_ID); PLAY is the play flavour without SG_AUTODEMO, as people
# first open it. Its key is trusted through a line of the manifest that only
# debug and profile builds have (app/build.gradle's SG_TEST_PLAY_SIGNER_SHA256:
# a release build with it set doesn't build). Profile, as for
# the notification tests: debuggable, so `run-as` can hand the demo its APKs
# and `sg_open` reaches it; a release build differs in R8 and in not being
# debuggable. Screenshots: build/out/itest-android-update-*.png. Logs:
# build/logs/update-android*.log. SG_UPDATE_REUSE=1 skips the builds and takes
# the last ones (build/update-itest/). SG_UPDATE_ONLY=play runs only the move
# to the sigcord from Google Play.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=env.sh
source "$root/scripts/env.sh"
app="$root/mobile/app"
out="$root/build/out"
logs="$root/build/logs"
work="$root/build/update-itest"
mkdir -p "$out" "$logs" "$work"
# sigcord's package, and the old one (the bridge's), which moves to it.
new_pkg=com.noblejury.sigcord
old_pkg=org.signalguilds.signal_guilds
# The app under test: the new package, then the old one for the move.
pkg=$new_pkg
# Emulator 1 is the integrator's: agents run with SG_EMU=2.
case "${SG_EMU:-1}" in 1) emu=1 serial=emulator-5554 ;; 2) emu=2 serial=emulator-5556 ;; *) echo "SG_EMU is 1 or 2" >&2; exit 2 ;; esac
rm -f "$out"/itest-android-update-*.png

[ "${1:-android}" = android ] || { echo "updates install only on Android: ./dev itest android update" >&2; exit 2; }

# run LABEL LOG CMD...: CMD into LOG, saying how it went.
run() {
  local label="$1" log="$2" t0=$SECONDS; shift 2
  echo "… $label (log: $log)"
  if "$@" > "$log" 2>&1; then echo "✓ $label ($((SECONDS - t0))s)"; return 0; fi
  echo "✗ $label ($((SECONDS - t0))s). From $log:"
  grep -E 'error:|Error:|FAILURE|BUILD FAILED|failed' "$log" | tail -20 || tail -20 "$log"
  return 1
}

bt="$(ls -d "$ANDROID_HOME"/build-tools/*/ | sort -V | tail -1)"
jhome="${JAVA_HOME:-/Applications/Android Studio.app/Contents/jbr/Contents/Home}"
apksigner() { "$jhome/bin/java" -jar "${bt}lib/apksigner.jar" "$@"; }
# The key every build is signed with (Gradle's debug key: see DESIGN.md, Updates).
debug_ks=(--ks "$HOME/.android/debug.keystore" --ks-pass pass:android --ks-key-alias androiddebugkey)

# build N NAME FILE [APP_ID]: a profile APK with build number N (versionCode
# 2000 + N), knowing the throwaway new key as the app signing key, of
# APP_ID's package (default com.noblejury.sigcord).
build() {
  local id="${4:-$new_pkg}"
  run "APK $2 ($((2000 + $1)); profile, SG_AUTODEMO, $id)" "$logs/update-android-build-$1-$id.log" \
    env SG_APP_SIGNER_SHA256="$new_fp" SG_TEST_PLAY_SIGNER_SHA256="$play_fp" SG_APP_ID="$id" bash -c "cd '$app' && flutter build apk --profile --flavor direct --split-per-abi \
      --target-platform android-arm64 --build-number $1 --build-name $2 --dart-define=SG_AUTODEMO=true"
  /bin/cp -c "$app/build/app/outputs/flutter-apk/app-arm64-v8a-direct-profile.apk" "$work/$3"
}

# Google Play's build as PLAY (see above), signed with the stand-in key.
build_play() {
  run "APK 1.0.1 (2002; profile, the play flavour)" "$logs/update-android-build-play.log" \
    env -u SG_APP_ID -u SG_TEST_PLAY_SIGNER_SHA256 bash -c "cd '$app' && flutter build apk --profile --flavor play --split-per-abi \
      --target-platform android-arm64 --build-number 2 --build-name 1.0.1"
  apksigner sign --ks "$work/play-key.jks" --ks-pass pass:sgitest --ks-key-alias play \
    --out "$work/play.apk" "$app/build/app/outputs/flutter-apk/app-arm64-v8a-play-profile.apk"
}

# A throwaway key: throwaway FILE ALIAS NAME.
throwaway() {
  "$jhome/bin/keytool" -genkeypair -keystore "$work/$1" -storepass sgitest -keypass sgitest -alias "$2" \
    -keyalg RSA -keysize 2048 -validity 30 -dname "CN=sigcord update itest $3 (throwaway)" -noprompt 2>/dev/null
}
fingerprint() {
  "$jhome/bin/keytool" -list -v -keystore "$work/$1" -storepass sgitest -alias "$2" 2>/dev/null |
    sed -n 's/^[[:space:]]*SHA256: //p' | head -1 | tr -d ':' | tr 'A-F' 'a-f'
}

# An APK's package.
package_of() { "${bt}aapt" dump badging "$1" 2>/dev/null | sed -n "s/^package: name='\([^']*\)'.*/\1/p"; }

# tiny PKG CODE NAME OUT: an app with no code, only a manifest (stands in for
# another app, or the old package signed by someone else), unsigned.
tiny() {
  mkdir -p "$work/tiny"
  cat > "$work/tiny/AndroidManifest.xml" <<XML
<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="$1"
    android:versionCode="$2" android:versionName="$3">
  <uses-sdk android:minSdkVersion="24" android:targetSdkVersion="34"/>
  <application android:label="not sigcord" android:hasCode="false"/>
</manifest>
XML
  local jar; jar="$(ls -d "$ANDROID_HOME"/platforms/android-*/android.jar | sort -V | tail -1)"
  "${bt}aapt2" link -o "$work/tiny/unaligned.apk" -I "$jar" --manifest "$work/tiny/AndroidManifest.xml"
  "${bt}zipalign" -f 4 "$work/tiny/unaligned.apk" "$4"
}

# SHA-256 of the first signer of an APK.
signer() { apksigner verify --print-certs "$1" | sed -n 's/^Signer #1 certificate SHA-256 digest: //p'; }

apks() {
  if [ -z "${SG_UPDATE_REUSE:-}" ] || [ ! -f "$work/a.apk" ] || [ ! -f "$work/b.apk" ] || [ ! -f "$work/c.apk" ] || [ ! -f "$work/old.apk" ] || [ ! -f "$work/play.apk" ] || [ ! -f "$work/new-key.jks" ] || [ ! -f "$work/play-key.jks" ]; then
    "$root/scripts/mobile.sh" android-lib
    rm -f "$work"/*.apk "$work/new-key.jks" "$work/play-key.jks"
    # The "new release key", and the one that stands for Google's: throwaway,
    # never committed, made with A and B (which know them) and kept for
    # SG_UPDATE_REUSE.
    throwaway new-key.jks newkey "new key"
    throwaway play-key.jks play "play key"
  fi
  new_fp="$(fingerprint new-key.jks newkey)" play_fp="$(fingerprint play-key.jks play)"
  [ ${#new_fp} = 64 ] && [ ${#play_fp} = 64 ] || { echo "✗ no fingerprint for the throwaway keys" >&2; exit 1; }
  if [ ! -f "$work/a.apk" ] || [ ! -f "$work/b.apk" ] || [ ! -f "$work/c.apk" ] || [ ! -f "$work/old.apk" ]; then
    build 1 1.0.0 a.apk
    build 2 1.0.1 b.apk
    build 3 1.0.2 c.apk
    build 1 1.0.0 old.apk "$old_pkg"
  fi
  [ -f "$work/play.apk" ] || build_play
  # B with a throwaway key: never committed, made again each run.
  rm -f "$work/wrong-key.jks"
  throwaway wrong-key.jks wrong "wrong key"
  apksigner sign --ks "$work/wrong-key.jks" --ks-pass pass:sgitest --ks-key-alias wrong --out "$work/b-wrong-key.apk" "$work/b.apk"
  # B with the new key A knows.
  apksigner sign --ks "$work/new-key.jks" --ks-pass pass:sgitest --ks-key-alias newkey --out "$work/b-new-key.apk" "$work/b.apk"
  # Another app: newer and signed with our own key, only its package differs.
  tiny org.signalguilds.not_sigcord 2003 1.0.2 "$work/tiny/other.apk"
  apksigner sign "${debug_ks[@]}" --out "$work/other.apk" "$work/tiny/other.apk"
  # The old package, newer, signed with a stranger's key.
  tiny "$old_pkg" 2003 1.0.2 "$work/tiny/old-wrong-key.apk"
  apksigner sign --ks "$work/wrong-key.jks" --ks-pass pass:sgitest --ks-key-alias wrong --out "$work/old-wrong-key.apk" "$work/tiny/old-wrong-key.apk"
  local a b c w o n d ow f
  a="$(signer "$work/a.apk")" b="$(signer "$work/b.apk")" c="$(signer "$work/c.apk")" w="$(signer "$work/b-wrong-key.apk")"
  o="$(signer "$work/other.apk")" n="$(signer "$work/b-new-key.apk")" d="$(signer "$work/old.apk")"
  ow="$(signer "$work/old-wrong-key.apk")"
  [ -n "$a" ] && [ "$a" = "$b" ] && [ "$a" = "$c" ] && [ "$a" = "$o" ] && [ "$a" = "$d" ] && [ -n "$w" ] && [ "$w" != "$a" ] && [ "$ow" = "$w" ] &&
    [ "$n" = "$new_fp" ] && [ "$n" != "$a" ] && [ "$n" != "$w" ] ||
    { echo "✗ the test APKs' keys aren't as planned: $a $b $o $d $w $ow $n $new_fp" >&2; exit 1; }
  for f in a.apk:$new_pkg b.apk:$new_pkg c.apk:$new_pkg b-new-key.apk:$new_pkg b-wrong-key.apk:$new_pkg play.apk:$new_pkg old.apk:$old_pkg old-wrong-key.apk:$old_pkg; do
    [ "$(package_of "$work/${f%%:*}")" = "${f#*:}" ] || { echo "✗ ${f%%:*} isn't ${f#*:} but $(package_of "$work/${f%%:*}") (a stale build? rerun without SG_UPDATE_REUSE)" >&2; exit 1; }
  done
  local baked
  for f in a.apk old.apk; do
    baked="$("${bt}aapt2" dump xmltree --file AndroidManifest.xml "$work/$f" | grep -A1 'org.signalguilds.app_signer' | sed -n 's/.*"sha256:\([0-9a-f]*\)".*/\1/p' | head -1)"
    [ "$baked" = "$new_fp" ] || { echo "✗ $f doesn't know the new key: ${baked:-none} (a stale build? rerun without SG_UPDATE_REUSE)" >&2; exit 1; }
  done
  baked="$("${bt}aapt2" dump xmltree --file AndroidManifest.xml "$work/old.apk" | grep -A1 'org.signalguilds.test_play_signer' | sed -n 's/.*"sha256:\([0-9a-f]*\)".*/\1/p' | head -1)"
  [ "$baked" = "$play_fp" ] && [ "$(signer "$work/play.apk")" = "$play_fp" ] && [ "$play_fp" != "$new_fp" ] ||
    { echo "✗ old.apk doesn't know play.apk's key: ${baked:-none}, not $play_fp (a stale build? rerun without SG_UPDATE_REUSE)" >&2; exit 1; }
  # Google Play's build can't install anything, itself or another.
  ! "${bt}aapt2" dump permissions "$work/play.apk" | grep -q REQUEST_INSTALL_PACKAGES || { echo "✗ play.apk may install packages" >&2; exit 1; }
  echo "✓ test APKs: a.apk, b.apk, c.apk ($new_pkg), old.apk ($old_pkg) and other.apk signed by ${a:0:16}…; b-wrong-key.apk and old-wrong-key.apk by ${w:0:16}…; b-new-key.apk by ${n:0:16}… (the new key every build knows); play.apk by ${play_fp:0:16}… (Google's stand-in)"
}

# Android: adb on that emulator only, and uiautomator through scripts/ui.sh.
adb() { "$SG_ADB" -s "$serial" "$@"; }
ui() { "$root/scripts/ui.sh" "$serial" "$@"; }
shot() { adb exec-out screencap -p > "$out/itest-android-update-$1.png"; echo "  shot $out/itest-android-update-$1.png"; }
# To stderr: a failure inside $(open_with ...) would vanish into the capture.
fail() { { echo "✗ $*"; shot failed; ui dump | sed 's/^/    /' | head -40; adb logcat -d | grep -E 'SGMove|sigcord: |ANR in' | tail -15 | cut -c1-200; activities; } >&2; exit 1; }
# What Android did with our windows and processes, and the home screen's.
activities() { adb logcat -d -b events | grep -E ' (wm_|am_(proc|kill|crash|anr))' | grep -E 'sigcord|signal_guilds|launcher' | tail -40 | cut -c1-200; }
# The demo's message notifications can push ours below the shade's fold:
# open the shade and scroll it until a label matching $1 shows.
in_shade() {
  local re="$1" first="${2:-30}" i
  adb shell cmd statusbar expand-notifications
  ui wait "$re" "$first" >/dev/null 2>&1 && return 0
  for i in 1 2 3; do
    adb shell input swipe 540 1500 540 500 300
    ui wait "$re" 4 >/dev/null 2>&1 && return 0
  done
  return 1
}
pkginfo() { adb shell dumpsys package "$pkg" | tr -d '\r'; }
version() { pkginfo | sed -n 's/.*versionCode=\([0-9]*\).*/\1/p' | head -1; }
first_install() { pkginfo | sed -n 's/.*firstInstallTime=//p' | head -1; }
last_update() { pkginfo | sed -n 's/.*lastUpdateTime=//p' | head -1; }
# Install sessions our app has made, live or done (dumpsys wraps its long
# lines anywhere, so without spaces or line breaks).
sessions() { adb shell dumpsys package installs | tr -d ' \r\n' | { grep -o "installInitiatingPackageName=$pkg" || true; } | wc -l | tr -d ' '; }
# How many of our notifications say we updated (Updater.updated).
said_updated() { adb shell dumpsys notification --noredact | tr -d '\r' | { grep -c "android.title=String (sigcord updated to" || true; }; }
# The update settings afresh (shared_prefs/updates.xml, the app stopped):
# none noted, Install updates automatically on or off ($1: true|false).
prefs_auto() {
  adb shell am force-stop "$pkg"
  printf '<?xml version="1.0" encoding="utf-8" standalone="yes" ?>\n<map>\n    <boolean name="auto_install" value="%s" />\n</map>\n' "$1" > "$work/updates.xml"
  adb push -q "$work/updates.xml" /data/local/tmp/sg-update-prefs.xml >/dev/null
  adb shell run-as "$pkg" mkdir -p shared_prefs
  adb shell run-as "$pkg" cp /data/local/tmp/sg-update-prefs.xml shared_prefs/updates.xml
  adb shell rm -f /data/local/tmp/sg-update-prefs.xml
}
# Android lets one installer update one app silently once per 30 s
# (AOSP's SilentUpdatePolicy): forget what it counted. It exits 1 when it
# worked (an error is 255, or says so).
silent_reset() {
  local out rc=0
  out="$(adb shell pm set-silent-updates-policy --reset 2>&1)" || rc=$?
  [ "$rc" -le 1 ] && [[ "$out" != *rror* && "$out" != *ailure* ]] || fail "couldn't reset Android's silent updates: $rc $out"
}
# Stay connected's foreground service is running (Background.kt).
stay_connected() {
  local d; d="$(adb shell dumpsys activity services "$pkg/org.signalguilds.signal_guilds.StayConnectedService" | tr -d '\r')"
  grep -q 'isForeground=true' <<<"$d"
}
# Our installer of record.
installer() { pkginfo | sed -n 's/.*installerPackageName=\([^ ]*\).*/\1/p' | head -1; }
# What's in front: our window, Settings or Android's installer.
focus() { adb shell dumpsys window | tr -d '\r' | sed -n 's/.*mCurrentFocus=Window{[^ ]* [^ ]* \([^ }]*\)}.*/\1/p' | head -1; }

# The demo's update group, with these posts ($1, JSON) and APKs (the rest,
# from build/update-itest/), opened fresh; prints the app's SGUPDATE line.
# With stay=1, Stay connected is turned on first (lib/update_demo.dart).
open_with() {
  local posts="$1" f t0=$SECONDS line=""; shift
  adb shell am force-stop "$pkg"
  adb shell cmd statusbar collapse
  adb shell run-as "$pkg" rm -rf cache/update-demo
  adb shell run-as "$pkg" mkdir -p cache/update-demo
  [ -z "${stay:-}" ] || adb shell run-as "$pkg" touch cache/update-demo/stay
  for f in "$@"; do
    adb push -q "$work/$f" "/data/local/tmp/sg-update-$f" >/dev/null
    adb shell run-as "$pkg" cp "/data/local/tmp/sg-update-$f" "cache/update-demo/$f"
    adb shell rm -f "/data/local/tmp/sg-update-$f"
  done
  printf '%s' "$posts" > "$work/posts.json"
  adb push -q "$work/posts.json" /data/local/tmp/sg-update-posts.json >/dev/null
  adb shell run-as "$pkg" cp /data/local/tmp/sg-update-posts.json cache/update-demo/posts.json
  adb shell rm -f /data/local/tmp/sg-update-posts.json
  adb logcat -c
  adb shell am start -W -n "$activity" --es sg_open update-demo >/dev/null
  until line="$(adb logcat -d -s flutter:I | tr -d '\r' | grep -m1 -o 'SGUPDATE .*')"; do
    (( SECONDS - t0 < 120 )) || fail "the demo's update group didn't open"
    sleep 2
  done
  echo "  $line" >&2
  echo "$line"
}

# Tap the update's notification in the shade: its text, or its title once
# the demo's own notifications have folded it, scrolling the list if they've
# pushed it down. Whole labels only: the status bar's icons are named
# "sigcord notification: Update available: …" too.
tap_update_notification() {
  local i d hit xy v="${1:-1\\.0\\.1}"
  for i in 1 2 3 4 5 6; do
    adb shell cmd statusbar expand-notifications
    sleep 1
    d="$(ui dump)"
    hit="$(grep -E -m1 $'^[0-9]+,[0-9]+\t'"(Tap to install it|Update available: $v)\$" <<<"$d" || true)"
    # Only in the shade (its notifications' headers), not the app's banner,
    # should a swipe have closed it.
    if [ -n "$hit" ] && grep -E -q $'\t(Alerted|Collapse|Expand)$' <<<"$d"; then
      xy="${hit%%$'\t'*}"
      adb shell input tap "${xy%,*}" "${xy#*,}"
      sleep 2
      # A tap clears it (auto-cancel). Still there: a demo notification
      # came between the dump and the tap and took it, so again.
      offered "$v" || return 0
      continue
    fi
    adb shell input swipe 540 1500 540 700 300
  done
  return 1
}
# Tap "sigcord updated to $1" in the shade and see it go (auto-cancel).
# Still there: a demo notification came between the dump and the tap and
# took it (the tap opened a demo chat), so again, as for the offer.
# Whole labels only, as above.
tap_updated_notification() {
  local i d hit xy
  for i in 1 2 3 4 5 6; do
    adb shell cmd statusbar expand-notifications
    sleep 1
    d="$(ui dump)"
    hit="$(grep -E -m1 $'^[0-9]+,[0-9]+\t'"sigcord updated to $1\$" <<<"$d" || true)"
    if [ -n "$hit" ]; then
      xy="${hit%%$'\t'*}"
      adb shell input tap "${xy%,*}" "${xy#*,}"
      sleep 2
      [ "$(said_updated)" = 0 ] && return 0
      continue
    fi
    adb shell input swipe 540 1500 540 700 300
  done
  return 1
}
offered() { local d; d="$(adb shell dumpsys notification --noredact | tr -d '\r')"; grep -E -q "android.title=String \(Update available: $1\)" <<<"$d"; }

# The refusal matching $1, with no tap: installing by itself (on by
# default) downloads and checks a post at once. Android is never asked: no
# new install session, no screen of its own, our version.
refused() {
  local why="$1" name="$2" before; before="$(sessions)"
  ui wait "$why" 120 >/dev/null || fail "no refusal saying: $why"
  shot "$name"
  [ "$(sessions)" = "$before" ] || fail "an install session was made"
  [[ "$(focus)" == "$pkg/"* ]] || fail "something else came in front: $(focus)"
  [ "$(version)" = 2001 ] || fail "the version changed to $(version)"
  echo "✓ refused before Android was asked: $why"
}

android() {
  apks
  if ! "$SG_ADB" devices | grep -q "^$serial[[:space:]]"; then
    "$root/scripts/emu.sh" "$emu" start
    trap "'$root/scripts/emu.sh' $emu stop" EXIT
  fi
  if [ "${SG_UPDATE_ONLY:-}" = play ]; then
    adb shell settings put global heads_up_notifications_enabled 0
    move_play
    echo "✓ the move to the sigcord from Google Play (nothing else run: SG_UPDATE_ONLY)"
    return 0
  fi
  # A clean install of A: notifications allowed, none popping up over the
  # screen, "Install unknown apps" not yet allowed (a fresh install's).
  adb uninstall "$pkg" >/dev/null 2>&1 || true
  adb install "$work/a.apk" | tail -1
  adb shell pm grant "$pkg" android.permission.POST_NOTIFICATIONS
  adb shell settings put global heads_up_notifications_enabled 0
  activity="$(adb shell cmd package resolve-activity --brief "$pkg" | tail -1 | tr -d '\r')"
  [ "$(version)" = 2001 ] || fail "A isn't installed as 2001"
  local first line
  first="$(first_install)"

  echo "… refused: B signed with another key"
  line="$(open_with '[{"body":"sigcord update 1.0.1 (2002)","apk":"b-wrong-key.apk"}]' b-wrong-key.apk)"
  [[ "$line" == *"offer=1.0.1 (2002)"* ]] || fail "B (wrong key) wasn't offered: $line"
  [[ "$line" == *"auto=true"* ]] || fail "Install updates automatically isn't on by default: $line"
  refused 'signed with a different key' refused-wrong-key

  echo "… refused: another app's APK"
  line="$(open_with '[{"body":"sigcord update 1.0.2 (2003)","apk":"other.apk"}]' other.apk)"
  [[ "$line" == *"offer=1.0.2 (2003)"* ]] || fail "the other app wasn't offered: $line"
  refused 'is another app \(org.signalguilds.not_sigcord\)' refused-other-app

  echo "… refused: A posted as a newer version"
  line="$(open_with '[{"body":"sigcord update 1.0.1 (2002)","apk":"a.apk"}]' a.apk)"
  [[ "$line" == *"offer=1.0.1 (2002)"* ]] || fail "the post wasn't offered: $line"
  refused "isn.t newer than the sigcord installed here" refused-not-newer

  echo "… refused: B signed with the new key over A signed with the debug key"
  line="$(open_with '[{"body":"sigcord update 1.0.1 (2002)","apk":"b-new-key.apk"}]' b-new-key.apk)"
  [[ "$line" == *"offer=1.0.1 (2002)"* ]] || fail "B (new key) wasn't offered: $line"
  refused 'signed with a different key' refused-new-key

  echo "… not offered: versions at or below ours"
  line="$(open_with '[{"body":"sigcord update 0.9.9 (2000)","apk":"a.apk"},{"body":"sigcord update 1.0.0 (2001)","apk":"a.apk"}]' a.apk)"
  [[ "$line" == *"installed=2001 offer=none posts=2"* ]] || fail "something was offered: $line"
  ! ui dump | grep -q 'Update available' || fail "a banner for an older version"
  shot not-offered
  adb shell cmd statusbar expand-notifications
  sleep 2
  ! ui dump | grep -q 'Update available' || fail "a notification for an older version"
  adb shell cmd statusbar collapse
  echo "✓ no banner or notification for 2000 or 2001"

  echo "… installed: B, Install updates automatically off (as before it was there)"
  # Each version notifies once (Updater.kt): start that afresh, with the
  # setting off, so the person installs it and Android asks.
  prefs_auto false
  local token="kept-$RANDOM$RANDOM"
  adb shell run-as "$pkg" sh -c "'echo $token > files/sg-update-itest'"
  ! adb shell appops get "$pkg" REQUEST_INSTALL_PACKAGES | grep -q ': allow' || fail "Install unknown apps is allowed already"
  local made; made="$(sessions)"
  line="$(open_with '[{"body":"sigcord update 1.0.1 (2002)\nFaster, kinder.","apk":"b.apk"}]' b.apk)"
  [[ "$line" == *"offer=1.0.1 (2002)"* ]] || fail "B wasn't offered: $line"
  [[ "$line" == *"auto=false"* ]] || fail "Install updates automatically isn't off: $line"
  ui wait 'Update available: 1.0.1' 30 >/dev/null || fail "no banner"
  shot offered
  in_shade 'Tap to install it' 30 || fail "no notification"
  shot notification
  adb shell cmd statusbar collapse
  ui tap 'Install$' >/dev/null || fail "no Install on the banner"
  ui wait 'Allow from this source' 120 >/dev/null || fail "Settings' Install unknown apps didn't open"
  shot unknown-apps
  ui tap 'Allow from this source' >/dev/null
  sleep 1
  adb shell appops get "$pkg" REQUEST_INSTALL_PACKAGES | grep -q allow || fail "Install unknown apps isn't allowed"
  shot unknown-apps-allowed
  adb shell input keyevent KEYCODE_BACK
  ui wait '(Update|UPDATE)$' 60 >/dev/null || fail "Android didn't ask to update"
  shot confirm
  [ "$(sessions)" -gt "$made" ] || fail "no install session counted (so the refusals' count proves nothing)"
  ui tap '(Cancel|CANCEL)$' >/dev/null || fail "no Cancel on Android's question"
  ui wait 'Update available: 1.0.1' 30 >/dev/null || fail "no banner after Cancel"
  shot cancelled
  [ "$(version)" = 2001 ] || fail "Cancel installed it"
  echo "✓ Cancel on Android's question: the offer stays"
  # Again, from the notification this time.
  tap_update_notification || fail "the notification has gone"
  ui wait '(Update|UPDATE)$' 60 >/dev/null || fail "Android didn't ask again"
  shot confirm-again
  ui tap '(Update|UPDATE)$' >/dev/null
  local t0=$SECONDS
  until [ "$(version)" = 2002 ]; do
    (( SECONDS - t0 < 120 )) || fail "B didn't install"
    sleep 2
  done
  shot updated
  [ "$(first_install)" = "$first" ] || fail "first install time changed: an uninstall?"
  # Android ended the app as it replaced it; the new version says so
  # (Updater.updated), and its notification opens it.
  in_shade 'sigcord updated to 1\.0\.1' 60 || fail "no notification saying it updated"
  ui wait 'Tap to open it' 5 >/dev/null || fail "the notification doesn't say what a tap does"
  [ "$(said_updated)" = 1 ] || fail "not one notification saying it updated: $(said_updated)"
  shot updated-notification
  tap_updated_notification '1\.0\.1' || fail "the notification stayed after its tap (6 tries)"
  ui wait 'Night Owls|#general|general' 60 >/dev/null || fail "B didn't open on the demo from the notification"
  sleep 3
  shot reopened
  [ "$(said_updated)" = 0 ] || fail "the notification stayed after its tap"
  echo "✓ \"sigcord updated to 1.0.1\" after the update; its tap opened it"
  [ "$(adb shell run-as "$pkg" cat files/sg-update-itest | tr -d '\r')" = "$token" ] || fail "the app's files didn't survive"
  adb shell run-as "$pkg" cat shared_prefs/updates.xml | grep -q 'notified_code" value="2002"' || fail "the app's update settings didn't survive"
  echo "✓ updated to 1.0.1 (2002): data kept, installed $first, updated $(last_update)"

  quietly

  echo "… not said: an adb install over it"
  local before; before="$(last_update)"
  adb install -r "$work/c.apk" | tail -1
  [ "$(last_update)" != "$before" ] || fail "adb didn't reinstall it"
  sleep 10
  [ "$(said_updated)" = 0 ] || fail "an adb install said it updated"
  adb shell cmd statusbar expand-notifications
  sleep 2
  shot adb-install
  adb shell cmd statusbar collapse
  echo "✓ no \"sigcord updated\" after an adb install"
  asks_anyway
  adb shell am force-stop "$pkg"
  adb uninstall "$pkg" >/dev/null 2>&1 || true
  move
  move_play
  silent_reset
  echo "✓ updates on Android"
}

# A line of ours in the log since it was last cleared (read whole first:
# grep -q's early exit would fail the pipe, pipefail).
logged() { local d; d="$(adb logcat -d | tr -d '\r')"; grep -q "$1" <<<"$d"; }

# Installing by itself (docs/design/updates.md, Installing by itself): B,
# installed by its own install session above (so it's the installer of
# record), offered C with the setting on and Stay connected on. Downloaded
# and checked at once, it waits while the app is on screen; once the app has
# left the screen it installs with no question from Android, and the new
# version says so and stays connected again.
quietly() {
  echo "… installed by itself: C, once the app has left the screen"
  [ "$(installer)" = "$pkg" ] || fail "B's installer of record isn't the app: $(installer)"
  prefs_auto true
  silent_reset
  local made line t0 pid token first
  made="$(sessions)" first="$(first_install)"
  token="$(adb shell run-as "$pkg" cat files/sg-update-itest | tr -d '\r')"
  stay=1
  line="$(open_with '[{"body":"sigcord update 1.0.2 (2003)","apk":"c.apk"}]' c.apk)"
  stay=
  [[ "$line" == *"offer=1.0.2 (2003)"* && "$line" == *"auto=true"* ]] || fail "C wasn't offered to install by itself: $line"
  ui wait 'installs by itself when you.re not using the app' 120 >/dev/null || fail "C wasn't downloaded and checked, waiting for the app to leave the screen"
  shot quiet-ready
  # On screen well past the moment it waits after leaving: nothing.
  sleep 15
  [ "$(version)" = 2002 ] && [ "$(sessions)" = "$made" ] || fail "C was installed while the app was on screen"
  stay_connected || fail "not staying connected before the update"
  pid="$(adb shell pidof "$pkg" | tr -d '\r')"
  adb logcat -c
  adb shell input keyevent KEYCODE_HOME
  t0=$SECONDS
  until [ "$(version)" = 2003 ]; do
    [[ "$(focus)" != *packageinstaller* ]] || fail "Android asked: $(focus)"
    ! logged 'Android asks before installing this update' || fail "Android wanted the person for C"
    (( SECONDS - t0 < 120 )) || fail "C didn't install by itself"
    sleep 1
  done
  echo "✓ C installed by itself $((SECONDS - t0))s after the app left the screen, Android asking nothing"
  [ "$(sessions)" = $((made + 1)) ] || fail "not one install session for C: $(sessions), was $made"
  [ "$(installer)" = "$pkg" ] || fail "C's installer of record isn't the app: $(installer)"
  in_shade 'sigcord updated to 1\.0\.2' 60 || fail "no notification saying it updated"
  shot quiet-updated
  adb shell cmd statusbar collapse
  t0=$SECONDS
  until stay_connected; do
    (( SECONDS - t0 < 60 )) || fail "Stay connected didn't come back after the update"
    sleep 2
  done
  [ "$(adb shell pidof "$pkg" | tr -d '\r')" != "$pid" ] || fail "still the old process"
  in_shade 'Connected for messages and calls' 10 || fail "no Stay connected notification after the update"
  shot quiet-stay-connected
  [ "$(adb shell run-as "$pkg" cat files/sg-update-itest | tr -d '\r')" = "$token" ] || fail "the app's files didn't survive"
  [ "$(first_install)" = "$first" ] || fail "first install time changed: an uninstall?"
  echo "✓ after it: \"sigcord updated to 1.0.2\", Stay connected back in a new process, data kept"
  # Its tap opens it, as after an install the person confirmed.
  tap_updated_notification '1\.0\.2' || fail "the notification stayed after its tap (6 tries)"
  ui wait 'Night Owls|#general|general' 60 >/dev/null || fail "C didn't open from the notification"
  sleep 3
  [ "$(said_updated)" = 0 ] || fail "the notification stayed after its tap"
}

# ... and where Android still asks: C installed by adb, with its updates
# owned by another installer (adb install --update-ownership, as a store
# that takes ownership would). A plain adb install isn't enough: Android
# lets any app update itself (AOSP's isSelfUpdate). Away from the screen,
# the install session is dropped rather than put Android's question in
# front of whoever is using the phone; the offer waits for Install, as
# before: the notification, Android's question, the update.
asks_anyway() {
  echo "… asks anyway: B by adb, its updates owned by another installer"
  adb uninstall "$pkg" >/dev/null 2>&1 || true
  adb install --update-ownership "$work/b.apk" | tail -1
  adb shell pm grant "$pkg" android.permission.POST_NOTIFICATIONS
  adb shell appops set "$pkg" REQUEST_INSTALL_PACKAGES allow
  local owner line t0 made
  owner="$(pkginfo | sed -n 's/.*updateOwnerPackageName=\([^ ]*\).*/\1/p' | head -1)"
  [ -n "$owner" ] && [ "$owner" != null ] && [ "$owner" != "$pkg" ] || fail "B's updates aren't owned by another installer: ${owner:-none}"
  silent_reset
  made="$(sessions)"
  line="$(open_with '[{"body":"sigcord update 1.0.2 (2003)","apk":"c.apk"}]' c.apk)"
  [[ "$line" == *"offer=1.0.2 (2003)"* && "$line" == *"auto=true"* ]] || fail "C wasn't offered to install by itself: $line"
  ui wait 'installs by itself when you.re not using the app' 120 >/dev/null || fail "C wasn't downloaded and checked"
  adb logcat -c
  adb shell input keyevent KEYCODE_HOME
  t0=$SECONDS
  until logged 'Android asks before installing this update'; do
    [[ "$(focus)" != *packageinstaller* ]] || fail "Android's question came in front: $(focus)"
    (( SECONDS - t0 < 120 )) || fail "no install session, or Android didn't ask"
    sleep 1
  done
  sleep 3
  [[ "$(focus)" != *packageinstaller* ]] || fail "Android's question came in front: $(focus)"
  [ "$(version)" = 2002 ] || fail "C installed although Android asked"
  [ "$(sessions)" = $((made + 1)) ] || fail "not one install session: $(sessions), was $made"
  echo "✓ Android wanted the person: the session dropped, nothing in front of the home screen"
  in_shade 'Update available: 1\.0\.2' 30 || fail "no notification offering it"
  shot asks-notification
  adb shell cmd statusbar collapse
  # As before: the banner's Install (the notification's tap is above), and
  # Android asks.
  adb shell am start -W -n "$activity" >/dev/null
  ui wait 'Update available: 1\.0\.2' 30 >/dev/null || fail "no banner offering it"
  ui tap 'Install$' >/dev/null || fail "no Install on the banner"
  ui wait '(Update anyway|UPDATE ANYWAY|Update|UPDATE)$' 60 >/dev/null || fail "Android didn't ask"
  shot asks-confirm
  ui tap '(Update anyway|UPDATE ANYWAY|Update|UPDATE)$' >/dev/null
  t0=$SECONDS
  until [ "$(version)" = 2003 ]; do
    (( SECONDS - t0 < 120 )) || fail "C didn't install"
    sleep 2
  done
  in_shade 'sigcord updated to 1\.0\.2' 60 || fail "no notification saying it updated"
  shot asks-updated
  adb shell cmd statusbar collapse
  owner="$(pkginfo | sed -n 's/.*updateOwnerPackageName=\([^ ]*\).*/\1/p' | head -1)"
  echo "✓ then as before: the notification and the banner's Install, Android's question, updated (installer of record now $(installer), update owner ${owner:-none})"
}

# Swipe up until a label matching $1 shows (a long screen).
scroll_to() {
  local i
  for i in 1 2 3 4 5 6; do
    ui dump | grep -E -q $'\t'".*($1)" && return 0
    adb shell input swipe 540 1700 540 900 400
    sleep 1
  done
  ui dump | grep -E -q $'\t'".*($1)"
}

# Hold an app still, wherever it is, and let it go on: what the other does
# meanwhile, or a kill at just that moment, isn't left to chance.
pid_of() { adb shell pidof "$1" | tr -d '\r' || true; }
hold() { adb shell run-as "$1" kill -STOP "$(pid_of "$1")"; }
let_go() { adb shell run-as "$1" kill -CONT "$(pid_of "$1")"; }
# Hold $1 the moment $2 has the file $3, or that file has the word $4 in it.
# On the phone, with both shells there already: the file's there for a tenth
# of a second, and a run-as takes a third of that.
hold_when() {
  local there="[ -e $3 ]"
  [ -z "${4:-}" ] || there="grep -qs $4 $3"
  adb shell "run-as $2 sh -c 'n=0; until $there; do n=\$((n+1)); [ \$n -lt 12000 ] || exit 1; sleep 0.005; done; echo now' | run-as $1 sh -c 'read now && kill -STOP $(pid_of "$1")'" ||
    fail "$2 never had $3, or $1 couldn't be held"
}
# $1 is asking $2 how it stands, and $2 ends before it has said: $1 goes on.
# (With an ordinary call to a provider Android ends both.)
survives() {
  local pid
  adb shell input keyevent KEYCODE_HOME
  sleep 1
  pid="$(pid_of "$1")"
  [ -n "$pid" ] && [ -n "$(pid_of "$2")" ] || fail "$1 or $2 isn't running"
  adb logcat -c
  hold "$2"
  start_app "$1"
  sleep 3
  adb shell am force-stop "$2"
  sleep 3
  logged "$2 didn't answer" || fail "$1 wasn't asking $2, so that proves nothing"
  [ "$(pid_of "$1")" = "$pid" ] || { adb logcat -d | grep -E 'Killing|depends on provider' | tail -5; fail "$1 was ended along with $2"; }
  echo "✓ $1 goes on when $2 ends in the middle of an answer"
}
has() { adb shell run-as "$1" ls "$2" >/dev/null 2>&1; }
# What OLD keeps in files of its own, beside its state (guild-core's
# linking/along.rs), by name; and all of that is in the new one's folder.
beside() {
  adb shell run-as "$old_pkg" find . -type f 2>/dev/null | tr -d '\r' | grep -v '\.tmp$' |
    grep -oE '(friend-map\.json\.z|(stickers|emoji|reports|apps|gif-search)\.json|(gifs|sticker_drafts)/.*)$' | sort -u
}
came_along() {
  local n
  [ -n "$1" ] || fail "OLD had nothing beside its state, so that proves nothing"
  for n in $1; do has "$new_pkg" "files/sg-demo-moved/$n" || fail "$n didn't come along"; done
  echo "  came along beside it: $(tr '\n' ' ' <<<"$1")"
}

# A recovery key as sigcord shows it, 13 groups of four, is in no file of
# either app and not in the log. $1: when.
key_re='([a-z2-7]{4} ){12}[a-z2-7]{4}'
no_key() {
  local p f log
  for p in "$old_pkg" "$new_pkg"; do
    f="$(adb shell run-as "$p" grep -rlaE "'$key_re'" "/data/data/$p" 2>/dev/null | tr -d '\r' || true)"
    [ -z "$f" ] || fail "$1: a recovery key is in $f"
  done
  log="$(adb logcat -d | tr -d '\r')"
  ! grep -qE "$key_re" <<<"$log" || fail "$1: a recovery key is in the log"
  echo "  no recovery key in a file or the log ($1)"
}
# ... which would find one.
no_key_works() {
  adb shell run-as "$old_pkg" sh -c "'echo made $(printf 'abcd %.0s' 1 2 3 4 5 6 7 8 9 10 11 12)efgh up > files/key-control'"
  local f; f="$(adb shell run-as "$old_pkg" grep -rlaE "'$key_re'" "/data/data/$old_pkg" 2>/dev/null | tr -d '\r' || true)"
  adb shell run-as "$old_pkg" rm files/key-control
  [[ "$f" == */files/key-control ]] || fail "looking for a key finds none that's there: ${f:-nothing}"
}

# The new app, just linked, asks: nothing has opened on this account yet.
asks_first() {
  ui wait 'Bring everything over\?' 90 >/dev/null || fail "the new app doesn't ask what to start with ($1)"
  unopened "$1"
}
unopened() {
  has "$new_pkg" files/sg-demo-moved/restore-question || fail "the question isn't kept ($1)"
  local f
  for f in guild-state.json.z guild-state.json messages.redb; do ! has "$new_pkg" "files/sg-demo-moved/$f" || fail "it opened before the answer ($1): $f"; done
  ! moved_flag || fail "OLD stopped too early ($1)"
}

# The move: OLD (the old package, debug key, knowing the new key) offered
# com.noblejury.sigcord. Strangers' keys and its own debug key on com.noblejury.sigcord, and a
# stranger's key on its own package, are refused before Android is asked;
# the new key is the move, through to OLD stopping for good.
installed_new() { adb shell pm list packages "$new_pkg" | tr -d '\r' | grep -qx "package:$new_pkg"; }
moved_flag() { adb shell run-as "$old_pkg" cat shared_prefs/updates.xml 2>/dev/null | grep -q '"moved" value="true"'; }
# Install sessions for the new app (whoever made them; B's update above
# made one, so compare with a count taken first).
new_sessions() { adb shell dumpsys package installs | tr -d ' \r\n' | { grep -o "appPackageName=$new_pkg" || true; } | wc -l | tr -d ' '; }

move() {
  echo "… the move: $old_pkg (debug key, knowing the new key) offered $new_pkg"
  pkg="$old_pkg"
  adb uninstall "$old_pkg" >/dev/null 2>&1 || true
  adb uninstall "$new_pkg" >/dev/null 2>&1 || true
  adb install "$work/old.apk" | tail -1
  adb shell pm grant "$pkg" android.permission.POST_NOTIFICATIONS
  adb shell appops set "$pkg" REQUEST_INSTALL_PACKAGES allow
  activity="$(adb shell cmd package resolve-activity --brief "$pkg" | tail -1 | tr -d '\r')"
  [ "$(version)" = 2001 ] || fail "OLD isn't installed as 2001"
  # A theme of its own, to come along.
  echo '{"theme":"light"}' | adb shell "run-as $old_pkg sh -c 'mkdir -p files; cat > files/appearance.json'"
  local before line ours new_before f info
  before="$(sessions)" new_before="$(new_sessions)"

  echo "… refused: $new_pkg signed with a stranger's key"
  line="$(open_with '[{"body":"sigcord update 1.0.1 (2002)","apk":"b-wrong-key.apk"}]' b-wrong-key.apk)"
  [[ "$line" == *"offer=1.0.1 (2002)"* ]] || fail "the new app (wrong key) wasn't offered: $line"
  refused "says it.s the new sigcord \($new_pkg\), but isn.t signed with sigcord.s key" move-refused-wrong-key
  echo "… refused: $new_pkg signed with OLD's own debug key"
  line="$(open_with '[{"body":"sigcord update 1.0.1 (2002)","apk":"b.apk"}]' b.apk)"
  [[ "$line" == *"offer=1.0.1 (2002)"* ]] || fail "the new app (debug key) wasn't offered: $line"
  refused "says it.s the new sigcord \($new_pkg\), but isn.t signed with sigcord.s key" move-refused-debug-key
  echo "… refused: $old_pkg signed with a stranger's key"
  line="$(open_with '[{"body":"sigcord update 1.0.2 (2003)","apk":"old-wrong-key.apk"}]' old-wrong-key.apk)"
  [[ "$line" == *"offer=1.0.2 (2003)"* ]] || fail "the old package (wrong key) wasn't offered: $line"
  refused 'signed with a different key' move-refused-old-wrong-key
  ! installed_new || fail "$new_pkg got installed"
  [ "$(sessions)" = "$before" ] && [ "$(new_sessions)" = "$new_before" ] || fail "an install session was made"
  echo "✓ no install session for a stranger's key, OLD's debug key on $new_pkg, or a stranger's $old_pkg"

  echo "… the move: $new_pkg signed with the new key"
  line="$(open_with '[{"body":"sigcord update 1.0.1 (2002)","apk":"b-new-key.apk"}]' b-new-key.apk)"
  [[ "$line" == *"offer=1.0.1 (2002)"* ]] || fail "the new app wasn't offered: $line"
  # Checked at once (installing by itself): the move is shown, nothing installed.
  ui wait 'is a new app' 120 >/dev/null || fail "no word of the move"
  shot move-banner
  [ "$(sessions)" = "$before" ] || fail "an install session was made before the move screen"
  ! installed_new || fail "$new_pkg got installed before the person asked"
  [ "$(version)" = 2001 ] || fail "OLD's version changed to $(version)"
  ui tap 'Show me$' >/dev/null || fail "no Show me on the banner"
  ui wait 'sigcord has moved' 30 >/dev/null || fail "the move screen didn't open"
  sleep 1
  shot move-screen
  ui tap 'Install$' >/dev/null || fail "no Install on the move screen"
  # Our own Install would match too: Android's question first.
  local t0=$SECONDS
  until f="$(focus)" && [ -n "$f" ] && [[ "$f" != "$pkg/"* ]]; do
    (( SECONDS - t0 < 60 )) || fail "Android's question didn't come"
    sleep 1
  done
  ui wait '(Install|INSTALL)$' 60 >/dev/null || fail "Android didn't ask to install"
  shot move-confirm
  [ "$(sessions)" = $((before + 1)) ] && [ "$(new_sessions)" = $((new_before + 1)) ] ||
    fail "not one install session, for $new_pkg: $(sessions) from OLD (was $before), $(new_sessions) for $new_pkg (was $new_before)"
  ui tap '(Install|INSTALL)$' >/dev/null
  t0=$SECONDS
  until installed_new; do
    (( SECONDS - t0 < 120 )) || fail "$new_pkg didn't install"
    sleep 2
  done
  [ "$(adb shell dumpsys package "$new_pkg" | tr -d '\r' | sed -n 's/.*versionCode=\([0-9]*\).*/\1/p' | head -1)" = 2002 ] || fail "$new_pkg isn't 2002"
  local path
  path="$(adb shell pm path "$new_pkg" | tr -d '\r' | sed -n 's/^package://p' | head -1)"
  adb pull "$path" "$work/installed.apk" >/dev/null
  [ "$(signer "$work/installed.apk")" = "$new_fp" ] || fail "$new_pkg isn't signed with the new key"
  # Read whole first: grep -q's early exit would fail the pipe (pipefail).
  info="$(adb shell dumpsys package "$new_pkg" | tr -d '\r')"
  grep -q "installerPackageName=$old_pkg" <<<"$info" || fail "$new_pkg wasn't installed by OLD ($(grep -o 'installerPackageName=[^ ]*' <<<"$info" | head -1))"
  [ "$(version)" = 2001 ] || fail "OLD changed: $(version)"
  # As for every install here: no notification prompt over the screens.
  adb shell pm grant "$new_pkg" android.permission.POST_NOTIFICATIONS
  ui wait 'Installed' 60 >/dev/null || fail "the move screen doesn't say it's installed"
  shot move-installed
  echo "✓ $new_pkg 1.0.1 installed beside OLD, by OLD's one install session, signed with the new key"

  scroll_to 'Open the new sigcord' || fail "no Open the new sigcord"
  ui tap 'Open the new sigcord$' >/dev/null
  ui wait 'Welcome back' 60 >/dev/null || fail "the new app didn't open offering the move"
  [[ "$(focus)" == "$new_pkg/"* ]] || fail "the new app isn't in front: $(focus)"
  shot move-start
  press 'Link to its demo account$' "no Link to its demo account"
  asks_first "just linked"
  shot move-linked
  adb logcat -c
  local beside held; beside="$(beside)"
  # OLD held once the copy is with the new app, so that restores and can't
  # tell it; then both killed. Watching from before the tap: all of it takes
  # less than a second.
  hold_when "$old_pkg" "$new_pkg" files/move-in/backup.sgbackup &
  held=$!
  press 'Bring everything over$' "no Bring everything over"
  wait "$held" || exit 1
  t0=$SECONDS
  until [ -n "$(pref "$new_pkg" move owed)" ]; do
    (( SECONDS - t0 < 90 )) || fail "the new app didn't restore OLD's copy"
    sleep 0.5
  done
  has "$new_pkg" files/sg-demo-moved/messages.redb || fail "restored, and nothing's there"
  came_along "$beside"
  [[ "$(adb shell run-as "$new_pkg" cat files/appearance.json)" == *light* ]] || fail "OLD's theme didn't come along"
  # Not let go: it would still get what the new one had begun to say.
  adb shell am force-stop "$new_pkg"
  adb shell am force-stop "$old_pkg"
  ! moved_flag || fail "OLD heard it had moved: held too late"
  start_app "$new_pkg"
  ui wait 'Night Owls|#general|general' 90 >/dev/null || fail "the new app didn't open on what it restored"
  sleep 2
  shot move-restored
  ! has "$new_pkg" files/move-in || fail "the new app kept the copy"
  echo "✓ the new app, linked, asked OLD for everything and restored it; both killed before OLD heard, its next start told it"

  t0=$SECONDS
  until moved_flag; do
    (( SECONDS - t0 < 30 )) || fail "OLD didn't hear it had moved"
    sleep 1
  done
  adb shell am start -W -n "$activity" >/dev/null
  ui wait 'sigcord moved' 30 >/dev/null || fail "OLD doesn't say it moved"
  shot moved
  adb shell am force-stop "$pkg"
  adb logcat -c
  adb shell am start -W -n "$activity" >/dev/null
  ui wait 'sigcord moved' 60 >/dev/null || fail "OLD doesn't say it moved after a restart"
  sleep 5
  info="$(adb logcat -d -s flutter:I | tr -d '\r')"
  grep -q 'sigcord moved: this copy stays stopped' <<<"$info" || fail "OLD's start didn't stop at the move"
  info="$(ui dump)"
  ! grep -E -q 'Night Owls|#general' <<<"$info" || fail "OLD opened its account again"
  info="$(adb shell dumpsys activity services "$pkg")"
  ! grep -q StayConnectedService <<<"$info" || fail "OLD stays connected"
  shot moved-restarted
  echo "✓ OLD stopped for good: \"sigcord moved\", after a restart too, no account opened"
  ui tap 'Open App info$' >/dev/null || fail "no Open App info"
  ui wait '(Uninstall|UNINSTALL)$' 30 >/dev/null || fail "App info (with Uninstall) didn't open"
  [[ "$(focus)" == com.android.settings/* ]] || fail "App info isn't in front: $(focus)"
  shot moved-app-info
  adb shell input keyevent KEYCODE_BACK
  ui tap 'Open the new sigcord$' >/dev/null || fail "no Open the new sigcord"
  sleep 3
  [[ "$(focus)" == "$new_pkg/"* ]] || fail "the new app didn't open: $(focus)"
  echo "✓ OLD's App info and Open the new sigcord"
  # The person's part: uninstall OLD. What Android does there isn't ours.
  adb uninstall "$old_pkg" | tail -1
  adb shell am force-stop "$new_pkg"
  adb shell am start -W -n "$new_pkg/org.signalguilds.signal_guilds.MainActivity" >/dev/null
  ui wait 'Night Owls|#general|general' 90 >/dev/null || fail "the new app didn't open without OLD"
  shot move-done
  ours="$(( $(new_sessions) - new_before ))"
  [ "$ours" = 1 ] || fail "$ours install sessions for $new_pkg, not 1"
  adb shell am force-stop "$new_pkg"
  pkg="$new_pkg"
  echo "✓ the move: OLD uninstalled, $new_pkg runs on its own"
}

# Tap $1 once it's there, or fail with $2.
press() { ui wait "$1" "${3:-30}" >/dev/null && ui tap "$1" >/dev/null || fail "$2"; }
front() {
  local t0=$SECONDS f
  until f="$(focus)" && [[ "$f" == "$1/"* ]]; do
    (( SECONDS - t0 < 30 )) || fail "$1 isn't in front, $f is"
    sleep 1
  done
}
# Whether $1 is in the chat on screen, or a few screens up.
find_up() {
  local i
  for i in 1 2 3 4 5 6; do
    ui wait "$1" 2 >/dev/null 2>&1 && return 0
    adb shell input swipe 540 900 540 1700 300
    sleep 1
  done
  return 1
}
# A message of ours in OLD's demo, once that has filled in (its own messages
# come one by one, and push ours up the screen). The chat may keep its NEW line
# in view (docs/design/navigation.md, A jump holds its message): then down.
send_in_old() {
  local i
  ui wait 'Night Owls|#general|general' 90 >/dev/null || fail "OLD's demo didn't open"
  for ((i = 0; i < 20; i++)); do
    ui wait 'pushing the fix now' 3 >/dev/null 2>&1 && break
    ui tap 'Jump To Present' >/dev/null 2>&1 || true
  done
  (( i < 20 )) || fail "OLD's demo didn't fill in"
  press 'Message #general|\(text field\)' "no composer in OLD"
  sleep 1
  adb shell input text "$1"
  press 'Send( message)?$' "no Send in OLD"
  find_up "You.*$1" || fail "OLD didn't send $1"
}
main_of() { echo "$1/org.signalguilds.signal_guilds.MainActivity"; }
start_app() { adb shell am start -W -n "$(main_of "$1")" ${2:+--es sg_open "$2"} >/dev/null; }
# A boolean or a string of one of an app's preferences: pref PKG FILE NAME.
pref() { adb shell run-as "$1" cat "shared_prefs/$2.xml" 2>/dev/null | tr -d '\r' | sed -n -E "s/.*name=\"$3\"( value=\"([^\"]*)\"|>([^<]*)<).*/\2\3/p" | head -1; }

# The move to the sigcord Google Play installed (docs/design/updates.md, The
# move): PLAY, installed as the Play Store does, with no post in any group.
move_play() {
  local offer='The new sigcord is on this phone' t0 before before_new line
  echo "… the move to $new_pkg from Google Play (another key, no updater)"
  pkg="$old_pkg"
  adb uninstall "$old_pkg" >/dev/null 2>&1 || true
  adb uninstall "$new_pkg" >/dev/null 2>&1 || true
  adb install "$work/old.apk" | tail -1
  adb shell pm grant "$old_pkg" android.permission.POST_NOTIFICATIONS
  adb shell appops set "$old_pkg" REQUEST_INSTALL_PACKAGES allow
  activity="$(main_of "$old_pkg")"
  before="$(sessions)"

  echo "… refused: PLAY posted in the update group"
  line="$(open_with '[{"body":"sigcord update 1.0.1 (2002)","apk":"play.apk"}]' play.apk)"
  [[ "$line" == *"offer=1.0.1 (2002)"* ]] || fail "PLAY wasn't offered: $line"
  refused "says it.s the new sigcord \($new_pkg\), but isn.t signed with sigcord.s key" play-refused-from-group

  echo "… offered nothing: $new_pkg signed by a stranger, and an old package that is"
  # As the store installs, all of them: adb's -i.
  adb install -i com.android.vending "$work/b-wrong-key.apk" | tail -1
  before_new="$(new_sessions)"
  adb shell am force-stop "$old_pkg"
  start_app "$old_pkg"
  ui wait 'Night Owls|#general|general' 90 >/dev/null || fail "OLD's demo didn't open"
  sleep 5
  line="$(ui dump)"
  ! grep -q "$offer" <<<"$line" || fail "OLD offers to move to a stranger's $new_pkg"
  adb uninstall "$new_pkg" >/dev/null
  adb uninstall "$old_pkg" >/dev/null
  adb install "$work/old-wrong-key.apk" | tail -1
  adb install -i com.android.vending "$work/play.apk" | tail -1
  adb shell pm grant "$new_pkg" android.permission.POST_NOTIFICATIONS
  start_app "$new_pkg"
  ui wait 'Start with Signal' 90 >/dev/null || fail "PLAY's first screen isn't the usual one beside a stranger's old package"
  sleep 3
  line="$(ui dump)"
  ! grep -q 'Welcome back' <<<"$line" || fail "PLAY offers to move from a stranger's $old_pkg"
  shot play-start-alone
  adb uninstall "$new_pkg" >/dev/null
  adb uninstall "$old_pkg" >/dev/null
  echo "✓ nothing offered to or from a stranger's package"

  adb install "$work/old.apk" | tail -1
  adb shell pm grant "$old_pkg" android.permission.POST_NOTIFICATIONS
  before="$(sessions)"
  start_app "$old_pkg"
  ui wait 'Night Owls|#general|general' 90 >/dev/null || fail "OLD's demo didn't open"
  line="$(ui dump)"
  ! grep -q "$offer" <<<"$line" || fail "OLD offers a move with no new app here"
  adb install -i com.android.vending "$work/play.apk" | tail -1
  adb shell pm grant "$new_pkg" android.permission.POST_NOTIFICATIONS
  before_new="$(new_sessions)"
  ui wait "$offer" 30 >/dev/null || fail "OLD didn't offer the move as PLAY was installed"
  front "$old_pkg"
  shot play-banner
  echo "✓ installed while OLD was open: OLD offers the move, with no post in any group"

  press 'Later$' "no Later on the banner"
  sleep 1
  line="$(ui dump)"
  ! grep -q "$offer" <<<"$line" || fail "Later didn't put the banner away"
  adb shell am force-stop "$old_pkg"
  start_app "$old_pkg" drawer
  press 'Settings$' "no Settings" 90
  sleep 2
  line="$(ui dump)"
  ! grep -q "$offer" <<<"$line" || fail "the banner came back within the day"
  scroll_to 'Move to the new sigcord' || fail "Settings has no way to the move"
  shot play-settings-old
  # A day later.
  adb shell am force-stop "$old_pkg"
  local later; later="$(pref "$old_pkg" updates move_later)"
  [ -n "$later" ] || fail "Later wasn't noted"
  adb shell run-as "$old_pkg" sed -i "s/$later/$((later - 90000000))/" shared_prefs/updates.xml
  start_app "$old_pkg"
  ui wait "$offer" 90 >/dev/null || fail "the banner didn't come back a day later"
  echo "✓ Later: gone for the day, kept in Settings, back a day later"
  # Something only OLD has: a message of ours, to find in PLAY after the move.
  local word="itest$RANDOM$RANDOM" word2="gap$RANDOM$RANDOM"
  send_in_old "$word"
  shot play-message-old

  # PLAY, first opened: the same offer from its side.
  start_app "$new_pkg"
  ui wait 'Welcome back' 90 >/dev/null || fail "PLAY's first screen doesn't offer the move"
  front "$new_pkg"
  shot play-start

  # PLAY set up by itself (the demo standing for an account).
  adb shell am force-stop "$new_pkg"
  start_app "$new_pkg" move-linked
  press 'Start fresh instead$' "no Start fresh instead" 90
  press 'Just look around' "the usual start didn't come back"
  ui wait 'still running beside this one' 90 >/dev/null || fail "PLAY doesn't say OLD still runs beside it"
  shot play-both-running
  press 'What to do$' "no What to do"
  ui wait 'Keep this one as it is' 30 >/dev/null || fail "PLAY doesn't say what can be done"
  shot play-both-running-what
  press 'Open the old sigcord$' "no Open the old sigcord"
  front "$old_pkg"
  ui wait 'The new sigcord is set up already' 30 >/dev/null || fail "OLD doesn't see that PLAY is set up already"
  ui wait 'Installed, from Google Play' 10 >/dev/null || fail "OLD's install step isn't done"
  shot play-set-up-already
  # Started over. First as Play leaves one that was updated from a build before all this
  # and not opened since: only its files to go by, its process started by
  # OLD's asking alone.
  look_again() { adb shell input keyevent KEYCODE_HOME; sleep 1; adb shell am force-stop "$new_pkg"; adb logcat -c; start_app "$old_pkg"; sleep 4; }
  adb shell pm clear "$new_pkg" >/dev/null
  adb shell run-as "$new_pkg" mkdir -p files/signal/guild
  adb shell run-as "$new_pkg" touch files/signal/presage.db files/signal/guild/guild-state.json.z
  look_again
  ui wait 'The new sigcord is set up already' 10 >/dev/null || fail "OLD doesn't see that an updated, unopened PLAY has an account"
  adb shell pidof "$new_pkg" >/dev/null || fail "PLAY wasn't asked"
  # The code to link shown, never scanned: a database, and no account.
  adb shell run-as "$new_pkg" rm files/signal/guild/guild-state.json.z
  look_again
  line="$(ui dump)"
  ! grep -q 'is set up already' <<<"$line" || fail "OLD takes a PLAY that only showed the code to link for one set up"
  adb shell pidof "$new_pkg" >/dev/null || fail "PLAY wasn't asked"
  shot play-updated-unopened
  echo "✓ PLAY updated and not opened since: with an account, or only the code shown, told apart"
  adb shell pm clear "$new_pkg" >/dev/null
  adb shell pm grant "$new_pkg" android.permission.POST_NOTIFICATIONS
  # Linked to another account: nothing goes there.
  adb shell am force-stop "$new_pkg"
  adb shell run-as "$new_pkg" mkdir -p shared_prefs
  printf '<?xml version="1.0" encoding="utf-8" standalone="yes" ?>\n<map>\n    <boolean name="account" value="false" />\n    <boolean name="waiting" value="true" />\n    <string name="who">7c1d2e3f-4a5b-4c6d-8e7f-9a0b1c2d3e4f</string>\n</map>\n' > "$work/move.xml"
  adb push -q "$work/move.xml" /data/local/tmp/sg-move.xml >/dev/null
  adb shell run-as "$new_pkg" cp /data/local/tmp/sg-move.xml shared_prefs/move.xml
  adb shell rm -f /data/local/tmp/sg-move.xml
  look_again
  ui wait 'is linked to another Signal account' 10 >/dev/null || fail "OLD doesn't see that PLAY is linked to another account"
  scroll_to 'Bring everything over' || fail "no Bring everything over in OLD"
  shot play-another-account
  ui tap 'Bring everything over$' >/dev/null || true
  sleep 3
  front "$old_pkg"
  ! ui wait 'Bringing everything over|Carry on in the new' 2 >/dev/null 2>&1 || fail "OLD brings everything to another account"
  echo "✓ PLAY linked to another account: OLD says so, and brings nothing"
  adb shell pm clear "$new_pkg" >/dev/null
  adb shell pm grant "$new_pkg" android.permission.POST_NOTIFICATIONS

  # Anyone may call the two providers; they answer each other alone. adb's
  # shell stands for any other app.
  local m to
  adb logcat -c
  for to in "$old_pkg" "$new_pkg"; do
    for m in state want moved refused; do
      line="$(adb shell content call --uri "content://$to.move" --method "$m" --arg ACI 2>&1 | tr -d '\r')"
      [ "$line" = 'Result: null' ] || fail "$to answered a stranger's \"$m\": $line"
    done
  done
  logged 'from someone else' || fail "no word of a stranger's asking"
  ! moved_flag && [ -z "$(pref "$old_pkg" updates move_refused)" ] || fail "a stranger's word counted in OLD"
  echo "✓ a stranger's \"state\", \"want\", \"moved\" and \"refused\" get no answer from either, and do nothing"

  # The move. PLAY is linked (to OLD's demo account: a stand-in), and asks
  # before it starts; killed, it asks again.
  no_key_works
  start_app "$new_pkg"
  press 'Link to its demo account$' "no Link to its demo account" 90
  asks_first "just linked"
  shot play-linked
  adb shell am force-stop "$new_pkg"
  start_app "$new_pkg"
  asks_first "killed after linking"
  # Started by Android and not the person, as after a restart or an update of
  # its own with Stay connected on.
  # (Not force-stopped, which Android wouldn't start.)
  adb shell input keyevent KEYCODE_HOME
  sleep 1
  adb shell run-as "$new_pkg" kill -9 "$(pid_of "$new_pkg")"
  printf '<?xml version="1.0" encoding="utf-8" standalone="yes" ?>\n<map>\n    <boolean name="stay_connected" value="true" />\n</map>\n' > "$work/background.xml"
  adb push -q "$work/background.xml" /data/local/tmp/sg-background.xml >/dev/null
  adb shell run-as "$new_pkg" cp /data/local/tmp/sg-background.xml shared_prefs/background.xml
  adb shell rm -f /data/local/tmp/sg-background.xml
  adb logcat -c
  adb install -r -i com.android.vending "$work/play.apk" | tail -1
  before_new="$(new_sessions)"
  t0=$SECONDS
  until logged 'sigcord: linked, and asks what to start with'; do
    (( SECONDS - t0 < 60 )) || fail "PLAY wasn't started in the background, or didn't get to the question"
    sleep 1
  done
  sleep 5
  [[ "$(focus)" != "$new_pkg/"* ]] || fail "PLAY came in front by itself"
  unopened "started in the background"
  start_app "$new_pkg"
  asks_first "opened after a start in the background"
  shot play-asks-again
  echo "✓ PLAY linked, killed, and started in the background: it asks each time, and nothing has opened"

  # A stranger's hand-over does nothing: any app can start PLAY with these.
  adb logcat -c
  adb shell am start -n "$(main_of "$new_pkg")" --ez sg_move_in true --es sg_move_id stranger --es sg_move_key KEY --es sg_move_me ACI >/dev/null
  t0=$SECONDS
  until logged "isn't the old app's"; do
    (( SECONDS - t0 < 20 )) || fail "PLAY didn't notice a handover that isn't OLD's"
    sleep 1
  done
  asks_first "after a stranger's hand-over"
  echo "✓ a handover that isn't OLD's does nothing"

  # OLD meanwhile: it works, and says the new one waits.
  # (Not started over: its demo is another account each time.)
  start_app "$old_pkg"
  ui wait 'Linked$' 30 >/dev/null || fail "OLD's move screen doesn't say PLAY is linked"
  shot play-old-waits
  adb shell input keyevent KEYCODE_BACK
  ui wait 'The new sigcord is linked, and waits' 30 >/dev/null || fail "OLD doesn't say PLAY waits"
  shot play-banner-linked
  send_in_old "$word2"

  # Asked for everything. PLAY killed while OLD makes the copy: it comes all
  # the same, into a PLAY that OLD's opening started.
  start_app "$new_pkg"
  asks_first "before asking OLD"
  adb logcat -c
  press 'Bring everything over$' "no Bring everything over"
  t0=$SECONDS
  until logged 'asks for everything: yes'; do
    (( SECONDS - t0 < 30 )) || fail "OLD wasn't asked"
    sleep 0.1
  done
  hold "$old_pkg"
  adb shell am force-stop "$new_pkg"
  let_go "$old_pkg"
  front "$old_pkg"
  shot play-bringing
  t0=$SECONDS
  until [ -n "$(pid_of "$new_pkg")" ]; do
    (( SECONDS - t0 < 60 )) || fail "OLD didn't start PLAY again"
    sleep 0.1
  done
  hold_when "$new_pkg" "$new_pkg" files/move-in/backup.sgbackup
  no_key "OLD's copy handed over, in PLAY and not restored yet"
  has "$old_pkg" cache/shared/move/sigcord-move.sgbackup || fail "OLD's own copy went before PLAY was done"
  unopened "the copy just here"
  adb shell am force-stop "$new_pkg"
  start_app "$new_pkg"
  asks_first "killed with the copy just here"
  ! has "$new_pkg" files/move-in || fail "PLAY kept a copy it has no key for"
  no_key "killed with the copy"
  echo "✓ PLAY killed as OLD made the copy: it came all the same; killed with it: it asks again, nothing kept"

  survives "$old_pkg" "$new_pkg"
  start_app "$new_pkg"
  asks_first "ended in the middle of an answer"

  # Killed again and again, a little later each time, until it has restored.
  # The first time as the restore begins, which MoveIn.kt notes: in the demo
  # it can be over before a kill from here arrives.
  local n=0 asked=0 wait=0 pid beside begins; pid="$(pid_of "$old_pkg")" beside="$(beside)"
  ! adb shell run-as "$new_pkg" grep -qs restoring shared_prefs/move.xml || fail "PLAY is restoring, unasked"
  hold_when "$new_pkg" "$new_pkg" shared_prefs/move.xml restoring & begins=$!
  while :; do
    n=$((n + 1))
    [ "$n" -le 25 ] || fail "PLAY never restored in $n tries"
    adb logcat -c
    press 'Bring everything over$' "no Bring everything over (try $n)"
    if [ "$n" = 1 ]; then
      wait "$begins" || fail "PLAY never began to restore"
    else
      wait="$(awk "BEGIN { print ($n - 2) * 0.12 }")"
      t0=$SECONDS
      until logged "took in the old app's copy"; do
        (( SECONDS - t0 < 90 )) || fail "OLD gave no other copy (try $n)"
        sleep 0.05
      done
      sleep "$wait"
    fi
    adb shell am force-stop "$new_pkg"
    ! moved_flag || { has "$new_pkg" files/sg-demo-moved/messages.redb || fail "OLD stopped, and PLAY has nothing (try $n)"; }
    [ "$(pid_of "$old_pkg")" = "$pid" ] || { adb logcat -d | grep -E 'Killing|depends on provider' | tail -5; fail "OLD ended too (try $n)"; }
    start_app "$new_pkg"
    ui wait 'Bring everything over\?|Night Owls|#general|general' 90 >/dev/null || fail "PLAY didn't open (try $n)"
    line="$(ui dump)"
    grep -q 'Bring everything over?' <<<"$line" || break
    asks_first "try $n"
    asked=$((asked + 1))
  done
  echo "  killed ${wait}s after the copy came: restored (try $n; before that it asked again $asked times)"
  [ "$asked" -ge 1 ] || fail "PLAY was never killed before it had restored, so that proves nothing"
  no_key "restored"
  came_along "$beside"
  t0=$SECONDS
  until moved_flag; do
    (( SECONDS - t0 < 30 )) || fail "OLD didn't hear it had moved"
    sleep 1
  done
  ui wait 'moved. The old sigcord has stopped' 60 >/dev/null || fail "PLAY doesn't say OLD can go"
  shot play-moved
  # Both messages, the one from before PLAY was linked and the one between
  # that and the copy, once each.
  for m in "$word2" "$word"; do
    find_up "You.*$m" || fail "OLD's message $m isn't in PLAY"
    [ "$(ui dump | grep -c "You.*$m")" = 1 ] || fail "OLD's message $m is in PLAY more than once"
  done
  shot play-moved-message
  ! adb shell run-as "$new_pkg" ls files/move-in >/dev/null 2>&1 || fail "PLAY kept the copy"
  [ "$(sessions)" = "$before" ] && [ "$(new_sessions)" = "$before_new" ] || fail "an install session was made"
  press 'Uninstall it$' "no Uninstall it"
  ui wait '(Uninstall|UNINSTALL)$' 30 >/dev/null || fail "App info (with Uninstall) didn't open"
  shot play-uninstall-old
  adb shell input keyevent KEYCODE_BACK
  # Its Settings: Updates are Play's.
  adb shell am force-stop "$new_pkg"
  start_app "$new_pkg" drawer
  press 'Settings$' "no Settings" 90
  scroll_to 'From Google Play' || fail "PLAY's Settings doesn't say Google Play updates it"
  shot play-settings-new
  echo "✓ the move to PLAY: restored, OLD stopped, no install session, Uninstall offered, updates from Play"

  start_app "$old_pkg"
  ui wait 'sigcord moved' 60 >/dev/null || fail "OLD doesn't say it moved"
  shot play-old-stopped
  survives "$new_pkg" "$old_pkg"
  # Half-way regrets: PLAY uninstalled, all there is is OLD's.
  adb uninstall "$new_pkg" >/dev/null
  adb shell input keyevent KEYCODE_HOME
  start_app "$old_pkg"
  press 'Use this copy again$' "OLD can't be used again with PLAY gone"
  ui wait 'Night Owls|#general|general' 90 >/dev/null || fail "OLD didn't open again"
  ! moved_flag || fail "OLD still says it moved"
  shot play-old-again
  echo "✓ PLAY uninstalled: OLD runs again"
  adb uninstall "$old_pkg" >/dev/null
  pkg="$new_pkg"
}

android
