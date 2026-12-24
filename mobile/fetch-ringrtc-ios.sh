#!/usr/bin/env bash
# Signal's prebuilt WebRTC for iOS, for the app's SignalRingRTC package
# (app/ios/SignalRingRTC/Package.swift): downloads the xcframework from
# Signal's build artifacts, checks it against the pinned SHA-256, and
# unpacks it into app/ios/SignalRingRTC/Frameworks (git-ignored). Does
# nothing when it's already there at this version. RingRTC itself is built
# from our patched copy (third_party/ringrtc-ios/build.sh).
#
#   mobile/fetch-ringrtc-ios.sh          (mobile/build.sh ios runs it)
#   FORCE=1 mobile/fetch-ringrtc-ios.sh  download again
#
# The pin is the checksum RingRTC v2.78.1 publishes (Package.swift,
# config/webrtc_artifact_checksums.json "ios-xcframework"); 2.78.0 had the
# same WebRTC. Bumping RingRTC: third_party/ringrtc/SIGCORD-PATCH.md.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="$HERE/app/ios/SignalRingRTC/Frameworks"

WEBRTC_VERSION=8127b
WEBRTC_URL="https://build-artifacts.signal.org/libraries/webrtc-${WEBRTC_VERSION}-ios-release.xcframework.zip"
WEBRTC_SHA256=c5a951b2a48c417e80b8ae61a787b09cb00c428a09437ce63cfc4e49fa664258

STAMP="$OUT/.version"
WANT="webrtc $WEBRTC_VERSION $WEBRTC_SHA256"
# (Before RingRTC was built here, the stamp named its download first.)
if [[ -z "${FORCE:-}" && -f "$STAMP" && "$(cat "$STAMP")" == *"$WANT" &&
      -d "$OUT/WebRTC.xcframework" ]]; then
  exit 0
fi

mkdir -p "$OUT"
work="$(mktemp -d "${TMPDIR:-/tmp}/ringrtc-ios.XXXXXX")"
trap 'rm -rf "$work"' EXIT

# fetch <url> <sha256> <name>: download, check, unpack <name>.xcframework.
fetch() {
  local url="$1" sum="$2" name="$3" zip="$work/$3.zip"
  echo "== $name.xcframework ($url)"
  curl -fsSL --retry 3 --proto '=https' --tlsv1.2 -o "$zip" "$url"
  local got
  got="$(shasum -a 256 "$zip" | cut -d' ' -f1)"
  if [[ "$got" != "$sum" ]]; then
    echo "error: $name: SHA-256 $got, expected $sum" >&2
    exit 1
  fi
  # The archive holds exactly <name>.xcframework/...
  if unzip -Z1 "$zip" | grep -qv "^$name\.xcframework/"; then
    echo "error: $name: unexpected paths in the archive" >&2
    exit 1
  fi
  mkdir -p "$work/$name"
  unzip -q "$zip" -d "$work/$name"
  rm -rf "${OUT:?}/$name.xcframework"
  mv "$work/$name/$name.xcframework" "$OUT/"
}

fetch "$WEBRTC_URL" "$WEBRTC_SHA256" WebRTC
echo "$WANT" > "$STAMP"
echo "WebRTC $WEBRTC_VERSION in $OUT"
