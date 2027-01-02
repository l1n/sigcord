//! History for new members (Discord shows a channel's past; Signal gives a
//! new group member nothing from before they joined).
//!
//! A member's client, on joining a channel's group (or, on a newly linked
//! device, on first learning the server), asks for those channels' history
//! in the server's control group with a fresh X25519 key. A Signal admin
//! of a channel, or another device of the asker's own, answers in the
//! control group with the recent history encrypted to that key as the
//! message's attachment. The control group is the whole server, and a
//! channel may be role-gated, so only the asker can read the answer.
//! Others see which channels were answered and don't answer those too.
//!
//! The history comes from the answerer's copy, so it's only as honest as
//! they are: the messages are marked imported, with who shared them.
//! Disappearing, view-once and deleted messages are never shared.
//!
//! Not translated: its errors are the log's.

use crate::backend::{Attachment, Quote, Sticker};
use crate::ids::Aci;
use crate::rich::BodyRange;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use verified_garbage::aead::chacha20poly1305::ChaCha20Poly1305;
use verified_garbage::hashes::sha256::Sha256;
use verified_garbage::kdf::hkdf::Hkdf;
use verified_garbage::x25519::{PrivateKey, PublicKey};

/// At most this many messages per channel,
pub const MAX_ITEMS: usize = 200;
/// and this many in one answer.
pub const MAX_TOTAL: usize = 4000;

/// How many messages to share per channel when answering for `n`.
pub fn per_channel(n: usize) -> usize {
    (MAX_TOTAL / n.max(1)).clamp(25, MAX_ITEMS)
}

/// One channel's history in an answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChannelHistory {
    pub group: crate::ids::GroupId,
    pub items: Vec<HistoryItem>,
}
/// The inflated JSON of an answer stays under this.
pub const MAX_JSON: u64 = 8 << 20;

/// Leave out the oldest messages until an answer is under [`MAX_JSON`], the
/// biggest channel's first: whoever asked would refuse one over it whole.
/// Each file on a message takes some 500 bytes, and a bridge's copied
/// channel can be all photos. What's left out comes as they scroll up.
pub fn fit(channels: &mut [ChannelHistory]) {
    fit_to(channels, MAX_JSON as usize);
}

fn fit_to(channels: &mut [ChannelHistory], max: usize) {
    let json = |i: &HistoryItem| serde_json::to_vec(i).map_or(0, |v| v.len() + 1);
    let sizes: Vec<Vec<usize>> = channels.iter().map(|c| c.items.iter().map(json).collect()).collect();
    // Around a channel's messages: its group's id, and the punctuation.
    let mut of: Vec<usize> = sizes.iter().map(|s| s.iter().sum::<usize>() + 100).collect();
    let mut dropped = vec![0; channels.len()];
    while of.iter().sum::<usize>() > max {
        let Some(big) = (0..of.len()).filter(|i| dropped[*i] < sizes[*i].len()).max_by_key(|i| of[*i]) else { break };
        of[big] -= sizes[big][dropped[big]];
        dropped[big] += 1;
    }
    for (c, n) in channels.iter_mut().zip(dropped) {
        c.items.drain(..n);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryItem {
    pub author: Aci,
    pub sent_at: u64,
    pub body: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ranges: Vec<BodyRange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<Quote>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sticker: Option<Sticker>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub edited: bool,
    // The rest only come from our phone's history transfer: our answers to
    // history requests never have them, and `Engine::history_arrived`
    // refuses them from anyone's (all but a timer, which only hides more).
    /// Disappearing: seconds it lives once seen, and when its timer
    /// started (ms; `None` until it's seen).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_in: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expire_start: Option<u64>,
    /// Deleted for everyone: shown as Signal shows it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
    /// View-once media: its placeholder, never the media.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub view_once: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poll: Option<crate::stored::Poll>,
    /// A call's line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<crate::backend::CallInfo>,
    /// Link previews, as the sender's app made them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub previews: Vec<crate::backend::LinkPreview>,
    /// Signal reactions on it: one per person (their latest), as Signal
    /// keeps them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<HistoryReaction>,
    /// A contact card, a payment, a gift badge, a story reply…, as live.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub special: Option<crate::special::Special>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<HistoryPin>,
    /// Who viewed or played it, when it's ours.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub viewed_by: Vec<Aci>,
    /// The phone had it unread.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unread: bool,
}

/// The pin on a message from our phone's history.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryPin {
    /// When it was pinned (ms), and when it unpins itself, if it does.
    pub at: u64,
    pub until: Option<u64>,
}

/// Someone's Signal reaction on a message from our phone's history.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryReaction {
    pub author: Aci,
    pub emoji: String,
    /// When they reacted (ms).
    pub at: u64,
}

/// A fresh key pair for one request: (secret, public key in hex).
pub fn new_key() -> Result<([u8; 32], String), String> {
    let k = PrivateKey::generate().map_err(|e| format!("no randomness: {e:?}"))?;
    Ok((*k.as_bytes(), hex::encode(k.public_key().as_bytes())))
}

fn public(hex_key: &str) -> Result<PublicKey, String> {
    let b: [u8; 32] = hex::decode(hex_key).ok().and_then(|v| v.try_into().ok()).ok_or("bad key")?;
    Ok(PublicKey::from_bytes(&b))
}

/// The answer's key: HKDF-SHA256 of the X25519 secret, bound to the
/// request's id. Every answer uses a fresh key pair, so each key encrypts
/// one message, and the nonce can be fixed.
fn derive(label: &str, secret: &PrivateKey, peer: &PublicKey, id: &str) -> Result<ChaCha20Poly1305, String> {
    let shared = secret.exchange(peer).map_err(|e| format!("key exchange: {e:?}"))?;
    let mut key = [0u8; 32];
    Hkdf::<Sha256>::new(None, &shared)
        .expand(format!("{label} {id}").as_bytes(), &mut key)
        .map_err(|e| e.to_string())?;
    Ok(ChaCha20Poly1305::new(&key))
}

// Not translated: part of what's hashed.
const LABEL: &str = "signal-guilds history v1";

/// Encrypt `data` to the key of request `id`, for the use `label` names.
/// Returns our public key (hex) and the ciphertext with its tag.
pub(crate) fn seal_to(label: &str, asker_key: &str, id: &str, mut data: Vec<u8>) -> Result<(String, Vec<u8>), String> {
    let mine = PrivateKey::generate().map_err(|e| format!("no randomness: {e:?}"))?;
    let tag = derive(label, &mine, &public(asker_key)?, id)?.encrypt_in_place(&[0; 12], id.as_bytes(), &mut data).map_err(|e| format!("{e:?}"))?;
    data.extend_from_slice(&tag);
    Ok((hex::encode(mine.public_key().as_bytes()), data))
}

/// What [`seal_to`] encrypted, with our request's secret.
pub(crate) fn open_from(label: &str, secret: &[u8; 32], answer_key: &str, id: &str, data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < 16 {
        return Err("too short".into());
    }
    let (body, tag) = data.split_at(data.len() - 16);
    let mut body = body.to_vec();
    let tag: [u8; 16] = tag.try_into().expect("16 bytes");
    derive(label, &PrivateKey::from_bytes(secret), &public(answer_key)?, id)?
        .decrypt_in_place(&[0; 12], id.as_bytes(), &mut body, &tag)
        .map_err(|_| "doesn't decrypt (not for us, or altered)".to_string())?;
    Ok(body)
}

/// Encrypt `items` to the asker's key. Returns our public key (hex) and
/// the ciphertext with its tag.
pub fn seal(asker_key: &str, id: &str, items: &[ChannelHistory]) -> Result<(String, Vec<u8>), String> {
    let json = serde_json::to_vec(items).map_err(|e| e.to_string())?;
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    enc.write_all(&json).map_err(|e| e.to_string())?;
    seal_to(LABEL, asker_key, id, enc.finish().map_err(|e| e.to_string())?)
}

/// Decrypt an answer with our request's secret.
pub fn open(secret: &[u8; 32], answer_key: &str, id: &str, data: &[u8]) -> Result<Vec<ChannelHistory>, String> {
    let body = open_from(LABEL, secret, answer_key, id, data)?;
    let mut json = vec![];
    flate2::read::DeflateDecoder::new(body.as_slice()).take(MAX_JSON + 1).read_to_end(&mut json).map_err(|e| e.to_string())?;
    if json.len() as u64 > MAX_JSON {
        return Err("history too large".into());
    }
    serde_json::from_slice(&json).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Too much for one answer: the oldest of the channel that takes the
    /// most go first, and it's read whole.
    #[test]
    fn an_answer_too_big_loses_its_oldest() {
        let photo = Attachment { id: "k".repeat(400), content_type: "image/jpeg".into(), ..Default::default() };
        let of = |n: u64, files: usize, group: u8| ChannelHistory {
            group: crate::ids::GroupId([group; 32]),
            items: (0..n).map(|i| HistoryItem { author: Aci::new("a"), sent_at: i, attachments: vec![photo.clone(); files], ..Default::default() }).collect(),
        };
        let mut chans = [of(50, 10, 1), of(50, 1, 2), of(0, 0, 3)];
        fit_to(&mut chans, 100_000);
        assert_eq!(chans[1].items.len(), 50);
        let kept = &chans[0].items;
        assert!((10..30).contains(&kept.len()) && kept.last().unwrap().sent_at == 49, "{}", kept.len());
        let len = serde_json::to_vec(&chans).unwrap().len();
        assert!((90_000..=100_000).contains(&len), "{len}");
        let all = [of(50, 10, 1), of(50, 1, 2)];
        let mut same = all.clone();
        fit(&mut same);
        assert_eq!(same, all, "one that fits is left as it is");
        // Twenty channels of nothing but photos, ten to a message.
        let mut album: Vec<_> = (0..20).map(|g| of(200, 10, g)).collect();
        let (secret, public) = new_key().unwrap();
        fit(&mut album);
        let (theirs, sealed) = seal(&public, "req1", &album).unwrap();
        assert!(open(&secret, &theirs, "req1", &sealed).unwrap() == album);
    }

    #[test]
    fn only_the_asker_reads_it() {
        let item = HistoryItem { author: Aci::new("a"), sent_at: 5, body: "hello".into(), ..Default::default() };
        let ch = ChannelHistory { group: crate::ids::GroupId([7; 32]), items: vec![item] };
        let (secret, public) = new_key().unwrap();
        let (theirs, sealed) = seal(&public, "req1", std::slice::from_ref(&ch)).unwrap();
        assert_eq!(open(&secret, &theirs, "req1", &sealed).unwrap(), vec![ch]);
        // Another key, another request id, or a flipped bit: nothing.
        let (other, _) = new_key().unwrap();
        assert!(open(&other, &theirs, "req1", &sealed).is_err());
        assert!(open(&secret, &theirs, "req2", &sealed).is_err());
        let mut bad = sealed.clone();
        bad[0] ^= 1;
        assert!(open(&secret, &theirs, "req1", &bad).is_err());
    }
}
