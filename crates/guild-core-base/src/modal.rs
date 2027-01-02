//! Bots' pop-up forms (Discord's modals). A bot answers an interaction by
//! opening a form for that one person, with a fresh X25519 key. Their app
//! shows it, and the answers go back through the control group sealed to
//! that key, so only the bot's app can read them.

use crate::tr;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use verified_garbage::aead::chacha20poly1305::ChaCha20Poly1305;
use verified_garbage::hashes::sha256::Sha256;
use verified_garbage::kdf::hkdf::Hkdf;
use verified_garbage::x25519::{PrivateKey, PublicKey};

pub const MAX_FIELDS: usize = 5;
pub const MAX_TITLE: usize = 45;
pub const MAX_VALUE: usize = 4000;
/// A form not answered within this long is dropped.
pub const LIFETIME_MS: u64 = 15 * 60_000;

/// One text box in a form.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModalField {
    pub id: String,
    pub label: String,
    /// A paragraph box, rather than one line.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub long: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub placeholder: String,
    /// The most characters (0: `MAX_VALUE`).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub max: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl ModalField {
    pub fn limit(&self) -> usize {
        if self.max == 0 { MAX_VALUE } else { (self.max as usize).min(MAX_VALUE) }
    }
}

/// A form's shape: a title and one to five boxes with their own ids.
pub fn valid_form(title: &str, fields: &[ModalField]) -> bool {
    let mut ids = std::collections::BTreeSet::new();
    (1..=MAX_TITLE).contains(&title.trim().chars().count())
        && (1..=MAX_FIELDS).contains(&fields.len())
        && fields.iter().all(|f| {
            (1..=100).contains(&f.id.chars().count())
                && (1..=MAX_TITLE).contains(&f.label.trim().chars().count())
                && f.placeholder.chars().count() <= 100
                && ids.insert(f.id.clone())
        })
}

/// Answers that fit the form: every required box filled, none too long,
/// no boxes it doesn't have.
pub fn valid_answers(fields: &[ModalField], values: &BTreeMap<String, String>) -> Result<(), String> {
    if let Some(k) = values.keys().find(|k| !fields.iter().any(|f| &f.id == *k)) {
        // Not translated: our apps draw every box there is, and no other.
        return Err(format!("the form has no box {k}"));
    }
    for f in fields {
        let v = values.get(&f.id).map(|v| v.trim()).unwrap_or("");
        if f.required && v.is_empty() {
            return Err(tr!("{box_name} is required", in "a box in a bot's form, by its label", box_name = f.label));
        }
        if v.chars().count() > f.limit() {
            return Err(tr!("{box_name} is too long", in "what was typed in a box of a bot's form, by its label", box_name = f.label));
        }
    }
    Ok(())
}

// Not translated: for our log.
pub fn new_key() -> Result<([u8; 32], String), String> {
    let k = PrivateKey::generate().map_err(|e| format!("no randomness: {e:?}"))?;
    Ok((*k.as_bytes(), hex::encode(k.public_key().as_bytes())))
}

// Not translated: for our log.
fn public(hex_key: &str) -> Result<PublicKey, String> {
    let b: [u8; 32] = hex::decode(hex_key).ok().and_then(|v| v.try_into().ok()).ok_or("bad key")?;
    Ok(PublicKey::from_bytes(&b))
}

// Not translated: for our log.
fn derive(secret: &PrivateKey, peer: &PublicKey, id: &str) -> Result<ChaCha20Poly1305, String> {
    let shared = secret.exchange(peer).map_err(|e| format!("key exchange: {e:?}"))?;
    let mut key = [0u8; 32];
    Hkdf::<Sha256>::new(None, &shared).expand(format!("signal-guilds modal v1 {id}").as_bytes(), &mut key).map_err(|e| e.to_string())?;
    Ok(ChaCha20Poly1305::new(&key))
}

/// Seal answers to the bot's key: our one-time public key (hex), and the
/// ciphertext with its tag (each key pair encrypts one message).
// Not translated: for our log.
pub fn seal(bot_key: &str, id: &str, values: &BTreeMap<String, String>) -> Result<(String, Vec<u8>), String> {
    let mut data = serde_json::to_vec(values).map_err(|e| e.to_string())?;
    let mine = PrivateKey::generate().map_err(|e| format!("no randomness: {e:?}"))?;
    let tag = derive(&mine, &public(bot_key)?, id)?.encrypt_in_place(&[0; 12], id.as_bytes(), &mut data).map_err(|e| format!("{e:?}"))?;
    data.extend_from_slice(&tag);
    Ok((hex::encode(mine.public_key().as_bytes()), data))
}

/// Open answers with the form's secret.
// Not translated: for our log.
pub fn open(secret: &[u8; 32], their_key: &str, id: &str, data: &[u8]) -> Result<BTreeMap<String, String>, String> {
    if data.len() < 16 || data.len() > 64 * 1024 {
        return Err("wrong size".into());
    }
    let (body, tag) = data.split_at(data.len() - 16);
    let mut body = body.to_vec();
    let tag: [u8; 16] = tag.try_into().expect("16 bytes");
    derive(&PrivateKey::from_bytes(secret), &public(their_key)?, id)?
        .decrypt_in_place(&[0; 12], id.as_bytes(), &mut body, &tag)
        .map_err(|_| "doesn't decrypt (not for us, or altered)".to_string())?;
    serde_json::from_slice(&body).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_to_the_bot() {
        let (secret, public) = new_key().unwrap();
        let v: BTreeMap<String, String> = [("why".to_string(), "because".to_string())].into();
        let (theirs, data) = seal(&public, "m1", &v).unwrap();
        assert_eq!(open(&secret, &theirs, "m1", &data).unwrap(), v);
        assert!(open(&secret, &theirs, "m2", &data).is_err(), "bound to the form");
        let (other, _) = new_key().unwrap();
        assert!(open(&other, &theirs, "m1", &data).is_err(), "only the bot");
        let mut bad = data.clone();
        bad[0] ^= 1;
        assert!(open(&secret, &theirs, "m1", &bad).is_err());
    }

    #[test]
    fn forms_and_answers() {
        let f = |id: &str, required: bool| ModalField { id: id.into(), label: id.into(), required, max: 5, ..Default::default() };
        assert!(valid_form("Report", &[f("a", true), f("b", false)]));
        assert!(!valid_form("Report", &[f("a", true), f("a", false)]), "ids differ");
        assert!(!valid_form("", &[f("a", true)]));
        assert!(!valid_form("x", &[]));
        let ok = |pairs: &[(&str, &str)]| valid_answers(&[f("a", true), f("b", false)], &pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
        assert!(ok(&[("a", "hi")]).is_ok());
        assert!(ok(&[("b", "hi")]).is_err(), "a is required");
        assert!(ok(&[("a", "too long")]).is_err());
        assert!(ok(&[("a", "hi"), ("c", "x")]).is_err());
    }
}
