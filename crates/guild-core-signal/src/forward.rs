//! Forwarding a message to other chats (docs/design/forwarding.md): its
//! words, and what's made of it on the way. It goes as a message of ours,
//! made anew: nothing in it names the chat, the person or the time it came
//! from. The engine says which messages may go and what each brings
//! (`engine/forward.rs`), the client gets the files and sends
//! (`client/forward.rs`), and the apps draw one picker.

use crate::backend::Attachment;
use crate::ids::Aci;
use crate::manifest::Manifest;
use crate::media::{kind, Kind};
use crate::place::chat_name;
use crate::rich::{BodyRange, RangeKind};
use crate::lang::Word;
use crate::{tr, tr_n, word};
use serde::{Deserialize, Serialize};

/// A chat to share or forward to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareTarget {
    /// Its Signal group (base64), which opens it.
    pub group: String,
    pub name: String,
    /// Its server; None for Signal's own chats.
    #[serde(default)]
    pub server: Option<String>,
    /// Its server's name, which the search looks in too: "Signal" for
    /// Signal's own chats.
    pub server_name: String,
    /// "text", "announcement", "dm" or "group", for its icon.
    pub kind: String,
    /// Note to Self: drawn with its note, as Home draws it.
    #[serde(default)]
    pub note_to_self: bool,
    /// A 1:1 chat's other person, for their photo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peer: Option<String>,
}

/// The most chats at once: Signal's.
pub const MAX_CHATS: usize = 5;

/// In a message's menu.
pub const ACTION: Word = word!("Forward", in "an action on a message: sends it to other chats too");
/// The picker's words.
pub const TITLE: Word = word!("Forward to", in "a heading: the chats to forward a message to");
pub const SEARCH: Word = word!("Search chats", in "an empty box to search in");
pub const NOTE: Word = word!("Add a message (optional)", in "an empty box: what you type goes with the message you forward");
pub const SEND: Word = word!("Send", in "a button: forwards a message");
pub const NOBODY: Word = word!("No chats by that name. Only ones you can post in are listed.", in "the chats a message can be forwarded to");
/// Why nothing went.
pub const CANT: Word = word!("That message can't be forwarded.");
pub const NO_CHAT: Word = word!("You can't post in one of those chats any more.");

/// The picker's words that take nothing, for the phone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub action: Word,
    pub title: Word,
    pub search: Word,
    pub note: Word,
    pub send: Word,
    pub nobody: Word,
    pub max: usize,
}

pub const WORDS: Words = Words { action: ACTION, title: TITLE, search: SEARCH, note: NOTE, send: SEND, nobody: NOBODY, max: MAX_CHATS };

/// Under the picker's list: how many are picked, and the most there can be.
pub fn picked_line(picked: usize) -> String {
    match picked {
        0 => tr_n!(most = MAX_CHATS, "Pick up to {most} chats"),
        n if n >= MAX_CHATS => tr_n!(most = MAX_CHATS, "{most} chats, the most at once"),
        n => tr_n!(n, "1 chat", "{n} chats"),
    }
}

/// A picture sent inside a message (a link card's, a shared contact's): its
/// bytes, as what we got it from is the old message's file on Signal's
/// servers, whose name there, key and upload time would be the same.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    pub id: String,
    pub content_type: String,
    #[serde(with = "as_base64")]
    pub bytes: Vec<u8>,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
}

/// The largest such picture passed on: without it, the card still goes.
pub const MAX_PICTURE: u64 = 2 * 1024 * 1024;

mod as_base64 {
    use base64::Engine as _;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(b: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&base64::engine::general_purpose::STANDARD.encode(b))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        base64::engine::general_purpose::STANDARD.decode(String::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

/// While its files are fetched: `done` of `files` are here.
pub fn getting(files: &[Attachment], done: usize) -> String {
    match files {
        [one] => match kind(one) {
            Kind::Voice => tr!("Getting the voice message…"),
            Kind::Gif => tr!("Getting the GIF…"),
            Kind::Video => tr!("Getting the video…"),
            Kind::Picture => tr!("Getting the photo…"),
            Kind::File => tr!("Getting the file…"),
        }
        .into(),
        _ => tr!("Getting its files: {at} of {all}…", at = (done + 1).min(files.len()), all = files.len()),
    }
}

/// A file that's gone: Signal keeps them a while, and this one was never
/// fetched here.
pub fn gone(a: &Attachment) -> String {
    match kind(a) {
        Kind::Voice => tr!("That voice message isn't on Signal's servers any more, and it isn't on this device, so it can't be forwarded."),
        Kind::Gif => tr!("That GIF isn't on Signal's servers any more, and it isn't on this device, so it can't be forwarded."),
        Kind::Video => tr!("That video isn't on Signal's servers any more, and it isn't on this device, so it can't be forwarded."),
        Kind::Picture => tr!("That photo isn't on Signal's servers any more, and it isn't on this device, so it can't be forwarded."),
        Kind::File => tr!("That file isn't on Signal's servers any more, and it isn't on this device, so it can't be forwarded."),
    }
    .into()
}

/// "Forwarded to Ada and #general", or to how many.
pub fn sent(chats: &[ShareTarget]) -> String {
    let names: Vec<String> = chats.iter().map(|c| chat_name(&c.kind, &c.name)).collect();
    match names.len() {
        0..=2 => tr!("Forwarded to {chats}", chats = crate::lang::list(&names)),
        n => tr_n!(n, "Forwarded to 1 chat", "Forwarded to {n} chats"),
    }
}

/// `a`'s name in the new message. A photo, video or voice message gets a
/// plain one: theirs is often the time it was saved. Any other file keeps
/// its own, which people read, without what isn't a name.
pub fn file_name(a: &Attachment) -> String {
    let theirs = a.file_name.as_deref().unwrap_or("");
    let base: String = theirs
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'))
        .collect();
    let base = base.trim().trim_start_matches('.').trim_end_matches(['.', ' ']);
    let own_ext = Some(crate::file_types::ext_of(base)).filter(|e| !e.is_empty() && e.len() <= 8 && e.chars().all(|c| c.is_ascii_alphanumeric()));
    let ext = crate::file_types::ext_of_type(&a.content_type).map(str::to_string);
    let t = a.content_type.trim().to_ascii_lowercase();
    let plain = match () {
        _ if a.voice => Some("voice-message"),
        _ if t.starts_with("image/") => Some("photo"),
        _ if t.starts_with("video/") => Some("video"),
        _ => None,
    };
    if let Some(stem) = plain {
        return match ext.or(own_ext) {
            Some(e) => format!("{stem}.{e}"),
            None => stem.into(),
        };
    }
    let stem = match base.is_empty() {
        true => "file",
        false => base,
    };
    // Long ones lose their middle, not their type.
    let named = match (&own_ext, ext) {
        (Some(e), _) => format!("{}.{e}", stem[..stem.len() - e.len() - 1].chars().take(100).collect::<String>().trim_end()),
        (None, Some(e)) => format!("{}.{e}", stem.chars().take(100).collect::<String>()),
        (None, None) => stem.chars().take(100).collect(),
    };
    match named.starts_with('.') {
        true => format!("file{named}"),
        false => named,
    }
}

/// `body` with each mention written out as "@" and `name_of` it, and the
/// formatting where it was: the people there may not know them, and a
/// mention is an account id.
pub fn named(body: &str, ranges: &[BodyRange], name_of: &dyn Fn(&Aci) -> String) -> (String, Vec<BodyRange>) {
    let mention = |at: u32| {
        ranges.iter().find_map(|r| match &r.kind {
            RangeKind::Mention { aci } if r.start == at => Some((aci, r.length.max(1))),
            _ => None,
        })
    };
    let mut out = String::with_capacity(body.len() + 16);
    // Where each UTF-16 unit of `body` is in `out`, and its end.
    let mut at: Vec<u32> = vec![];
    let (mut here, mut new, mut skip) = (0u32, 0u32, 0u32);
    for c in body.chars() {
        let units = c.len_utf16() as u32;
        if here >= skip {
            if let Some((aci, len)) = mention(here) {
                skip = here + len;
                let name = format!("@{}", name_of(aci));
                at.push(new);
                new += name.encode_utf16().count() as u32;
                out.push_str(&name);
                at.extend(std::iter::repeat_n(new, units as usize - 1));
                here += units;
                continue;
            }
        }
        if here < skip {
            at.extend(std::iter::repeat_n(new, units as usize));
        } else {
            at.extend((0..units).map(|i| new + i));
            new += units;
            out.push(c);
        }
        here += units;
    }
    at.push(new);
    let place = |old: u32| at[(old as usize).min(at.len() - 1)];
    let kept = ranges
        .iter()
        .filter(|r| !matches!(r.kind, RangeKind::Mention { .. }))
        .filter_map(|r| {
            let (from, to) = (place(r.start), place(r.start.saturating_add(r.length)));
            (to > from).then(|| BodyRange { start: from, length: to - from, kind: r.kind.clone() })
        })
        .collect();
    (out, kept)
}

/// Shown nowhere; between an "@" and a name, it's no mention any more.
const NOTHING: char = '\u{200B}';

/// The text as it goes to a server where we may mention its groups, or a
/// chat with commands: a forward pings nobody and runs nothing, whatever
/// the one who wrote it meant. `command`: its first word is one there.
pub fn hushed(body: String, ranges: Vec<BodyRange>, manifest: Option<&Manifest>, me: &Aci, command: bool) -> (String, Vec<BodyRange>) {
    // Byte offsets to put one at, last first.
    let mut cuts: Vec<usize> = manifest.map(|m| m.group_mention_ranges(&crate::rich::outside_code(&body, &ranges), me)).unwrap_or_default().into_iter().map(|(r, _)| r.start + 1).collect();
    if command {
        cuts.push(0);
    }
    cuts.sort_unstable();
    let (mut body, mut ranges) = (body, ranges);
    for cut in cuts.into_iter().rev() {
        let at = body[..cut].encode_utf16().count() as u32;
        for r in &mut ranges {
            if r.start >= at {
                r.start += 1;
            } else if r.start.saturating_add(r.length) > at {
                r.length += 1;
            }
        }
        body.insert(cut, NOTHING);
    }
    (body, ranges)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn att(content_type: &str, name: Option<&str>) -> Attachment {
        Attachment { id: "x".into(), content_type: content_type.into(), file_name: name.map(Into::into), ..Default::default() }
    }

    fn range(start: u32, length: u32, kind: RangeKind) -> BodyRange {
        BodyRange { start, length, kind }
    }

    #[test]
    fn a_picture_says_nothing_of_when_and_a_file_keeps_its_name() {
        let name = |t: &str, n: Option<&str>| file_name(&att(t, n));
        assert_eq!(name("image/jpeg", Some("signal-2026-12-03-101112.jpeg")), "photo.jpg");
        assert_eq!(name("image/avif", Some("a.avif")), "photo.avif");
        assert_eq!(name("image/avif", None), "photo");
        assert_eq!(name("video/quicktime", None), "video.mov");
        assert_eq!(file_name(&Attachment { voice: true, ..att("audio/aac", Some("signal-2026-12-03.aac")) }), "voice-message.aac");
        assert_eq!(name("application/pdf", Some("Minutes.pdf")), "Minutes.pdf");
        assert_eq!(name("application/pdf", Some("Minutes")), "Minutes.pdf");
        assert_eq!(name("application/x-thing", Some("../../etc/pass\u{202E}wd")), "passwd");
        assert_eq!(name("application/x-thing", Some("C:\\tmp\\.profile")), "profile");
        assert_eq!(name("application/pdf", None), "file.pdf");
        assert_eq!(name("application/octet-stream", Some(" . ")), "file");
        let long = name("application/pdf", Some(&format!("{}.pdf", "ä".repeat(300))));
        assert!(long.ends_with("ä.pdf") && long.chars().count() == 104, "{long}");
    }

    #[test]
    fn mentions_are_names_and_the_rest_stays_put() {
        let ada = Aci("ada-id".into());
        let body = "🎉 \u{FFFC} and \u{FFFC} won";
        let ranges = [
            range(3, 1, RangeKind::Mention { aci: ada.clone() }),
            range(9, 1, RangeKind::Mention { aci: Aci("bo-id".into()) }),
            range(0, 4, RangeKind::Bold),
            range(5, 3, RangeKind::Italic),
            range(9, 5, RangeKind::Spoiler),
        ];
        let (b, r) = named(body, &ranges, &|a| if *a == ada { "Ada".into() } else { "Bo L".into() });
        assert_eq!(b, "🎉 @Ada and @Bo L won");
        assert_eq!(r, [range(0, 7, RangeKind::Bold), range(8, 3, RangeKind::Italic), range(12, 9, RangeKind::Spoiler)]);
    }

    #[test]
    fn its_words() {
        assert_eq!(picked_line(0), "Pick up to 5 chats");
        assert_eq!((picked_line(1), picked_line(3), picked_line(5)), ("1 chat".into(), "3 chats".into(), "5 chats, the most at once".into()));
        let two = [att("image/png", None), att("application/pdf", None)];
        assert_eq!(getting(&two[..1], 0), "Getting the photo…");
        assert_eq!((getting(&two, 0), getting(&two, 1), getting(&two, 2)), ("Getting its files: 1 of 2…".into(), "Getting its files: 2 of 2…".into(), "Getting its files: 2 of 2…".into()));
        let chat = |kind: &str, name: &str| ShareTarget { kind: kind.into(), name: name.into(), ..Default::default() };
        let l = [chat("dm", "Ada"), chat("text", "general"), chat("group", "Family")];
        assert_eq!((sent(&l[..1]), sent(&l[..2]), sent(&l)), ("Forwarded to Ada".into(), "Forwarded to Ada and #general".into(), "Forwarded to 3 chats".into()));
    }

    #[test]
    fn a_picture_keeps_its_bytes_in_json() {
        let p = Picture { id: "picture:0".into(), content_type: "image/png".into(), bytes: vec![0, 1, 255], width: 2, height: 3 };
        assert_eq!(serde_json::from_str::<Picture>(&serde_json::to_string(&p).unwrap()).unwrap(), p);
    }

    fn kinds() -> impl Strategy<Value = RangeKind> {
        prop_oneof![
            Just(RangeKind::Bold),
            Just(RangeKind::Monospace),
            (0..3u8).prop_map(|i| RangeKind::Mention { aci: Aci(format!("source-id-{i}")) }),
        ]
    }

    proptest! {
        /// Whatever Signal sent, and however its ranges lie: nobody's id is
        /// left, the text between mentions is as it was, and each range is
        /// inside the new text.
        #[test]
        fn nobody_is_named_by_their_id(
            body in "[a b🎉\u{FFFC}é@]{0,24}",
            ranges in proptest::collection::vec((0..30u32, 0..12u32, kinds()).prop_map(|(s, l, k)| range(s, l, k)), 0..6),
        ) {
            let (b, r) = named(&body, &ranges, &|_| "Someone".into());
            let units = b.encode_utf16().count() as u32;
            let kept = r.iter().all(|r| !matches!(r.kind, RangeKind::Mention { .. }) && r.length > 0 && r.start + r.length <= units);
            prop_assert!(kept);
            prop_assert!(!b.contains("source-id"));
            if ranges.iter().all(|r| !matches!(r.kind, RangeKind::Mention { .. })) {
                prop_assert_eq!(b, body);
            }
        }
    }
}
