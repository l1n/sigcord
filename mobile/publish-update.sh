#!/usr/bin/env bash
# What to post in the update group for an Android build: the APK to attach
# and the exact text to go with it. It never sends anything: you post it
# yourself, from your own Signal app. See DESIGN.md, "Updates".
#
#   mobile/publish-update.sh [path/to.apk]
#
# Default APK: the arm64 release split of the direct build (Google Play's
# has no updater), as built by `./dev apk release`, or
#   cd mobile/app && flutter build apk --release --flavor direct --split-per-abi --target-platform android-arm64
# Always publish the same kind of build: a split's versionCode is 1000 × its
# ABI's number plus the build number (arm64: 2000 + n), so after a
# split, a universal APK (n) would be a downgrade Android refuses.
#
# The version comes from the APK itself (aapt, from the Android SDK's
# build-tools), else from pubspec.yaml. `./dev apk` sets each build's
# number from the time, always above the last (see scripts/mobile.sh).
#
# Env: ANDROID_HOME (default ~/Library/Android/sdk); JAVA_HOME, to print
# the signing key (else Android Studio's bundled Java, if it's there).
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
APP="$HERE/app"
PKG=com.noblejury.sigcord
# The old package: what testers' installs have until the move. Before it
# (no key pinned in app-signing-cert.sha256) its builds are routine
# updates; once a key is pinned, only the bridge (./dev apk bridge), the
# last one old installs update to, which moves them to com.noblejury.sigcord
# (docs/release/google-play.md, "Moving testers").
OLD_PKG=org.signalguilds.signal_guilds
apk="${1:-$APP/build/app/outputs/flutter-apk/app-arm64-v8a-direct-release.apk}"
[ -f "$apk" ] || { echo "No APK at $apk. Build one first (see the top of $0)." >&2; exit 1; }

sdk="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
bt="$(ls -d "$sdk"/build-tools/*/ 2>/dev/null | sort -V | tail -1 || true)"

pkg="" code="" name="" from=""
if [ -n "$bt" ] && [ -x "${bt}aapt" ]; then
  badge="$("${bt}aapt" dump badging "$apk" 2>/dev/null | head -1 || true)"
  pkg="$(sed -n "s/^package: name='\([^']*\)'.*/\1/p" <<<"$badge")"
  code="$(sed -n "s/.* versionCode='\([0-9]*\)'.*/\1/p" <<<"$badge")"
  name="$(sed -n "s/.* versionName='\([^']*\)'.*/\1/p" <<<"$badge")"
  from="read from the APK"
fi
if [ -z "$code" ]; then
  v="$(sed -n 's/^version:[[:space:]]*\([^[:space:]#]*\).*/\1/p' "$APP/pubspec.yaml" | head -1)"
  name="${v%%+*}"
  build="${v#*+}"
  [ "$build" = "$v" ] && build=1
  case "$(basename "$apk")" in
    *armeabi-v7a*) code=$((1000 + build)) ;;
    *arm64-v8a*) code=$((2000 + build)) ;;
    *x86_64*) code=$((4000 + build)) ;;
    *) code=$build ;;
  esac
  pkg=$PKG
  from="from pubspec.yaml (no aapt found): make sure it's what this APK was built from"
fi

[ "$pkg" = "$PKG" ] || [ "$pkg" = "$OLD_PKG" ] || { echo "$apk is $pkg, not sigcord ($PKG)." >&2; exit 1; }
pin="$(grep -v '^#' "$APP/android/app-signing-cert.sha256" 2>/dev/null | tr -d '[:space:]' || true)"
if [ "$pkg" = "$OLD_PKG" ] && [ -n "$pin" ]; then
  # A bridge that doesn't know the new key would refuse the move, and its
  # testers would be stranded on it.
  baked=""
  if [ -n "$bt" ] && [ -x "${bt}aapt2" ]; then
    baked="$("${bt}aapt2" dump xmltree --file AndroidManifest.xml "$apk" 2>/dev/null |
      grep -A1 'org.signalguilds.app_signer' | sed -n 's/.*"sha256:\([0-9a-f]*\)".*/\1/p' | head -1 || true)"
  fi
  [ "$baked" = "$pin" ] || { echo "$apk is the old package ($OLD_PKG), but doesn't know the new key (${baked:-none}, not ${pin:0:16}…): build the bridge with ./dev apk bridge." >&2; exit 1; }
fi
[[ "$name" =~ ^[0-9A-Za-z][0-9A-Za-z._+-]{0,39}$ ]] || { echo "versionName '$name' doesn't fit the update line; use digits, letters, . _ + -" >&2; exit 1; }

# Signal takes attachments up to 100 MiB.
bytes=$(wc -c <"$apk" | tr -d ' ')
if [ "$bytes" -gt $((100 * 1024 * 1024)) ]; then
  echo "$apk is $((bytes / 1024 / 1024)) MiB: over Signal's 100 MiB limit. Publish the arm64 split (see the top of $0)." >&2
  exit 1
fi

# The update config baked into this build. Without it, whoever installs
# this build never hears of the next one.
cfg="$(unzip -p "$apk" assets/flutter_assets/assets/update.json 2>/dev/null | tr -d '[:space:]' || true)"
if [ -z "$cfg" ] || [[ "$cfg" == *'"invite_link":""'* ]] || [[ "$cfg" == *'"publishers":[]'* ]]; then
  echo "This APK's update config is empty or missing (mobile/app/assets/update.json when it was built)." >&2
  echo "Testers who install it would get no more updates. Fill the file in, rebuild, and run this again." >&2
  [ "${ALLOW_EMPTY_CONFIG:-}" = 1 ] || { echo "(ALLOW_EMPTY_CONFIG=1 prints the post anyway.)" >&2; exit 1; }
fi

# The signing key, when there's a Java to run apksigner with.
java=""
if [ -n "${JAVA_HOME:-}" ] && [ -x "$JAVA_HOME/bin/java" ]; then
  java="$JAVA_HOME/bin/java"
elif [ -x "/Applications/Android Studio.app/Contents/jbr/Contents/Home/bin/java" ]; then
  java="/Applications/Android Studio.app/Contents/jbr/Contents/Home/bin/java"
fi
signer=""
if [ -n "$java" ] && [ -n "$bt" ] && [ -f "${bt}lib/apksigner.jar" ]; then
  signer="$("$java" -jar "${bt}lib/apksigner.jar" verify --print-certs "$apk" 2>/dev/null |
    sed -n 's/^Signer #1 certificate SHA-256 digest: //p' | head -1 || true)"
fi

echo "APK:      $apk ($((bytes / 1024 / 1024)) MiB)"
echo "Package:  $pkg"
if [ "$pkg" = "$OLD_PKG" ] && [ -n "$pin" ]; then
  echo "          The bridge: old installs update to it, and it moves them to $PKG."
elif [ "$pkg" = "$OLD_PKG" ]; then
  echo "          Before the move (no key pinned): a routine update."
fi
echo "Version:  $name ($code), $from"
if [ -n "$signer" ]; then
  echo "Signed:   SHA-256 $signer"
  echo "          Every update must be signed with this same key, or phones refuse it."
fi
echo
echo "In the update group, from your own Signal app: attach the APK above and send it with this text:"
echo
echo "sigcord update $name ($code)"
echo
echo "Nothing has been sent. Testers whose installed versionCode is below $code will be offered it."
