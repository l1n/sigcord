# Draft issue for pyca/verified-garbage

**Title:** Request: Curve25519 group arithmetic (Edwards25519 / Ristretto255) and XEdDSA

---

We'd like to run Signal's protocol library, libsignal, on verified-garbage primitives. Most of what it needs is already here:

- SHA-256/512, HMAC and HKDF
- AES-256-CBC, AES-CTR and AES-GCM-SIV
- X25519
- ML-KEM-1024

Two gaps remain, and both need Curve25519 group operations that aren't exposed today:

1. **XEdDSA** signs with an X25519 private key. libsignal uses it for identity keys, signed prekeys, sender-key messages and sealed-sender certificates. That puts it on the receive path of every group message: two certificate checks plus one sender-key signature check. The current `ed25519` API signs only from an RFC 8032 seed, so it can't produce these signatures. Its verifier also accepts a different set of signatures (details below).
2. **Ristretto255** underlies zkgroup: Groups v2 credentials, group send endorsements and username proofs.

## 1. XEdDSA, as libsignal implements it

The reference is libsignal `rust/core/src/curve/curve25519.rs` (`calculate_signature` / `verify_signature`). It differs slightly from the [XEdDSA paper](https://signal.org/docs/specifications/xeddsa/). We need byte-exact compatibility, including which signatures verify, because otherwise a sender could craft a signature that official clients accept and we reject, or the reverse.

**Sign**(k: 32-byte X25519 private key, M: message, Z: 64 random bytes):
- `a = k mod ℓ`. The key is used as stored, with no clamping or negation inside the signer. libsignal clamps keys when it generates them.
- `A = a·B`. Let `s_A` be the top bit of `encode(A)`.
- `r = SHA-512(0xFE ‖ 0xFF×31 ‖ k ‖ M ‖ Z) mod ℓ`, then `R = r·B`.
- `h = SHA-512(encode(R) ‖ encode(A) ‖ M) mod ℓ`, then `s = h·a + r mod ℓ`.
- The signature is `encode(R) ‖ s`, with bit 511 (the top bit of the last byte) set to `s_A`.
- Difference from the paper: `a` is never negated to force the sign bit to 0. The sign bit travels in the signature instead.

**Verify**(u: 32-byte Montgomery public key, M, sig):
- Take the sign bit from bit 511 of `sig`.
- Decode `u` the way curve25519-dalek's `MontgomeryPoint::to_edwards` does: bit 255 is ignored, a non-canonical `u ≥ p` is reduced rather than rejected, and `u = −1` is rejected.
- Compute `A` by the birational map, `y = (u−1)/(u+1)`, using that sign bit. Reject if `y` doesn't decompress to a curve point (`u` on the twist).
- Clear bit 255 of `s`. Reject if any of the next three bits is set, so `s < 2^253` is required, **not** `s < ℓ`. Then reduce `s` mod ℓ.
- `h = SHA-512(R_bytes ‖ encode(A) ‖ M) mod ℓ`.
- Accept iff `encode(s·B − h·A)` equals `R_bytes` byte for byte. The check is cofactorless, and `R` is never decoded.

Requested API (names are only a suggestion):
```rust
xeddsa::sign(private: &x25519::PrivateKey, msg: &[&[u8]], z: &[u8; 64]) -> [u8; 64]
xeddsa::verify(public: &x25519::PublicKey, msg: &[&[u8]], sig: &[u8; 64]) -> bool
```
- Explicit `z`, so test vectors can be byte-exact.
- A multipart `msg`, because libsignal hashes several pieces without concatenating them.

Proof goals:
- `verify(pub(k), M, sign(k, M, z))` holds for every clamped `k`.
- `verify`'s acceptance predicate equals the one above.
- Signing has data-independent timing in `k` and `z`.

## 2. Group arithmetic

These are the operations libsignal calls today, found by grepping its tree. "CT" means data-independent timing in the secret inputs; "vartime" means public inputs only.

**Scalars mod ℓ**
- Constructors:
  - `from_bytes_mod_order` (32-byte input)
  - `from_bytes_mod_order_wide` (64-byte input)
  - `from_canonical_bytes` (returns an error if the input isn't canonical)
  - `from_hash` (SHA-512)
- Arithmetic: `+`, `−`, `×`, `invert` (all CT)
- `to_bytes`

**Edwards25519**
- Fixed-base and variable-base scalar multiplication (CT)
- `compress` and `decompress`
- Montgomery-u → Edwards conversion, with a sign bit
- `vartime_double_scalar_mul_basepoint`
- `vartime_multiscalar_mul`, which keytrans uses for VRF verification

**Ristretto255 (RFC 9496)**
- `encode` and `decode`
- `from_uniform_bytes`, the 64-byte one-way map
- `identity`, add, sub, neg, `conditional_select`
- `mul_base` (CT) and variable-base multiplication (CT)
- `multiscalar_mul` (CT): zkgroup provers use it with secret scalars
- `vartime_multiscalar_mul`
- `double_and_compress_batch`
- Lizard encoding (`lizard_encode` / `lizard_decode`, curve25519-dalek's `lizard` feature): an injective map from 16 bytes into Ristretto points, which Groups v2 uses to encrypt member UUIDs. It isn't standardized, so it's the lowest-priority item and could be split into its own issue.

Proof goals:
- Functional correctness against the group law
- Encode and decode round-trip, with canonical encodings only (where RFC 9496 requires it)
- CT for the secret paths
- Agreement with the RFC 9496 test vectors

## Priority

1. XEdDSA: it runs once or more for every received message.
2. Scalar and Edwards operations: needed for XEdDSA anyway.
3. Ristretto255: group membership operations, which are less frequent.
4. Lizard.

## Test vectors we can contribute

- XEdDSA vectors (key, message, Z → signature) generated from libsignal, plus edge cases:
  - `s` in `[ℓ, 2^253)`, which must be accepted
  - `s ≥ 2^253`, which must be rejected
  - non-canonical `u`
  - `u = −1`
  - the sign bit set both ways
- Ristretto vectors from RFC 9496 and curve25519-dalek's tests
- zkgroup end-to-end vectors from libsignal's test suite

## Why

A rough benchmark on one loaded machine (load average ~44, single run) shows verified-garbage is already competitive with or faster than the crates libsignal uses:

| Operation | verified-garbage | dalek / RustCrypto |
|---|---|---|
| X25519 | 16.6 µs | 27.2 µs |
| Ed25519 verify, 1 KB message | 24.9 µs | 26.0 µs |
| AES-256-CBC decrypt, 1 KB | 0.26 µs | 4.96 µs |
| HMAC-SHA256, 1 KB | 0.53 µs | 2.77 µs |

With XEdDSA and Ristretto255, the whole per-message path could run on verified code. ML-KEM is already covered here, and libsignal's libcrux ML-KEM is formally verified too.
