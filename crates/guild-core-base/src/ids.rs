//! Identifiers shared by every layer.
//!
//! Signal identifies accounts by ACI (a UUID), groups by a 32-byte group id
//! derived from the group's master key, and individual messages by
//! (author, sent timestamp). Everything Discord-shaped that we add on top
//! (servers, channels, roles) gets its own random id.
//!
//! Not translated: ids, and what's wrong with one is for us.

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use std::fmt;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

/// A Signal account identifier (ACI service id, a UUID string).
#[derive(Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Aci(pub String);

impl Aci {
    pub fn new(s: impl Into<String>) -> Self {
        Aci(s.into())
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
/// The last 3 characters only, as the debug log's scrubber leaves a UUID
/// (docs/design/debug-log.md, Scrubbing): enough to tell lines apart, not
/// to say who.
impl fmt::Debug for Aci {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = &self.0;
        let last = s.char_indices().rev().nth(2).map_or(s.as_str(), |(i, _)| &s[i..]);
        write!(f, "Aci(…{last})")
    }
}
impl fmt::Display for Aci {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

macro_rules! bytes32 {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub [u8; 32]);

        impl $name {
            pub fn to_base64(&self) -> String {
                B64.encode(self.0)
            }
            pub fn from_base64(s: &str) -> Result<Self, crate::Error> {
                let v = B64
                    .decode(s.trim())
                    .map_err(|e| crate::Error::Decode(format!("{}: {e}", stringify!($name))))?;
                let arr: [u8; 32] = v
                    .try_into()
                    .map_err(|_| crate::Error::Decode(format!("{}: wrong length", stringify!($name))))?;
                Ok($name(arr))
            }
        }
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), &self.to_base64()[..8])
            }
        }
        impl Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(&self.to_base64())
            }
        }
        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let s = String::deserialize(d)?;
                $name::from_base64(&s).map_err(serde::de::Error::custom)
            }
        }
    };
}

bytes32!(GroupId, "A Signal group v2 identifier (32 bytes, base64 on the wire, as signal-cli prints it).");
bytes32!(MasterKey, "A Signal group v2 master key. Whoever holds it can read the group's state, so it only travels inside the encrypted control group.");

/// A group plus the secret needed to talk to it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GroupRef {
    pub id: GroupId,
    /// Absent when a backend (e.g. signal-cli) does not expose master keys.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub master_key: Option<MasterKey>,
}

macro_rules! random_id {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);
        impl $name {
            pub fn random() -> Self {
                $name(uuid::Uuid::new_v4().simple().to_string()[..12].to_string())
            }
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.0)
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

random_id!(ServerId, "Our id for a Discord-style server (a set of Signal groups plus a manifest).");
random_id!(ChannelId, "Our id for a channel; each channel is backed by exactly one Signal group.");
random_id!(CategoryId, "Our id for a channel category.");
random_id!(RoleId, "Our id for a role.");

/// Signal identifies a message by its author and the sender's timestamp (ms).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MessageRef {
    pub group: GroupId,
    pub author: Aci,
    pub sent_at: u64,
}

/// A Signal sticker pack: id and key are hex, as in signal.art links.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PackRef {
    pub pack_id: String,
    pub pack_key: String,
}

impl PackRef {
    /// The https://signal.art/addstickers link that official clients understand.
    pub fn signal_art_url(&self) -> String {
        format!(
            "https://signal.art/addstickers/#pack_id={}&pack_key={}",
            self.pack_id, self.pack_key
        )
    }

    /// The pack a sticker pack link names: Signal's share link
    /// (`https://signal.art/addstickers/#pack_id=…&pack_key=…`) or its app
    /// link (`sgnl://addstickers/?pack_id=…&pack_key=…`). The id is 16
    /// bytes and the key 32, in hex, as Signal makes them; kept in lower
    /// case. Every app's Add a pack asks this (see DESIGN.md, Stickers).
    pub fn from_link(link: &str) -> Option<PackRef> {
        const WORD: &str = "addstickers";
        let t = link.trim();
        let rest = &t[t.find(WORD)? + WORD.len()..];
        let rest = rest.strip_prefix('/').unwrap_or(rest);
        let rest = rest.strip_prefix('#').or_else(|| rest.strip_prefix('?'))?;
        let (mut id, mut key) = (None, None);
        for kv in rest.split('&') {
            match kv.split_once('=') {
                Some(("pack_id", v)) => id = Some(v),
                Some(("pack_key", v)) => key = Some(v),
                _ => {}
            }
        }
        let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|c| c.is_ascii_hexdigit());
        match (id, key) {
            (Some(i), Some(k)) if hex(i, 32) && hex(k, 64) => Some(PackRef { pack_id: i.to_ascii_lowercase(), pack_key: k.to_ascii_lowercase() }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod pack_tests {
    use super::*;

    #[test]
    fn sticker_links() {
        let (id, key) = ("a".repeat(32), "b".repeat(64));
        let pack = PackRef { pack_id: id.clone(), pack_key: key.clone() };
        assert_eq!(PackRef::from_link(&pack.signal_art_url()), Some(pack.clone()), "our own link reads back");
        assert_eq!(PackRef::from_link(&format!("  sgnl://addstickers/?pack_id={id}&pack_key={key}\n")), Some(pack.clone()));
        assert_eq!(PackRef::from_link(&format!("sgnl://addstickers?pack_key={key}&pack_id={id}")), Some(pack.clone()));
        assert_eq!(PackRef::from_link(&format!("https://signal.art/addstickers/#pack_id={}&pack_key={key}", id.to_uppercase())), Some(pack), "kept in lower case");
        assert_eq!(PackRef::from_link("https://signal.art/addstickers/#pack_id=zz&pack_key=1"), None);
        assert_eq!(PackRef::from_link(&format!("https://signal.art/addstickers/#pack_id={}&pack_key={key}", "a".repeat(30))), None, "an id is 16 bytes");
        assert_eq!(PackRef::from_link(&format!("pack_id={id}&pack_key={key}")), None, "not a link");
        assert_eq!(PackRef::from_link(&format!("https://signal.art/addstickers/pack_id={id}&pack_key={key}")), None, "no fragment or query");
    }
}

/// Marks a [`GroupId`] that stands for a 1:1 chat. Real group ids are
/// hashes, so none starts with this and ends in twelve zero bytes.
const DM_TAG: [u8; 4] = *b"dm\0\x01";

/// The id we give the 1:1 chat with `peer`, so a direct message travels
/// through everything built for groups (history, read state, timers,
/// reactions, search). Each side names the chat by the other person.
pub fn dm_group(peer: &Aci) -> Option<GroupId> {
    let u = uuid::Uuid::parse_str(&peer.0).ok()?;
    let mut b = [0u8; 32];
    b[..4].copy_from_slice(&DM_TAG);
    b[4..20].copy_from_slice(u.as_bytes());
    Some(GroupId(b))
}

/// Who a 1:1 chat is with, if this id is one.
pub fn dm_peer(g: &GroupId) -> Option<Aci> {
    if g.0[..4] != DM_TAG || g.0[20..].iter().any(|b| *b != 0) {
        return None;
    }
    Some(Aci(uuid::Uuid::from_slice(&g.0[4..20]).ok()?.to_string()))
}

#[cfg(test)]
mod dm_tests {
    use super::*;

    #[test]
    fn dm_ids_round_trip_and_never_look_like_groups() {
        let a = Aci("a9a9a9a9-0000-4000-8000-00000000a9a9".into());
        let g = dm_group(&a).unwrap();
        assert_eq!(dm_peer(&g), Some(a));
        assert_eq!(dm_peer(&GroupId([7; 32])), None);
        assert_eq!(dm_group(&Aci("not a uuid".into())), None);
    }
}

/// The wall clock's time when a test asked for a steady one, and since when.
static STEADY: std::sync::OnceLock<(u64, std::time::Instant)> = std::sync::OnceLock::new();

/// For a test: from here on [`now_ms`] only counts what this process sees go
/// by. A Mac that sleeps in the middle of it, or has its clock set, would
/// make everything in it a quarter of an hour old at once.
#[doc(hidden)]
pub fn steady_clock() {
    let now = now_ms();
    STEADY.get_or_init(|| (now, std::time::Instant::now()));
}

pub fn now_ms() -> u64 {
    if let Some((at, since)) = STEADY.get() {
        return at + since.elapsed().as_millis() as u64;
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
