# Signal's root certificates

`signal/` holds Signal's own root CAs ("Signal Messenger, LLC"), byte for byte
as libsignal-service-rs ships them (`certs/` at its rev e4b545d), which trusts
both. Signal's call server (`sfu.voip.signal.org`) has a certificate from the
first; the second is its successor. Public trust stores have neither, so
calls trust exactly these for `*.signal.org` (docs/design/calls.md, Signal's
roots).

| File | SHA-256 fingerprint | Valid to |
|---|---|---|
| `signal-root-ca-2022-01-26.pem` | `DD:B0:F9:2B:B9:5C:8D:6F:D2:02:EA:6E:8C:C5:CC:D1:82:B5:44:F8:CD:69:6F:47:D5:80:65:9D:DC:9D:F6:5A` | 2032-01-24 |
| `signal-root-ca-2026-06-16.pem` (Ed25519) | `26:42:F1:F9:0B:38:9F:ED:25:58:D7:32:4C:A2:6D:70:E7:50:B0:6F:87:C5:95:C5:DE:95:5E:25:60:82:16:57` | 2036-06-16 |

This is the only copy. The desktop takes them with `include_str!`
(`src/tls.rs`, whose tests check these fingerprints), Android as assets
(`mobile/app/android/app/build.gradle`), iOS as bundle resources (the Runner
target). A new root means a new file here and its name in `src/tls.rs`,
`SignalTls.kt`, `SignalTls.swift` and the Runner target's resources.
