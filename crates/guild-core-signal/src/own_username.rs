//! Our own Signal username and its link, as My Profile shows them (see
//! docs/design/own-profile.md, Our username).
//!
//! The account record on Signal's storage service has the username, and the
//! link's two halves: 32 bytes of entropy and the server's 16-byte id for it.
//! The link is `https://signal.me/#eu/` and both, in that order, as base64url:
//! what [`username_link`] takes back.
//!
//! Read only: the username is made, changed and removed in Signal on the
//! phone. And neither the username nor the link is for a log: whoever has
//! the link can find us, so neither type here says them in its `Debug`.

use crate::tr;
use base64::Engine as _;
use serde::{Deserialize, Serialize};

/// Our username as last read from Signal. Saved with the rest of Signal's
/// account record (`ChatOrganisation::username`).
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnUsername {
    /// As Signal has it (`name.42`); empty: the account has none.
    #[serde(default)]
    pub name: String,
    /// The whole `https://signal.me/#eu/…` link; none if there's no link (or
    /// one we can't read).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

impl OwnUsername {
    /// From the account record: its username, and its link's entropy and
    /// server id (both empty without a link).
    pub fn of_record(name: &str, entropy: &[u8], server_id: &[u8]) -> Self {
        let name = name.trim().to_string();
        // A link without a username finds nobody.
        let link = if name.is_empty() { None } else { link_of(entropy, server_id) };
        OwnUsername { name, link }
    }
}

impl std::fmt::Debug for OwnUsername {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Not translated: for the log.
        write!(f, "OwnUsername(set: {}, link: {})", !self.name.is_empty(), self.link.is_some())
    }
}

/// The link with these halves; none if they aren't Signal's sizes.
fn link_of(entropy: &[u8], server_id: &[u8]) -> Option<String> {
    if entropy.len() != 32 || server_id.len() != 16 {
        return None;
    }
    let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([entropy, server_id].concat());
    Some(format!("https://signal.me/#eu/{payload}"))
}

/// What My Profile shows of it, words included, the same on every app.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct OwnUsernameView {
    pub title: &'static str,
    pub name: Option<String>,
    pub link: Option<String>,
    /// In the username's place while there's none to show.
    pub none: Option<&'static str>,
    /// What it's for, or how to get one.
    pub note: &'static str,
    /// Under the link and its QR code, or why there's no link.
    pub link_note: Option<&'static str>,
    pub copy: &'static str,
    pub copy_link: &'static str,
    pub share_link: &'static str,
    /// Said once copied.
    pub copied: &'static str,
    pub link_copied: &'static str,
    /// The one-tap copy in the status menu.
    pub menu: &'static str,
}

impl std::fmt::Debug for OwnUsernameView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Not translated: for the log.
        write!(f, "OwnUsernameView(name: {}, link: {}, none: {:?})", self.name.is_some(), self.link.is_some(), self.none)
    }
}

/// The view of what was last read (`None`: nothing was yet, as on an
/// account linked before we read it, until storage is next read).
pub fn view(read: Option<&OwnUsername>) -> OwnUsernameView {
    let set = read.filter(|u| !u.name.is_empty());
    let link = set.and_then(|u| u.link.clone());
    let (none, note) = match (read, set) {
        (_, Some(_)) => (None, tr!("People can find you on Signal by it. It isn't the name shown in chats: that's your profile's name.", in "about your username")),
        (Some(_), None) => (
            Some(tr!("No username yet")),
            tr!("Make one in Signal on your phone: Settings, your profile, Username. People can then find you by it. It isn't the name shown in chats.", in "about a username: Settings, your profile, Username are the words of Signal's own app"),
        ),
        (None, None) => (Some(tr!("Not read from Signal yet", in "in place of your username")), tr!("It shows here once this device has read your account's settings from Signal.", in "about your username")),
    };
    let link_note = set.map(|_| match link {
        Some(_) => tr!("Anyone with this link or QR code can find you on Signal and write to you. To change your username or reset the link, use Signal on your phone."),
        None => tr!("No link yet. Make one in Signal on your phone: Settings, your profile, QR code or link.", in "a link to your username: Settings, your profile, QR code or link are the words of Signal's own app"),
    });
    OwnUsernameView {
        title: tr!("Username", in "a heading in your profile"),
        name: set.map(|u| u.name.clone()),
        link,
        none,
        note,
        link_note,
        copy: tr!("Copy", in "a button: copies your username"),
        copy_link: tr!("Copy Link", in "a button: copies the link to your username"),
        share_link: tr!("Share Link", in "a button: gives the link to your username to another app"),
        copied: tr!("Username copied."),
        link_copied: tr!("Username link copied."),
        menu: tr!("Copy Username"),
    }
}

/// A username link (`https://signal.me/#eu/…`), normalised; or `None` if
/// `s` isn't one.
pub fn username_link(s: &str) -> Option<String> {
    let s = s.trim();
    let rest = s.strip_prefix("https://").or_else(|| s.strip_prefix("http://")).unwrap_or(s);
    let payload = rest.strip_prefix("signal.me/#eu/")?;
    (payload.len() == 64 && payload.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
        .then(|| format!("https://signal.me/#eu/{payload}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: [u8; 16] = [0xA5; 16];

    fn made_up() -> OwnUsername {
        OwnUsername::of_record("moth.27", &[0xFB; 32], &ID)
    }

    #[test]
    fn the_link_is_built_as_username_link_takes_it() {
        // Bytes that need base64url's own characters, and every length of run.
        for seed in 0..=255u8 {
            let entropy: Vec<u8> = (0..32).map(|i| seed.wrapping_mul(31).wrapping_add(i * 7)).collect();
            let link = OwnUsername::of_record("moth.27", &entropy, &[seed; 16]).link.unwrap();
            assert_eq!(username_link(&link).as_deref(), Some(link.as_str()));
            let payload = link.strip_prefix("https://signal.me/#eu/").unwrap();
            let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload).unwrap();
            assert_eq!((&bytes[..32], &bytes[32..]), (&entropy[..], &[seed; 16][..]), "the entropy, then the server's id");
        }
    }

    #[test]
    fn absent_or_odd_halves_make_no_link() {
        assert_eq!(OwnUsername::of_record("", &[], &[]), OwnUsername::default());
        for (e, s) in [(0, 0), (32, 0), (0, 16), (31, 16), (32, 17)] {
            let u = OwnUsername::of_record("moth.27", &vec![1; e], &vec![1; s]);
            assert_eq!((u.name.as_str(), u.link), ("moth.27", None), "{e} and {s} bytes");
        }
        assert_eq!(OwnUsername::of_record("", &[1; 32], &ID).link, None, "a link to no username");
    }

    #[test]
    fn the_view_says_what_there_is() {
        let v = view(Some(&made_up()));
        assert_eq!((v.name.as_deref(), v.none), (Some("moth.27"), None));
        assert!(v.link.is_some() && v.note.contains("isn't the name shown in chats"));

        let v = view(Some(&OwnUsername { name: "moth.27".into(), link: None }));
        assert!(v.link.is_none() && v.link_note.unwrap().starts_with("No link yet"));

        let v = view(Some(&OwnUsername::default()));
        assert_eq!((v.name, v.link, v.none, v.link_note), (None, None, Some("No username yet"), None));
        assert!(v.note.contains("Settings, your profile, Username"));

        let v = view(None);
        assert_eq!((v.name, v.none), (None, Some("Not read from Signal yet")), "not known to be none");
    }

    #[test]
    fn saved_with_the_account_record_and_unknown_in_an_older_builds_save() {
        use crate::chats::{ChatOrganisation, ChatsState};
        let mut state: ChatsState = serde_json::from_str(r#"{"org": {"preferred_reactions": ["🔥"]}}"#).unwrap();
        assert_eq!(state.org.username, None, "not taken for having none");
        // Read again after the update: news, though nothing else changed.
        assert!(state.set_org(ChatOrganisation { username: Some(made_up()), ..state.org.clone() }));
        let back: ChatsState = serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
        assert_eq!(back.org.username, Some(made_up()));
    }

    #[test]
    fn neither_is_in_a_log() {
        let u = made_up();
        let org = crate::chats::ChatOrganisation { username: Some(u.clone()), ..Default::default() };
        for said in [format!("{u:?}"), format!("{:?}", view(Some(&u))), format!("{org:?}")] {
            assert!(!said.contains("moth") && !said.contains("signal.me"), "{said}");
        }
    }
}
