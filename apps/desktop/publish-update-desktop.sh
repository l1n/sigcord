#!/usr/bin/env bash
# What to post in the update group for a Linux or Windows build: the zip to
# attach and the exact text to go with it, as publish-update.sh is for the
# Mac. It never sends anything: you post it yourself, from your own Signal
# app. See DESIGN.md, Linux and Windows from the same group.
#
#   apps/desktop/publish-update-desktop.sh linux|windows [path/to/sigcord]
#
# With no folder given, it builds one on the build server with
# `./dev linux package` or `./dev windows package` (the release build with
# real Signal, the working copy's update.json in it) into
# build/out/<os>-package/sigcord. A folder given must be one of those: the
# program, its files, and sigcord-build.json (src/updates/folder.rs), whose
# build number is the build's time, so a later build is always newer.
#
# It zips the folder with sigcord-update-sign pack (the zip the app's own
# reader takes) and signs the zip's bytes with the same key as the Mac's
# updates (~/.config/sigcord/update-ed25519, or SIGCORD_UPDATE_KEY), made
# the first time, as publish-update.sh says. It refuses a build that
# doesn't carry that key or an update config, since whoever installs it
# would never hear of the next one (ALLOW_EMPTY_CONFIG=1 prints the post
# anyway). SIGCORD_UPDATE_SIGNER: a sigcord-update-sign already built (no
# build here); SIGCORD_UPDATE_OUT: where the zip goes.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
os="${1:-}"
case "$os" in linux|windows) ;; *) echo "usage: $0 linux|windows [path/to/sigcord]" >&2; exit 2 ;; esac
out="${SIGCORD_UPDATE_OUT:-$here/target-signal/update}"
signer="${SIGCORD_UPDATE_SIGNER:-$here/target-signal/debug/sigcord-update-sign}"
ID=org.signalguilds.desktop
die() { echo "$*" >&2; exit 1; }

if [ $# -ge 2 ]; then
  app="$(cd "$2" && pwd)"
else
  "$root/dev" "$os" package
  app="$root/build/out/$os-package/sigcord"
fi
[ -f "$app/sigcord-build.json" ] || die "$app has no sigcord-build.json: not a packaged sigcord folder"
# Only the signing tool, unless one was given.
[ -n "${SIGCORD_UPDATE_SIGNER:-}" ] || PRESAGE=1 "$here/build.sh" build -q --bin sigcord-update-sign
[ -x "$signer" ] || die "no $signer: the build didn't make it"

info() { sed -n "s/.*\"$1\": *\"\([^\"]*\)\".*/\1/p" "$app/sigcord-build.json" | head -1; }
id="$(info id)"
name="$(info name)"
build="$(info build)"
exe_name="$(info exe)"
exe="$app/$exe_name"
[ "$id" = "$ID" ] || die "$app is $id, not sigcord ($ID)."
[[ "$name" =~ ^[0-9A-Za-z][0-9A-Za-z._+-]{0,39}$ ]] || die "its name '$name' doesn't fit the update line; use digits, letters, . _ + -"
[[ "$build" =~ ^[0-9]{1,12}(\.[0-9]{1,12}){0,2}$ ]] || die "its build '$build' isn't up to three numbers with dots."
[[ "$exe_name" =~ ^[^/\\]+$ ]] && [ -f "$exe" ] || die "$app has no program at $exe"
# The other system's build, posted as this one's, would be refused by
# every copy; say so here.
magic="$(head -c 4 "$exe" | od -An -c | tr -d ' ')"
case "$os:$magic" in
  linux:177ELF|windows:MZ*) ;;
  *) die "$exe isn't a $os program" ;;
esac

# The key, made the first time (printed lines: key=, public=).
keyinfo="$("$signer" --public)"
keyfile="$(sed -n 's/^key=//p' <<<"$keyinfo")"
public="$(sed -n 's/^public=//p' <<<"$keyinfo")"
[ -n "$public" ] || die "the signing tool gave no public key"

# What this build will trust and watch, read from its own program.
problems=()
committed="$(grep -v '^[[:space:]]*#' "$here/update-key.pub" | tr -d '[:space:]' || true)"
[ "$committed" = "$public" ] || problems+=("apps/desktop/update-key.pub doesn't hold this key. Put this line in it, commit it, and run this again (it rebuilds): $public")
LC_ALL=C grep -a -q -F "$public" "$exe" || problems+=("This build wasn't made with this key in update-key.pub, so it would refuse the next update.")
link="$(LC_ALL=C grep -a -o '"invite_link": *"[^"]*"' "$exe" | head -1 | sed 's/.*: *"\(.*\)"/\1/' || true)"
[ -n "$link" ] || problems+=("This build's update config is empty (mobile/app/assets/update.json when it was built), so it would never look for updates. Fill the file in and run this again.")
if [ ${#problems[@]} -gt 0 ]; then
  printf '%s\n' "${problems[@]}" >&2
  [ "${ALLOW_EMPTY_CONFIG:-}" = 1 ] || die "(ALLOW_EMPTY_CONFIG=1 prints the post anyway.)"
fi

mkdir -p "$out"
zip="$out/sigcord-$os-$name-$build.zip"
rm -f "$zip"
"$signer" pack "$app" "$exe_name" "$zip"

# Signal takes attachments up to 100 MiB.
bytes=$(wc -c <"$zip" | tr -d ' ')
[ "$bytes" -le $((100 * 1024 * 1024)) ] || die "$zip is $((bytes / 1024 / 1024)) MiB: over Signal's 100 MiB limit."

signed="$("$signer" "$zip")"
sig="$(sed -n 's/^sig=//p' <<<"$signed")"
[ -n "$sig" ] || die "the signing tool gave no signature"

echo
echo "Folder:   $app"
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
echo "sigcord update $os $name ($build)"
echo "sig=$sig"
echo
echo "Nothing has been sent. $([ "$os" = linux ] && echo Linux || echo Windows) copies of sigcord with a build below $build will offer it."
