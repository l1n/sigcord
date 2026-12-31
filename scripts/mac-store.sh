#!/usr/bin/env bash
# The Mac App Store's build of the desktop app, for ./dev mac-store: with real
# Signal, in Apple's sandbox, with no updater in it and the demo offered on the
# link window (guild_core::flavour). What it can and can't do there, and what
# you do at Apple: docs/release/apple.md.
#
#   mac-store unsigned   build/mac-store/sigcord.app, sandboxed and signed locally
#                        ("-"), checked for the update group and the updater
#   mac-store [build]    the same, exported for App Store Connect with the team and
#                        key ./dev ios-store uses -> build/out/sigcord-mac-store.pkg.
#                        It isn't uploaded: that's yours
#   mac-store try [ARG...]  a sandboxed copy with a bundle id of its own
#                        (app.sigcord.sandboxtest), so data, settings and
#                        permissions of its own, opened on the demo: to see what the
#                        sandbox stops. SG_TRY_OPEN=0 only makes it.
#                        SG_TRY_ENTITLEMENTS: another entitlements file.
#                        SG_TRY_SHOTS=GLOB[,GLOB...]: it draws those of ./dev
#                        shots' states instead, into its own folder, and quits.
#                        What the sandbox refused is listed at the end
#
# SG_MAC_STORE_ID: the bundle id (default app.sigcord, the iPhone's: one app
# at Apple for both; for good once the first build is up). It isn't the
# Mac app's we hand out, org.signalguilds.desktop, so the two can be on one
# Mac, and never share an account's files.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
desk="$root/apps/desktop"
work="$root/build/mac-store"
out="$root/build/out"
config="$root/mobile/app/assets/update.json"
mkdir -p "$work" "$out"
die() { echo "$*" >&2; exit 1; }

# make ID DEST ENTITLEMENTS [FEATURE]: the app at DEST (bundle.sh replaces
# what's there).
make() {
  local id="$1" dest="$2" ents="$3" features="app-store${4:+,$4}" p
  python3 -I "$root/scripts/store_check.py" blank "$config" "$work/update.json"
  echo "… building the App Store's sigcord (presage, no updater)"
  SG_STORE_UPDATE_JSON="$work/update.json" PRESAGE=1 "$desk/build.sh" build -q --bin guild-desktop --features "$features"
  # Put together from a copy of its own: ./dev install's build has the same name.
  mkdir -p "$work/stage"
  /bin/cp -cf "$desk/target-signal/debug/guild-desktop" "$work/stage/guild-desktop"
  NO_REGISTER=1 "$desk/bundle.sh" "$work/stage/guild-desktop" "$dest" >/dev/null
  p="$dest/Contents/Info.plist"
  plutil -replace CFBundleIdentifier -string "$id" "$p"
  codesign --force --sign - --identifier "$id" --entitlements "$ents" "$dest"
  codesign --verify --strict "$dest"
  codesign -d --entitlements - --xml "$dest" 2>/dev/null | plutil -extract 'com\.apple\.security\.app-sandbox' raw - >/dev/null ||
    die "✗ $dest isn't sandboxed"
  # The shots' states have made-up invite links of their own.
  [ -n "${4:-}" ] ||
    python3 -I "$root/scripts/store_check.py" check "$dest" --config "$config" || die "✗ $dest isn't a build for the App Store"
}

# archive APP: an .xcarchive around it in a new temporary folder, as Xcode
# would leave one: what its export signs. Prints where.
archive() {
  local a
  a="$(mktemp -d)/sigcord.xcarchive"
  mkdir -p "$a/Products/Applications"
  /bin/cp -c -R "$1" "$a/Products/Applications/sigcord.app"
  python3 -I - "$a" <<'PY'
import datetime, plistlib, sys
a = sys.argv[1]
app = plistlib.load(open(f"{a}/Products/Applications/sigcord.app/Contents/Info.plist", "rb"))
with open(f"{a}/Info.plist", "wb") as f:
    plistlib.dump({
        "ApplicationProperties": {
            "ApplicationPath": "Applications/sigcord.app",
            "Architectures": ["arm64"],
            **{k: app[k] for k in ("CFBundleIdentifier", "CFBundleShortVersionString", "CFBundleVersion")},
            "SigningIdentity": "-",
        },
        "ArchiveVersion": 2,
        "CreationDate": datetime.datetime.now(datetime.timezone.utc).replace(tzinfo=None),
        "Name": "sigcord",
        "SchemeName": "sigcord",
    }, f)
PY
  echo "$a"
}

cmd="${1:-build}"; shift || true
case "$cmd" in
  unsigned)
    make "${SG_MAC_STORE_ID:-app.sigcord}" "$work/sigcord.app" "$desk/store.entitlements"
    echo "✓ $work/sigcord.app, sandboxed, signed locally. No package: that needs your team (docs/release/apple.md)." ;;
  build)
    "$root/scripts/ios-adhoc.sh" store ready
    make "${SG_MAC_STORE_ID:-app.sigcord}" "$work/sigcord.app" "$desk/store.entitlements"
    archived="$(archive "$work/sigcord.app")"
    "$root/scripts/ios-adhoc.sh" store export "$archived" "$out/sigcord-mac-store.pkg"
    echo "✓ $out/sigcord-mac-store.pkg. Not uploaded: that's yours, in Transporter (docs/release/apple.md)." ;;
  try)
    app="$work/try/sigcord-sandbox.app"
    make app.sigcord.sandboxtest "$app" "${SG_TRY_ENTITLEMENTS:-$desk/store.entitlements}" ${SG_TRY_SHOTS:+screenshot}
    files="$HOME/Library/Containers/app.sigcord.sandboxtest/Data"
    echo "✓ $app (its files: $files)"
    [ "${SG_TRY_OPEN:-1}" != 0 ] || exit 0
    began="$(date '+%Y-%m-%d %H:%M:%S')"
    if [ -n "${SG_TRY_SHOTS:-}" ]; then
      mkdir -p "$files/tmp/shots"
      SIGNAL_GUILDS_SHOTS_ONLY="$SG_TRY_SHOTS" "$app/Contents/MacOS/guild-desktop" --demo --screenshot "$files/tmp/shots" "$@" || true
      echo "✓ $files/tmp/shots"
    else
      "$app/Contents/MacOS/guild-desktop" --demo "$@" || true
    fi
    echo "What the sandbox refused:"
    /usr/bin/log show --start "$began" --style compact --predicate 'process == "kernel" AND eventMessage CONTAINS "guild-desktop" AND eventMessage CONTAINS "deny"' 2>/dev/null |
      sed -nE 's/^.*Sandbox: guild-desktop\([0-9]+\) //p' | sort | uniq -c | sort -rn ;;
  *) awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "$0"; exit 2 ;;
esac
