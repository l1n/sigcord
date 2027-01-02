//! A chat's photos, files and links in one place
//! (docs/design/chat-media.md): its tabs, which of them a message has
//! something for, and the words. The store keeps an index by the same rule
//! (`store/media_index.rs`), the engine reads pages of it
//! (`engine/chat_media.rs`), and both apps draw them.

use crate::backend::Attachment;
use crate::stored::StoredMessage;
use crate::ids::Aci;
use crate::lang::Word;
use crate::media::{kind, Kind};
use crate::when::Local;
use crate::{tr, word};
use serde::{Deserialize, Serialize};

/// Opening it, from a chat's header or details.
pub const TITLE: Word = word!("Photos, Files and Links");
/// Under a list once it's all there. True of every device: one that was
/// linked late has less.
pub const END: Word = word!("That's all this device has. Anything older isn't on it.", in "under the last of a chat's photos, files or links");
pub const LOADING: Word = word!("Loading…", in "under a list: more of it is on its way");
/// There instead when a page couldn't be read, on the phone (the desktop
/// asks core itself, which can't fail).
pub const FAILED: Word = word!("Couldn't load the rest. Tap to try again.", in "under a chat's photos, files or links");
/// An item's own action, beside Forward.
pub const GO_TO: Word = word!("Go to Message", in "a button on a photo, a file or a link: shows the message it came in");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tab {
    /// Photos, videos and GIFs: a grid, by month.
    Media,
    Files,
    Links,
    /// Voice messages and other audio.
    Audio,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Media, Tab::Files, Tab::Links, Tab::Audio];

    pub fn name(self) -> &'static str {
        match self {
            Tab::Media => tr!("Photos and Videos", in "a tab: which of the things in a chat are shown"),
            Tab::Files => tr!("Files", in "a tab: which of the things in a chat are shown"),
            Tab::Links => tr!("Links", in "a tab: which of the things in a chat are shown"),
            Tab::Audio => tr!("Audio", in "a tab: which of the things in a chat are shown"),
        }
    }

    pub fn empty(self) -> &'static str {
        match self {
            Tab::Media => tr!("No photos or videos", in "a chat has none"),
            Tab::Files => tr!("No files", in "a chat has none"),
            Tab::Links => tr!("No links", in "a chat has none"),
            Tab::Audio => tr!("No voice messages or other audio", in "a chat has none"),
        }
    }

    /// Its place in the store's index. Kept on disk: never renumbered.
    pub fn code(self) -> u8 {
        self as u8
    }
}

/// The screen's words that take nothing, for the phone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub title: Word,
    pub end: Word,
    pub loading: Word,
    pub failed: Word,
    pub go_to: Word,
    pub forward: &'static str,
    pub tabs: Vec<TabWords>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TabWords {
    pub id: Tab,
    pub name: &'static str,
    pub empty: &'static str,
}

pub fn words() -> Words {
    let tabs = Tab::ALL.into_iter().map(|t| TabWords { id: t, name: t.name(), empty: t.empty() }).collect();
    Words { title: TITLE, end: END, loading: LOADING, failed: FAILED, go_to: GO_TO, forward: crate::forward::ACTION.text(), tabs }
}

/// The tab an attachment goes under.
pub fn tab_of(a: &Attachment) -> Tab {
    match kind(a) {
        Kind::Picture | Kind::Video | Kind::Gif => Tab::Media,
        Kind::Voice => Tab::Audio,
        Kind::File if a.content_type.trim().to_ascii_lowercase().starts_with("audio/") => Tab::Audio,
        Kind::File => Tab::Files,
    }
}

/// Which tabs a message has something for: [`Tab::ALL`]'s order. Nothing
/// of a view-once or deleted one; and an activity's or a call's line has a
/// card, not a link. What the store indexes, so a change to this needs a
/// new `media_index::VERSION`.
pub fn tabs_of(m: &StoredMessage) -> [bool; 4] {
    let mut has = [false; 4];
    if m.deleted || m.view_once {
        return has;
    }
    for a in &m.attachments {
        has[tab_of(a) as usize] = true;
    }
    has[Tab::Links as usize] = m.call.is_none() && m.poll.is_none() && !crate::rich::find_links(&m.body).is_empty() && crate::activity::parse_start(&m.body).is_none();
    has
}

/// Under a file's name or a link's title: "12 KB · Ada · Today at 2:05
/// PM", a link's without the size.
pub fn line(size: Option<u64>, author: &str, at: Local, now: Local, clock24: bool) -> String {
    crate::lang::facts([size.map(crate::fmt::size_text).unwrap_or_default(), author.into(), crate::when::when_label(at, now, clock24)])
}

/// Under a picture that's open large: its size in pixels, its file's (0:
/// not known), and which it is of several. Each app had them in an order
/// of its own.
pub fn picture_line(size: Option<(u32, u32)>, bytes: u64, at: usize, of: usize) -> String {
    crate::lang::facts([
        size.map(|(w, h)| format!("{w}×{h}")).unwrap_or_default(),
        if bytes > 0 { crate::fmt::size_text(bytes) } else { String::new() },
        if of > 1 { tr!("{at} of {all}", in "which one of several pictures this is: 2 of 5", at = at + 1, all = of) } else { String::new() },
    ])
}

/// Where a list goes on: before this message, newest first.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Cursor {
    pub sent_at: u64,
    pub author: Aci,
}

/// A photo, file, link or recording, and the message it came in.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Item {
    /// The message's chat (base64), writer and time: Go to Message.
    pub group: String,
    pub author: String,
    pub author_name: String,
    pub is_me: bool,
    pub sent_at: u64,
    /// Its place among the message's own.
    pub place: usize,
    /// In a thread, or opening a forum's post: whose view it's in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "crate::views::message::cover_with_kind")]
    pub attachment: Option<Attachment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<Link>,
    pub can_forward: bool,
}

/// A link someone sent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Link {
    pub url: String,
    /// The card's, or the link itself.
    pub title: String,
    pub host: String,
    /// The card's picture.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "crate::views::message::cover_with_kind")]
    pub image: Option<Attachment>,
}

/// Some of a list, newest first.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Page {
    pub items: Vec<Item>,
    /// Ask on from here; None: that's all this device has. A page can come
    /// up short, or empty, with more to ask for.
    pub next: Option<Cursor>,
}

/// How many items the apps ask for at a time.
pub const PAGE: usize = 60;

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(body: &str, types: &[&str]) -> StoredMessage {
        let attachments: Vec<Attachment> = types.iter().map(|t| Attachment { content_type: t.replace("vaudio", "audio"), voice: t.starts_with("vaudio"), ..Default::default() }).collect();
        serde_json::from_value(serde_json::json!({"author": "a", "sent_at": 1, "received_at": 1, "body": body, "attachments": attachments})).unwrap()
    }

    #[test]
    fn what_goes_under_each_tab() {
        let of = |types: &[&str]| tabs_of(&msg("hi", types));
        assert_eq!(of(&[]), [false; 4]);
        for t in ["image/png", "image/gif", "video/mp4"] {
            assert_eq!(of(&[t]), [true, false, false, false], "{t}");
        }
        // What the apps can't draw is a file, as in the chat.
        for t in ["application/pdf", "image/heic", "image/svg+xml", ""] {
            assert_eq!(of(&[t]), [false, true, false, false], "{t}");
        }
        for t in ["vaudio/aac", "audio/mpeg", "Audio/ogg; codecs=opus"] {
            assert_eq!(of(&[t]), [false, false, false, true], "{t}");
        }
        assert_eq!(of(&["image/png", "application/pdf", "audio/mpeg"]), [true, true, false, true]);
        let links = |body: &str| tabs_of(&msg(body, &[]))[Tab::Links as usize];
        assert!(links("see https://example.org.") && links("HTTP://EXAMPLE.org") && !links("example.org") && !links("xhttps://a.b"));
        // Neither deleted nor view-once, whatever is left on it.
        let m = msg("https://example.org", &["image/png"]);
        assert_eq!(tabs_of(&StoredMessage { deleted: true, ..m.clone() }), [false; 4]);
        assert_eq!(tabs_of(&StoredMessage { view_once: true, ..m }), [false; 4]);
    }

    /// On disk in every index.
    #[test]
    fn the_index_numbers_stay() {
        assert_eq!(Tab::ALL.map(Tab::code), [0, 1, 2, 3]);
        assert_eq!(serde_json::to_string(&Tab::ALL).unwrap(), r#"["media","files","links","audio"]"#);
    }
}
