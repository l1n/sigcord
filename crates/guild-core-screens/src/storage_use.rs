//! How much room sigcord takes, by kind and by chat, and deleting files
//! one by one (docs/design/storage-and-downloads.md, Manage storage). The
//! store finds what's there (`store/usage.rs`), the client asks and
//! deletes (`client/data_settings.rs`), and both apps draw [`Use`] and
//! [`FilePage`].

use crate::confirm::Confirm;
use crate::auto_download::Kind as Media;
use crate::backend::Attachment;
use crate::ids::MessageRef;
use crate::fmt::size_text;
use crate::lang::{self, Word};
use crate::{tr, tr_n, word};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const TITLE: Word = word!("Manage storage");
pub const KINDS: Word = word!("Storage usage", in "a heading: what takes room on this device");
pub const CHATS: Word = word!("Chats", in "a heading: the chats whose files take the most room");
pub const NOTHING: Word = word!("Nothing here takes any space yet");
pub const NO_FILES: Word = word!("No files here");
pub const LOADING: Word = word!("Calculating…", in "while it's found out how much room everything takes");
pub const DELETE: Word = word!("Delete", in "a button: deletes a file from this device");
pub const OPEN: Word = word!("Open", in "a button: shows a file that's on this device");
pub const DELETE_ALL: Word = word!("Delete All Files", in "a button: deletes the files of a list from this device");
/// Under the list of files.
pub const NOTE: Word = word!("Deleting a file removes it from this device. Its message stays.");

/// How long Signal's servers keep a file: past it, one deleted here can't
/// be downloaded again.
pub const SERVER_DAYS: u64 = 45;

/// How many files a page has.
pub const PAGE: usize = 60;

/// What takes the room.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Photos,
    Videos,
    Audio,
    Files,
    Stickers,
    Maps,
    Messages,
    Other,
}

impl Kind {
    pub const ALL: [Kind; 8] = [Kind::Photos, Kind::Videos, Kind::Audio, Kind::Files, Kind::Stickers, Kind::Maps, Kind::Messages, Kind::Other];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Photos => tr!("Photos", in "a kind of file"),
            Kind::Videos => tr!("Videos", in "a kind of file"),
            Kind::Audio => tr!("Voice messages and audio"),
            Kind::Files => tr!("Files", in "a kind of file"),
            Kind::Stickers => tr!("Stickers, emoji and saved GIFs"),
            Kind::Maps => tr!("Maps", in "what takes room on this device"),
            Kind::Messages => tr!("Messages", in "what takes room on this device"),
            Kind::Other => tr!("Other", in "what takes room on this device"),
        }
    }

    /// Its part of the bar and the dot beside its name, on a light theme
    /// and on a dark one: hues chosen to be told apart side by side in this
    /// order, whatever kind of colour vision.
    fn colors(self) -> (&'static str, &'static str) {
        match self {
            Kind::Photos => ("#257de0", "#338ced"),
            Kind::Videos => ("#f47230", "#e76624"),
            Kind::Audio => ("#00b894", "#00a888"),
            Kind::Files => ("#f2a600", "#d28e05"),
            Kind::Stickers => ("#ee7fac", "#e24d8b"),
            Kind::Maps => ("#008a17", "#0aac23"),
            Kind::Messages => ("#6a4ce2", "#9887ef"),
            Kind::Other => ("#8a8a8a", "#7d7d7d"),
        }
    }

    /// The files in chats it stands for, which can be looked through.
    pub fn media(self) -> Option<Media> {
        Some(match self {
            Kind::Photos => Media::Photos,
            Kind::Videos => Media::Videos,
            Kind::Audio => Media::Audio,
            Kind::Files => Media::Files,
            _ => return None,
        })
    }
}

/// A file of a message that's on this device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredFile {
    pub of: MessageRef,
    pub file: Attachment,
    /// What it takes here.
    pub bytes: u64,
    /// From a Signal backup: nobody else has it.
    pub kept: bool,
}

/// What the store found (`Store::usage`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub files: Vec<StoredFile>,
    /// Stickers, their packs, and GIPHY's.
    pub stickers: u64,
    /// Files no message here has: a webhook's face, a group's photo, a
    /// chat's wallpaper.
    pub loose: u64,
    /// The messages themselves, with what finds them.
    pub messages: u64,
}

impl Found {
    fn files_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }
}

/// What's beside the store, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Beside {
    /// The store's own file.
    pub store: u64,
    /// Saved GIFs and stickers being made.
    pub stickers: u64,
    pub maps: u64,
    pub other: u64,
}

/// The page.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Use {
    pub bytes: u64,
    pub total: String,
    /// Always in the one order, as Signal's are; none that takes nothing.
    pub kinds: Vec<KindRow>,
    /// The chats whose files take the most.
    pub chats: Vec<ChatRow>,
    /// Room given back at the next start, if that's worth saying.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub free: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct KindRow {
    pub id: Kind,
    pub label: &'static str,
    /// "#257de0"
    pub color: &'static str,
    pub color_dark: &'static str,
    pub bytes: u64,
    pub size: String,
    /// Of the whole, 0 to 1: its part of the bar.
    pub share: f64,
    /// Its files can be looked through.
    pub opens: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChatRow {
    /// base64
    pub group: String,
    pub title: String,
    pub bytes: u64,
    pub size: String,
    /// "12 files"
    pub files: String,
}

/// Below this, what a store has free isn't worth a line.
const FREE_LINE: u64 = 20_000_000;

/// `found` and what's beside it, added up; `title` names a chat.
pub fn tally(found: &Found, beside: &Beside, title: impl Fn(&crate::ids::GroupId) -> String) -> Use {
    let mut by_kind: HashMap<Kind, u64> = HashMap::new();
    let mut chats: HashMap<crate::ids::GroupId, (u64, usize)> = HashMap::new();
    for f in &found.files {
        let kind = Kind::ALL.into_iter().find(|k| k.media() == Some(Media::of(&f.file))).unwrap_or(Kind::Files);
        *by_kind.entry(kind).or_default() += f.bytes;
        let c = chats.entry(f.of.group).or_default();
        *c = (c.0 + f.bytes, c.1 + 1);
    }
    *by_kind.entry(Kind::Stickers).or_default() += found.stickers + beside.stickers;
    *by_kind.entry(Kind::Maps).or_default() += beside.maps;
    *by_kind.entry(Kind::Messages).or_default() += found.messages;
    *by_kind.entry(Kind::Other).or_default() += found.loose + beside.other;
    let used = found.files_bytes() + found.stickers + found.loose + found.messages;
    let free = beside.store.saturating_sub(used);
    let bytes: u64 = by_kind.values().sum();
    let kinds: Vec<KindRow> = Kind::ALL
        .into_iter()
        .filter_map(|id| {
            let b = *by_kind.get(&id).filter(|b| **b > 0)?;
            let (color, color_dark) = id.colors();
            Some(KindRow { id, label: id.label(), color, color_dark, bytes: b, size: size_text(b), share: b as f64 / bytes as f64, opens: id.media().is_some() })
        })
        .collect();
    let mut chats: Vec<ChatRow> = chats
        .into_iter()
        .filter(|(_, (b, _))| *b > 0)
        .map(|(g, (b, n))| ChatRow { group: g.to_base64(), title: title(&g), bytes: b, size: size_text(b), files: files(n) })
        .collect();
    chats.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.title.cmp(&b.title)));
    Use {
        bytes,
        total: size_text(bytes),
        kinds,
        chats,
        free: (free >= FREE_LINE).then(|| tr!("{size} more is free inside sigcord's own files, and goes back to this device the next time sigcord starts.", size = size_text(free))),
    }
}

fn files(n: usize) -> String {
    tr_n!(n, "1 file", "{n} files")
}

/// Which files a list has.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Which {
    /// A chat's (base64).
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub kind: Option<Media>,
    /// These alone, by their ids.
    #[serde(default)]
    pub ids: Option<Vec<String>>,
}

impl Which {
    pub fn has(&self, f: &StoredFile) -> bool {
        self.group.as_ref().is_none_or(|g| *g == f.of.group.to_base64())
            && self.kind.is_none_or(|k| k == Media::of(&f.file))
            && self.ids.as_ref().is_none_or(|ids| ids.contains(&f.file.id))
    }
}

/// Some of a list of files, biggest first.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct FilePage {
    /// "34 files · 1.2 GB": all of the list's.
    pub line: String,
    pub items: Vec<FileRow>,
    /// Where the next page starts; none: that's all.
    pub next: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FileRow {
    pub group: String,
    pub author: String,
    pub sent_at: u64,
    /// Where its message is: the server's id, none for a plain chat, and
    /// the thread's in it.
    pub server: Option<String>,
    pub thread: Option<String>,
    pub name: String,
    pub size: u64,
    /// "Ada in #general · Night Owls": for `chat_media::line`, which puts
    /// the size and when round it.
    pub from: String,
    #[serde(serialize_with = "crate::views::message::cover_with_kind")]
    pub attachment: Option<Attachment>,
}

/// What a file is called in the list: its name, or what it is. A GIF is a
/// silent video among the photos, so it says so.
pub fn file_name(f: &Attachment) -> String {
    match f.file_name.as_deref().filter(|n| !n.trim().is_empty()) {
        Some(n) => n.into(),
        None if f.gif => tr!("GIF", in "what a file without a name is called").into(),
        None => crate::file_types::plain_name(&f.content_type),
    }
}

/// "34 files · 1.2 GB".
pub fn files_line(n: usize, bytes: u64) -> String {
    lang::facts([files(n), size_text(bytes)])
}

/// The question before `gone` leave this device: whether each can be had
/// again. `now` in ms.
pub fn delete_confirm(gone: &[&StoredFile], now: u64) -> Confirm {
    let n = gone.len();
    let one = n == 1;
    let kept = gone.iter().filter(|f| f.kept).count();
    let limit = SERVER_DAYS * 86_400_000;
    let old = gone.iter().filter(|f| !f.kept && now.saturating_sub(f.of.sent_at) > limit).count();
    let mut body = vec![if one {
        tr!("It goes from this device only: its message stays, and everyone else keeps theirs.").to_string()
    } else {
        tr!("They go from this device only: their messages stay, and everyone else keeps theirs.").to_string()
    }];
    if kept > 0 {
        body.push(match () {
            _ if one => tr!("It came with a Signal backup, so it can't be downloaded again.").into(),
            _ if kept == n => tr!("They came with a Signal backup, so they can't be downloaded again.").into(),
            _ => tr_n!(kept, "1 of them came with a Signal backup, and can't be downloaded again.", "{kept} of them came with a Signal backup, and can't be downloaded again."),
        });
    }
    if old > 0 {
        body.push(match () {
            _ if one => tr_n!(days = SERVER_DAYS, "Signal's servers keep a file for about {days} days, and it's older than that, so it can't be downloaded again."),
            _ if old == n => tr_n!(days = SERVER_DAYS, "Signal's servers keep a file for about {days} days, and they're older than that, so they can't be downloaded again."),
            _ => tr_n!(
                old,
                "Signal's servers keep a file for about {days} days: 1 of them is older than that, and can't be downloaded again.",
                "Signal's servers keep a file for about {days} days: {old} of them are older than that, and can't be downloaded again.",
                days = SERVER_DAYS
            ),
        });
    } else if kept < n {
        body.push(match () {
            _ if one => tr_n!(days = SERVER_DAYS, "You can download it again until it's about {days} days old, when Signal's servers delete it."),
            _ if kept > 0 => tr_n!(days = SERVER_DAYS, "You can download the others again until they're about {days} days old, when Signal's servers delete them."),
            _ => tr_n!(days = SERVER_DAYS, "You can download them again until they're about {days} days old, when Signal's servers delete them."),
        });
    }
    Confirm {
        title: tr_n!(n, "Delete this file?", "Delete {n} files?"),
        body: lang::sentences(body),
        action: DELETE.text().into(),
        danger: true,
        reason: None,
    }
}

/// The page's words that take nothing, for the phone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub title: Word,
    pub kinds: &'static str,
    pub chats: &'static str,
    pub nothing: &'static str,
    pub no_files: &'static str,
    pub loading: &'static str,
    pub open: &'static str,
    pub delete: &'static str,
    pub delete_all: &'static str,
    pub note: &'static str,
}

pub fn words() -> Words {
    Words { title: TITLE, kinds: KINDS.text(), chats: CHATS.text(), nothing: NOTHING.text(), no_files: NO_FILES.text(), loading: LOADING.text(), open: OPEN.text(), delete: DELETE.text(), delete_all: DELETE_ALL.text(), note: NOTE.text() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{Aci, GroupId};

    const DAY: u64 = 86_400_000;
    const NOW: u64 = 1_800_000_000_000;

    fn file(g: u8, id: &str, content_type: &str, bytes: u64, days: u64, kept: bool) -> StoredFile {
        StoredFile {
            of: MessageRef { group: GroupId([g; 32]), author: Aci("ada".into()), sent_at: NOW - days * DAY },
            file: Attachment { id: id.into(), content_type: content_type.into(), size: bytes, ..Default::default() },
            bytes,
            kept,
        }
    }

    #[test]
    fn a_file_without_a_name_says_what_it_is() {
        let video = Attachment { content_type: "video/mp4".into(), ..Default::default() };
        assert_eq!(file_name(&video), "video.mp4");
        assert_eq!(file_name(&Attachment { gif: true, ..video.clone() }), "GIF", "it's among the photos");
        assert_eq!(file_name(&Attachment { gif: true, file_name: Some("owl.mp4".into()), ..video }), "owl.mp4");
    }

    fn found() -> Found {
        Found {
            files: vec![
                file(1, "a", "image/jpeg", 3_000_000, 1, false),
                file(1, "b", "video/mp4", 40_000_000, 60, false),
                file(2, "c", "image/png", 2_000_000, 1, false),
                file(2, "d", "application/pdf", 500_000, 100, true),
            ],
            stickers: 1_000_000,
            loose: 200_000,
            messages: 10_000_000,
        }
    }

    #[test]
    fn added_up_by_kind_and_chat() {
        let beside = Beside { store: 60_000_000, stickers: 1_000_000, maps: 5_000_000, other: 300_000 };
        let u = tally(&found(), &beside, |g| format!("chat {}", g.0[0]));
        let kinds: Vec<_> = u.kinds.iter().map(|k| (k.id, k.bytes, k.opens)).collect();
        assert_eq!(
            kinds,
            [
                (Kind::Photos, 5_000_000, true),
                (Kind::Videos, 40_000_000, true),
                (Kind::Files, 500_000, true),
                (Kind::Stickers, 2_000_000, false),
                (Kind::Maps, 5_000_000, false),
                (Kind::Messages, 10_000_000, false),
                (Kind::Other, 500_000, false),
            ]
        );
        assert_eq!((u.bytes, u.total.as_str()), (63_000_000, "63 MB"));
        assert!((u.kinds.iter().map(|k| k.share).sum::<f64>() - 1.0).abs() < 1e-9);
        let chats: Vec<_> = u.chats.iter().map(|c| (c.title.as_str(), c.size.as_str(), c.files.as_str())).collect();
        assert_eq!(chats, [("chat 1", "43 MB", "2 files"), ("chat 2", "2.5 MB", "2 files")]);
        assert_eq!(u.free, None, "3 MB free isn't worth a line");
        let u = tally(&found(), &Beside { store: 556_700_000, ..beside }, |_| String::new());
        assert!(u.free.unwrap().starts_with("500 MB more is free"));
        assert_eq!(u.bytes, 63_000_000, "and it isn't in the total");
    }

    #[test]
    fn nothing_kept_nothing_shown() {
        let u = tally(&Found::default(), &Beside::default(), |_| String::new());
        assert_eq!((u.kinds.len(), u.chats.len(), u.total.as_str()), (0, 0, "0 B"));
    }

    #[test]
    fn which_files() {
        let f = found().files;
        let ids = |w: Which| f.iter().filter(|x| w.has(x)).map(|x| x.file.id.as_str()).collect::<Vec<_>>();
        assert_eq!(ids(Which::default()), ["a", "b", "c", "d"]);
        assert_eq!(ids(Which { group: Some(GroupId([2; 32]).to_base64()), ..Default::default() }), ["c", "d"]);
        assert_eq!(ids(Which { kind: Some(Media::Photos), ..Default::default() }), ["a", "c"]);
        assert_eq!(ids(Which { ids: Some(vec!["d".into(), "gone".into()]), ..Default::default() }), ["d"]);
        assert_eq!(files_line(2, 2_500_000), "2 files · 2.5 MB");
    }

    /// What can't be had again is said, for each of the ways it can't.
    #[test]
    fn the_question_says_what_cant_come_back() {
        let ask = |list: &[StoredFile]| delete_confirm(&list.iter().collect::<Vec<_>>(), NOW);
        let new = file(1, "a", "image/jpeg", 1, 3, false);
        let old = file(1, "b", "image/jpeg", 1, 46, false);
        let kept = file(1, "c", "image/jpeg", 1, 3, true);
        let q = ask(std::slice::from_ref(&new));
        assert_eq!(q.title, "Delete this file?");
        assert!(q.danger && q.body.contains("this device only") && q.body.contains("You can download it again until it's about 45 days old"), "{}", q.body);
        let q = ask(std::slice::from_ref(&old));
        assert!(q.body.ends_with("and it's older than that, so it can't be downloaded again."), "{}", q.body);
        let q = ask(std::slice::from_ref(&kept));
        assert!(q.body.ends_with("It came with a Signal backup, so it can't be downloaded again."), "{}", q.body);
        assert!(!q.body.contains("You can download"));
        let q = ask(&[new.clone(), new.clone()]);
        assert_eq!(q.title, "Delete 2 files?");
        assert!(q.body.contains("You can download them again until they're about 45"), "{}", q.body);
        let q = ask(&[new.clone(), old.clone(), kept.clone()]);
        assert!(q.body.contains("1 of them came with a Signal backup") && q.body.contains("1 of them is older than that, and can't"), "{}", q.body);
        let q = ask(&[old.clone(), old.clone()]);
        assert!(q.body.contains("they're older than that, so they can't"), "{}", q.body);
        let q = ask(&[new, kept]);
        assert!(q.body.contains("You can download the others again"), "{}", q.body);
    }
}
