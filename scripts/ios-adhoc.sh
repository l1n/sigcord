#!/usr/bin/env bash
# iOS Ad Hoc builds for ./dev ios-adhoc: the app signed by your Apple Developer
# team for the testers' registered iPhones. Step by step, with what you set up
# at Apple first: docs/release/ios-ad-hoc.md.
#
#   ios-adhoc [build]    archive a release build signed by your team and export an
#                        Ad Hoc IPA -> build/out/sigcord-<version>-<build>.ipa; with
#                        SG_IOS_OTA_URL, also build/out/ios-ota/ (manifest.plist, an
#                        install page and the IPA) to put on that https address
#   ios-adhoc check      what's set and what's missing, and each target's bundle id,
#                        entitlements and signing as the archive would use them
#                        (no build, no account; a placeholder team without one)
#   ios-adhoc unsigned   the same release archive for a generic iOS device, with no
#                        team: signed locally ("-", as on the simulator), so it installs
#                        nowhere, but it compiles, links, holds the extensions and
#                        carries the entitlements a team's build would
#   ios-adhoc devices    check the testers' UDIDs (SG_IOS_DEVICES) and write the file
#                        the developer portal's "Register Multiple Devices" takes
#   ios-adhoc ota [IPA]  (re)write build/out/ios-ota/ for IPA (default: the newest
#                        in build/out), e.g. after SG_IOS_OTA_URL changes
#   ios-adhoc inspect [IPA]  an IPA's profiles (devices, expiry) and entitlements
#   ios-adhoc store [build|unsigned|check]  the App Store's build of the same app
#                        (./dev ios-store; docs/release/apple.md): exported for App
#                        Store Connect -> build/out/sigcord-app-store.ipa, which this
#                        script doesn't upload. No update notice, the demo on the first
#                        screen (guild_core::flavour), and checked for the update group
#                        (store_check.py). Its own work folder, build/ios-store/
#   ios-adhoc store export ARCHIVE DEST  export another archive the same way
#                        (scripts/mac-store.sh's); store ready: whether it could
#   ios-adhoc sync [--dry-run] [--force] [--release]  iPhone sign-ups from the bot's server:
#                        register them at Apple (SG_IOS_ASC_KEY), build if one
#                        isn't in the last build, upload its install page
#                        (SG_IOS_OTA_REMOTE) and have the bot tell the testers
#                        (docs/release/ios-signup.md). --release: a new
#                        version for the iPhones that have the last one
#                        (./dev release-all --yes does it). It runs its own copy of
#                        guild-admind (build/ios-sync), renewed from target/ when
#                        a build there (./dev test-all) left a newer one
#   ios-adhoc sync rebuild  that copy built now from HEAD's Rust, in a folder of
#                        its own (also what sync does when there's no copy at all)
#   ios-adhoc sync check the App Store Connect key, read-only (counts only)
#   ios-adhoc sync agent install|remove|status|print  run sync every
#                        SG_IOS_SYNC_MINUTES (5) while this Mac is awake (launchd)
#
# Settings (SG_IOS_*) come from .dev.local, or the file SG_IOS_CONF names; see
# .dev.local.example. Without SG_IOS_TEAM, a device build signs with no
# entitlements (no app group, no communication notifications), so a free
# personal team or `flutter run` on a phone still works; with it, this script
# passes a generated xcconfig (-xcconfig, so it beats the project's settings
# for every target) that turns them on. The simulator always has the app group.
#
# This script never signs in to Apple. Automatic signing is xcodebuild's own
# -allowProvisioningUpdates (with the account in Xcode's settings, or an App
# Store Connect API key): it registers the bundle ids and capabilities under
# your team and makes the Ad Hoc profile from the devices registered there.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=env.sh
source "$root/scripts/env.sh"
app="$root/mobile/app"
ios="$app/ios"
out="$root/build/out"
logs="$root/build/logs"
# Who the build is for: testers' iPhones, or the App Store.
flavour=adhoc
work="$root/build/ios-adhoc"
if [ "${1:-}" = store ]; then flavour=store; work="$root/build/ios-store"; shift; fi
mkdir -p "$out" "$logs" "$work"

DEFAULT_BUNDLE=app.sigcord
# Only for `check` and `unsigned` without a team: shows where a team goes.
PLACEHOLDER_TEAM=TEAMID0000

conf="${SG_IOS_CONF:-$root/.dev.local}"
# shellcheck source=/dev/null
[ ! -f "$conf" ] || source "$conf"

team="${SG_IOS_TEAM:-}"
signing="${SG_IOS_SIGNING:-automatic}"
bundle="${SG_IOS_BUNDLE_ID:-$DEFAULT_BUNDLE}"
group="${SG_IOS_APP_GROUP:-group.$bundle}"
comm="${SG_IOS_COMM_NOTIFICATIONS:-1}"
widget="${SG_IOS_WIDGET:-0}"
identity="${SG_IOS_IDENTITY:-Apple Distribution}"
ota_url="${SG_IOS_OTA_URL:-}"
ota_url="${ota_url%/}"
devices="${SG_IOS_DEVICES:-}"
devices="${devices/#\~/$HOME}"
asc_key="${SG_IOS_ASC_KEY:-}"
asc_key="${asc_key/#\~/$HOME}"

die() { echo "$*" >&2; exit 1; }
# A path, with ~ for the home folder (bash 5.2+ would expand a bare ~ back).
tilde() { local h="~"; echo "${1/#$HOME/$h}"; }

# step LABEL LOGNAME CMD...: as scripts/mobile.sh's, into build/logs/LOGNAME.log.
step() {
  local label="$1" log="$logs/$2.log" t0=$SECONDS rc=0; shift 2
  echo "… $label (log: $log)"
  "$@" > "$log" 2>&1 || rc=$?
  if [ $rc -eq 0 ]; then echo "✓ $label ($((SECONDS - t0))s)"; return 0; fi
  echo "✗ $label ($((SECONDS - t0))s). From $log:"
  local errs; errs="$(grep -E '(^error|error:|Error:|FAILED|Failed|No profiles|requires a provisioning profile|No Accounts)' "$log" | sort -u | tail -25 || true)"
  if [ -n "$errs" ]; then echo "$errs"; else tail -25 "$log"; fi
  return $rc
}

# --- settings -----------------------------------------------------------------

# A value that goes into an xcconfig or a plist: one line, no macro or comment.
plain() { [[ "$1" != *$'\n'* && "$1" != *'$('* && "$1" != *'//'* ]]; }

# problems KIND: every missing or malformed setting, one per line ("" if none).
# KIND build needs a team; check and unsigned don't.
problems() {
  local kind="$1"
  if [ -z "$team" ]; then
    [ "$kind" = build ] && echo "SG_IOS_TEAM: your team ID, 10 letters and digits (developer.apple.com > Account > Membership details)"
  elif ! [[ "$team" =~ ^[A-Z0-9]{10}$ ]]; then
    echo "SG_IOS_TEAM: \"$team\" isn't a team ID (10 capital letters and digits)"
  fi
  case "$signing" in
    automatic)
      local n=0
      [ -n "$asc_key" ] && n=$((n + 1)); [ -n "${SG_IOS_ASC_KEY_ID:-}" ] && n=$((n + 1)); [ -n "${SG_IOS_ASC_ISSUER:-}" ] && n=$((n + 1))
      if [ $n -ne 0 ] && [ $n -ne 3 ]; then
        echo "SG_IOS_ASC_KEY, SG_IOS_ASC_KEY_ID, SG_IOS_ASC_ISSUER: all three or none (an App Store Connect API key; none: the account in Xcode's settings)"
      elif [ -n "$asc_key" ] && [ ! -f "$asc_key" ]; then
        echo "SG_IOS_ASC_KEY: no file at $asc_key"
      fi ;;
    manual)
      [ $flavour = adhoc ] || { echo "SG_IOS_SIGNING: only automatic for the App Store (its profiles have other names)"; return 0; }
      local v
      for v in SG_IOS_PROFILE_APP SG_IOS_PROFILE_SHARE SG_IOS_PROFILE_SCREENSHARE; do
        if [ -z "${!v:-}" ]; then echo "$v: the name of its Ad Hoc provisioning profile (manual signing)"
        elif ! plain "${!v}"; then echo "$v: one line, without \$( or //"; fi
      done ;;
    *) echo "SG_IOS_SIGNING: automatic or manual, not \"$signing\"" ;;
  esac
  [[ "$bundle" =~ ^[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)+$ ]] || echo "SG_IOS_BUNDLE_ID: \"$bundle\" isn't a bundle id (reverse-DNS: letters, digits, - and dots)"
  [[ "$group" =~ ^group\.[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)+$ ]] || echo "SG_IOS_APP_GROUP: \"$group\" isn't an app group id (group. then reverse-DNS)"
  case "$comm" in 0|1) ;; *) echo "SG_IOS_COMM_NOTIFICATIONS: 1 (on) or 0 (off)" ;; esac
  case "$widget" in 0|1) ;; *) echo "SG_IOS_WIDGET: 1 (in the build) or 0 (left out)" ;; esac
  plain "$identity" || echo "SG_IOS_IDENTITY: one line, without \$( or //"
  if [ -n "$ota_url" ] && ! [[ "$ota_url" =~ ^https://[A-Za-z0-9.-]+(:[0-9]+)?(/[A-Za-z0-9._~%!*+,;=:@/-]*)?$ ]]; then
    echo "SG_IOS_OTA_URL: an https:// address with no query, fragment or spaces (iOS installs only over https)"
  fi
  if [ -n "$devices" ] && [ ! -f "$devices" ]; then echo "SG_IOS_DEVICES: no file at $devices"; fi
  return 0
}

# require KIND: stop here, before building anything, if a setting is missing.
require() {
  local p; p="$(problems "$1")"
  [ -z "$p" ] && return 0
  {
    if [ $flavour = store ]; then
      echo "✗ ./dev ios-store: the App Store's builds use the Ad Hoc ones' settings."
    elif [ -z "$team" ] && [ "$1" = build ]; then
      echo "✗ ./dev ios-adhoc signs with your Apple Developer team, and none is set up."
    else
      echo "✗ ./dev ios-adhoc: some settings need fixing."
    fi
    echo "  Missing or wrong, in $(tilde "$conf"):"
    printf '%s\n' "$p" | sed 's/^/    /'
    echo "  What each one is: .dev.local.example. The whole setup at Apple, step by step:"
    echo "  docs/release/ios-ad-hoc.md. Without a team, \`./dev ios-adhoc unsigned\` checks the"
    echo "  build itself and \`./dev ios-adhoc check\` shows the signing settings."
  } >&2
  exit 1
}

# Xcode 15.3 renamed the export methods: ad-hoc to release-testing, app-store
# to app-store-connect (the old names still work there, deprecated).
export_method() {
  local v; v="$(xcodebuild -version 2>/dev/null | awk 'NR == 1 { print $2 }')"
  local major="${v%%.*}" minor; minor="$(echo "$v" | cut -d. -f2)"
  [[ "$major" =~ ^[0-9]+$ ]] || die "✗ xcodebuild doesn't answer (is Xcode installed and selected? xcode-select -p)"
  [[ "$minor" =~ ^[0-9]+$ ]] || minor=0
  if [ "$major" -gt 15 ] || { [ "$major" -eq 15 ] && [ "$minor" -ge 3 ]; }; then
    if [ $flavour = store ]; then echo app-store-connect; else echo release-testing; fi
  else
    if [ $flavour = store ]; then echo app-store; else echo ad-hoc; fi
  fi
}

# The settings this script overrides, for every target (-xcconfig beats the
# project's own). TEAM is the team to sign with. The per-target values go
# through $(TARGET_NAME), so the Swift packages' targets get none.
write_xcconfig() {
  local team="$1" f="$work/signing.xcconfig" runner_ent=Runner/Runner.entitlements
  [ "$comm" = 1 ] && runner_ent=Runner/RunnerCommunication.entitlements
  {
    echo "// Made by scripts/ios-adhoc.sh from .dev.local; don't edit (it's rewritten each run)."
    echo "DEVELOPMENT_TEAM = $team"
    echo "SG_APP_GROUP = $group"
    if [ $flavour = store ]; then
      echo "// The project's Store Build phase leaves the update group out."
      echo "SG_FLAVOUR = app-store"
      echo "// iPhone only: an app can take iPads in later, but never drop them"
      echo "// (docs/release/apple.md)."
      echo "TARGETED_DEVICE_FAMILY = 1"
    fi
    echo "// The project leaves device builds unentitled (no team, no app group);"
    echo "// with a team, each target gets its own file back."
    echo "SG_RUNNER_ENTITLEMENTS = $runner_ent"
    echo "SG_ENTITLEMENTS_Runner = \$(SG_RUNNER_ENTITLEMENTS)"
    echo "SG_ENTITLEMENTS_Share = Share/Share.entitlements"
    echo "SG_ENTITLEMENTS_ScreenShare = ScreenShare/ScreenShare.entitlements"
    echo "SG_ENTITLEMENTS_MapWidget = MapWidget/MapWidget.entitlements"
    echo "CODE_SIGN_ENTITLEMENTS = \$(SG_ENTITLEMENTS_\$(TARGET_NAME))"
    if [ "$widget" = 0 ]; then
      echo "// Its App ID isn't at Apple yet: built, but not put in the app, so the"
      echo "// export has nothing to register or sign for it."
      echo "SG_LEAVE_OUT_Runner = MapWidget.appex"
      echo "EXCLUDED_SOURCE_FILE_NAMES = \$(inherited) \$(SG_LEAVE_OUT_\$(TARGET_NAME))"
    fi
    if [ "$bundle" != "$DEFAULT_BUNDLE" ]; then
      echo "SG_BUNDLE_Runner = $bundle"
      echo "SG_BUNDLE_Share = $bundle.Share"
      echo "SG_BUNDLE_ScreenShare = $bundle.ScreenShare"
      echo "SG_BUNDLE_MapWidget = $bundle.MapWidget"
      echo "PRODUCT_BUNDLE_IDENTIFIER = \$(SG_BUNDLE_\$(TARGET_NAME):default=\$(inherited))"
    fi
    if [ "$signing" = manual ]; then
      echo "CODE_SIGN_STYLE = Manual"
      echo "CODE_SIGN_IDENTITY = $identity"
      echo "SG_PROFILE_Runner = ${SG_IOS_PROFILE_APP:-}"
      echo "SG_PROFILE_Share = ${SG_IOS_PROFILE_SHARE:-}"
      echo "SG_PROFILE_ScreenShare = ${SG_IOS_PROFILE_SCREENSHARE:-}"
      echo "PROVISIONING_PROFILE_SPECIFIER = \$(SG_PROFILE_\$(TARGET_NAME))"
    else
      echo "CODE_SIGN_STYLE = Automatic"
    fi
  } > "$f"
  echo "$f"
}

# ExportOptions.plist for an Ad Hoc export, or the App Store's: a file to
# upload by hand ("destination" export, never upload), numbered as we built it.
write_export_options() {
  local f="$work/ExportOptions.plist"
  python3 -I - "$f" "$(export_method)" "$team" "$signing" "$identity" "$bundle" \
    "${SG_IOS_PROFILE_APP:-}" "${SG_IOS_PROFILE_SHARE:-}" "${SG_IOS_PROFILE_SCREENSHARE:-}" <<'PY'
import plistlib, sys
f, method, team, style, identity, bundle, p_app, p_share, p_screen = sys.argv[1:]
o = {
    "method": method,
    "teamID": team,
    "signingStyle": style,
    "destination": "export",
    "thinning": "<none>",
    "stripSwiftSymbols": True,
}
if method.startswith("app-store"):
    del o["thinning"]
    o["manageAppVersionAndBuildNumber"] = False
    o["uploadSymbols"] = True
if style == "manual":
    o["signingCertificate"] = identity
    o["provisioningProfiles"] = {bundle: p_app, bundle + ".Share": p_share, bundle + ".ScreenShare": p_screen}
with open(f, "wb") as fh:
    plistlib.dump(o, fh)
PY
  echo "$f"
}

# xcodebuild's account arguments for automatic signing.
auth_args() {
  [ "$signing" = automatic ] || return 0
  echo -allowProvisioningUpdates
  if [ -n "$asc_key" ]; then
    printf '%s\n' -authenticationKeyPath "$asc_key" -authenticationKeyID "$SG_IOS_ASC_KEY_ID" -authenticationKeyIssuerID "$SG_IOS_ASC_ISSUER"
  fi
}

version_name() { sed -n 's/^version: *\([^+ ]*\).*/\1/p' "$app/pubspec.yaml" | head -1; }

# The update notice's state, from assets/update.json (lib/updates_ios.dart).
updates_state() {
  python3 -I - "$app/assets/update.json" <<'PY'
import json, sys
try:
    j = json.load(open(sys.argv[1]))
    ok = bool(j.get("invite_link")) and bool(j.get("publishers"))
except Exception:
    ok = False
print("on" if ok else "off")
PY
}

# --- the archive --------------------------------------------------------------

# flutter's part: Generated.xcconfig for a release build with BUILD, the Dart
# defines and the Swift package of plugins. Then xcodebuild does the rest,
# signing included, so flutter isn't to pick a signing identity
# (--no-codesign; it leaves nothing in Generated.xcconfig).
flutter_config() {
  local define="SG_ADHOC_BUILD=$1"
  [ $flavour = adhoc ] || define="SG_FLAVOUR=app-store"
  (cd "$app" && flutter build ios --config-only --release --no-codesign --build-name "$(version_name)" \
     --build-number "$1" "--dart-define=$define")
}

# archive XCCONFIG SIGN: Runner.xcarchive in build/ios-adhoc/ (or ios-store/). Its own
# DerivedData, so it never mixes with ios-sim's or another checkout's.
# SIGN 0: no team, signed locally ("-"), which needs no account and still
# signs in the entitlements (with signing off, Xcode skips them). The export
# signs it all again, so with an API key that's also how a build for the
# testers is archived (cloud_signed).
archive() {
  local xcc="$1" sign="$2" extra=()
  rm -rf "$work/Runner.xcarchive"
  if [ "$sign" = 1 ]; then
    while IFS= read -r a; do extra+=("$a"); done < <(auth_args)
  else
    extra=(CODE_SIGN_IDENTITY=- CODE_SIGN_STYLE=Manual AD_HOC_CODE_SIGNING_ALLOWED=YES
           PROVISIONING_PROFILE_SPECIFIER= DEVELOPMENT_TEAM=)
  fi
  xcodebuild archive -workspace "$ios/Runner.xcworkspace" -scheme Runner -configuration Release \
    -destination 'generic/platform=iOS' -archivePath "$work/Runner.xcarchive" \
    -derivedDataPath "$work/DerivedData" -xcconfig "$xcc" ${extra[@]+"${extra[@]}"}
}

# With an App Store Connect key, Xcode's export has Apple sign with the
# team's cloud-managed certificate, whose private key never comes here. So
# nothing asks for the login keychain's password: a development certificate
# there made codesign ask, and a sync with nobody at the Mac waited on that
# window for half an hour (2026-12-22).
cloud_signed() { [ "$signing" = automatic ] && [ -n "$asc_key" ]; }

# The entitlements signed into the archive's app and extensions.
show_entitlements() {
  local a="$work/Runner.xcarchive/Products/Applications/Runner.app" p e="$work/entitlements.plist"
  for p in "$a" "$a"/PlugIns/*.appex; do
    [ -d "$p" ] || continue
    codesign -d --entitlements - --xml "$p" > "$e" 2>/dev/null || : > "$e"
    python3 -I - "$e" "$(basename "$p")" <<'PY'
import plistlib, sys
f, name = sys.argv[1:]
try:
    d = plistlib.load(open(f, "rb"))
except Exception:
    d = {}
keep = {k.rsplit(".", 1)[-1]: v for k, v in d.items()
        if k in ("com.apple.security.application-groups", "com.apple.developer.usernotifications.communication",
                 "com.apple.developer.team-identifier")}
print(f"  {name:<18} " + (", ".join(f"{k}={v}" for k, v in sorted(keep.items())) or "(no entitlements)"))
PY
  done
  rm -f "$e"
}

# The archive's app: version, build, and the extensions inside.
show_archive() {
  local a="$work/Runner.xcarchive/Products/Applications/Runner.app" p
  [ -d "$a" ] || die "✗ no Runner.app in the archive ($work/Runner.xcarchive)"
  p="$a/Info.plist"
  echo "  app: $(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$p") $(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$p") ($(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "$p")), $(lipo -archs "$a/Runner" 2>/dev/null)"
  for p in "$a"/PlugIns/*.appex; do
    [ -d "$p" ] || continue
    echo "  extension: $(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$p/Info.plist") ($(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "$p/Info.plist"))"
  done
}

# Every function of the Rust library that Dart looks up by name is in the
# archive's app. The linker drops those nothing else calls unless
# Rust.xcconfig names them, and an app without one of them starts nothing on
# any iPhone, which no simulator shows (its builds drop nothing).
check_library() {
  local looked have missing
  looked="$(grep -rhoE "'sg_[a-z0-9_]+'" "$app/lib" --include='*.dart' | tr -d "'" | sort -u)"
  have="$(xcrun nm -gU "$work/Runner.xcarchive/Products/Applications/Runner.app/Runner" | sed -n 's/^.* _\(sg_[a-z0-9_]*\)$/\1/p' | sort -u)"
  grep -qx sg_start <<< "$looked" || die "✗ found no functions that Dart looks up in $app/lib: check_library needs a look"
  missing="$(comm -23 <(printf '%s\n' "$looked") <(printf '%s\n' "$have"))"
  [ -z "$missing" ] || die "✗ the built app lacks $(tr '\n' ' ' <<< "$missing"), which Dart looks up: it wouldn't start on any iPhone. Name it in mobile/app/ios/Flutter/Rust.xcconfig"
  echo "  the library's $(wc -l <<< "$looked" | tr -d ' ') functions Dart looks up are all in it"
}

# --- after the export: what the IPA holds -------------------------------------

# inspect IPA: the profile each part carries (team, devices, expiry) and the
# entitlements signed in, and which of SG_IOS_DEVICES the profile leaves out.
inspect_ipa() {
  local ipa x="$work/inspect" part
  ipa="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
  rm -rf "$x"; mkdir -p "$x"
  (cd "$x" && unzip -q "$ipa")
  for part in "$x"/Payload/Runner.app "$x"/Payload/Runner.app/PlugIns/*.appex; do
    [ -d "$part" ] || continue
    security cms -D -i "$part/embedded.mobileprovision" > "$part.profile.plist" 2>/dev/null || { echo "  $(basename "$part"): no profile in it"; continue; }
    codesign -d --entitlements - --xml "$part" > "$part.ent.plist" 2>/dev/null || true
  done
  python3 -I - "$x/Payload" "$devices" <<'PY'
import datetime, os, plistlib, re, sys
payload, devices = sys.argv[1:]
udid = re.compile(r"^([0-9A-F]{8}-[0-9A-F]{16}|[0-9A-F]{40})$")
want = {}
if devices:
    for line in open(devices, encoding="utf-8"):
        line = line.split("#", 1)[0].strip()
        u, _, name = line.partition("\t") if "\t" in line else line.partition(" ")
        if udid.match(u.strip().upper()):
            want.setdefault(u.strip().upper(), name.strip())
parts = [os.path.join(payload, "Runner.app")]
plug = os.path.join(parts[0], "PlugIns")
if os.path.isdir(plug):
    parts += [os.path.join(plug, p) for p in sorted(os.listdir(plug)) if p.endswith(".appex")]
now = datetime.datetime.now(datetime.timezone.utc)
first, app_devs = None, set()
for part in parts:
    name = os.path.basename(part)
    try:
        prof = plistlib.load(open(part + ".profile.plist", "rb"))
    except Exception:
        continue
    ent = {}
    try:
        ent = plistlib.load(open(part + ".ent.plist", "rb"))
    except Exception:
        pass
    exp = prof["ExpirationDate"].replace(tzinfo=datetime.timezone.utc)
    devs = {d.upper() for d in prof.get("ProvisionedDevices", [])}
    groups = ent.get("com.apple.security.application-groups", [])
    extra = []
    if groups:
        extra.append("app group " + ", ".join(groups))
    if ent.get("com.apple.developer.usernotifications.communication"):
        extra.append("communication notifications")
    print(f"  {name}: profile \"{prof.get('Name', '?')}\", {len(devs)} devices, expires {exp:%Y-%m-%d}"
          + (f"; {', '.join(extra)}" if extra else "; no entitlements"))
    first = exp if first is None else min(first, exp)
    if name == "Runner.app":
        app_devs = devs
if first is not None and (first - now).days < 30:
    print(f"  ! its profile expires in {(first - now).days} days ({first:%Y-%m-%d}): after that the app won't open. Rebuild before then.")
missing = [f"{u} ({n})" if n else u for u, n in want.items() if u not in app_devs] if want else []
if missing:
    print(f"  ! {len(missing)} of SG_IOS_DEVICES aren't in this build's profile, so it won't install there:")
    for m in missing:
        print("      " + m)
    print("    Register them (./dev ios-adhoc devices), then build again.")
elif want:
    print(f"  every device in SG_IOS_DEVICES ({len(want)}) is in the profile")
PY
}

# --- over the air -------------------------------------------------------------

# ota IPA: build/out/ios-ota/, the files to put at SG_IOS_OTA_URL: the IPA,
# manifest.plist (what iOS reads), icons, and index.html with the install link.
ota() {
  local ipa="$1" d="$out/ios-ota" info bundle_id short build name icon
  [ -n "$ota_url" ] || die "✗ SG_IOS_OTA_URL isn't set: the https address the files will be at (.dev.local.example)"
  [ -f "$ipa" ] || die "✗ no IPA at $ipa"
  info="$work/ota-Info.plist"
  unzip -p "$ipa" 'Payload/Runner.app/Info.plist' > "$info"
  bundle_id="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$info")"
  short="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$info")"
  build="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "$info")"
  name="sigcord-$short-$build.ipa"
  rm -rf "$d"; mkdir -p "$d"
  /bin/cp -c "$ipa" "$d/$name" 2>/dev/null || /bin/cp "$ipa" "$d/$name"
  icon="$ios/Runner/Assets.xcassets/AppIcon.appiconset/Icon-App-1024x1024@1x.png"
  sips -z 57 57 "$icon" --out "$d/icon-57.png" >/dev/null
  sips -z 512 512 "$icon" --out "$d/icon-512.png" >/dev/null
  python3 -I - "$d" "$ota_url" "$name" "$bundle_id" "$short" "$build" <<'PY'
import html, plistlib, sys, urllib.parse
d, base, ipa, bundle, short, build = sys.argv[1:]
manifest = {"items": [{
    "assets": [
        {"kind": "software-package", "url": f"{base}/{ipa}"},
        {"kind": "display-image", "url": f"{base}/icon-57.png"},
        {"kind": "full-size-image", "url": f"{base}/icon-512.png"},
    ],
    "metadata": {"bundle-identifier": bundle, "bundle-version": short, "kind": "software", "title": "sigcord"},
}]}
with open(f"{d}/manifest.plist", "wb") as f:
    plistlib.dump(manifest, f)
link = "itms-services://?action=download-manifest&url=" + urllib.parse.quote(f"{base}/manifest.plist", safe="")
e = html.escape
page = f"""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex, nofollow">
<title>Install sigcord {e(short)} ({e(build)})</title>
<style>
  body {{ font: 17px -apple-system, system-ui, sans-serif; margin: 2em auto; max-width: 32em; padding: 0 1em; color: #17181C; }}
  a.install {{ display: inline-block; background: #E8503A; color: #fff; padding: .7em 1.4em; border-radius: .6em; text-decoration: none; font-weight: 600; }}
  p.small {{ color: #555; font-size: 15px; }}
</style>
</head>
<body>
<h1>sigcord {e(short)}</h1>
<p>Test build {e(build)}, for iPhones registered for it.</p>
<p><a class="install" href="{e(link)}">Install</a></p>
<p class="small">Open this page in Safari on the iPhone. If it says it can't install the app, this
iPhone isn't in this build yet: send its UDID to whoever makes the builds and wait for the next one.
After installing, the app opens only on the iPhones it was built for.</p>
<p class="small">On a Mac instead: download <a href="{e(ipa)}">{e(ipa)}</a> and drag it onto the
iPhone in Finder (or add it in Apple Configurator).</p>
</body>
</html>
"""
with open(f"{d}/index.html", "w", encoding="utf-8") as f:
    f.write(page)
PY
  echo "✓ over-the-air files: $d"
  echo "  Put everything in it at $ota_url/ (https with a certificate iOS trusts),"
  echo "  then send testers $ota_url/index.html to open in Safari."
  echo "  To tell installed Ad Hoc builds (they look in the update group), post:"
  echo "    ./dev bot announce \"\$(printf 'sigcord update ios %s (%s)\\n%s' '$short' '$build' '$ota_url/index.html')\""
  echo "  (without --yes it only shows what it would send)."
}

# --- devices ------------------------------------------------------------------

devices_cmd() {
  [ -n "$devices" ] || die "✗ SG_IOS_DEVICES isn't set: a file outside the repo with a line per tester's device, \"UDID<tab>name\" (.dev.local.example)"
  [ -f "$devices" ] || die "✗ no file at $devices (SG_IOS_DEVICES)"
  local portal="$work/devices-portal.txt"
  (umask 077; python3 -I - "$devices" "$portal") <<'PY'
import re, sys
src, portal = sys.argv[1:]
# iPhone XS and later (2018 on): 8 hex, a dash, 16 hex. Older: 40 hex.
ok = re.compile(r"^([0-9A-F]{8}-[0-9A-F]{16}|[0-9A-F]{40})$")
seen, rows, bad = {}, [], []
for n, line in enumerate(open(src, encoding="utf-8"), 1):
    line = line.split("#", 1)[0].strip()
    if not line:
        continue
    raw, _, name = line.partition("\t") if "\t" in line else line.partition(" ")
    raw, name = raw.strip(), name.strip()
    u = raw.upper()
    if not ok.match(u):
        bad.append(f"line {n}: {raw!r} isn't a UDID (Finder shows it under the iPhone's name; see docs/release/ios-ad-hoc.md)")
        continue
    if u in seen:
        bad.append(f"line {n}: {raw} again (line {seen[u]})")
        continue
    seen[u] = n
    rows.append((raw, name or f"device {len(rows) + 1}"))
for b in bad:
    print("  ! " + b)
with open(portal, "w", encoding="utf-8") as f:
    f.write("Device ID\tDevice Name\tDevice Platform\n")
    for u, name in rows:
        f.write(f"{u}\t{name}\tios\n")
print(f"✓ {len(rows)} devices, written for the portal: {portal}")
if len(rows) > 100:
    print("  ! more than 100: a team registers at most 100 iPhones (and 100 iPads) a membership year")
print("  Upload it in Certificates, Identifiers & Profiles > Devices > + > Register Multiple Devices,")
print("  then ./dev ios-adhoc again: a build only installs on the devices in its profile.")
sys.exit(1 if bad else 0)
PY
}

# --- check --------------------------------------------------------------------

check_cmd() {
  local p t="$team" xcc unset_team="(not set: no signing)" unset_ota="(not set: no install page)"
  local account="the account in Xcode > Settings > Accounts (only xcodebuild can tell if it is there)"
  echo "Settings ($(tilde "$conf")):"
  printf '  %-26s %s\n' SG_IOS_TEAM "${team:-$unset_team}" \
    SG_IOS_SIGNING "$signing" SG_IOS_BUNDLE_ID "$bundle" SG_IOS_APP_GROUP "$group" \
    SG_IOS_COMM_NOTIFICATIONS "$comm" SG_IOS_WIDGET "$widget" SG_IOS_OTA_URL "${ota_url:-$unset_ota}" \
    SG_IOS_DEVICES "${devices:-(not set)}"
  if [ "$signing" = automatic ]; then
    [ -z "$asc_key" ] || account="App Store Connect API key ${SG_IOS_ASC_KEY_ID:-}"
    printf '  %-26s %s\n' "account" "$account"
  else
    printf '  %-26s %s\n' "identity" "$identity: $(identities) in the keychain for this team"
  fi
  printf '  %-26s %s\n' "export method" "$(export_method)" "update notice" "$(updates_state) (assets/update.json)"
  p="$(problems build)"
  if [ -n "$p" ]; then echo "Missing or wrong:"; printf '%s\n' "$p" | sed 's/^/  /'; else echo "✓ ready for ./dev ios-$flavour"; fi
  [ -n "$t" ] && [[ "$t" =~ ^[A-Z0-9]{10}$ ]] || t=$PLACEHOLDER_TEAM
  xcc="$(write_xcconfig "$t")"
  [ -d "$ios/Flutter/ephemeral/Packages/FlutterGeneratedPluginSwiftPackage" ] ||
    die "(No per-target view yet: it needs a Flutter build first, e.g. ./dev ios-adhoc unsigned.)"
  echo "Per target, for the archive$([ "$t" = $PLACEHOLDER_TEAM ] && echo " (placeholder team $t)"):"
  settings_table -xcconfig "$xcc"
  echo "Without a team (a device build from Xcode or flutter, as the project is):"
  settings_table
}

# How many signing identities named $identity for $team the keychain has (a
# count only: their names carry a person's name).
identities() {
  security find-identity -v -p codesigning 2>/dev/null |
    awk -v id="\"$identity: " -v tm="($team)\"" 'index($0, id) && index($0, tm) { n++ } END { print n + 0 }'
}

# settings_table [XCODEBUILD ARGS]: Release, iphoneos, each target's signing.
settings_table() {
  local tgt j="$work/settings.json"
  for tgt in Runner Share ScreenShare; do
    if ! xcodebuild -project "$ios/Runner.xcodeproj" -target "$tgt" -configuration Release -sdk iphoneos \
           -showBuildSettings -json "$@" > "$j" 2>/dev/null; then
      echo "  $tgt: xcodebuild -showBuildSettings failed"
      continue
    fi
    python3 -I - "$j" <<'PY'
import json, sys
s = json.load(open(sys.argv[1]))[0]["buildSettings"]
g = lambda k: s.get(k) or "-"
print(f"  {g('TARGET_NAME'):<12} {g('PRODUCT_BUNDLE_IDENTIFIER')}  team {g('DEVELOPMENT_TEAM')}  {g('CODE_SIGN_STYLE')}"
      f"  entitlements {g('CODE_SIGN_ENTITLEMENTS')}  profile {g('PROVISIONING_PROFILE_SPECIFIER')}")
PY
  done
}

# --- build / unsigned ---------------------------------------------------------

# export_archive ARCHIVE: into build/ios-<adhoc|store>/export, signed as the
# settings say. With automatic signing this is where Apple is asked for the
# certificate and the profiles.
export_archive() {
  local opts extra=()
  opts="$(write_export_options)"
  while IFS= read -r a; do extra+=("$a"); done < <(auth_args)
  rm -rf "$work/export"
  step "export ($(export_method))" "ios-$flavour-export" xcodebuild -exportArchive -archivePath "$1" \
    -exportPath "$work/export" -exportOptionsPlist "$opts" ${extra[@]+"${extra[@]}"}
}

# Another archive exported for the App Store (scripts/mac-store.sh's): its
# package goes to DEST.
export_cmd() {
  local made
  [ $flavour = store ] && [ -d "${1:-}" ] && [ -n "${2:-}" ] || die "usage: ios-adhoc store export ARCHIVE DEST"
  require build
  export_archive "$1"
  made="$(find "$work/export" -maxdepth 1 \( -name '*.pkg' -o -name '*.ipa' \) | head -1)"
  [ -n "$made" ] || die "✗ the export made no package (log: $logs/ios-store-export.log)"
  /bin/cp "$made" "$2"
}

build_cmd() {
  local sign="$1" t0=$SECONDS build xcc ver ipa dest
  if [ "$sign" = 1 ]; then require build; else require unsigned; fi
  ver="$(version_name)"
  [ -n "$ver" ] || die "✗ no version in mobile/app/pubspec.yaml"
  [ $flavour = store ] || [ "$(updates_state)" = on ] || echo "- assets/update.json is empty: this build won't hear of newer ones (the update notice is off)"
  "$root/scripts/mobile.sh" ios-libs iphoneos
  build="$("$root/scripts/mobile.sh" build-number)"
  step "Flutter's release config (build $build)" "ios-$flavour-flutter" flutter_config "$build"
  if [ "$sign" = 1 ]; then
    xcc="$(write_xcconfig "$team")"
    if cloud_signed; then
      step "archive (signed locally; the export signs it as team $team, at Apple)" "ios-$flavour-archive" archive "$xcc" 0
    else
      step "archive, signed by team $team ($signing)" "ios-$flavour-archive" archive "$xcc" 1
    fi
  else
    local t="$team"; [ -n "$t" ] || t=$PLACEHOLDER_TEAM
    xcc="$(write_xcconfig "$t")"
    step "archive for a generic iOS device, no team (signed locally)" "ios-$flavour-archive" archive "$xcc" 0
  fi
  show_archive
  check_library
  [ "$widget" = 1 ] || [ ! -d "$work/Runner.xcarchive/Products/Applications/Runner.app/PlugIns/MapWidget.appex" ] ||
    die "✗ the home screen widget is in the archive, though SG_IOS_WIDGET is 0: not exporting it"
  echo "  entitlements signed in:"
  show_entitlements
  if [ $flavour = store ]; then
    echo "  the store's rules:"
    python3 -I "$root/scripts/store_check.py" check "$work/Runner.xcarchive/Products/Applications/Runner.app" --config "$app/assets/update.json" ||
      die "✗ not a build for the App Store"
  fi
  if [ "$sign" = 0 ]; then
    echo "✓ archive with no team: $work/Runner.xcarchive ($((SECONDS - t0))s). No IPA: that needs a team (docs/release/ios-ad-hoc.md)."
    return 0
  fi
  export_archive "$work/Runner.xcarchive"
  ipa="$(find "$work/export" -maxdepth 1 -name '*.ipa' | head -1)"
  [ -n "$ipa" ] || die "✗ the export made no IPA (log: $logs/ios-$flavour-export.log)"
  dest="$out/sigcord-$ver-$build.ipa"
  [ $flavour = adhoc ] || dest="$out/sigcord-app-store.ipa"
  rm -f "$dest"
  /bin/cp -c "$ipa" "$dest" 2>/dev/null || /bin/cp "$ipa" "$dest"
  if [ $flavour = store ]; then
    python3 -I "$root/scripts/store_check.py" check "$dest" --config "$app/assets/update.json" || die "✗ $dest isn't a build for the App Store"
  fi
  echo "✓ $dest ($((SECONDS - t0))s)"
  inspect_ipa "$dest"
  if [ $flavour = store ]; then
    echo "  Not uploaded: that's yours, in Transporter (docs/release/apple.md)."
    return 0
  fi
  if [ -n "$ota_url" ]; then ota "$dest"; else
    echo "  Install it from Finder or Apple Configurator, or set SG_IOS_OTA_URL for an install link (docs/release/ios-ad-hoc.md)."
  fi
}

# --- sync -------------------------------------------------------------------------
# guild-admind ios-sync does the work (crates/guild-admind/src/iossync/); this
# hands it the settings and keeps launchd's agent.
AGENT=app.sigcord.ios-sync
agent_plist="$HOME/Library/LaunchAgents/$AGENT.plist"

# agent_print: the agent's plist, for this checkout, with this shell's PATH
# (launchd's own has no Homebrew, nix or Flutter).
agent_print() {
  local mins="${SG_IOS_SYNC_MINUTES:-5}"
  [[ "$mins" =~ ^[0-9]+$ ]] && [ "$mins" -ge 2 ] || die "✗ SG_IOS_SYNC_MINUTES: 2 or more"
  python3 -I - "$root/deploy/ios-signup/$AGENT.plist" "$root" "$PATH" "$HOME" "$((mins * 60))" <<'PY'
import plistlib, sys
template, root, path, home, secs = sys.argv[1:]
with open(template, "rb") as f:
    p = plistlib.load(f)
p["ProgramArguments"] = [f"{root}/dev", "ios-adhoc", "sync"]
p["WorkingDirectory"] = root
p["EnvironmentVariables"] = {"PATH": path, "HOME": home}
p["StartInterval"] = int(secs)
p["StandardOutPath"] = p["StandardErrorPath"] = f"{root}/build/logs/ios-sync.log"
sys.stdout.buffer.write(plistlib.dumps(p))
PY
}

agent_cmd() {
  local dom="gui/$(id -u)"
  case "${1:-status}" in
    print) agent_print ;;
    install)
      mkdir -p "$(dirname "$agent_plist")" "$logs"
      agent_print > "$agent_plist.tmp"
      plutil -lint -s "$agent_plist.tmp" >/dev/null || die "✗ the agent's plist didn't come out right"
      launchctl bootout "$dom/$AGENT" 2>/dev/null || true
      mv "$agent_plist.tmp" "$agent_plist"
      launchctl bootstrap "$dom" "$agent_plist"
      echo "✓ $AGENT: ./dev ios-adhoc sync every ${SG_IOS_SYNC_MINUTES:-5} min while this Mac is awake."
      echo "  Log: $(tilde "$logs/ios-sync.log"). Off again: ./dev ios-adhoc sync agent remove" ;;
    remove)
      launchctl bootout "$dom/$AGENT" 2>/dev/null || true
      rm -f "$agent_plist"
      echo "✓ $AGENT removed" ;;
    status)
      if launchctl print "$dom/$AGENT" >/dev/null 2>&1; then
        echo "$AGENT: loaded ($(tilde "$agent_plist"))"
        launchctl print "$dom/$AGENT" | grep -E '^\s*(state|runs|last exit code|run interval) =' || true
      else
        echo "$AGENT: not loaded (./dev ios-adhoc sync agent install)"
      fi
      [ ! -f "$logs/ios-sync.log" ] || { echo "Last of $(tilde "$logs/ios-sync.log"):"; tail -15 "$logs/ios-sync.log"; } ;;
    *) die "usage: ./dev ios-adhoc sync agent install|remove|status|print" ;;
  esac
}

# The sync runs a guild-admind of its own and never builds in target/: that
# held cargo's lock there for many minutes while ./dev test-all waited (see
# docs/design/ios-signup.md, The Mac's guild-admind).
admind="$root/build/ios-sync/guild-admind"

# admind_take FILE: FILE becomes the sync's guild-admind, keeping its date. A
# copy renamed in, so a sync already running keeps the one it started with.
admind_take() {
  mkdir -p "$(dirname "$admind")"
  rm -f "$admind.new"
  { /bin/cp -c -p "$1" "$admind.new" 2>/dev/null || /bin/cp -p "$1" "$admind.new"; } && mv -f "$admind.new" "$admind"
}

# admind_build: guild-admind from HEAD's committed Rust (never a tree in the
# middle of a merge), in a target folder of its own at low priority. The
# folder is deleted once it has built; after a failure it stays for the next try.
admind_build() {
  local b="$root/build/ios-sync/build" rev main t0=$SECONDS
  rev="$(git -C "$root" rev-parse HEAD)" || return 1
  main="$(dirname "$(git -C "$root" rev-parse --path-format=absolute --git-common-dir)")" || return 1
  # It waits for disk space as ./dev's builds do, but takes no build slot.
  [ "${SG_NO_GATE:-}" = 1 ] || python3 -I "$root/scripts/gate.py" --main "$main" --checkout "$root" --pid $$ --min-gb 8 || return 1
  rm -rf "$b/src" && mkdir -p "$b/src" || return 1
  # -m dates the files now, so cargo rebuilds our crates over an earlier try's.
  git -C "$root" archive "$rev" Cargo.toml Cargo.lock rust-toolchain.toml crates | tar -x -m -C "$b/src" || return 1
  echo "building the sync's guild-admind from ${rev:0:9} (build/ios-sync, low priority)..."
  (cd "$b/src" && CARGO_TARGET_DIR="$b/target" CARGO_INCREMENTAL=0 nice -n 19 cargo build -q --locked -p guild-admind --bin guild-admind) || return 1
  admind_take "$b/target/debug/guild-admind" || return 1
  rm -rf "$b"
  echo "✓ the sync's guild-admind, from ${rev:0:9} ($((SECONDS - t0))s)"
}

# admind_date: when the sync's guild-admind was built (seconds).
admind_date() { /usr/bin/stat -f %m "$admind"; }

sync_cmd() {
  if [ "${1:-}" = agent ]; then shift; agent_cmd "$@"; return; fi
  if [ "${1:-}" = rebuild ]; then admind_build || die "✗ couldn't build the sync's guild-admind"; return; fi
  [ -z "${SG_IOS_TEAM:-}" ] && [ "${1:-}" != check ] && die "✗ SG_IOS_TEAM isn't set (.dev.local): sync builds for your team"
  echo "== ios-sync $(date -u +%FT%TZ)"
  # .dev.local's settings, for guild-admind (it reads them from the environment).
  export SG_ROOT="$root" SG_IOS_OTA_URL="$ota_url" SG_IOS_ASC_KEY="$asc_key"
  export SG_IOS_ASC_KEY_ID SG_IOS_ASC_ISSUER SG_IOS_ASC_API SG_IOS_OTA_REMOTE SG_IOS_DEVICE_STOP \
    SG_IOS_DAILY_CAP SG_IOS_SYNC_HOME SG_BOT_HOME SG_BOT_REMOTE SG_BOT_REMOTE_DIR \
    SG_BOT_REMOTE_ADMIND SG_BOT_REMOTE_ADMIND_DATA SG_BOT_SSH SG_BOT_SCP
  # target/'s guild-admind when it's newer (the root tests build it, so
  # ./dev test-all renews it), else the last one; built only if there's none.
  local built="${CARGO_TARGET_DIR:-$root/target}/debug/guild-admind" t
  if [ -x "$built" ] && { [ ! -x "$admind" ] || [ "$built" -nt "$admind" ]; }; then
    if admind_take "$built"; then
      echo "guild-admind: target/'s, built $(/bin/date -r "$(admind_date)" '+%F %R')"
    else
      echo "! couldn't copy $(tilde "$built"); running the last guild-admind"
    fi
  fi
  [ -x "$admind" ] || admind_build || die "✗ no guild-admind to run, and couldn't build one"
  t="$(git -C "$root" log -1 --first-parent --format=%ct HEAD -- Cargo.lock crates/guild-core{,-base,-files,-signal,-screens,-friends,-calls,-engine} crates/guild-signalcli crates/guild-admind 2>/dev/null || true)"
  [ "${t:-0}" -le "$(admind_date)" ] || echo "guild-admind predates HEAD's last change to its Rust: ./dev test-all renews it, or ./dev ios-adhoc sync rebuild"
  exec "$admind" ios-sync "$@"
}

cmd="${1:-build}"; shift || true
case "$cmd" in
  build)    build_cmd 1 ;;
  unsigned) build_cmd 0 ;;
  check)    check_cmd ;;
  export)   export_cmd "$@" ;;
  ready)    require build ;;
  devices)  devices_cmd ;;
  sync)     sync_cmd "$@" ;;
  ota|inspect)
    require unsigned
    ipa="${1:-$(ls -t "$out"/sigcord-*.ipa 2>/dev/null | head -1)}"
    [ -n "$ipa" ] || die "✗ no IPA in $out (./dev ios-adhoc)"
    if [ "$cmd" = ota ]; then ota "$ipa"; else echo "$ipa:"; inspect_ipa "$ipa"; fi ;;
  *) awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "$0"; exit 2 ;;
esac
