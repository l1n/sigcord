//! An attachment as Signal keeps it: padded, encrypted and signed under a
//! key of its own, as libsignal-service makes one (`sender.rs`,
//! `upload_attachment`; `attachment_cipher.rs`). guild-presage's tests open
//! what this makes with the apps' own download code.

use guild_core_signal::at_rest;
use std::io;
use std::sync::OnceLock;
use verified_garbage::cipher::aes::{AesCbcDecryptor, AesCbcEncryptor};
use verified_garbage::hashes::sha256::Sha256;
use verified_garbage::hmac::Hmac;

/// The most Signal takes, encrypted: `global.attachments.maxBytes`, whose
/// default in its apps is this (docs/design/bridges.md, Copied history).
pub const MAX_SEALED: u64 = 100 << 20;

const IV: usize = 16;
const BLOCK: usize = 16;
const MAC: usize = 32;

/// What a file was encrypted with that its pointer doesn't say: the IV, and
/// the length it was padded to (little endian). With these and the key, the
/// same file is the same encrypted bytes again, so the digest in the message
/// it came with proves it's the one sent (docs/design/files-again.md calls
/// the two a file's seal).
pub type Seal = [u8; IV + 4];

/// An encrypted file, and what opens it. No `Debug`: the key is a secret.
pub struct Sealed {
    /// AES-256's 32 bytes, then HMAC-SHA256's.
    pub key: [u8; 64],
    pub seal: Seal,
    /// SHA-256 of `bytes`.
    pub digest: [u8; 32],
    pub bytes: Vec<u8>,
}

/// How long a file of `len` bytes is padded to, so that its size says
/// little: the next power of 1.05, and 541 at least.
pub fn padded_len(len: usize) -> usize {
    let step = 1.05f64.powf((len as f64).log(1.05).ceil()).floor() as usize;
    step.max(541).max(len)
}

/// How long a file of `len` bytes is encrypted: its padding, a block's fill
/// (a whole one where it would need none), and the IV and MAC around it.
pub fn sealed_len(len: u64) -> u64 {
    let padded = padded_len(len as usize);
    (IV + (padded / BLOCK + 1) * BLOCK + MAC) as u64
}

/// The biggest file that Signal takes: the padding goes up in steps, so
/// some 97 MB of its 100.
pub fn max_len() -> u64 {
    static MAX: OnceLock<u64> = OnceLock::new();
    *MAX.get_or_init(|| {
        let (mut fits, mut over) = (0, MAX_SEALED);
        while over - fits > 1 {
            let mid = fits + (over - fits) / 2;
            if sealed_len(mid) <= MAX_SEALED {
                fits = mid;
            } else {
                over = mid;
            }
        }
        fits
    })
}

/// Encrypt a file, under a new key.
pub fn seal(plain: Vec<u8>) -> io::Result<Sealed> {
    let (mut key, mut iv) = ([0; 64], [0; IV]);
    at_rest::random(&mut key)?;
    at_rest::random(&mut iv)?;
    let padded = padded_len(plain.len());
    Ok(seal_with(plain, key, iv, padded))
}

/// `plain` under this key and seal: the encrypted bytes it was, if it's the
/// same file, as their digest says. None if the seal can't be this file's.
pub fn again(plain: Vec<u8>, key: &[u8; 64], seal: &Seal) -> Option<Sealed> {
    let (iv, padded) = seal.split_at(IV);
    let padded = u32::from_le_bytes(padded.try_into().ok()?) as usize;
    let fits = padded >= plain.len() && padded as u64 <= MAX_SEALED;
    fits.then(|| seal_with(plain, *key, iv.try_into().expect("16 bytes"), padded))
}

/// The digest `plain` has under this key and seal: the one it had, if it's
/// the same file. None if the seal can't be this file's.
pub fn digest_again(plain: Vec<u8>, key: &[u8; 64], seal: &Seal) -> Option<[u8; 32]> {
    again(plain, key, seal).map(|s| s.digest)
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).as_ref().try_into().expect("32 bytes")
}

fn seal_with(plain: Vec<u8>, key: [u8; 64], iv: [u8; IV], padded: usize) -> Sealed {
    let len = plain.len();
    let fill = BLOCK - padded % BLOCK;
    let mut bytes = plain;
    // In place: a big file is in memory once.
    bytes.reserve_exact(IV + (padded - len) + fill + MAC);
    bytes.resize(len + IV, 0);
    bytes.copy_within(..len, IV);
    bytes[..IV].copy_from_slice(&iv);
    bytes.resize(IV + padded, 0);
    bytes.resize(IV + padded + fill, fill as u8);
    let mut aes = AesCbcEncryptor::new(&key[..32], &iv).expect("a 32-byte key");
    aes.encrypt(&mut bytes[IV..]).expect("whole blocks");
    let mac = Hmac::<Sha256>::mac(&key[32..], &bytes);
    bytes.extend_from_slice(mac.as_ref());
    let mut seal = [0; IV + 4];
    seal[..IV].copy_from_slice(&iv);
    seal[IV..].copy_from_slice(&(padded as u32).to_le_bytes());
    Sealed { digest: sha256(&bytes), key, seal, bytes }
}

/// Open an encrypted file, `size` bytes long before its padding.
pub fn open(mut bytes: Vec<u8>, key: &[u8; 64], digest: &[u8], size: u64) -> Result<Vec<u8>, &'static str> {
    if sha256(&bytes) != digest {
        return Err("it isn't the file that was sent (its digest differs)");
    }
    if bytes.len() < IV + BLOCK + MAC || (bytes.len() - IV - MAC) % BLOCK != 0 {
        return Err("it's cut short");
    }
    let end = bytes.len() - MAC;
    Hmac::<Sha256>::verify_mac(&key[32..], &bytes[..end], &bytes[end..]).map_err(|_| "its key isn't the one it was made with")?;
    let iv: [u8; IV] = bytes[..IV].try_into().expect("16 bytes");
    let mut aes = AesCbcDecryptor::new(&key[..32], &iv).expect("a 32-byte key");
    aes.decrypt(&mut bytes[IV..end]).expect("whole blocks");
    let padded = end - IV - usize::from(bytes[end - 1]).min(BLOCK);
    let size = usize::try_from(size).ok().filter(|s| *s <= padded).ok_or("it's shorter than it says")?;
    bytes.truncate(IV + size);
    bytes.drain(..IV);
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The steps Signal's own apps pad to (Signal-Android's
    /// PaddingInputStream, libsignal-service's `upload_attachment`).
    #[test]
    fn pads_in_signals_steps() {
        for (len, padded) in [(0, 541), (1, 541), (541, 541), (542, 568), (10_000, 10_110), (1_000_000, 1_041_743)] {
            assert_eq!(padded_len(len), padded, "{len}");
        }
        for len in [1usize, 500, 541, 542, 99_999, 12_345_678] {
            assert!(padded_len(len) >= len && (len < 541 || padded_len(len) as f64 <= len as f64 * 1.0501), "{len}");
        }
    }

    #[test]
    fn opens_what_it_seals() {
        for len in [0usize, 1, 15, 16, 540, 541, 542, 70_000] {
            let plain: Vec<u8> = (0..len).map(|i| (i * 7) as u8).collect();
            let s = seal(plain.clone()).unwrap();
            let key = s.key;
            assert_eq!(s.bytes.len() as u64, sealed_len(len as u64), "{len}");
            assert!(len < 16 || !s.bytes.windows(16).any(|w| w == &plain[..16]), "it's encrypted");
            assert_eq!(open(s.bytes.clone(), &key, &s.digest, len as u64).unwrap(), plain, "{len}");
            // Another key, a byte changed on the way, or cut short.
            let mut other = key;
            other[40] ^= 1;
            assert!(open(s.bytes.clone(), &other, &s.digest, len as u64).is_err());
            let mut bytes = s.bytes.clone();
            bytes[20] ^= 1;
            assert!(open(bytes, &key, &s.digest, len as u64).is_err());
            assert!(open(s.bytes[..40].to_vec(), &key, &sha256(&s.bytes[..40]), len as u64).is_err());
            assert!(open(s.bytes.clone(), &key, &s.digest, 1 << 40).is_err());
        }
        let (a, b) = (seal(vec![1; 50]).unwrap(), seal(vec![1; 50]).unwrap());
        assert!(a.key != b.key && a.bytes != b.bytes, "each has a key of its own");
    }

    /// The same file has the digest the message already gives, and no other
    /// file has.
    #[test]
    fn the_same_file_again() {
        let s = seal(vec![1; 5000]).unwrap();
        assert!(s.seal[..16] == s.bytes[..16] && s.seal[16..] == (padded_len(5000) as u32).to_le_bytes());
        assert_eq!(digest_again(vec![1; 5000], &s.key, &s.seal), Some(s.digest));
        for other in [vec![2; 5000], vec![1; 4999], vec![1; 5001]] {
            assert_ne!(digest_again(other, &s.key, &s.seal), Some(s.digest));
        }
        assert_eq!(digest_again(vec![1; 9000], &s.key, &s.seal), None, "it's longer than that one was padded to");
        assert_eq!(digest_again(vec![1; 5000], &s.key, &[0xFF; 20]), None);
    }

    /// The biggest one fits and the next doesn't.
    #[test]
    fn the_most_signal_takes() {
        let max = max_len();
        assert!(sealed_len(max) <= MAX_SEALED && sealed_len(max + 1) > MAX_SEALED, "{max}");
        assert!((96 << 20..100 << 20).contains(&max), "{max}");
    }
}
