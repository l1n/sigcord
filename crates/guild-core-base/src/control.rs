//! Control messages: the small protocol our clients speak inside each
//! server's hidden control group.
//!
//! On the wire a control message is an ordinary Signal text message whose
//! body starts with [`PREFIX`]. The payload is deflate-compressed JSON in
//! base64url, split into chunks small enough that every Signal client keeps
//! them as plain message bodies:
//!
//! ```text
//! 🛡sg1 <msgid> <index>/<total> <base64url chunk>
//! ```
//!
//! Anyone on the official app who is in the control group just sees short
//! lines of noise (the group's name tells them to mute it).

use crate::ids::*;
use crate::manifest::Manifest;
use base64::Engine as _;
use flate2::{read::DeflateDecoder, write::DeflateEncoder, Compression};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Write};

pub const PREFIX: &str = "🛡sg1 ";
/// Keep bodies well under the ~2000 bytes official clients send inline.
pub const CHUNK_CHARS: usize = 1500;
const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE_NO_PAD;

/// The reaction a user picked: a real emoji or one of the server's own.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "t", content = "v")]
pub enum ReactionEmoji {
    Unicode(String),
    Custom(String),
}

impl ReactionEmoji {
    pub fn label(&self) -> String {
        match self {
            ReactionEmoji::Unicode(s) => s.clone(),
            ReactionEmoji::Custom(n) => format!(":{n}:"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum ControlEvent {
    /// A full manifest snapshot: a new server, or an answer to
    /// [`ControlEvent::SyncRequest`]. Large ones travel as
    /// [`ControlEvent::SnapshotRef`] instead.
    Manifest { manifest: Manifest },
    /// An edit, as a change against a named parent snapshot.
    Delta { delta: crate::delta::ManifestDelta },
    /// A full snapshot too big for text messages, carried as the Signal
    /// attachment of the same message (deflated JSON of a `Manifest` event).
    SnapshotRef { server_id: ServerId, version: u64, id: String, size: u64, sha256: String },
    /// "I have this version, send me anything newer." New members and newly
    /// linked devices don't get old Signal messages, so they ask.
    SyncRequest { server_id: ServerId, have_version: u64 },
    /// Discord-style reactions that Signal can't carry: custom emoji and more
    /// than one reaction per person. The real Signal reaction we send next to
    /// it is only a fallback for official clients.
    Reaction { target: MessageRef, emoji: ReactionEmoji, add: bool },
    /// Introduces a client so admins know who runs signal-guilds.
    Hello { server_id: ServerId, client: String },
    /// Opt-in presence and custom status (see `presence.rs`).
    Presence { presence: crate::presence::Presence },
    /// A super reaction (Discord's burst reaction), counted apart.
    SuperReaction { target: MessageRef, emoji: ReactionEmoji, add: bool },
    /// Buttons a bot puts under its own message (Discord's message
    /// components). Empty: take them away.
    Buttons { target: MessageRef, buttons: Vec<Button> },
    /// Someone pressed one (or picked from a select menu: `values`): only
    /// the bot's app acts on it.
    ButtonPress {
        target: MessageRef,
        id: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        values: Vec<String>,
    },
    /// A bot's form for one person (`to`), about something in channel
    /// `group`; answers are sealed to `key` (see `modal.rs`).
    Modal { id: String, to: Aci, group: GroupId, title: String, fields: Vec<crate::modal::ModalField>, key: String },
    /// Answers to a form: `data` (base64) sealed with the one-time `key`.
    ModalSubmit { id: String, key: String, data: String },
    /// "Webhooks I host are at `base_url`/api/webhooks/{id}/{token}."
    WebhookHost { server_id: ServerId, base_url: String },
    /// "I just joined these channels: may I have what came before?", with
    /// a fresh X25519 key for the answer (see `history.rs`).
    HistoryRequest { groups: Vec<GroupId>, id: String, key: String, before: u64 },
    /// An answer for some of those channels: their history, encrypted to
    /// the request's key, is this message's attachment. `key` is the
    /// answerer's public key. Of `all`, nothing is older than what's in
    /// here, or, those not in `groups`, than what was asked for: then the
    /// message may have no attachment. Only a bridge says so, of what it
    /// carries; an older one never does.
    HistoryRef {
        groups: Vec<GroupId>,
        id: String,
        key: String,
        count: u32,
        sha256: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        all: Vec<GroupId>,
    },
    /// "These channels' history just grew below what you have" (a bridge
    /// finished copying a Discord channel's past): ask again. Only their
    /// Signal admins are heeded.
    HistoryReady { groups: Vec<GroupId> },
    /// The picture to show beside posts a bridge or webhook host makes as
    /// `name` (Discord's per-message avatars). The image is this message's
    /// attachment, with its SHA-256.
    Persona { server_id: ServerId, name: String, sha256: String },
    /// "Signal no longer has these files: does anyone?" (`files_again.rs`;
    /// docs/design/files-again.md). Each by a name that only who has its
    /// message can tell; `key` is a fresh X25519 key for the answer, `at`
    /// when it's asked (ms). Not for those in `except`.
    FilesWanted {
        id: String,
        key: String,
        at: u64,
        files: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        except: Vec<Aci>,
    },
    /// An answer: `files` (by their place in the request) are uploaded
    /// again, and `data` says where, sealed with `key` for the asker alone.
    /// Those in `coming` are on their way up.
    FilesAgain {
        id: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        key: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<u32>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        coming: Vec<u32>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        data: String,
    },
}

/// Encode an event into one or more message bodies.
pub fn encode(ev: &ControlEvent) -> Vec<String> {
    let json = serde_json::to_vec(ev).expect("control events always serialise");
    let mut enc = DeflateEncoder::new(Vec::new(), Compression::best());
    enc.write_all(&json).expect("in-memory write");
    let packed = B64.encode(enc.finish().expect("in-memory deflate"));
    let chunks: Vec<&str> = packed
        .as_bytes()
        .chunks(CHUNK_CHARS)
        .map(|c| std::str::from_utf8(c).expect("base64 is ascii"))
        .collect();
    let id = &uuid::Uuid::new_v4().simple().to_string()[..10];
    let total = chunks.len().max(1);
    if chunks.is_empty() {
        return vec![format!("{PREFIX}{id} 1/1 ")];
    }
    chunks
        .iter()
        .enumerate()
        .map(|(i, c)| format!("{PREFIX}{id} {}/{} {c}", i + 1, total))
        .collect()
}

/// For one that has to fit in a single message, as its file goes with it:
/// an error, and not its first piece, if it doesn't.
pub fn encode_one(ev: &ControlEvent) -> Result<String, String> {
    match <[String; 1]>::try_from(encode(ev)) {
        Ok([body]) => Ok(body),
        // Not translated: for our log.
        Err(bodies) => Err(format!("a control message meant to fit in one takes {}", bodies.len())),
    }
}

/// Which message this is, or is a piece of.
pub fn message_id(body: &str) -> Option<&str> {
    body.strip_prefix(PREFIX)?.split(' ').next()
}

pub fn is_control_body(body: &str) -> bool {
    body.starts_with(PREFIX)
}

// Not translated: for our log.
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum DecodeError {
    #[error("not a control message")]
    NotControl,
    #[error("malformed control header")]
    Header,
    #[error("bad payload: {0}")]
    Payload(String),
}

/// Reassembles chunked control messages per (sender, message id).
#[derive(Default, Debug)]
pub struct Reassembler {
    partial: HashMap<(Aci, String), (usize, Vec<Option<String>>, u64)>,
}

impl Reassembler {
    /// Feed one body. Returns the event once all chunks have arrived.
    pub fn push(&mut self, sender: &Aci, body: &str, now: u64) -> Result<Option<ControlEvent>, DecodeError> {
        let rest = body.strip_prefix(PREFIX).ok_or(DecodeError::NotControl)?;
        let mut parts = rest.splitn(3, ' ');
        let id = parts.next().ok_or(DecodeError::Header)?.to_string();
        let pos = parts.next().ok_or(DecodeError::Header)?;
        let data = parts.next().unwrap_or("").to_string();
        let (i, n) = pos.split_once('/').ok_or(DecodeError::Header)?;
        let i: usize = i.parse().map_err(|_| DecodeError::Header)?;
        let n: usize = n.parse().map_err(|_| DecodeError::Header)?;
        if n == 0 || i == 0 || i > n || n > 4096 {
            return Err(DecodeError::Header);
        }
        if n == 1 {
            return decode_payload(&data).map(Some);
        }
        let key = (sender.clone(), id);
        let entry = self.partial.entry(key.clone()).or_insert_with(|| (n, vec![None; n], now));
        if entry.0 != n {
            return Err(DecodeError::Header);
        }
        entry.1[i - 1] = Some(data);
        if entry.1.iter().all(Option::is_some) {
            let (_, parts, _) = self.partial.remove(&key).expect("present");
            let joined: String = parts.into_iter().map(Option::unwrap).collect();
            return decode_payload(&joined).map(Some);
        }
        Ok(None)
    }

    /// Messages that had pieces missing for ten minutes are given up, so a
    /// lost one can't take up memory: whose, which, and how many pieces of
    /// how many had come.
    pub fn lost(&mut self, now: u64) -> Vec<(Aci, String, usize, usize)> {
        let mut lost = vec![];
        self.partial.retain(|(who, id), (n, parts, t)| {
            let keep = now.saturating_sub(*t) < 10 * 60 * 1000;
            if !keep {
                lost.push((who.clone(), id.clone(), parts.iter().flatten().count(), *n));
            }
            keep
        });
        lost
    }
}

fn decode_payload(data: &str) -> Result<ControlEvent, DecodeError> {
    let raw = B64.decode(data.trim()).map_err(|e| DecodeError::Payload(e.to_string()))?;
    inflate_event(&raw, INLINE_MAX_JSON)
}

/// Text control messages stay small: anything bigger goes as an attachment.
pub const INLINE_MAX_JSON: u64 = 8 * 1024 * 1024;
/// Most chunks we send inline before switching to an attachment.
pub const INLINE_MAX_CHUNKS: usize = 16;
/// Cap on a decompressed snapshot attachment (a 100k-channel manifest is
/// about 25 MB).
pub const SNAPSHOT_MAX_JSON: u64 = 512 * 1024 * 1024;

/// Inflate and parse a control event, refusing to expand past `max` bytes
/// (a deflate bomb can't take the client down).
// Not translated: for our log.
pub fn inflate_event(raw: &[u8], max: u64) -> Result<ControlEvent, DecodeError> {
    let mut json = Vec::new();
    DeflateDecoder::new(raw)
        .take(max + 1)
        .read_to_end(&mut json)
        .map_err(|e| DecodeError::Payload(e.to_string()))?;
    if json.len() as u64 > max {
        return Err(DecodeError::Payload(format!("expands past {max} bytes")));
    }
    serde_json::from_slice(&json).map_err(|e| DecodeError::Payload(e.to_string()))
}

/// Deflated JSON of an event, for a snapshot attachment.
pub fn deflate_event(ev: &ControlEvent) -> Vec<u8> {
    let json = serde_json::to_vec(ev).expect("control events always serialise");
    let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
    enc.write_all(&json).expect("in-memory write");
    enc.finish().expect("in-memory deflate")
}

/// SHA-256 (verified-garbage) of a snapshot attachment, hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(verified_garbage::hashes::sha256::Sha256::digest(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Manifest;

    fn big_manifest() -> Manifest {
        let owner = Aci::new("owner");
        let mut m = Manifest::new("Big", owner, GroupRef { id: GroupId([7; 32]), master_key: Some(MasterKey([9; 32])) });
        for i in 0..300 {
            m.members.insert(Aci::new(uuid::Uuid::new_v4().to_string()), crate::manifest::Member { joined_at: i, ..Default::default() });
        }
        m
    }

    /// The two that go with a file are far from the limit at their longest;
    /// what isn't is an error, never its first piece.
    #[test]
    fn what_has_to_fit_in_one_does_or_fails() {
        let long = |n: usize| (0..n).map(|_| uuid::Uuid::new_v4().simple().to_string()).collect::<String>();
        let id = || ServerId(long(1));
        let name: String = long(10).chars().take(crate::webhook::MAX_NAME).map(|c| char::from_u32(0x1F600 + c as u32).unwrap()).collect();
        for ev in [
            ControlEvent::Persona { server_id: id(), name, sha256: long(2) },
            ControlEvent::SnapshotRef { server_id: id(), version: u64::MAX, id: long(2), size: u64::MAX, sha256: long(2) },
        ] {
            let body = encode_one(&ev).unwrap();
            assert!(body.len() < CHUNK_CHARS / 2, "{}", body.len());
            assert_eq!(message_id(&body).unwrap().len(), 10);
        }
        assert!(encode_one(&ControlEvent::Manifest { manifest: big_manifest() }).is_err());
        assert!(message_id("hello").is_none());
    }

    #[test]
    fn roundtrip_single_and_chunked() {
        let small = ControlEvent::SyncRequest { server_id: ServerId("abc".into()), have_version: 3 };
        let bodies = encode(&small);
        assert_eq!(bodies.len(), 1);
        let mut r = Reassembler::default();
        assert_eq!(r.push(&Aci::new("a"), &bodies[0], 0).unwrap(), Some(small));

        let big = ControlEvent::Manifest { manifest: big_manifest() };
        let bodies = encode(&big);
        assert!(bodies.len() > 1, "300 members should need several chunks");
        assert!(bodies.iter().all(|b| b.len() < CHUNK_CHARS + 40));
        // Out of order, interleaved with another sender's partial message.
        let mut r = Reassembler::default();
        let other = encode(&big);
        let mut got = None;
        for (i, b) in bodies.iter().enumerate().rev() {
            if i > 0 {
                assert_eq!(r.push(&Aci::new("x"), &other[i], 0).unwrap(), None);
            }
            if let Some(ev) = r.push(&Aci::new("a"), b, 0).unwrap() {
                got = Some(ev);
            }
        }
        assert_eq!(got, Some(big));
    }

    #[test]
    fn rejects_garbage() {
        let mut r = Reassembler::default();
        assert_eq!(r.push(&Aci::new("a"), "hello", 0), Err(DecodeError::NotControl));
        assert_eq!(r.push(&Aci::new("a"), "🛡sg1 x 0/1 abc", 0), Err(DecodeError::Header));
        assert!(matches!(r.push(&Aci::new("a"), "🛡sg1 x 1/1 !!!", 0), Err(DecodeError::Payload(_))));
    }

    #[test]
    fn select_menus() {
        // Older apps' buttons and presses still read.
        let b: Button = serde_json::from_str(r#"{"id":"y","label":"Yes"}"#).unwrap();
        assert!(!b.is_select() && b.accepts(&[]) && !b.accepts(&["y".into()]));
        let press = ControlEvent::ButtonPress { target: MessageRef { group: GroupId([1; 32]), author: Aci::new("a"), sent_at: 1 }, id: "y".into(), values: vec![] };
        let old = serde_json::to_value(&press).unwrap();
        assert!(old.get("values").is_none(), "a plain press looks as it did");
        assert!(matches!(serde_json::from_value(old).unwrap(), ControlEvent::ButtonPress { values, .. } if values.is_empty()));
        let o = |v: &str| SelectOption { value: v.into(), label: v.into(), description: String::new() };
        let menu = Button { id: "m".into(), label: "Pick".into(), options: vec![o("a"), o("b"), o("c")], ..Default::default() };
        assert!(valid_buttons(&[menu.clone()]));
        assert_eq!(menu.max_picks(), 1, "one unless it says");
        assert!(menu.accepts(&["a".into()]) && menu.accepts(&[]) && !menu.accepts(&["a".into(), "b".into()]) && !menu.accepts(&["z".into()]));
        let two = Button { min: 2, max: 2, ..menu.clone() };
        assert!(two.accepts(&["a".into(), "c".into()]) && !two.accepts(&["a".into(), "a".into()]) && !two.accepts(&["a".into()]));
        assert!(!valid_buttons(&[Button { max: 4, ..menu.clone() }]), "more than its choices");
        assert!(!valid_buttons(&[Button { min: 2, ..menu.clone() }]), "min above max");
        assert!(!valid_buttons(&[Button { style: "danger".into(), ..menu.clone() }]), "menus have no style");
        assert!(!valid_buttons(&[Button { options: (0..26).map(|n| o(&n.to_string())).collect(), ..menu.clone() }]), "25 choices at most");
        assert!(!valid_buttons(&[Button { options: vec![o("a"), o("a")], ..menu.clone() }]), "values differ");
        assert!(!valid_buttons(&[Button { id: "b".into(), label: "B".into(), max: 1, ..Default::default() }]), "a button has no counts");
    }
}

/// A button under a bot's message.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Button {
    pub id: String,
    pub label: String,
    /// "primary", "secondary", "success" or "danger" (Discord's styles).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub style: String,
    /// A select menu instead (Discord's string select), with `label` as
    /// its placeholder: the choices. Apps that don't know menus show a
    /// button, whose press comes with no choices.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<SelectOption>,
    /// How many choices may be picked: `min` to `max` (0: one).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub min: u8,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub max: u8,
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

/// A choice in a select menu.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SelectOption {
    pub value: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

impl Button {
    pub fn is_select(&self) -> bool {
        !self.options.is_empty()
    }

    /// The most choices that may be picked from a select menu.
    pub fn max_picks(&self) -> usize {
        (self.max.max(1) as usize).min(self.options.len())
    }

    /// Whether `values` may be sent for this button or menu.
    pub fn accepts(&self, values: &[String]) -> bool {
        if !self.is_select() {
            return values.is_empty();
        }
        let distinct: std::collections::BTreeSet<&String> = values.iter().collect();
        distinct.len() == values.len()
            && (self.min as usize..=self.max_picks()).contains(&values.len())
            && values.iter().all(|v| self.options.iter().any(|o| &o.value == v))
    }
}

pub const MAX_BUTTONS: usize = 10;
pub const MAX_OPTIONS: usize = 25;

/// Buttons (and select menus) a bot may put under a message: at most ten,
/// each with its own id (1-100 characters) and a label (1-80). A menu has
/// 1-25 choices with their own values (1-100 characters), labels (1-100)
/// and descriptions (up to 100), and picks `min` to `max` of them.
pub fn valid_buttons(b: &[Button]) -> bool {
    let mut ids = std::collections::BTreeSet::new();
    let len = |s: &str| s.trim().chars().count();
    b.len() <= MAX_BUTTONS
        && b.iter().all(|x| {
            (1..=100).contains(&x.id.chars().count())
                && (1..=80).contains(&len(&x.label))
                && ["", "primary", "secondary", "success", "danger"].contains(&x.style.as_str())
                && ids.insert(x.id.clone())
                && (if x.is_select() {
                    let mut values = std::collections::BTreeSet::new();
                    x.style.is_empty()
                        && x.options.len() <= MAX_OPTIONS
                        && (x.max as usize) <= x.options.len()
                        && x.min as usize <= x.max_picks()
                        && x.options.iter().all(|o| {
                            (1..=100).contains(&o.value.chars().count())
                                && (1..=100).contains(&len(&o.label))
                                && len(&o.description) <= 100
                                && values.insert(o.value.clone())
                        })
                } else {
                    x.min == 0 && x.max == 0
                })
        })
}
