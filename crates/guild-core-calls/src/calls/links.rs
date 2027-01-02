//! Call links we made: the list, what each one's state is, what may be done
//! about it, and every word of it, once for the desktop and both phones
//! (docs/design/calls.md, Call links). The call server's side is the call
//! engine's (RingRTC); what's kept and changed is `client/call_links.rs`'s.

use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;
use verified_garbage::hashes::sha256::Sha256;
use verified_garbage::kdf::hkdf::Hkdf;

use super::CallLinkInfo;
use crate::confirm::Confirm;
use crate::ids::GroupId;
use crate::lang::Word;
use crate::{tr, tr_n, word};

const PREFIX: &str = "https://signal.link/call/#key=";
/// Signal's alphabet for a link's key: no vowels, so no words.
const ALPHABET: &[u8; 16] = b"bcdfghkmnpqrstxz";
/// The key's own bytes: a newer key has a version and the server's epoch
/// after them.
const SECRET: usize = 16;
const WITH_EPOCH: usize = 21;

/// The longest name Signal's apps take: letters, and bytes of UTF-8.
pub const NAME_MAX: usize = 32;
pub const NAME_MAX_BYTES: usize = 120;
/// A link's details are asked of the call server again this long after the
/// last time, when the list is on screen.
pub const READ_EVERY_MS: u64 = 60_000;

/// A call link's root key, as RingRTC reads it. Core has no RingRTC, and
/// needs the link and the room of a key another of our devices sends.
#[derive(Clone, PartialEq, Eq)]
pub struct LinkKey(Vec<u8>);

impl LinkKey {
    pub fn from_bytes(bytes: &[u8]) -> Option<LinkKey> {
        let good = match bytes.len() {
            SECRET => true,
            WITH_EPOCH => bytes[SECRET] == 1,
            _ => false,
        };
        // RingRTC takes no key with a group of four the same.
        let repeats = || bytes[..SECRET].chunks(2).any(|c| c[0] == c[1] && c[0] >> 4 == c[0] & 15);
        (good && !repeats()).then(|| LinkKey(bytes.to_vec()))
    }

    /// From a link, or a key as it's written in one.
    pub fn parse(text: &str) -> Option<LinkKey> {
        let key = super::words::parse_call_link(text).unwrap_or_else(|| text.trim().to_ascii_lowercase());
        let digits = key.bytes().filter(|b| *b != b'-').map(|b| ALPHABET.iter().position(|a| *a == b).map(|i| i as u8)).collect::<Option<Vec<u8>>>()?;
        if digits.len() % 2 != 0 {
            return None;
        }
        LinkKey::from_bytes(&digits.chunks(2).map(|d| d[0] << 4 | d[1]).collect::<Vec<u8>>())
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    /// The link to share.
    pub fn link(&self) -> String {
        let letters = |b: &[u8]| -> String { b.iter().flat_map(|b| [ALPHABET[(b >> 4) as usize], ALPHABET[(b & 15) as usize]]).map(char::from).collect() };
        // As RingRTC groups them: fours of letters, eights in a newer key.
        let (secret, rest) = self.0.split_at(SECRET);
        let mut groups: Vec<String> = secret.chunks(if rest.is_empty() { 2 } else { 4 }).map(letters).collect();
        if let Some((version, epoch)) = rest.split_first() {
            groups.extend([letters(&[*version]), letters(epoch)]);
        }
        format!("{PREFIX}{}", groups.join("-"))
    }

    /// The room the link's call goes by.
    pub fn room(&self) -> GroupId {
        let mut out = [0u8; 32];
        Hkdf::<Sha256>::new(None, &self.0[..SECRET]).expand(b"20230501-Signal-CallLinkRootKey-RoomId", &mut out).expect("32 bytes");
        GroupId(out)
    }
}

/// What we keep of a link we made.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptLink {
    pub link: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub approval: bool,
    #[serde(default)]
    pub revoked: bool,
    /// When it lapses unless used (ms); 0: not known.
    #[serde(default)]
    pub expires_at: u64,
    /// When it came into the list (ms).
    #[serde(default)]
    pub added_at: u64,
    /// When the call server last told us about it (ms); 0: never.
    #[serde(default)]
    pub read_at: u64,
    /// When we last asked (ms).
    #[serde(default)]
    pub asked_at: u64,
    /// The last time we asked, no answer came: this is how it was.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unchecked: bool,
    /// The call server said there's no such link.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
    /// Another of our devices says it deleted this. The call server has the
    /// last word: Signal Desktop says so before it has asked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub said_deleted: bool,
    /// Deleted (ms), and the call server said so: out of the list, and kept
    /// so an old record from another device doesn't bring it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<u64>,
    /// Our other devices haven't heard of it, or of its last change.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub untold: bool,
}

impl KeptLink {
    pub fn take(&mut self, info: &CallLinkInfo, now: u64) {
        self.link = info.link.clone();
        self.name = info.name.clone();
        self.approval = info.approval;
        self.revoked = info.revoked;
        self.expires_at = info.expires_at;
        self.read_at = now;
        self.asked_at = now;
        self.unchecked = false;
        self.gone = false;
        self.said_deleted = false;
    }
}

/// Something to change about a link we made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum LinkChange {
    /// An empty name takes it away.
    Rename { name: String },
    /// Require admin approval, or let in anyone with the link.
    Approval { on: bool },
    Delete,
}

/// The call server's no, or not reaching it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkFail {
    /// It answered with this HTTP status.
    Status(u16),
    /// It never answered.
    Offline,
    /// It never got that far: already in words.
    Other(String),
}

impl LinkFail {
    /// RingRTC's status for a request: the server's, or one of its own
    /// (600 and up) when there was no answer or it wasn't readable.
    pub fn of_status(code: u16) -> LinkFail {
        match code {
            600..=699 => LinkFail::Offline,
            704 => LinkFail::Other(NOT_A_LINK.text().into()),
            _ => LinkFail::Status(code),
        }
    }

    /// The answer to a delete says the link is no more: there's no such
    /// link, or the server said yes in a way RingRTC couldn't read (701,
    /// 702: it looks only once the status is a yes).
    pub fn deleted(&self) -> bool {
        matches!(self, LinkFail::Status(404 | 701 | 702))
    }

    /// Looking a link up.
    pub fn words(&self) -> String {
        match self {
            LinkFail::Status(404) => tr!("That call link doesn't exist, or was deleted.").into(),
            LinkFail::Status(401 | 403) => tr!("Signal's call server wouldn't show that link.").into(),
            f => f.other_words(),
        }
    }

    /// Changing a link of ours. Nothing was changed.
    pub fn change_words(&self, change: &LinkChange) -> String {
        match (self, change) {
            (LinkFail::Status(404), _) => tr!("That call link was already deleted.").into(),
            (LinkFail::Status(409), LinkChange::Delete) => tr!("Couldn't delete the link while its call is on. Try again once everyone has left.").into(),
            (LinkFail::Status(409), _) => tr!("Couldn't change the link while its call is on. Try again once everyone has left.").into(),
            (LinkFail::Status(s @ (401 | 403)), _) => tr!("Signal's call server didn't take this link's admin key ({code}), so nothing was changed.", code = s),
            (f, _) => f.other_words(),
        }
    }

    fn other_words(&self) -> String {
        match self {
            LinkFail::Status(429) => tr!("Signal's call server is busy. Try again later.").into(),
            LinkFail::Status(s) => tr!("Signal's call server had a problem ({code}). Try again later.", code = s),
            LinkFail::Offline => tr!("Couldn't reach Signal's call server. Check your connection and try again.").into(),
            LinkFail::Other(w) => w.clone(),
        }
    }
}

impl std::fmt::Display for LinkFail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.words())
    }
}

/// How a link is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkState {
    Live,
    /// The call server hasn't told us about it yet.
    Unread,
    Revoked,
    Expired,
    /// Deleted: the call server knows no such link.
    Gone,
}

/// A call link as the apps draw it: one of ours in the list, or any link
/// looked up.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkView {
    pub room: GroupId,
    pub link: String,
    /// Its name, or "Call link".
    pub title: String,
    /// Its name alone, for the rename box.
    pub name: String,
    pub state: LinkState,
    /// Under the title.
    pub note: String,
    /// Why there's less to do here than one might expect, or that this is
    /// how the link was when we last heard.
    pub warning: Option<String>,
    pub approval: bool,
    pub can_join: bool,
    /// Rename, and Require admin approval.
    pub can_change: bool,
    pub can_delete: bool,
    /// Take it out of the list: nothing to delete, or no way to.
    pub can_remove: bool,
}

impl LinkView {
    /// One of ours. `admin`: we have its passkey.
    pub fn ours(room: GroupId, l: &KeptLink, admin: bool, now: u64) -> LinkView {
        let state = if l.gone {
            LinkState::Gone
        } else if l.read_at == 0 {
            LinkState::Unread
        } else if l.revoked {
            LinkState::Revoked
        } else if l.expires_at != 0 && l.expires_at <= now {
            LinkState::Expired
        } else {
            LinkState::Live
        };
        let open = matches!(state, LinkState::Live | LinkState::Unread);
        let warning = if state == LinkState::Gone {
            None
        } else if !admin {
            Some(tr!("This link's admin key is lost, so it can't be renamed, changed or deleted here, and nobody can be let in or removed.").into())
        } else if l.read_at != 0 && l.unchecked {
            Some(tr!("Couldn't check this link just now. This is how it was when last seen.").into())
        } else {
            None
        };
        LinkView {
            room,
            link: l.link.clone(),
            title: super::words::link_title(&l.name),
            name: l.name.trim().to_string(),
            state,
            note: note(state, l.approval).into(),
            warning,
            approval: l.approval,
            can_join: open,
            can_change: admin && open,
            can_delete: admin && state != LinkState::Gone,
            can_remove: state == LinkState::Gone || !admin,
        }
    }

    /// Someone else's, looked up: join it or copy it.
    pub fn theirs(info: &CallLinkInfo, now: u64) -> LinkView {
        let mut l = KeptLink::default();
        l.take(info, now);
        LinkView { warning: None, can_change: false, can_delete: false, can_remove: false, ..LinkView::ours(info.room, &l, false, now) }
    }
}

fn note(state: LinkState, approval: bool) -> &'static str {
    match state {
        LinkState::Live if approval => tr!("An admin lets each person in", in "under a call link"),
        LinkState::Live => tr!("Anyone with the link can join", in "under a call link"),
        LinkState::Unread => tr!("Not looked up yet", in "under a call link: Signal hasn't said yet how it is"),
        LinkState::Revoked => tr!("This link was turned off", in "under a call link"),
        LinkState::Expired => tr!("This link has expired", in "under a call link"),
        LinkState::Gone => tr!("This link was deleted", in "under a call link"),
    }
}

/// A name as it's saved: trimmed, on one line, no longer than Signal's apps
/// take.
pub fn clean_name(name: &str) -> String {
    let one_line = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for g in one_line.graphemes(true).take(NAME_MAX) {
        if out.len() + g.len() > NAME_MAX_BYTES {
            break;
        }
        out.push_str(g);
    }
    out.trim_end().to_string()
}

/// Delete's question: for good, and for everyone.
pub fn delete_confirm(name: &str) -> Confirm {
    Confirm {
        title: tr!("Delete call link?").into(),
        body: match name.trim() {
            "" => tr!("This link will no longer work for anyone who has it. This can't be undone.").into(),
            call => tr!("The link to {call} will no longer work for anyone who has it. This can't be undone."),
        },
        action: crate::asks::DELETE.text().into(),
        danger: true,
        reason: None,
    }
}

/// Removing someone from a call on our link: two ways, or neither.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RemoveAsk {
    pub title: String,
    pub body: String,
    pub remove: &'static str,
    pub block: &'static str,
}

pub fn remove_ask(name: &str) -> RemoveAsk {
    RemoveAsk {
        title: tr!("Remove {name} from the call?"),
        body: tr!("Someone removed can join again, or ask to. Someone blocked can't come back to this call.").into(),
        remove: tr!("Remove", in "a button: puts somebody out of a call, and they can come back"),
        block: tr!("Block from call", in "a button: puts somebody out of a call for good"),
    }
}

/// People asking to join, in a line: "Ada would like to join".
pub fn requests_line(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [name] => tr!("{name} would like to join", in "a call"),
        all => tr_n!(n = all.len(), "{n} people would like to join", in "a call"),
    }
}

// For translators: "Rename" is a button's name.
const RENAME_IT: Word = word!("The link was made, but its name couldn't be saved. Try Rename.");

/// A link was made, but not with the name asked for.
pub fn made_note(asked: &str, info: &CallLinkInfo) -> Option<&'static str> {
    (info.name.is_empty() && !clean_name(asked).is_empty()).then(|| RENAME_IT.text())
}

/// The words that take nothing.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct LinkWords {
    pub title: Word,
    pub about: Word,
    pub yours: Word,
    pub none: Word,
    pub name: Word,
    pub create: Word,
    /// The computer's button, under a heading that says it whole.
    pub make: Word,
    pub making: Word,
    pub join_with: Word,
    pub open: Word,
    pub not_a_link: Word,
    pub looking: Word,
    pub rename: Word,
    pub rename_label: Word,
    pub save: Word,
    pub approval: Word,
    pub approval_about: Word,
    pub delete: Word,
    pub remove: Word,
    pub copy: Word,
    pub copied: Word,
    pub join: Word,
    pub deleted: Word,
    pub let_in: Word,
    pub refuse: Word,
    pub let_all_in: Word,
    pub refuse_all: Word,
    pub remove_person: Word,
}

pub const WORDS: LinkWords = LinkWords {
    title: word!("Call links", in "the heading of a page"),
    about: word!("A link anyone can join a call with, Signal's apps too. You let each person in, unless you say otherwise."),
    yours: word!("Your call links", in "a heading over a list"),
    none: word!("Links you make show up here.", in "in place of the list of your call links"),
    name: word!("Call name (optional)", in "in an empty box"),
    create: word!("Create a call link", in "a button"),
    make: word!("Create", in "a button: a call link, beside a box for its name"),
    making: word!("Creating…", in "on a button: a call link"),
    join_with: word!("Join with a link", in "a heading over a box for somebody else's call link"),
    open: word!("Open the link", in "a button: looks up the call link typed"),
    not_a_link: NOT_A_LINK,
    looking: word!("Looking the link up…"),
    rename: word!("Rename", in "a button: gives a call link another name"),
    rename_label: word!("Call name", in "over a box"),
    save: word!("Save", in "a button: keeps a call link's new name"),
    approval: word!("Require admin approval", in "a switch on a call link"),
    approval_about: word!("You let each person in when they ask to join."),
    delete: word!("Delete link", in "a button: a call link stops working"),
    remove: word!("Remove from the list", in "a button: a call link that's gone goes off the list"),
    copy: word!("Copy link", in "a button"),
    copied: word!("Call link copied", in "said after Copy link"),
    join: word!("Join call", in "a button"),
    deleted: word!("Call link deleted", in "said after Delete link"),
    let_in: word!("Let in", in "a button: somebody who asked may join the call"),
    refuse: word!("Refuse", in "a button: somebody who asked may not join the call"),
    let_all_in: word!("Let all in", in "a button: everybody who asked may join the call"),
    refuse_all: word!("Refuse all", in "a button: nobody of those who asked may join the call"),
    remove_person: word!("Remove from call", in "a row in a menu: puts somebody out of a call"),
};

pub const NOT_A_LINK: Word = word!("That isn't a Signal call link.");
/// Someone pressed a button that was drawn before the link changed.
pub const NOT_NOW: Word = word!("That can't be done with this link any more.");

#[cfg(test)]
mod tests {
    use super::*;

    /// Bytes no server ever sent: turned down, never a panic.
    #[test]
    fn keys_of_any_length() {
        for n in 0..40 {
            let _ = LinkKey::from_bytes(&(1..=n).collect::<Vec<u8>>()).map(|k| (k.link(), k.room()));
        }
    }

    fn key() -> LinkKey {
        LinkKey::from_bytes(&(0u8..16).map(|i| i * 13 + 1).collect::<Vec<_>>()).unwrap()
    }

    #[test]
    fn keys_as_ringrtc_writes_them() {
        let k = key();
        assert!(k.link().starts_with(PREFIX));
        assert!(LinkKey::parse(&k.link()) == Some(k.clone()));
        assert!(LinkKey::parse(&k.link().to_uppercase()) == Some(k.clone()));
        // An epoch changes the link, not the room.
        let mut b = k.bytes().to_vec();
        b.extend([1, 0, 0, 0, 7]);
        let e = LinkKey::from_bytes(&b).unwrap();
        assert!(LinkKey::parse(&e.link()) == Some(e.clone()));
        assert_eq!((e.room(), e.link() == k.link()), (k.room(), false));
        for bad in ["", "https://signal.link/call/#key=bcdf", "https://example.com", "aeio-aeio-aeio-aeio-aeio-aeio-aeio-aeio"] {
            assert!(LinkKey::parse(bad).is_none(), "{bad}");
        }
        assert!(LinkKey::from_bytes(&[0x11; 16]).is_none(), "RingRTC wouldn't take it");
    }

    #[test]
    fn what_each_state_offers() {
        let now = 1_000_000;
        let live = KeptLink { link: key().link(), name: "Book club".into(), approval: true, read_at: 5, asked_at: 5, expires_at: now + 1, ..Default::default() };
        let v = |l: &KeptLink, admin| LinkView::ours(key().room(), l, admin, now);
        let can = |v: &LinkView| (v.can_join, v.can_change, v.can_delete, v.can_remove);
        assert_eq!((v(&live, true).state, can(&v(&live, true))), (LinkState::Live, (true, true, true, false)));
        assert_eq!(v(&live, true).warning, None);
        // The passkey's lost: join and share, and it says so.
        let lost = v(&live, false);
        assert_eq!(can(&lost), (true, false, false, true));
        assert!(lost.warning.unwrap().contains("admin key is lost"));
        for (l, state, offers) in [
            (KeptLink { gone: true, ..live.clone() }, LinkState::Gone, (false, false, false, true)),
            (KeptLink { revoked: true, ..live.clone() }, LinkState::Revoked, (false, false, true, false)),
            (KeptLink { expires_at: now, ..live.clone() }, LinkState::Expired, (false, false, true, false)),
            (KeptLink { read_at: 0, ..live.clone() }, LinkState::Unread, (true, true, true, false)),
        ] {
            assert_eq!((v(&l, true).state, can(&v(&l, true))), (state, offers));
        }
        // Offline: as it was, and it says so.
        let stale = v(&KeptLink { unchecked: true, ..live }, true);
        assert!(stale.title == "Book club" && stale.warning.unwrap().contains("Couldn't check"));
    }

    #[test]
    fn names_as_signals_apps_take_them() {
        assert_eq!(clean_name("  Book \n club "), "Book club");
        assert_eq!(clean_name("  "), "");
        assert_eq!(clean_name(&"x".repeat(40)).len(), 32);
        let families = clean_name(&"👨‍👩‍👧‍👦".repeat(10));
        assert!(families.len() <= NAME_MAX_BYTES && families.graphemes(true).all(|g| g == "👨‍👩‍👧‍👦"), "cut between letters");
    }

    #[test]
    fn why_a_change_failed() {
        let rename = LinkChange::Rename { name: "x".into() };
        assert!(LinkFail::Status(409).change_words(&rename).contains("while its call is on"));
        assert!(LinkFail::Status(403).change_words(&rename).contains("(403)"));
        assert!(LinkFail::Offline.change_words(&LinkChange::Delete).contains("connection"));
        assert!(LinkFail::Status(502).to_string().contains("502"));
        assert_eq!((LinkFail::of_status(602), LinkFail::of_status(409)), (LinkFail::Offline, LinkFail::Status(409)));
        assert!(LinkFail::of_status(702).deleted() && !LinkFail::of_status(602).deleted() && !LinkFail::of_status(500).deleted());
        assert_eq!(LinkFail::Other("No microphone".into()).to_string(), "No microphone");
        assert!(delete_confirm(" ").body.starts_with("This link will no longer work for anyone"));
        assert_eq!(requests_line(&["Ada".into(), "Bo".into()]), "2 people would like to join");
    }
}
