#!/usr/bin/env bash
# Android release signing for ./dev (docs/release/google-play.md, "Signing"):
#
#   ./dev keys new [--dname DN]   make sigcord's two release keys, outside the repo:
#                                 the app signing key (direct APKs; Play signs with it
#                                 too, after `pepk`) and the upload key (the AAB sent to
#                                 Play). Passwords go to the macOS Keychain; the app
#                                 key's certificate fingerprint (public) to
#                                 mobile/app/android/app-signing-cert.sha256, to commit
#   ./dev keys status             where the keys are and their certificates' SHA-256
#   ./dev keys pepk PEPK_JAR ENCRYPTION_KEY_PEM
#                                 the app signing key, encrypted for Play with Google's
#                                 PEPK tool (both files from Play Console), ready to upload
#   ./dev keys copy-password app|upload
#                                 a key's password to the clipboard for 45 s (PEPK asks)
#
#   scripts/signing.sh exec [--need app|upload] CMD...
#                                 run CMD (a release build) with the keys in its
#                                 environment (SG_APP_*, SG_UPLOAD_*: app/build.gradle)
#
# The keystores (PKCS12) live in SG_ANDROID_KEYS (default ~/.config/sigcord/android-signing,
# mode 700; set it in .dev.local to move them), their passwords in the Keychain (items
# "sigcord android app signing key" and "sigcord android upload key"; SG_KEYCHAIN: another
# keychain file, for tests). Nothing here prints a password. Already set SG_APP_KEYSTORE
# or SG_UPLOAD_KEYSTORE (with their passwords) win over all that, for tests and CI.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
conf="$root/.dev.local"
# shellcheck disable=SC1090
[ -f "$conf" ] && source "$conf"
dir="${SG_ANDROID_KEYS:-$HOME/.config/sigcord/android-signing}"
signer_file="${SG_APP_SIGNER_FILE:-$root/mobile/app/android/app-signing-cert.sha256}"
jhome="${JAVA_HOME:-/Applications/Android Studio.app/Contents/jbr/Contents/Home}"
keytool="$jhome/bin/keytool"
keychain=()
[ -n "${SG_KEYCHAIN:-}" ] && keychain=("$SG_KEYCHAIN")

die() { echo "✗ $*" >&2; exit 1; }

# The two keys: KIND -> keystore file, alias, Keychain service.
store() { case "$1" in app) echo "$dir/app-signing.p12" ;; upload) echo "$dir/upload.p12" ;; *) die "app or upload, not $1" ;; esac; }
alias_of() { case "$1" in app) echo sigcord ;; upload) echo upload ;; esac; }
service() { case "$1" in app) echo "sigcord android app signing key" ;; upload) echo "sigcord android upload key" ;; esac; }

# The Keychain's password for KIND, or nothing.
password() { /usr/bin/security find-generic-password -a sigcord -s "$(service "$1")" -w ${keychain[@]+"${keychain[@]}"} 2>/dev/null || true; }

# SHA-256 of KIND's certificate, lower-case hex without colons: the
# keystore in SG_<KIND>_KEYSTORE if that's set, else ours.
fingerprint() {
  local kind="$1" var ks alias pw
  var="SG_$(echo "$kind" | tr a-z A-Z)"
  ks="$(printenv "${var}_KEYSTORE" || true)"
  if [ -n "$ks" ]; then
    alias="$(printenv "${var}_KEY_ALIAS" || echo sigcord)"
    pw="$(printenv "${var}_KEYSTORE_PASSWORD" || true)"
  else
    ks="$(store "$kind")" alias="$(alias_of "$kind")" pw="$(password "$kind")"
  fi
  [ -n "$pw" ] || return 1
  SG_KEY_PW="$pw" "$keytool" -list -v -keystore "$ks" -storepass:env SG_KEY_PW -alias "$alias" 2>/dev/null |
    sed -n 's/^[[:space:]]*SHA256: //p' | head -1 | tr -d ':' | tr 'A-F' 'a-f'
}

new_keys() {
  local dname="CN=sigcord"
  case "${1:-}" in
    --dname) dname="${2:?--dname needs a value, e.g. 'CN=sigcord'}" ;;
    "") ;;
    *) die "usage: ./dev keys new [--dname DN]" ;;
  esac
  [ -x "$keytool" ] || die "no keytool at $keytool (set JAVA_HOME)"
  local kind
  for kind in app upload; do
    [ ! -e "$(store "$kind")" ] || die "$(store "$kind") exists already: never make a new one over it (every install would need a reinstall). ./dev keys status"
    [ -z "$(password "$kind")" ] || die "the Keychain already has \"$(service "$kind")\": delete it in Keychain Access first if it's really unused"
  done
  mkdir -p "$dir"
  chmod 700 "$dir"
  umask 077
  for kind in app upload; do
    local pw
    # 30 random bytes in hex: nothing to quote, and typeable if PEPK asks.
    pw="$(head -c 30 /dev/urandom | xxd -p | tr -d '\n')"
    [ ${#pw} = 60 ] || die "couldn't make a password"
    # Into the Keychain through stdin, so the password is on no command line.
    printf 'add-generic-password -a sigcord -s "%s" -l "%s" -T /usr/bin/security -w "%s" %s\n' \
      "$(service "$kind")" "$(service "$kind")" "$pw" "${SG_KEYCHAIN:-}" | /usr/bin/security -i >/dev/null
    [ "$(password "$kind")" = "$pw" ] || die "couldn't keep the $kind key's password in the Keychain"
    # RSA 4096, valid 30 years: Play wants a key valid past 2033, and an app
    # signing key can never change without every install reinstalling.
    SG_KEY_PW="$pw" "$keytool" -genkeypair -keystore "$(store "$kind")" -storetype PKCS12 \
      -storepass:env SG_KEY_PW -keypass:env SG_KEY_PW -alias "$(alias_of "$kind")" \
      -keyalg RSA -keysize 4096 -validity 10950 -dname "$dname" -noprompt 2>/dev/null ||
      die "keytool couldn't make the $kind key"
    chmod 600 "$(store "$kind")"
    echo "✓ $(store "$kind") ($kind key, alias $(alias_of "$kind"); password in the Keychain as \"$(service "$kind")\")"
  done
  # Play asks for the upload key's certificate when you use your own app signing key.
  SG_KEY_PW="$(password upload)" "$keytool" -exportcert -rfc -keystore "$(store upload)" -storetype PKCS12 \
    -storepass:env SG_KEY_PW -alias upload -file "$dir/upload_certificate.pem" 2>/dev/null
  echo "✓ $dir/upload_certificate.pem (the upload key's certificate, for Play)"
  local fp; fp="$(fingerprint app)"
  [ -n "$fp" ] || die "couldn't read the app key's certificate"
  {
    echo "# SHA-256 of sigcord's app signing key's certificate (public). Written by"
    echo "# ./dev keys new; commit it. Builds bake it in: the old package's updater"
    echo "# moves to com.noblejury.sigcord signed with this key and no other"
    echo "# (docs/release/google-play.md, \"Moving testers\")."
    echo "$fp"
  } > "$signer_file"
  echo "✓ $signer_file: $fp"
  cat <<EOF

Back these up now, offline (an encrypted USB stick, a password manager's file
attachment), and somewhere other than this Mac:
  $dir/app-signing.p12
  $dir/upload.p12
  and both passwords (Keychain Access: "$(service app)", "$(service upload)").
Lose the app signing key and no update can ever reach a direct install again:
everyone reinstalls. Play keeps its own copy for Play's installs (after
./dev keys pepk), but never gives it back. The upload key can be replaced
through Play's support if it's lost.

Next (docs/release/google-play.md, "Moving testers"): commit
mobile/app/android/app-signing-cert.sha256, then publish the bridge, the old
package's last build, signed with the old key and knowing the new one:
./dev apk bridge, then ./dev publish build/out/sigcord-bridge.apk.
EOF
}

status() {
  local kind fp committed app_fp=""
  echo "keys: $dir"
  for kind in app upload; do
    if [ ! -f "$(store "$kind")" ]; then echo "  $kind: none (./dev keys new)"; continue; fi
    if [ -z "$(password "$kind")" ]; then echo "  $kind: $(store "$kind"), but no password in the Keychain (\"$(service "$kind")\")"; continue; fi
    fp="$(fingerprint "$kind" || true)"
    [ "$kind" = app ] && app_fp="$fp"
    echo "  $kind: $(store "$kind"), certificate SHA-256 ${fp:-unreadable (wrong password?)}"
  done
  committed="$(grep -v '^#' "$signer_file" 2>/dev/null | tr -d '[:space:]' || true)"
  echo "  baked into builds ($(basename "$signer_file")): ${committed:-none}"
  if [ -n "$app_fp" ] && [ "$committed" != "$app_fp" ]; then
    echo "  ! that isn't the app key's certificate: the bridge would refuse the move"
  fi
}

pepk() {
  local jar="${1:-}" pem="${2:-}"
  [ -f "$jar" ] && [ -f "$pem" ] || die "usage: ./dev keys pepk PEPK_JAR ENCRYPTION_KEY_PEM (both from Play Console: App integrity > App signing > Use a different key > Export and upload a key from Java keystore)"
  [ -f "$(store app)" ] || die "no app signing key: ./dev keys new"
  local out="$dir/play-app-signing-key.zip"
  echo "PEPK asks for the keystore's password, then the key's: they're the same."
  echo "./dev keys copy-password app (in another terminal) puts it on the clipboard."
  "$jhome/bin/java" -jar "$jar" --keystore="$(store app)" --alias=sigcord --output="$out" \
    --include-cert --rsa-aes-encryption --encryption-key-path="$pem"
  chmod 600 "$out"
  echo "✓ $out: upload it in Play Console (it's encrypted for Google; delete it after)."
}

copy_password() {
  local kind="${1:-}" pw
  case "$kind" in app|upload) ;; *) die "usage: ./dev keys copy-password app|upload" ;; esac
  pw="$(password "$kind")"
  [ -n "$pw" ] || die "no password in the Keychain for \"$(service "$kind")\""
  printf '%s' "$pw" | pbcopy
  # Cleared in 45 s, unless something else has been copied since.
  ( sleep 45; [ "$(pbpaste)" = "$pw" ] && printf '' | pbcopy ) >/dev/null 2>&1 &
  disown 2>/dev/null || true
  echo "✓ the $kind key's password is on the clipboard for 45 s"
}

# exec [--need app|upload] CMD...: the keys in CMD's environment.
run_signed() {
  local need=""
  if [ "${1:-}" = --need ]; then need="${2:?--need app|upload}"; shift 2; fi
  local kind var pw
  for kind in app upload; do
    var="SG_$(echo "$kind" | tr a-z A-Z)"
    if [ -n "$(printenv "${var}_KEYSTORE" || true)" ]; then continue; fi   # set already (tests, CI)
    [ -f "$(store "$kind")" ] || continue
    pw="$(password "$kind")"
    [ -n "$pw" ] || die "$(store "$kind") has no password in the Keychain (\"$(service "$kind")\")"
    export "${var}_KEYSTORE=$(store "$kind")" "${var}_KEY_ALIAS=$(alias_of "$kind")" "${var}_KEYSTORE_PASSWORD=$pw"
  done
  if [ -n "$need" ]; then
    var="SG_$(echo "$need" | tr a-z A-Z)_KEYSTORE"
    [ -n "$(printenv "$var" || true)" ] || die "no $need key (./dev keys new; see docs/release/google-play.md)"
  fi
  exec "$@"
}

cmd="${1:-}"; shift || true
case "$cmd" in
  new) new_keys "$@" ;;
  status) status ;;
  pepk) pepk "$@" ;;
  copy-password) copy_password "$@" ;;
  exec) run_signed "$@" ;;
  fingerprint) fingerprint "${1:?app|upload}" ;;   # for scripts/mobile.sh's checks
  *) sed -n '2,25p' "$0" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac
