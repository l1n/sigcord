//! Which files come down by themselves, and which wait for a tap
//! (docs/design/storage-and-downloads.md, Automatic downloads): Signal's
//! four kinds by its three connections, with its defaults. Both apps ask
//! [`by_itself`] (through `Client::attachment_by_itself` and its kin)
//! before they fetch a file nobody asked for.

use crate::backend::Attachment;
use crate::lang::{self, Word};
use crate::{tr, word};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// What the device is connected by, as it says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Connection {
    /// Wi-Fi or a cable; and any computer's.
    #[default]
    Wifi,
    Mobile,
    Roaming,
}

impl Connection {
    /// Its row's name, Signal's.
    pub fn label(self) -> &'static str {
        match self {
            Connection::Wifi => tr!("When using Wi-Fi"),
            Connection::Mobile => tr!("When using mobile data"),
            Connection::Roaming => tr!("When roaming"),
        }
    }
}

/// Signal's kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Photos and GIFs.
    Photos,
    Audio,
    Videos,
    Files,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Photos, Kind::Audio, Kind::Videos, Kind::Files];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Photos => tr!("Photos", in "a kind of file"),
            Kind::Audio => tr!("Audio", in "a kind of file"),
            Kind::Videos => tr!("Videos", in "a kind of file"),
            Kind::Files => tr!("Files", in "a kind of file"),
        }
    }

    /// What `a` is, by its type and Signal's flags alone. A GIF is a photo,
    /// though Signal sends it as a video.
    pub fn of(a: &Attachment) -> Kind {
        let t = a.content_type.trim().to_ascii_lowercase();
        match t.split('/').next().unwrap_or("") {
            _ if a.voice => Kind::Audio,
            "image" => Kind::Photos,
            "video" if a.gif => Kind::Photos,
            "video" => Kind::Videos,
            "audio" => Kind::Audio,
            _ => Kind::Files,
        }
    }
}

/// A voice message up to this size always comes by itself, as in Signal
/// (and a sticker, which isn't asked about here at all).
pub const ALWAYS_BYTES: u64 = 100 * 1024;

/// Nothing bigger comes by itself: it's fetched when it's looked at, and
/// one glance shouldn't cost this much. Signal's own limit is 200 MB.
pub const MOST_BYTES: u64 = crate::media::AUTO_FETCH_BYTES;

/// What comes by itself on each connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rules {
    pub wifi: BTreeSet<Kind>,
    pub mobile: BTreeSet<Kind>,
    pub roaming: BTreeSet<Kind>,
}

impl Default for Rules {
    /// Signal's.
    fn default() -> Self {
        Rules { wifi: Kind::ALL.into(), mobile: [Kind::Photos, Kind::Audio].into(), roaming: BTreeSet::new() }
    }
}

impl Rules {
    pub fn on(&self, c: Connection) -> &BTreeSet<Kind> {
        match c {
            Connection::Wifi => &self.wifi,
            Connection::Mobile => &self.mobile,
            Connection::Roaming => &self.roaming,
        }
    }

    pub fn set(&mut self, c: Connection, kind: Kind, on: bool) {
        let kinds = match c {
            Connection::Wifi => &mut self.wifi,
            Connection::Mobile => &mut self.mobile,
            Connection::Roaming => &mut self.roaming,
        };
        match on {
            true => kinds.insert(kind),
            false => kinds.remove(&kind),
        };
    }

    /// "Photos, Audio", or "None": a row's value.
    pub fn line(&self, c: Connection) -> String {
        let on: Vec<&str> = self.on(c).iter().map(|k| k.label()).collect();
        if on.is_empty() { tr!("None", in "which media comes down by itself: no kind of it").into() } else { lang::commas(&on) }
    }
}

/// Whether `a` may come down with nobody asking for it. A size its sender
/// left out (0) is taken for a small one, as it was before.
pub fn by_itself(rules: &Rules, on: Connection, a: &Attachment) -> bool {
    a.size <= MOST_BYTES && (a.voice && a.size <= ALWAYS_BYTES || rules.on(on).contains(&Kind::of(a)))
}

/// What a shared post's video may weigh where videos don't come by
/// themselves: a clip at a size that a phone shows well.
pub const SMALL_VIDEO: usize = 4 * 1024 * 1024;

/// The most bytes of a shared post's video that are fetched, and sent along
/// with its card (docs/design/card-videos.md): nobody asked for that either,
/// and it costs them twice. 0: none. `again`: they pressed Retry, which
/// asks for it, if not for a big one.
pub fn along(rules: &Rules, on: Connection, again: bool) -> usize {
    match on {
        _ if rules.on(on).contains(&Kind::Videos) => crate::card_video::MAX_BYTES,
        Connection::Roaming if !again => 0,
        _ => SMALL_VIDEO,
    }
}

pub const TITLE: Word = word!("Media auto-download");

/// Under the choices.
pub fn note(device: super::data_settings::Device) -> String {
    let most = crate::fmt::size_text(MOST_BYTES);
    let roams = match device {
        super::data_settings::Device::Iphone => tr!("An iPhone doesn't tell apps when it's roaming: that counts as mobile data."),
        _ => "",
    };
    lang::sentences([
        tr!("Voice messages and stickers under 100 KB are always downloaded. Anything over {most} waits until you ask for it, and so does everything from someone whose message request you haven't accepted."),
        roams.into(),
    ])
}

/// On a file that hasn't come: its button, and what a screen reader says.
pub fn download_label(size: u64) -> String {
    let size = if size == 0 { String::new() } else { crate::fmt::size_text(size) };
    lang::facts([tr!("Download", in "a button on a file that isn't on this device yet"), &size])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn att(content_type: &str, size: u64) -> Attachment {
        Attachment { id: "x".into(), content_type: content_type.into(), size, ..Default::default() }
    }

    #[test]
    fn signals_defaults() {
        let r = Rules::default();
        let which = |c| Kind::ALL.into_iter().filter(|k| r.on(c).contains(k)).collect::<Vec<_>>();
        assert_eq!(which(Connection::Wifi), Kind::ALL);
        assert_eq!(which(Connection::Mobile), [Kind::Photos, Kind::Audio]);
        assert!(which(Connection::Roaming).is_empty());
        assert_eq!(r.line(Connection::Mobile), "Photos, Audio");
        assert_eq!(r.line(Connection::Roaming), "None");
    }

    #[test]
    fn kinds_go_by_type_and_flags() {
        assert_eq!(Kind::of(&att("image/heic", 1)), Kind::Photos);
        assert_eq!(Kind::of(&att("Video/MP4", 1)), Kind::Videos);
        assert_eq!(Kind::of(&Attachment { gif: true, ..att("video/mp4", 1) }), Kind::Photos);
        assert_eq!(Kind::of(&att("audio/mpeg", 1)), Kind::Audio);
        assert_eq!(Kind::of(&Attachment { voice: true, ..att("application/octet-stream", 1) }), Kind::Audio);
        assert_eq!(Kind::of(&att("application/pdf", 1)), Kind::Files);
        assert_eq!(Kind::of(&att("", 1)), Kind::Files);
    }

    #[test]
    fn what_comes_by_itself() {
        let mut r = Rules::default();
        let (photo, video) = (att("image/jpeg", 3 << 20), att("video/mp4", 5 << 20));
        assert!(by_itself(&r, Connection::Wifi, &video));
        assert!(!by_itself(&r, Connection::Mobile, &video));
        assert!(by_itself(&r, Connection::Mobile, &photo));
        assert!(!by_itself(&r, Connection::Roaming, &photo));
        r.set(Connection::Mobile, Kind::Photos, false);
        assert!(!by_itself(&r, Connection::Mobile, &photo));
        r.set(Connection::Roaming, Kind::Videos, true);
        assert!(by_itself(&r, Connection::Roaming, &video));
        // A big one never, whatever's chosen.
        assert!(!by_itself(&r, Connection::Wifi, &att("video/mp4", MOST_BYTES + 1)));
        assert!(by_itself(&r, Connection::Wifi, &att("video/mp4", MOST_BYTES)));
    }

    #[test]
    fn how_big_a_shared_posts_video_may_be() {
        let most = crate::card_video::MAX_BYTES;
        let mut r = Rules::default();
        let all = |r: &Rules, again| [Connection::Wifi, Connection::Mobile, Connection::Roaming].map(|c| along(r, c, again));
        assert_eq!(all(&r, false), [most, SMALL_VIDEO, 0]);
        assert_eq!(all(&r, true), [most, SMALL_VIDEO, SMALL_VIDEO], "asked for");
        for c in [Connection::Mobile, Connection::Roaming] {
            r.set(c, Kind::Videos, true);
        }
        r.set(Connection::Wifi, Kind::Videos, false);
        assert_eq!(all(&r, false), [SMALL_VIDEO, most, most], "what they chose");
    }

    #[test]
    fn a_short_voice_message_always_comes() {
        let none = Rules { wifi: BTreeSet::new(), mobile: BTreeSet::new(), roaming: BTreeSet::new() };
        let voice = |size| Attachment { voice: true, ..att("audio/aac", size) };
        assert!(by_itself(&none, Connection::Roaming, &voice(ALWAYS_BYTES)));
        assert!(!by_itself(&none, Connection::Roaming, &voice(ALWAYS_BYTES + 1)));
        assert!(!by_itself(&none, Connection::Wifi, &att("audio/aac", 10)), "music isn't one");
    }

    #[test]
    fn saved_as_lists() {
        let r = Rules::default();
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(v["mobile"], serde_json::json!(["photos", "audio"]));
        assert_eq!(serde_json::from_value::<Rules>(v).unwrap(), r);
    }

    #[test]
    fn the_button_says_how_big() {
        assert_eq!(download_label(2_500_000), format!("Download · {}", crate::fmt::size_text(2_500_000)));
        assert_eq!(download_label(0), "Download");
    }
}
