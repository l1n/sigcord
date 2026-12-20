#!/usr/bin/env bash
# Build RingRTC's Android AAR from source (see BUILDING-SIGCORD.md), and
# publish it as org.signal:ringrtc-android:$VERSION into out/maven, where the
# app's Gradle finds it (mobile/app/android, property sigcord.ringrtc.local).
#
#   third_party/ringrtc-android/build.sh
#
# Sources: src/ is RingRTC v2.78.1 as released (never edited). The build runs
# in out/tree, a copy of src/ with the Rust crates (src/rust, mrp, protobuf)
# and any Java API changes (src/android) taken from third_party/ringrtc when
# that exists: our patched copy, which the desktop builds too. So one patch
# serves both.
#
# WebRTC is Signal's prebuilt archive for Android (checksummed by RingRTC's own
# fetch-artifact.py); only RingRTC's Rust (libringrtc.so) and the AAR are built.
#
# Env:
#   RINGRTC_USE_PATCHED=auto   auto: third_party/ringrtc if it exists; 0: RingRTC
#                              as released (src/ only); 1: require the patch
#   RINGRTC_ARCHS="arm64"      GN arch names to build: arm64 (phone, emulator),
#                              x64, arm, x86. Each needs its rustup target.
#   RINGRTC_VERSION=2.78.1-sigcord   the Maven version to publish
#   RINGRTC_RUST_TOOLCHAIN     default: the one RingRTC pins (rust-toolchain)
#   RINGRTC_JAVA_HOME          a JDK >= 21 (libwebrtc.jar is Java 21 bytecode);
#                              default: the repo flake's ringrtc-jdk (jdk25)
#   ANDROID_HOME, ANDROID_NDK_HOME (defaults: ~/Library/Android/sdk, and its
#                              NDK that RingRTC names (build-aar.py's NDK_REVISION,
#                              28.0.13004108), else ndk/27.2.12479018 (mobile/build.sh's))
#
# Everything it downloads or builds stays in out/: the WebRTC archive, Rust
# crates (its own CARGO_HOME), Gradle and its caches (its own GRADLE_USER_HOME).
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
# protoc (PROTOC) from the repo's flake, and sg_nix_out for the JDK.
# shellcheck source=../../scripts/env.sh
source "$ROOT/scripts/env.sh"
SRC="$HERE/src"
PATCHED="$ROOT/third_party/ringrtc"
OUT="$HERE/out"
TREE="$OUT/tree"
BUILD="$OUT/build"
MAVEN="$OUT/maven"
GRADLE_HOME="$OUT/gradle-home"

USE_PATCHED="${RINGRTC_USE_PATCHED:-auto}"
ARCHS="${RINGRTC_ARCHS:-arm64}"
VERSION="${RINGRTC_VERSION:-2.78.1-sigcord}"
ANDROID_HOME="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
XCODE=/Applications/Xcode.app/Contents/Developer
PYTHON="${PYTHON:-$(command -v python3)}"

start=$SECONDS
mkdir -p "$OUT"

# 1. The tree to build: pristine RingRTC, with our patched crates if present.
#    Copied by content (-c) and without keeping the sources' times, so a file
#    that changes gets a new mtime and Cargo rebuilds it (third_party/ringrtc's
#    files can be older than our last build). Unchanged files keep theirs.
#    Gradle's project cache (.gradle) survives between runs.
if [ "$USE_PATCHED" = 1 ] && [ ! -d "$PATCHED/src/rust" ]; then
  echo "RINGRTC_USE_PATCHED=1 but $PATCHED/src/rust doesn't exist" >&2; exit 1
fi
overlay=()
if [ "$USE_PATCHED" = 1 ] || { [ "$USE_PATCHED" = auto ] && [ -d "$PATCHED/src/rust" ]; }; then
  for d in src/rust src/android mrp protobuf; do
    if [ -d "$PATCHED/$d" ]; then overlay+=("$d"); fi
  done
  echo "== Rust from $PATCHED (patched: ${overlay[*]})"
else
  echo "== Rust from $SRC (RingRTC as released)"
fi
excludes=(--exclude=/.gradle)
for d in ${overlay[@]+"${overlay[@]}"}; do excludes+=(--exclude="/$d/"); done
rsync -rlpc --delete "${excludes[@]}" "$SRC/" "$TREE/"
for d in ${overlay[@]+"${overlay[@]}"}; do
  rsync -rlpc --delete "$PATCHED/$d/" "$TREE/$d/"
done

webrtc_version=$(sed -n 's/^webrtc\.version=//p' "$TREE/config/version.properties")
toolchain="${RINGRTC_RUST_TOOLCHAIN:-$(tr -d '[:space:]' < "$TREE/rust-toolchain")}"

# The NDK RingRTC names (Signal links its releases with it), if installed;
# else the one mobile/build.sh uses, which links RingRTC fine too.
ndk_wanted=$(sed -n "s/^NDK_REVISION = '\(.*\)'.*/\1/p" "$TREE/bin/build-aar.py")
if [ -z "${ANDROID_NDK_HOME:-}" ]; then
  if [ -n "$ndk_wanted" ] && [ -d "$ANDROID_HOME/ndk/$ndk_wanted" ]; then
    ANDROID_NDK_HOME="$ANDROID_HOME/ndk/$ndk_wanted"
  else
    ANDROID_NDK_HOME="$ANDROID_HOME/ndk/27.2.12479018"
  fi
fi
ndk_version=$(sed -n 's/^Pkg.Revision *= *//p' "$ANDROID_NDK_HOME/source.properties")
echo "== NDK $ndk_version ($ANDROID_NDK_HOME)${ndk_wanted:+; RingRTC names $ndk_wanted}"

# 2. Signal's prebuilt WebRTC for Android (all four ABIs in one archive; only
#    the ones in RINGRTC_ARCHS are used). Downloaded once, checksum verified
#    against config/webrtc_artifact_checksums.json, unpacked where build-aar
#    expects it.
"$PYTHON" -I "$TREE/bin/fetch-artifact.py" -p android --release \
  --webrtc-version "$webrtc_version" --archive-dir "$OUT" -o "$BUILD"

# 3. A JDK >= 21: javac must read libwebrtc.jar, which is Java 21 bytecode.
#    (Android Studio's bundled JBR here is 17.)
java_home="${RINGRTC_JAVA_HOME:-}"
if [ -z "$java_home" ]; then
  java_home=$(sg_nix_out ringrtc-jdk)
fi
[ -x "$java_home/bin/javac" ] || { echo "no javac in $java_home (set RINGRTC_JAVA_HOME to a JDK >= 21)" >&2; exit 1; }

# RingRTC's protobuf crate runs prost-build, which needs protoc (from the
# repo's nix flake via scripts/env.sh, as in mobile/build.sh).
protoc="${PROTOC:-}"
[ -x "$protoc" ] || { echo "no protoc (set PROTOC, or see scripts/env.sh)" >&2; exit 1; }

# 4. Gradle settings for this build only (its own user home): no daemon left
#    behind, never install SDK packages, publish "to Maven Local" = out/maven,
#    and resolve plugins from Google's Maven and Maven Central only.
mkdir -p "$GRADLE_HOME/init.d" "$MAVEN"
cat > "$GRADLE_HOME/gradle.properties" <<EOF
org.gradle.daemon=false
android.builder.sdkDownload=false
systemProp.maven.repo.local=$MAVEN
EOF
cat > "$GRADLE_HOME/init.d/sigcord-repos.gradle" <<'EOF'
// sigcord: AGP comes from Google's Maven; skip the Gradle Plugin Portal.
settingsEvaluated { settings ->
    settings.pluginManagement.repositories.removeIf { repo ->
        repo instanceof MavenArtifactRepository && repo.url.host == 'plugins.gradle.org'
    }
}
EOF
# AGP 9.1.1 (RingRTC's) refuses build-tools older than 36.0.0. With 36
# installed, Gradle uses the real SDK. Without it (a fallback for machines
# that lack it), rather than install packages, Gradle gets its own view of
# the SDK in out/android-sdk: the installed platforms, and the newest
# installed build-tools presented as 36.0.0. (An AAR uses build-tools only
# for core-lambda-stubs.jar on javac's boot classpath; RingRTC has no AIDL or
# RenderScript.)
gradle_sdk="$ANDROID_HOME"
if ! ls -d "$ANDROID_HOME"/build-tools/36.* >/dev/null 2>&1; then
  newest=$(ls "$ANDROID_HOME/build-tools" | sort -V | tail -1)
  gradle_sdk="$OUT/android-sdk"
  bt="$gradle_sdk/build-tools/36.0.0"
  mkdir -p "$bt"
  ln -sfn "$ANDROID_HOME/platforms" "$gradle_sdk/platforms"
  for f in "$ANDROID_HOME/build-tools/$newest"/*; do
    case "${f##*/}" in package.xml|source.properties) ;; *) ln -sfn "$f" "$bt/" ;; esac
  done
  sed "s/build-tools;$newest/build-tools;36.0.0/; s|<major>[0-9]*</major><minor>[0-9]*</minor><micro>[0-9]*</micro>|<major>36</major><minor>0</minor><micro>0</micro>|" \
    "$ANDROID_HOME/build-tools/$newest/package.xml" > "$bt/package.xml"
  sed "s/^Pkg.Revision=.*/Pkg.Revision=36.0.0/" "$ANDROID_HOME/build-tools/$newest/source.properties" > "$bt/source.properties"
  echo "== build-tools 36 isn't installed: Gradle uses $newest as 36.0.0 ($gradle_sdk)"
else
  echo "== Gradle uses the SDK ($ANDROID_HOME, build-tools $(ls -d "$ANDROID_HOME"/build-tools/36.* | sort -V | tail -1 | sed 's|.*/||'))"
fi

# 5. RingRTC's own build-aar.py (Rust via cargo, then Gradle's assembleRelease
#    and publishToMavenLocal), with its ARCHS list narrowed. --ringrtc-only
#    skips compiling WebRTC (the prebuilt is used).
cd "$TREE"
env -i HOME="$HOME" USER="$USER" TERM="${TERM:-xterm}" LANG=en_US.UTF-8 \
  PATH="/usr/bin:/bin:/usr/sbin:/sbin:$HOME/.cargo/bin" \
  DEVELOPER_DIR="$XCODE" \
  RUSTUP_TOOLCHAIN="$toolchain" \
  CARGO_HOME="$OUT/cargo-home" \
  PROTOC="$protoc" \
  ANDROID_HOME="$gradle_sdk" ANDROID_NDK_HOME="$ANDROID_NDK_HOME" \
  JAVA_HOME="$java_home" \
  GRADLE_USER_HOME="$GRADLE_HOME" \
  "$PYTHON" -I - "$TREE/bin/build-aar.py" "$ARCHS" \
    --build-dir="$BUILD" \
    --webrtc-src-dir="$TREE/src/webrtc/src" \
    --gradle-dir="$TREE" \
    --publish-version="$VERSION" \
    --webrtc-version="$webrtc_version" \
    --ringrtc-only --release --install-local <<'PY'
import importlib.util, sys
script, archs = sys.argv[1], sys.argv[2].split()
spec = importlib.util.spec_from_file_location("build_aar", script)
build_aar = importlib.util.module_from_spec(spec)
spec.loader.exec_module(build_aar)
build_aar.ARCHS = archs
sys.argv = [script] + sys.argv[3:]
sys.exit(build_aar.main())
PY

aar="$MAVEN/org/signal/ringrtc-android/$VERSION/ringrtc-android-$VERSION.aar"
[ -f "$aar" ] || { echo "no AAR at $aar" >&2; exit 1; }
if ! cmp -s "$SRC/Cargo.lock" "$TREE/Cargo.lock"; then
  echo "note: cargo changed Cargo.lock (see diff $SRC/Cargo.lock $TREE/Cargo.lock)"
fi
echo "== built $aar ($(( (SECONDS - start) / 60 ))m$(( (SECONDS - start) % 60 ))s)"
unzip -l "$aar" | grep -E 'jni/|classes.jar|libs/'
