#!/usr/bin/env bash
# Remakes ios-signup-answer.p7: an iPhone's answer to the sign-up profile in
# the format iOS posts it (a DER PKCS#7 SignedData with the plist inside,
# not detached), from ios-signup-answer.plist. The UDID is made up, and the
# signer is a throwaway self-signed certificate, not an Apple device's:
# sign-ups don't check the signature (docs/design/ios-signup.md). The key
# is deleted at once; the certificate stays inside the .p7, as a device's
# would.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
t="$(mktemp -d)"
trap 'rm -rf "$t"' EXIT
/usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -subj "/CN=sigcord test device (not Apple)" \
  -keyout "$t/key.pem" -out "$t/cert.pem" 2>/dev/null
/usr/bin/openssl smime -sign -binary -nodetach -outform DER -in "$here/ios-signup-answer.plist" \
  -signer "$t/cert.pem" -inkey "$t/key.pem" -out "$here/ios-signup-answer.p7"
echo "wrote $here/ios-signup-answer.p7 ($(wc -c <"$here/ios-signup-answer.p7") bytes)"
