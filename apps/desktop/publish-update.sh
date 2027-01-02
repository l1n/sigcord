#!/usr/bin/env bash
# What to post in the update group for a Mac build: the zip to attach and
# the exact text to go with it. It never sends anything: you post it
# yourself, from your own Signal app. See DESIGN.md, "Mac updates through
# the same group".
#
#   apps/desktop/publish-update.sh [path/to/sigcord.app]
#   apps/desktop/publish-update.sh --published ZIP
#                                  that one has been posted (./dev publish
#                                  says so): of the zips beside it, the
#                                  newest three stay
#
# With no app given, it builds one as `./dev install` does (presage, debug
# build, bundle.sh), but into apps/desktop/target-signal/update/ rather
# than /Applications: nothing installed changes.
#
# It zips the app with ditto and signs the zip's bytes (Ed25519) with the
# key at ~/.config/sigcord/update-ed25519 (SIGCORD_UPDATE_KEY to use
# another), making that key, mode 600, the first time. The key is the
# trust root: back it up offline, never commit it. Its public half goes in
# apps/desktop/update-key.pub, committed, so every build trusts it; this
# refuses an app that doesn't carry that key or an update config, since
# whoever installs it would never hear of the next one
# (ALLOW_EMPTY_CONFIG=1 prints the post anyway).
#
# The build number (CFBundleVersion) is the build's time, from bundle.sh,
# so a later build is always newer. The version name is Cargo.toml's.
#
# It asks nothing, so `./dev publish --mac --yes` (scripts/bot.sh) runs it
# unattended. For ./dev bot test, with an APP given:
# SIGCORD_UPDATE_SIGNER, a sigcord-update-sign already built (no build
# here), and SIGCORD_UPDATE_OUT, where the zip goes.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
out="${SIGCORD_UPDATE_OUT:-$here/target-signal/update}"
signer="${SIGCORD_UPDATE_SIGNER:-$here/target-signal/debug/sigcord-update-sign}"
ID=org.signalguilds.desktop
die() { echo "$*" >&2; exit 1; }

# tidy ZIP: now that ZIP is posted, the zips made here before it go, but for
# the newest three, by their build numbers. Only files named as this script
# names them, in its own folder; never one newer than ZIP, nor the app.
tidy() {
  local posted="${1##*/}" file build n=0
  local named='^sigcord-mac-[0-9A-Za-z][0-9A-Za-z._+-]*-([0-9]{1,12}(\.[0-9]{1,12}){0,2})\.zip$'
  [[ "$posted" =~ $named ]] || return 0
  [ -f "$out/$posted" ] && [ "$(cd "$(dirname "$1")" && pwd -P)" = "$(cd "$out" && pwd -P)" ] || return 0
  while read -r build file; do
    n=$((n + 1))
    if [ "$file" = "$posted" ]; then posted=""; continue; fi
    # (Empty: ZIP was further up, so this one is older.)
    if [ "$n" -gt 3 ] && [ -z "$posted" ]; then rm -f "$out/$file" && echo "  deleted $file, an older one"; fi
  done < <(for file in "$out"/sigcord-mac-*.zip; do
    file="${file##*/}"
    if [[ "$file" =~ $named ]] && [ -f "$out/$file" ] && [ ! -L "$out/$file" ]; then echo "${BASH_REMATCH[1]} $file"; fi
  done | sort -t. -k1,1nr -k2,2nr -k3,3nr)
}
if [ "${1:-}" = --published ]; then tidy "${2:?--published needs the zip}"; exit 0; fi

if [ $# -ge 1 ]; then
  app="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
  [ -f "$app/Contents/Info.plist" ] || die "$1 isn't an app bundle"
  # Only the signing tool, unless one was given.
  [ -n "${SIGCORD_UPDATE_SIGNER:-}" ] || PRESAGE=1 "$here/build.sh" build -q --bin sigcord-update-sign
else
  PRESAGE=1 "$here/build.sh" build -q
  mkdir -p "$out"
  # An explicit destination (never /Applications), and not registered with
  # Launch Services: this copy is only for zipping.
  app="$(NO_REGISTER=1 "$here/bundle.sh" "$here/target-signal/debug/guild-desktop" "$out/sigcord.app")"
fi
[ -x "$signer" ] || die "no $signer: the build didn't make it"

plist="$app/Contents/Info.plist"
info() { /usr/bin/plutil -extract "$1" raw -o - "$plist" 2>/dev/null || true; }
id="$(info CFBundleIdentifier)"
name="$(info CFBundleShortVersionString)"
build="$(info CFBundleVersion)"
exe="$app/Contents/MacOS/$(info CFBundleExecutable)"
[ "$id" = "$ID" ] || die "$app is $id, not sigcord ($ID)."
[[ "$name" =~ ^[0-9A-Za-z][0-9A-Za-z._+-]{0,39}$ ]] || die "CFBundleShortVersionString '$name' doesn't fit the update line; use digits, letters, . _ + -"
[[ "$build" =~ ^[0-9]{1,12}(\.[0-9]{1,12}){0,2}$ ]] || die "CFBundleVersion '$build' isn't up to three numbers with dots."
[ -f "$exe" ] || die "$app has no executable at $exe"
/usr/bin/codesign --verify --strict "$app" 2>/dev/null || die "$app's code signature is broken; Macs would refuse it."

# The key, made the first time (printed lines: key=, public=).
keyinfo="$("$signer" --public)"
keyfile="$(sed -n 's/^key=//p' <<<"$keyinfo")"
public="$(sed -n 's/^public=//p' <<<"$keyinfo")"
[ -n "$public" ] || die "the signing tool gave no public key"

# What this app will trust and watch, read from its own binary: without
# them, whoever installs it never hears of the next update.
problems=()
committed="$(grep -v '^[[:space:]]*#' "$here/update-key.pub" | tr -d '[:space:]' || true)"
[ "$committed" = "$public" ] || problems+=("apps/desktop/update-key.pub doesn't hold this key. Put this line in it, commit it, and run this again (it rebuilds): $public")
LC_ALL=C grep -a -q -F "$public" "$exe" || problems+=("This app wasn't built with this key in update-key.pub, so it would refuse the next update.")
link="$(LC_ALL=C grep -a -o '"invite_link": *"[^"]*"' "$exe" | head -1 | sed 's/.*: *"\(.*\)"/\1/' || true)"
[ -n "$link" ] || problems+=("This app's update config is empty (mobile/app/assets/update.json when it was built), so it would never look for updates. Fill the file in and run this again.")
if [ ${#problems[@]} -gt 0 ]; then
  printf '%s\n' "${problems[@]}" >&2
  [ "${ALLOW_EMPTY_CONFIG:-}" = 1 ] || die "(ALLOW_EMPTY_CONFIG=1 prints the post anyway.)"
fi

mkdir -p "$out"
zip="$out/sigcord-mac-$name-$build.zip"
rm -f "$zip"
/usr/bin/ditto -c -k --norsrc --noextattr --noacl --keepParent "$app" "$zip"

# Signal takes attachments up to 100 MiB.
bytes=$(wc -c <"$zip" | tr -d ' ')
[ "$bytes" -le $((100 * 1024 * 1024)) ] || die "$zip is $((bytes / 1024 / 1024)) MiB: over Signal's 100 MiB limit."

signed="$("$signer" "$zip")"
sig="$(sed -n 's/^sig=//p' <<<"$signed")"
[ -n "$sig" ] || die "the signing tool gave no signature"

echo
echo "App:      $app"
echo "Zip:      $zip ($((bytes / 1024 / 1024)) MiB)"
echo "Version:  $name ($build)"
echo "Key:      $keyfile"
echo "          public key $public"
if grep -q '(new)' <<<"$keyinfo"; then
  echo "          A new key, made just now: back it up offline. Without it, installed copies can't be updated."
fi
echo
echo "In the update group, from your own Signal app: attach the zip above and send it with this text:"
echo
echo "sigcord update mac $name ($build)"
echo "sig=$sig"
echo
echo "Nothing has been sent. Macs running sigcord.app with a build below $build will offer it."
