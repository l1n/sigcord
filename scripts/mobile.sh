#!/usr/bin/env bash
# Mobile builds for ./dev:
#
#   apk [release|profile|debug] [play]
#                                Android: RingRTC and the Rust library if their sources
#                                changed, then the split arm64 APK, copied to
#                                build/out/sigcord-<mode>.apk (default release). play:
#                                Google Play's build instead, sigcord-play-<mode>.apk.
#                                Release APKs are signed with the release keys once
#                                there are some (scripts/signing.sh), else the debug key
#   apk bridge                   the bridge: the old package (org.signalguilds.signal_guilds),
#                                release, debug key, knowing the new key; it updates old
#                                installs and moves them to com.noblejury.sigcord ->
#                                build/out/sigcord-bridge.apk (docs/release/google-play.md)
#   ios-sim [--run]              iOS: the simulator's Rust library if its sources changed,
#                                then `flutter build ios --simulator`. --run builds with
#                                SG_AUTODEMO, runs it on the simulator, and saves a
#                                screenshot to build/out/ios-sim.png
#   release                      the whole release: Rust for Android, the release and
#                                profile APKs, Rust for iOS (device and simulator), then
#                                `./dev install` unless the Mac app is running
#                                (SG_SKIP_INSTALL=1 skips it too)
#   mobile-run [flutter args]    `flutter run` on a running emulator (else starts emulator
#                                1) for hot reload: for Dart-only changes
#   aab                          Google Play's App Bundle (the play flavour, release),
#                                signed with the upload key, -> build/out/sigcord-play.aab;
#                                checked (its signer, no install permission) before it's
#                                called done (docs/release/google-play.md)
#   test-kotlin                  the unit tests of the Kotlin that has no Android in it
#                                (whom the move from the old package trusts), on this Mac
#
# The Rust libraries are always built as the release ships them (FEATURES=presage
# PROFILE=release), so one build serves every command. apk and ios-sim skip that
# build when the checksum of its sources matches the one recorded at the last
# build (build/stamps/); with no record, when no source is newer than the
# library. Checksums rather than times, because a worktree's cloned libraries
# keep their old times. SG_FORCE_RUST=1 rebuilds anyway; `release` always runs
# cargo. Logs: build/logs/.
#
# SG_MADE_UP_WORDS=1 ./dev apk debug, or ios-sim: with the made-up language, en-XA
# (docs/design/languages.md).
#
# iOS simulator: SG_SIM_DEVICE (default "iPhone 17"), SG_SIM_RUNTIME ("iOS 26.3"),
# SG_SIM_WAIT (seconds before the screenshot, default 20).
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=env.sh
source "$root/scripts/env.sh"
app="$root/mobile/app"
out="$root/build/out"
logs="$root/build/logs"
stamps="$root/build/stamps"
mkdir -p "$out" "$logs" "$stamps"

# What the FFI library is built from (guild-ffi and its path dependencies).
ffi_srcs=(crates/guild-core{,-base,-files,-signal,-screens,-friends,-calls,-engine} crates/guild-tr words crates/guild-keystore crates/guild-map crates/guild-video-reactions
          mobile/rust/guild-ffi mobile/rust/guild-presage third_party/presage
          third_party/libsqlite3-sys
          mobile/rust/Cargo.toml mobile/rust/Cargo.lock mobile/rust/rust-toolchain
          mobile/build.sh)
rust_mode="presage release"
# SG_MADE_UP_WORDS=1: the made-up language in the library (docs/design/languages.md),
# which is a release one in every app. Recorded, so no other build takes it
# for its own; and never in what people get.
case "${1:-}" in release|aab) unset SG_MADE_UP_WORDS ;; esac
[ "${SG_MADE_UP_WORDS:-}" != 1 ] || rust_mode="$rust_mode, made-up language"

# The source files under PATHS (relative to the repo), build outputs and
# tests left out.
src_files() {
  (cd "$root" && find "$@" \( -name 'target' -o -name 'target-*' -o -name tests -o -name benches \
     -o -name examples -o -name out -o -name build -o -name .DS_Store \) -prune -o -type f -print) | LC_ALL=C sort
}
# A checksum of those files' names and contents.
src_sum() {
  local files; files="$(src_files "$@")"
  { echo "$files"; (cd "$root" && echo "$files" | tr '\n' '\0' | xargs -0 cat); } | cksum | tr -s ' ' '-'
}

# fresh NAME ARTIFACT SUM PATHS...: whether ARTIFACT was built from sources
# with checksum SUM.
fresh() {
  local name="$1" art="$2" sum="$3"; shift 3
  [ -f "$art" ] && [ "${SG_FORCE_RUST:-0}" != 1 ] || return 1
  if [ -f "$stamps/$name" ]; then
    [ "$(cat "$stamps/$name")" = "$rust_mode $sum" ]
    return
  fi
  # No record yet: go by times, and start the record if it's fresh.
  local newer
  newer="$(cd "$root" && find "$@" \( -name 'target' -o -name 'target-*' -o -name tests \) -prune \
             -o -type f -newer "$art" -print 2>/dev/null | head -1)"
  [ -z "$newer" ] && echo "$rust_mode $sum" > "$stamps/$name"
  [ -z "$newer" ]
}

# step LABEL LOGNAME CMD...: run CMD into build/logs/LOGNAME.log, say how it went.
step() {
  local label="$1" log="$logs/$2.log" t0=$SECONDS rc=0; shift 2
  echo "… $label (log: $log)"
  "$@" > "$log" 2>&1 || rc=$?
  if [ $rc -eq 0 ]; then echo "✓ $label ($((SECONDS - t0))s)"; return 0; fi
  echo "✗ $label ($((SECONDS - t0))s). From $log:"
  local errs; errs="$(grep -E '(^error|error:|Error:|FAILURE|BUILD FAILED|Failed)' "$log" | tail -25 || true)"
  if [ -n "$errs" ]; then echo "$errs"; else tail -25 "$log"; fi
  return $rc
}
in_app() { (cd "$app" && "$@"); }

# Android's RingRTC (built from source, third_party/ringrtc-android) when the
# app uses the local build: built if missing or its sources changed. An AAR
# already there with no record is taken as current.
ringrtc_android() {
  grep -q '^sigcord.ringrtc.local=true' "$app/android/gradle.properties" || return 0
  local aar sum
  aar="$(ls "$root"/third_party/ringrtc-android/out/maven/org/signal/ringrtc-android/*/ringrtc-android-*.aar 2>/dev/null | head -1 || true)"
  sum="$(src_sum third_party/ringrtc third_party/ringrtc-android/src third_party/ringrtc-android/build.sh)"
  if [ -n "$aar" ]; then
    [ -f "$stamps/ringrtc-android" ] || echo "$sum" > "$stamps/ringrtc-android"
    [ "$(cat "$stamps/ringrtc-android")" = "$sum" ] && return 0
  fi
  "$root/scripts/from-another.sh" build/stamps/ringrtc-android "$sum" third_party/ringrtc-android/out/maven && return 0
  step "RingRTC for Android, from source" ringrtc-android nice -n 5 "$root/third_party/ringrtc-android/build.sh"
  echo "$sum" > "$stamps/ringrtc-android"
}

# android_lib [force]: the Rust library for arm64-v8a.
android_lib() {
  local so="$app/android/app/src/main/jniLibs/arm64-v8a/libguild_ffi.so" sum
  sum="$(src_sum "${ffi_srcs[@]}")"
  if [ -z "${1:-}" ] && fresh android-arm64-v8a "$so" "$sum" "${ffi_srcs[@]}"; then
    echo "✓ Rust for Android is up to date"
    return 0
  fi
  step "Rust for Android ($rust_mode, arm64-v8a)" rust-android \
    env FEATURES=presage PROFILE=release ANDROID_ABIS=arm64-v8a nice -n 5 "$root/mobile/build.sh" android
  echo "$rust_mode $sum" > "$stamps/android-arm64-v8a"
}

# ios_libs [force] SDK...: the Rust staticlibs for those SDKs (iphoneos, iphonesimulator).
ios_libs() {
  local force=""; [ "${1:-}" = force ] && { force=1; shift; }
  local sum stale=() sdk
  # RingRTC too, when our copy of it changed (nothing to do otherwise).
  nice -n 5 "$root/mobile/build.sh" ringrtc-ios
  sum="$(src_sum "${ffi_srcs[@]}")"
  for sdk in "$@"; do
    if [ -n "$force" ] || ! fresh "ios-$sdk" "$app/ios/rust/$sdk/libguild_ffi.a" "$sum" "${ffi_srcs[@]}"; then stale+=("$sdk"); fi
  done
  if [ ${#stale[@]} -eq 0 ]; then echo "✓ Rust for iOS is up to date ($*)"; return 0; fi
  step "Rust for iOS ($rust_mode: ${stale[*]})" rust-ios \
    env FEATURES=presage PROFILE=release IOS_SDKS="${stale[*]}" nice -n 5 "$root/mobile/build.sh" ios
  for sdk in "${stale[@]}"; do echo "$rust_mode $sum" > "$stamps/ios-$sdk"; done
}

# check_pages ZIP PREFIX: every native library under PREFIX (lib/ in an
# APK, base/lib/ in a bundle) loads on a phone with 16 KB memory pages:
# each ELF LOAD segment aligned to 16 KB or more. Google Play refuses apps
# targeting Android 15+ with one that isn't, and such a phone can't load
# it. (Ours are packed compressed, so the zip's own alignment doesn't
# matter: Android extracts them at install.)
check_pages() {
  local zip="$1" prefix="$2" readelf tmp bad="" so align
  readelf="${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/27.2.12479018}/toolchains/llvm/prebuilt/darwin-x86_64/bin/llvm-readelf"
  [ -x "$readelf" ] || { echo "✗ no llvm-readelf at $readelf to check $zip's page alignment" >&2; return 1; }
  tmp="$(mktemp -d)"
  unzip -q -o "$zip" "${prefix}*.so" -d "$tmp" 2>/dev/null || true
  while IFS= read -r so; do
    align="$("$readelf" -lW "$so" | awk '$1 == "LOAD" { print $NF }' | sort -u | tr '\n' ' ')"
    for a in $align; do
      [ $((a)) -ge 16384 ] || bad="$bad ${so#"$tmp"/}($align)"
    done
  done < <(find "$tmp" -name '*.so')
  local n; n="$(find "$tmp" -name '*.so' | wc -l | tr -d ' ')"
  rm -rf "$tmp"
  [ "$n" -gt 0 ] || { echo "✗ no native libraries under $prefix in $zip to check" >&2; return 1; }
  if [ -n "$bad" ]; then
    echo "✗ $zip has native code aligned for 4 KB pages only:$bad (mobile/build.sh links ours for 16 KB)" >&2
    return 1
  fi
  echo "  16 KB pages: all $n native libraries aligned"
}

# check_pins FILE MANIFEST DIRECT: whom a release build trusts when the old
# package moves to the new one (Moving.kt). Never the test key of
# scripts/update-itest.sh; and a direct one (DIRECT=1) knows Google's
# certificates (play-signing-certs.sha256), or it couldn't hand over to the
# sigcord Play installed. MANIFEST: its merged manifest's strings.
check_pins() {
  local file="$1" manifest="$2" direct="$3" pins
  if grep -a -q test_play_signer <<<"$manifest"; then
    echo "✗ $file has the update test's extra key in its manifest: a release trusts no test key (app/build.gradle)" >&2
    return 1
  fi
  [ "$direct" = 1 ] || return 0
  pins="$(grep -v -e '^#' -e '^$' "$app/android/play-signing-certs.sha256" | paste -sd, -)"
  grep -q "sha256:$pins" <<<"$manifest" || { echo "✗ $file doesn't know Google's certificates (play-signing-certs.sha256): it couldn't move to the sigcord from Google Play" >&2; return 1; }
}

# An APK's manifest, readable.
apk_manifest() { "$(ls -d "$ANDROID_HOME"/build-tools/*/ | sort -V | tail -1)aapt2" dump xmltree --file AndroidManifest.xml "$1"; }

# Every APK gets a build number above the last, so phones take it as an
# update: Android offers one only for a higher versionCode, and
# --split-per-abi makes that 1000 × the ABI's number + the build number
# (arm64: 2000 + n). The build number is the UTC time as YMMDDhhmm, Y
# counted from 2020 (612151430: 2026-12-15 14:30), or one more than the
# last one used (build/stamps/build-number) when the clock gives no more,
# so it never goes down. That fits Android's 2100000000 until 2040. One per
# run: `./dev release`'s release and profile APKs share it.
build_no=""
set_build_number() {
  [ -z "$build_no" ] || return 0
  local f="${SG_BUILD_NUMBER_FILE:-$stamps/build-number}" t last
  t="$(date -u +%Y%m%d%H%M)"
  t="$((10#${t:0:4} - 2020))${t:4}"
  last="$(cat "$f" 2>/dev/null || true)"
  [[ "$last" =~ ^[0-9]+$ ]] || last=0
  build_no=$((10#$t > 10#$last ? 10#$t : 10#$last + 1))
  if [ $((build_no + 4000)) -gt 2100000000 ]; then
    echo "build number $build_no is past Android's largest versionCode: see set_build_number in $0" >&2
    return 1
  fi
  echo "$build_no" > "$f"
}

# apk_build MODE [FLAVOUR]: the split arm64 APK of the direct build (the
# default) or Google Play's (play), copied to build/out/sigcord-MODE.apk or
# sigcord-play-MODE.apk. Release builds get the release keys
# (scripts/signing.sh; app/build.gradle picks the one for the flavour).
apk_build() {
  local mode="$1" flavour="${2:-direct}" name="sigcord-$1.apk" log="apk-$1" sign=()
  [ "$flavour" = direct ] || { name="sigcord-$flavour-$mode.apk"; log="apk-$flavour-$mode"; }
  [ "$mode" != release ] || sign=("$root/scripts/signing.sh" exec)
  set_build_number
  step "APK ($flavour $mode, arm64, build $build_no)" "$log" in_app ${sign[@]+"${sign[@]}"} flutter build apk "--$mode" --flavor "$flavour" \
    --split-per-abi --target-platform android-arm64 --build-number "$build_no"
  rm -f "$out/$name"
  /bin/cp -c "$app/build/app/outputs/flutter-apk/app-arm64-v8a-$flavour-$mode.apk" "$out/$name"
  echo "  $out/$name (versionCode $((2000 + build_no)))"
  check_pages "$out/$name" lib/
  [ "$mode" != release ] || check_pins "$out/$name" "$(apk_manifest "$out/$name")" "$([ "$flavour" = direct ] && echo 1 || echo 0)"
}

apk() {
  local mode="${1:-release}" flavour="${2:-direct}"
  [ "${SG_MADE_UP_WORDS:-}" != 1 ] || [ "$mode" = debug ] || { echo "SG_MADE_UP_WORDS=1 is for ./dev apk debug" >&2; exit 2; }
  [ "$mode" != bridge ] || { bridge; return; }
  case "$mode" in release|profile|debug) ;; *) echo "usage: ./dev apk [release|profile|debug] [play] | bridge" >&2; exit 2 ;; esac
  case "$flavour" in direct|play) ;; *) echo "usage: ./dev apk [release|profile|debug] [play]" >&2; exit 2 ;; esac
  ringrtc_android
  android_lib
  apk_build "$mode" "$flavour"
}

# The bridge (docs/release/google-play.md, "Moving testers"): the last build
# of the old package, signed with the debug key as testers' installs are, so
# it updates them. It knows the new key (app-signing-cert.sha256, baked in)
# and moves them to com.noblejury.sigcord (Move.kt), so there must be one.
bridge() {
  local pin name=sigcord-bridge.apk
  pin="$(grep -v '^#' "$app/android/app-signing-cert.sha256" 2>/dev/null | tr -d '[:space:]' || true)"
  [ -n "$pin" ] || { echo "✗ app-signing-cert.sha256 is empty: the bridge must know the new key (./dev keys new first)" >&2; exit 1; }
  ringrtc_android
  android_lib
  set_build_number
  step "APK (bridge: old package, release, debug key, build $build_no)" apk-bridge in_app \
    env SG_APP_ID=org.signalguilds.signal_guilds SG_SIGN=debug flutter build apk --release --flavor direct \
    --split-per-abi --target-platform android-arm64 --build-number "$build_no"
  rm -f "$out/$name"
  /bin/cp -c "$app/build/app/outputs/flutter-apk/app-arm64-v8a-direct-release.apk" "$out/$name"
  check_pins "$out/$name" "$(apk_manifest "$out/$name")" 1
  echo "  $out/$name (versionCode $((2000 + build_no)); moves to com.noblejury.sigcord signed by ${pin:0:16}…)"
}

# Google Play's App Bundle: the play flavour, release, arm64 only (the
# Rust core is built for nothing else; see mobile/build.sh), signed with
# the upload key; Play re-signs what it serves with the app signing key.
# Its versionCode is the arm64 APK's for the same build (2000 + n), so a
# direct install and Play's compare as the same build. Before it's called
# done: the signer is the upload key (Play refuses a debug-signed one),
# and the manifest asks for no install permission (Play's Device and
# Network Abuse policy). Also: every native library aligned for 16 KB
# pages, and no update group's invite link.
aab() {
  ringrtc_android
  android_lib
  set_build_number
  local code=$((2000 + build_no)) aab="$out/sigcord-play.aab"
  step "AAB (play, release, arm64, versionCode $code)" aab-play in_app "$root/scripts/signing.sh" exec --need upload \
    flutter build appbundle --release --flavor play --target-platform android-arm64 --build-number "$code"
  rm -f "$aab"
  /bin/cp -c "$app/build/app/outputs/bundle/playRelease/app-play-release.aab" "$aab"
  local jhome="${JAVA_HOME:-/Applications/Android Studio.app/Contents/jbr/Contents/Home}" signer upload
  signer="$("$jhome/bin/keytool" -printcert -jarfile "$aab" 2>/dev/null | sed -n 's/^[[:space:]]*SHA256: //p' | head -1 | tr -d ':' | tr 'A-F' 'a-f')"
  upload="$("$root/scripts/signing.sh" fingerprint upload || true)"
  [ -n "$signer" ] && [ "$signer" = "$upload" ] || { echo "✗ $aab isn't signed with the upload key (signer ${signer:-none}, upload key ${upload:-unknown})" >&2; return 1; }
  check_pins "$aab" "$(unzip -p "$aab" base/manifest/AndroidManifest.xml | LC_ALL=C tr -d '\000')" 0 || return 1
  # The manifest is protobuf in a bundle, its strings plain.
  if unzip -p "$aab" base/manifest/AndroidManifest.xml | LC_ALL=C grep -a -q -e REQUEST_INSTALL_PACKAGES -e UpdateReceiver; then
    echo "✗ $aab asks to install packages: the play flavour mustn't (src/play)" >&2
    return 1
  fi
  if unzip -l "$aab" | grep -q -e 'base/lib/x86_64/' -e 'base/lib/armeabi-v7a/' -e 'base/lib/x86/'; then
    echo "✗ $aab carries native code for ABIs other than arm64-v8a, without Flutter's: those devices would crash" >&2
    return 1
  fi
  check_pages "$aab" base/lib/ || return 1
  # No update group in Play's build (app/build.gradle, PlayUpdateConfigTask),
  # checked as Apple's builds are.
  python3 -I "$root/scripts/store_check.py" check "$aab" --config "$app/assets/update.json" || return 1
  echo "  $aab (versionCode $code, signed with the upload key ${signer:0:16}…, no install permission, no update group)"
}

# The simulator's UDID: SG_SIM_DEVICE under SG_SIM_RUNTIME.
sim_udid() {
  local name="${SG_SIM_DEVICE:-iPhone 17}" runtime="${SG_SIM_RUNTIME:-iOS 26.3}"
  xcrun simctl list devices available | awk -v sec="-- $runtime --" -v nm="$name" '
    /^-- / { here = ($0 == sec); next }
    here { l = $0; sub(/^ +/, "", l)
           if (index(l, nm " (") == 1) { split(substr(l, length(nm) + 3), a, ")"); print a[1]; exit } }'
}

# Install and launch the autodemo build, screenshot it, and shut the
# simulator down again if this booted it.
sim_smoke() {
  local appdir="$1" udid bundle shot="$out/ios-sim.png" booted=0
  udid="$(sim_udid)"
  [ -n "$udid" ] || { echo "no simulator \"${SG_SIM_DEVICE:-iPhone 17}\" with ${SG_SIM_RUNTIME:-iOS 26.3} (xcrun simctl list devices)" >&2; return 1; }
  bundle="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$appdir/Info.plist")"
  if ! xcrun simctl list devices | grep -q "($udid) (Booted)"; then
    xcrun simctl boot "$udid"
    booted=1
    trap "xcrun simctl shutdown '$udid' 2>/dev/null || true" EXIT
  fi
  xcrun simctl bootstatus "$udid" -b >/dev/null
  xcrun simctl install "$udid" "$appdir"
  # SG_OPEN: a picture's run, so iOS doesn't ask about notifications over it.
  SIMCTL_CHILD_SG_OPEN="${SG_OPEN:-chat}" xcrun simctl launch --terminate-running-process "$udid" "$bundle" >/dev/null
  echo "… running $bundle on ${SG_SIM_DEVICE:-iPhone 17} ($udid); screenshot in ${SG_SIM_WAIT:-20}s"
  sleep "${SG_SIM_WAIT:-20}"
  xcrun simctl io "$udid" screenshot "$shot" >/dev/null 2>&1
  xcrun simctl terminate "$udid" "$bundle" 2>/dev/null || true
  if [ $booted = 1 ]; then xcrun simctl shutdown "$udid"; trap - EXIT; echo "✓ shut the simulator down"; fi
  echo "✓ screenshot: $shot"
}

ios_sim() {
  # Signed, not --no-codesign: on the simulator Xcode signs ad hoc ("Sign
  # to Run Locally", no team or profile), and only a signed build carries
  # the entitlements the simulator reads, so only it gets the app group
  # (the share inbox, the screen share's socket).
  local run=0 what="iOS simulator build" args=(--simulator)
  case "${1:-}" in
    --run) run=1; what="$what (SG_AUTODEMO)"; args+=(--dart-define=SG_AUTODEMO=true) ;;
    "") ;;
    *) echo "usage: ./dev ios-sim [--run]" >&2; exit 2 ;;
  esac
  ios_libs iphonesimulator
  step "$what" ios-sim in_app flutter build ios "${args[@]}"
  local appdir="$app/build/ios/iphonesimulator/Runner.app"
  echo "  $appdir"
  [ $run = 1 ] || return 0
  sim_smoke "$appdir"
}

release() {
  local t0=$SECONDS
  ringrtc_android
  android_lib force
  apk_build release
  apk_build profile
  ios_libs force iphoneos iphonesimulator
  if [ "${SG_SKIP_INSTALL:-0}" = 1 ]; then
    echo "- skipped the Mac app (SG_SKIP_INSTALL=1)"
  elif pgrep -f "sigcord.app/Contents/MacOS|guild-desktop" >/dev/null; then
    echo "- the Mac app is running, so it isn't reinstalled: quit it, then ./dev install"
  else
    step "Mac app (./dev install)" mac-install "$root/dev" install
    tail -1 "$logs/mac-install.log"
  fi
  echo "release done ($((SECONDS - t0))s):"
  for f in "$out/sigcord-release.apk" "$out/sigcord-profile.apk"; do
    [ -f "$f" ] && echo "  $f  sha256 $(shasum -a 256 "$f" | cut -c1-16)…"
  done
  return 0
}

mobile_run() {
  local serial
  serial="$("$SG_ADB" devices | awk '$2 == "device" && $1 ~ /^emulator-/ { print $1; exit }')"
  if [ -z "$serial" ]; then
    "$root/scripts/emu.sh" 1 start
    serial=emulator-5554
  fi
  cd "$app"
  # The direct build unless asked for another (--flavor play).
  case " $* " in *" --flavor"*) exec flutter run -d "$serial" "$@" ;; esac
  exec flutter run -d "$serial" --flavor direct "$@"
}

# The app's Kotlin with no Android in it (app/src/test), on this Mac.
test_kotlin() {
  ringrtc_android
  step "Kotlin unit tests" test-kotlin env JAVA_HOME="${JAVA_HOME:-/Applications/Android Studio.app/Contents/jbr/Contents/Home}" bash -c "cd '$app/android' && ./gradlew --console=plain :app:testDirectDebugUnitTest"
  grep -h -o '<testsuite [^>]*' "$app"/build/app/test-results/testDirectDebugUnitTest/*.xml | sed -E 's/<testsuite name="([^"]*)" tests="([0-9]*)" skipped="([0-9]*)" failures="([0-9]*)" errors="([0-9]*)".*/  \1: \2 tests, \3 skipped, \4 failed, \5 errors/'
  # A release build with the update test's extra key set doesn't start.
  local log="$logs/test-kotlin-release.log" v
  echo "… release builds refuse the update test's key (log: $log)"
  env JAVA_HOME="${JAVA_HOME:-/Applications/Android Studio.app/Contents/jbr/Contents/Home}" SG_TEST_PLAY_SIGNER_SHA256="$(printf '%064d' 0)" \
    bash -c "cd '$app/android' && ./gradlew --console=plain --continue :app:preDirectReleaseBuild :app:prePlayReleaseBuild" > "$log" 2>&1 || true
  for v in Direct Play; do
    grep -q "Execution failed for task ':app:noTestSigner${v}Release'" "$log" || { echo "✗ a $v release build would take SG_TEST_PLAY_SIGNER_SHA256: see $log" >&2; return 1; }
  done
  echo "✓ release builds refuse the update test's key"
}

cmd="${1:-}"; shift || true
case "$cmd" in
  apk) apk "$@" ;;
  aab) aab ;;
  ios-sim) ios_sim "$@" ;;
  ios-libs) [ $# -gt 0 ] || set -- iphoneos iphonesimulator; ios_libs "$@" ;;
  release) release ;;
  test-kotlin) test_kotlin ;;
  mobile-run) mobile_run "$@" ;;
  build-number) set_build_number; echo "$build_no" ;;   # the next APK's (scripts/bot-test.sh)
  android-lib) ringrtc_android; android_lib ;;          # for scripts/itest.sh
  sim-udid) sim_udid ;;
  *) sed -n '2,44p' "$0" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac
