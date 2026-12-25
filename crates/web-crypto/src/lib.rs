//! verified-garbage for our crates in a browser (docs/design/web.md, The
//! platform layer).
//!
//! That crate is assembly for each processor, and there's none for wasm. A
//! wasm build calls this one by its name: the calls our crates make, on
//! RustCrypto's code, giving the same bytes (the test below).
//!
//! What's lost is that crate's proofs. This code is written to take the
//! same time whatever the secret, but a browser compiles wasm as it likes,
//! so nobody can promise it here.

pub mod aead {
    pub mod chacha20poly1305 {
        use chacha20poly1305::{aead::AeadInOut, KeyInit};

        super::errors!();

        pub struct ChaCha20Poly1305(chacha20poly1305::ChaCha20Poly1305);

        impl ChaCha20Poly1305 {
            pub fn new(key: &[u8; 32]) -> Self {
                Self(chacha20poly1305::ChaCha20Poly1305::new(key.into()))
            }
        }

        super::in_place!(ChaCha20Poly1305);
    }

    pub mod aes_gcm_siv {
        use crate::error::InvalidKeyLength;
        use aes_gcm_siv::{aead::AeadInOut, KeyInit};

        super::errors!();

        /// Only the 256-bit kind, the one we use.
        pub struct AesGcmSiv(aes_gcm_siv::Aes256GcmSiv);

        impl AesGcmSiv {
            pub fn new(key: &[u8]) -> Result<Self, InvalidKeyLength> {
                aes_gcm_siv::Aes256GcmSiv::new_from_slice(key).map(Self).map_err(|_| InvalidKeyLength)
            }
        }

        super::in_place!(AesGcmSiv);
    }

    macro_rules! errors {
        () => {
            #[derive(Clone, Copy, Debug, PartialEq, Eq)]
            pub enum Error {
                TooLong,
                InvalidTag,
            }

            impl std::fmt::Display for Error {
                fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    f.write_str(match self {
                        Error::TooLong => "too long for the cipher",
                        Error::InvalidTag => "the tag doesn't match",
                    })
                }
            }

            impl std::error::Error for Error {}
        };
    }

    macro_rules! in_place {
        ($t:ident) => {
            impl $t {
                pub fn encrypt_in_place(&self, nonce: &[u8; 12], aad: &[u8], data: &mut [u8]) -> Result<[u8; 16], Error> {
                    self.0.encrypt_inout_detached(nonce.into(), aad, data.into()).map(Into::into).map_err(|_| Error::TooLong)
                }

                pub fn decrypt_in_place(&self, nonce: &[u8; 12], aad: &[u8], data: &mut [u8], tag: &[u8; 16]) -> Result<(), Error> {
                    self.0.decrypt_inout_detached(nonce.into(), aad, data.into(), tag.into()).map_err(|_| Error::InvalidTag)
                }
            }
        };
    }

    use {errors, in_place};
}

pub mod error {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct InvalidKeyLength;

    impl std::fmt::Display for InvalidKeyLength {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("invalid key length")
        }
    }

    impl std::error::Error for InvalidKeyLength {}

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum XdhError {
        /// The other side's key gives nothing secret.
        LowOrder,
        NoRandomness,
    }
}

pub mod hashes {
    pub mod sha256 {
        use sha2::Digest;

        #[derive(Clone, Default)]
        pub struct Sha256(sha2::Sha256);

        impl Sha256 {
            pub fn new() -> Self {
                Self::default()
            }
            pub fn update(&mut self, data: &[u8]) {
                self.0.update(data);
            }
            pub fn finalize(self) -> [u8; 32] {
                self.0.finalize().into()
            }
            pub fn digest(data: &[u8]) -> [u8; 32] {
                sha2::Sha256::digest(data).into()
            }
        }
    }
}

pub mod kdf {
    pub mod hkdf {
        use crate::hashes::sha256::Sha256;
        use std::marker::PhantomData;

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct OutputTooLong;

        impl std::fmt::Display for OutputTooLong {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("too much key asked for")
            }
        }

        impl std::error::Error for OutputTooLong {}

        /// Only with SHA-256, the one we use.
        pub struct Hkdf<H>(hkdf::Hkdf<sha2::Sha256>, PhantomData<H>);

        impl Hkdf<Sha256> {
            pub fn new(salt: Option<&[u8]>, ikm: &[u8]) -> Self {
                Self(hkdf::Hkdf::new(salt, ikm), PhantomData)
            }
            pub fn expand(&self, info: &[u8], okm: &mut [u8]) -> Result<(), OutputTooLong> {
                self.0.expand(info, okm).map_err(|_| OutputTooLong)
            }
        }
    }
}

pub mod x25519 {
    use crate::error::XdhError;

    pub struct PrivateKey(x25519_dalek::StaticSecret);

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct PublicKey([u8; 32]);

    impl PrivateKey {
        pub fn generate() -> Result<Self, XdhError> {
            let mut b = [0; 32];
            getrandom::fill(&mut b).map_err(|_| XdhError::NoRandomness)?;
            Ok(Self::from_bytes(&b))
        }
        pub fn from_bytes(bytes: &[u8; 32]) -> Self {
            Self(x25519_dalek::StaticSecret::from(*bytes))
        }
        pub fn as_bytes(&self) -> &[u8; 32] {
            self.0.as_bytes()
        }
        pub fn public_key(&self) -> PublicKey {
            PublicKey(x25519_dalek::PublicKey::from(&self.0).to_bytes())
        }
        pub fn exchange(&self, peer: &PublicKey) -> Result<[u8; 32], XdhError> {
            let s = self.0.diffie_hellman(&x25519_dalek::PublicKey::from(peer.0));
            if s.was_contributory() { Ok(s.to_bytes()) } else { Err(XdhError::LowOrder) }
        }
    }

    impl PublicKey {
        pub fn from_bytes(bytes: &[u8; 32]) -> Self {
            Self(*bytes)
        }
        pub fn as_bytes(&self) -> &[u8; 32] {
            &self.0
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    //! Each call here and in verified-garbage, on the same bytes.

    use verified_garbage as theirs;

    fn bytes<const N: usize>(seed: u8) -> [u8; N] {
        std::array::from_fn(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
    }

    const LENS: [usize; 8] = [0, 1, 15, 16, 17, 64, 255, 5000];

    #[test]
    fn hashes_and_keys_are_the_same() {
        for n in LENS {
            let d = vec![n as u8; n];
            let mut h = crate::hashes::sha256::Sha256::new();
            h.update(&d[..n / 2]);
            h.update(&d[n / 2..]);
            let want = theirs::hashes::sha256::Sha256::digest(&d);
            assert_eq!((h.finalize(), crate::hashes::sha256::Sha256::digest(&d)), (want, want));
            for salt in [None, Some(&d[..])] {
                let (mut a, mut b) = ([0; 77], [0; 77]);
                crate::kdf::hkdf::Hkdf::<crate::hashes::sha256::Sha256>::new(salt, &d).expand(b"for", &mut a).unwrap();
                theirs::kdf::hkdf::Hkdf::<theirs::hashes::sha256::Sha256>::new(salt, &d).expand(b"for", &mut b).unwrap();
                assert_eq!(a, b);
            }
        }
    }

    macro_rules! same_cipher {
        ($ours:expr, $theirs:expr) => {
            for n in LENS {
                let plain = vec![7u8; n];
                let (mut a, mut b) = (plain.clone(), plain.clone());
                let nonce = bytes::<12>(n as u8);
                let tag = $ours.encrypt_in_place(&nonce, b"about", &mut a).unwrap();
                assert_eq!((tag, &a), ($theirs.encrypt_in_place(&nonce, b"about", &mut b).unwrap(), &b));
                let mut bad = tag;
                bad[3] ^= 1;
                assert!($ours.decrypt_in_place(&nonce, b"about", &mut a.clone(), &bad).is_err());
                assert!($ours.decrypt_in_place(&nonce, b"else", &mut a.clone(), &tag).is_err());
                $ours.decrypt_in_place(&nonce, b"about", &mut b, &tag).unwrap();
                $theirs.decrypt_in_place(&nonce, b"about", &mut a, &tag).unwrap();
                assert_eq!((&a, &b), (&plain, &plain));
            }
        };
    }

    #[test]
    fn ciphers_are_the_same() {
        let k = bytes::<32>(9);
        same_cipher!(crate::aead::chacha20poly1305::ChaCha20Poly1305::new(&k), theirs::aead::chacha20poly1305::ChaCha20Poly1305::new(&k));
        same_cipher!(crate::aead::aes_gcm_siv::AesGcmSiv::new(&k).unwrap(), theirs::aead::aes_gcm_siv::AesGcmSiv::new(&k).unwrap());
    }

    #[test]
    fn exchanges_are_the_same() {
        for s in 0..8 {
            let (a, b) = (bytes::<32>(s), bytes::<32>(s + 100));
            let (ours, them) = (crate::x25519::PrivateKey::from_bytes(&a), theirs::x25519::PrivateKey::from_bytes(&b));
            let (p, q) = (*ours.public_key().as_bytes(), *them.public_key().as_bytes());
            assert_eq!(p, *theirs::x25519::PrivateKey::from_bytes(&a).public_key().as_bytes());
            let one = ours.exchange(&crate::x25519::PublicKey::from_bytes(&q)).unwrap();
            assert_eq!(one, them.exchange(&theirs::x25519::PublicKey::from_bytes(&p)).unwrap());
        }
        // A key that gives nothing secret is refused by both.
        let k = bytes::<32>(1);
        assert!(crate::x25519::PrivateKey::from_bytes(&k).exchange(&crate::x25519::PublicKey::from_bytes(&[0; 32])).is_err());
        assert!(theirs::x25519::PrivateKey::from_bytes(&k).exchange(&theirs::x25519::PublicKey::from_bytes(&[0; 32])).is_err());
    }
}
