#!/usr/bin/env bash
# Signal's prebuilt RingRTC for iOS, for the app's SignalRingRTC package
# (app/ios/SignalRingRTC/Package.swift): downloads the two xcframeworks from
# Signal's build artifacts, checks them against the pinned SHA-256s, and
# unpacks them into app/ios/SignalRingRTC/Frameworks (git-ignored). Does
# nothing when they're already there at this version.
#
#   mobile/fetch-ringrtc-ios.sh          (mobile/build.sh ios runs it)
#   FORCE=1 mobile/fetch-ringrtc-ios.sh  download again
#
# The pins: WebRTC's checksum is the one RingRTC v2.78.0 publishes
# (Package.swift, config/webrtc_artifact_checksums.json "ios-xcframework").
# RingRTC publishes none for its FFI library, so that pin is the SHA-256 of
# the file as first downloaded (2026-12-14); its link-time version check
# (_ringrtcVersion_2_78_0, see FFIVersion.swift) catches a mismatched build.
# Bumping RingRTC: change the versions and pins here, and replace
# app/ios/SignalRingRTC/Sources with that tag's src/ios/SignalRingRTC/
# {SignalRingRTC,RingRTCFfi}.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="$HERE/app/ios/SignalRingRTC/Frameworks"

RINGRTC_VERSION=2.78.0
WEBRTC_VERSION=8127b
WEBRTC_URL="https://build-artifacts.signal.org/libraries/webrtc-${WEBRTC_VERSION}-ios-release.xcframework.zip"
WEBRTC_SHA256=c5a951b2a48c417e80b8ae61a787b09cb00c428a09437ce63cfc4e49fa664258
RINGRTC_URL="https://build-artifacts.signal.org/libraries/ringrtc-ios-build-v${RINGRTC_VERSION}.xcframework.zip"
RINGRTC_SHA256=dbc30aa4d07e7409cc9f13aae86629e1e4450ff0dba818d8d1ab270ad78601be

STAMP="$OUT/.version"
WANT="ringrtc $RINGRTC_VERSION $RINGRTC_SHA256 webrtc $WEBRTC_VERSION $WEBRTC_SHA256"
if [[ -z "${FORCE:-}" && -f "$STAMP" && "$(cat "$STAMP")" == "$WANT" &&
      -d "$OUT/WebRTC.xcframework" && -d "$OUT/LibRingRTCFfi.xcframework" ]]; then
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
fetch "$RINGRTC_URL" "$RINGRTC_SHA256" LibRingRTCFfi
echo "$WANT" > "$STAMP"
echo "RingRTC $RINGRTC_VERSION (WebRTC $WEBRTC_VERSION) in $OUT"
