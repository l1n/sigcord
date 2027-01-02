//! Mac update signatures: Ed25519 over the zip's bytes, detached.
//!
//! The app trusts one public key, baked in at build time from
//! `apps/desktop/update-key.pub`. The publisher's private key stays outside
//! the repo, in `~/.config/sigcord/update-ed25519` (mode 600), and signs
//! with `sigcord-update-sign` (src/bin), which shares this file.
//!
//! Both files hold one base64 line (32 bytes: the public key, or the
//! private key's seed). Blank lines and lines starting with `#` are
//! comments, so an empty or comment-only `update-key.pub` means no key:
//! Mac updates are off.
//!
//! Not translated: for the log, and for whoever publishes.

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
#[cfg_attr(not(unix), allow(unused_imports))] // load_or_create's
use std::io::{Read, Write};
use std::path::Path;

/// A signature's length in bytes.
pub const SIG_LEN: usize = 64;

/// The public key the app was built with (`apps/desktop/update-key.pub`).
pub const EMBEDDED_PUBLIC: &str = include_str!("../../update-key.pub");

/// A key file's one line, decoded: `None` if it has none.
pub fn parse_key_text(text: &str) -> Result<Option<[u8; 32]>, String> {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    match lines.as_slice() {
        [] => Ok(None),
        [one] => {
            let b = B64.decode(one).map_err(|e| format!("not base64: {e}"))?;
            let k: [u8; 32] = b.try_into().map_err(|_| "not a 32-byte key".to_string())?;
            Ok(Some(k))
        }
        _ => Err("more than one key line".into()),
    }
}

/// A public key file's key, if it has one and it's a valid point.
pub fn public_key(text: &str) -> Result<Option<VerifyingKey>, String> {
    match parse_key_text(text)? {
        None => Ok(None),
        Some(b) => VerifyingKey::from_bytes(&b).map(Some).map_err(|_| "not an Ed25519 public key".into()),
    }
}

/// The key updates must be signed with, if this build has one.
pub fn embedded() -> Result<Option<VerifyingKey>, String> {
    public_key(EMBEDDED_PUBLIC)
}

/// Whether `sig` is the key's signature of `data`. Strict: no weak keys or
/// malleable signatures.
pub fn verify(key: &VerifyingKey, data: &[u8], sig: &[u8; SIG_LEN]) -> Result<(), String> {
    key.verify_strict(data, &Signature::from_bytes(sig)).map_err(|_| "its signature doesn't match sigcord's update key".into())
}

// Signing and making keys is the signing tool's (src/bin); the app only
// verifies.
#[allow(dead_code)]
pub fn sign(key: &SigningKey, data: &[u8]) -> [u8; SIG_LEN] {
    key.sign(data).to_bytes()
}

#[allow(dead_code)]
pub fn encode(bytes: &[u8]) -> String {
    B64.encode(bytes)
}

/// A `sig=` value: base64 of exactly 64 bytes (read by core, which reads
/// the post). Not in sigcord-update-sign, which only makes them.
#[allow(unused_imports)]
pub use guild_core::updates::decode_sig;

/// The private key at `path`, made first if there's none there: a new
/// file, mode 600, in a folder made mode 700 if it wasn't there. An
/// existing file is never overwritten. Returns the key and whether it's new.
#[allow(dead_code)]
#[cfg(unix)]
pub fn load_or_create(path: &Path) -> Result<(SigningKey, bool), String> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    match std::fs::read_to_string(path) {
        Ok(text) => {
            if std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o077 != 0) {
                eprintln!("warning: {} can be read by other users; chmod 600 it", path.display());
            }
            let seed = parse_key_text(&text).map_err(|e| format!("{}: {e}", path.display()))?.ok_or_else(|| format!("{} has no key in it", path.display()))?;
            Ok((SigningKey::from_bytes(&seed), false))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty() && !d.exists()) {
                std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
                std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(|e| format!("{}: {e}", dir.display()))?;
            }
            let mut seed = [0u8; 32];
            // macOS's urandom never blocks and is the system CSPRNG.
            std::fs::File::open("/dev/urandom").and_then(|mut r| r.read_exact(&mut seed)).map_err(|e| format!("no randomness: {e}"))?;
            let key = SigningKey::from_bytes(&seed);
            let text = format!(
                "# sigcord's Mac update signing key (Ed25519 seed, base64). Secret: never commit it.\n# Back it up offline: without it, installed copies can't be updated.\n{}\n",
                B64.encode(seed)
            );
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path).map_err(|e| format!("{}: {e}", path.display()))?;
            f.write_all(text.as_bytes()).and_then(|_| f.sync_all()).map_err(|e| format!("{}: {e}", path.display()))?;
            Ok((key, true))
        }
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Windows: the publisher's key is made and kept on a Mac (or Linux),
/// where its file can be made private by its mode.
#[allow(dead_code)]
#[cfg(not(unix))]
pub fn load_or_create(path: &Path) -> Result<(SigningKey, bool), String> {
    Err(format!("{}: the signing key is kept on macOS or Linux", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: u8) -> SigningKey {
        SigningKey::from_bytes(&[n; 32])
    }

    #[test]
    fn signs_and_verifies() {
        let k = key(7);
        let data = b"PK\x03\x04 a zip of sigcord.app";
        let sig = sign(&k, data);
        assert_eq!(verify(&k.verifying_key(), data, &sig), Ok(()));
    }

    #[test]
    fn refuses_bad_wrong_key_and_truncated() {
        let k = key(7);
        let data = b"PK\x03\x04 a zip of sigcord.app".to_vec();
        let sig = sign(&k, &data);
        // Another key's signature.
        assert!(verify(&k.verifying_key(), &data, &sign(&key(8), &data)).is_err());
        // Checked against another key.
        assert!(verify(&key(8).verifying_key(), &data, &sig).is_err());
        // A changed byte, in the data or the signature.
        let mut changed = data.clone();
        changed[5] ^= 1;
        assert!(verify(&k.verifying_key(), &changed, &sig).is_err());
        let mut bad = sig;
        bad[10] ^= 1;
        assert!(verify(&k.verifying_key(), &data, &bad).is_err());
        // A download cut short.
        assert!(verify(&k.verifying_key(), &data[..data.len() - 1], &sig).is_err());
        assert!(verify(&k.verifying_key(), b"", &sig).is_err());
        // A signature cut short doesn't even decode.
        assert_eq!(decode_sig(&encode(&sig[..63])), None);
        assert_eq!(decode_sig(&encode(&sig)), Some(sig));
        assert_eq!(decode_sig("not base64!"), None);
    }

    #[test]
    fn key_files() {
        let pk = key(3).verifying_key();
        let text = format!("# sigcord's update key\n\n{}\n", encode(pk.as_bytes()));
        assert_eq!(public_key(&text), Ok(Some(pk)));
        // Empty, or only comments: off.
        assert_eq!(public_key(""), Ok(None));
        assert_eq!(public_key("# none yet\n\n"), Ok(None));
        assert!(public_key("abc").is_err());
        assert!(public_key(&encode(&[1u8; 31])).is_err());
        assert!(public_key(&format!("{0}\n{0}\n", encode(pk.as_bytes()))).is_err());
        // Whatever the shipped file holds, it must parse (empty is fine).
        assert!(embedded().is_ok(), "apps/desktop/update-key.pub doesn't parse");
    }

    /// Unix only: Windows never makes the key (`load_or_create` says so).
    #[test]
    #[cfg(unix)]
    fn makes_a_private_key_once() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("sigcord-key-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("sigcord/update-ed25519");
        let (k1, new1) = load_or_create(&path).unwrap();
        assert!(new1);
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(path.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
        let (k2, new2) = load_or_create(&path).unwrap();
        assert!(!new2);
        assert_eq!(k1.to_bytes(), k2.to_bytes(), "the same key, never a new one");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
