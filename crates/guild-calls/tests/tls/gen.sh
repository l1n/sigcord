#!/usr/bin/env bash
# Regenerates the throwaway TLS fixtures for src/tls.rs's tests: a test CA
# (standing in for a CA that isn't Signal's) and a certificate it issued for
# sfu.voip.signal.org. Nothing real: the keys exist only for these tests.
set -euo pipefail
cd "$(dirname "$0")"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$tmp/ca-key.pem"
openssl req -x509 -new -key "$tmp/ca-key.pem" -days 36500 -subj "/CN=sigcord test CA (not Signal)" \
  -addext "basicConstraints=critical,CA:TRUE" -addext "keyUsage=critical,keyCertSign,cRLSign" -out test-ca.pem

openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out sfu-key.pem
openssl req -new -key sfu-key.pem -subj "/CN=sfu.voip.signal.org" -out "$tmp/sfu.csr"
printf '%s\n' "basicConstraints=critical,CA:FALSE" "keyUsage=critical,digitalSignature" \
  "extendedKeyUsage=serverAuth" "subjectAltName=DNS:sfu.voip.signal.org" > "$tmp/ext"
openssl x509 -req -in "$tmp/sfu.csr" -CA test-ca.pem -CAkey "$tmp/ca-key.pem" -CAcreateserial -days 36500 \
  -extfile "$tmp/ext" -out sfu-cert.pem
rm -f test-ca.srl
