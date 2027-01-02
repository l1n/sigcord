# Signal's root certificates

`signal/` holds Signal's own root CAs ("Signal Messenger, LLC"), byte for byte
as libsignal-service-rs ships them (`certs/` at its rev e4b545d), but for the
ML-DSA one: that's libsignal's `rust/net/res/signal-mldsa-87.cer` (v0.109.2 to
v0.110.0), turned into PEM and named by its first day as the others are.
Signal's call server (`sfu.voip.signal.org`) has a certificate from the
first; the others are its successors. Public trust stores have none, so
calls trust exactly these for `*.signal.org` (docs/design/calls.md, Signal's
roots).

| File | SHA-256 fingerprint | Valid to |
|---|---|---|
| `signal-root-ca-2022-01-26.pem` | `DD:B0:F9:2B:B9:5C:8D:6F:D2:02:EA:6E:8C:C5:CC:D1:82:B5:44:F8:CD:69:6F:47:D5:80:65:9D:DC:9D:F6:5A` | 2032-01-24 |
| `signal-root-ca-2026-06-16.pem` (Ed25519) | `26:42:F1:F9:0B:38:9F:ED:25:58:D7:32:4C:A2:6D:70:E7:50:B0:6F:87:C5:95:C5:DE:95:5E:25:60:82:16:57` | 2036-06-16 |
| `signal-root-ca-2026-12-04.pem` (ML-DSA-87) | `83:EF:44:58:0D:6A:C6:07:E8:39:02:8B:49:B3:77:73:65:D7:DE:71:21:AA:64:47:A5:C3:91:2E:05:C6:1B:D2` | 2036-12-04 |

This is the calls' only copy. The desktop takes them with `include_str!`
(`src/tls.rs`, whose tests check these fingerprints), Android as assets
(`mobile/app/android/app/build.gradle`), iOS as bundle resources (the Runner
target). The connections to the rest of Signal have the same files of their
own, in `third_party/presage/libsignal-service/certs`. A new root means a new
file here and there, and its name in `src/tls.rs`, `SignalTls.kt`,
`SignalTls.swift`, the Runner target's resources, libsignal-service's
`configuration.rs` and guild-signalcli's `uploads/servers.rs`; its
`tests/signal_roots.rs` fails until they all have it.
