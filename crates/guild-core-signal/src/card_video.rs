//! The video of a link card (see docs/design/card-videos.md). Signal's card
//! is a picture and words, so a post's video goes as a second message of the
//! sender's, a reply to the first, and our apps play it in the card.
//!
//! This is what's known without asking anyone: what may be fetched, how a
//! video says which link it's of, and when it belongs in a card. What a
//! post's own site says of it is in [`posts`].

pub mod posts;

use crate::backend::Attachment;
use crate::stored::StoredMessage;

/// The biggest video that's fetched and sent along: 720p for some minute,
/// 360p for two and a half. A longer one is its still, and plays where the
/// link goes.
pub const MAX_BYTES: usize = 16 * 1024 * 1024;
/// The biggest answer read about a post.
pub const MAX_ANSWER: usize = 1024 * 1024;

/// The only places asked or fetched from, over https.
const HOSTS: [&str; 4] = ["api.fxtwitter.com", "api.vxtwitter.com", "video.twimg.com", "pbs.twimg.com"];

/// Whether `url` may be asked or fetched from.
pub fn allowed(url: &str) -> bool {
    host(url).is_some_and(|h| HOSTS.contains(&h))
}

/// The host of an https address, as it's written there: one with a name, a
/// port or anything else about it is no host of ours.
fn host(url: &str) -> Option<&str> {
    url.strip_prefix("https://")?.split(['/', '?', '#', '\\']).next()
}

/// Whether these are an MP4's first bytes.
pub fn is_mp4(bytes: &[u8]) -> bool {
    crate::file_types::type_of_bytes(bytes) == Some("video/mp4")
}

/// What a card's video is of, as its file's name begins: a post on X, or
/// something on another site (a bridge has those from Discord), which is
/// then named in place of whoever posted it.
const SITES: [&str; 3] = ["x", "link", GIF];
/// The last, where it loops: from a bridge, whose signal-cli can't say that
/// of a file it sends ([`loops`]).
pub const GIF: &str = "gif";

/// The name a card's video goes under, "x-owls-1a2b3c4d.mp4": for whoever
/// saves it from Signal's own apps, whose it is and where from; for ours,
/// which link it's of. It's the one video that keeps its name
/// (`file_types::sent_name`).
pub fn file_name(link: &str, site: &str, user: &str) -> String {
    let user: String = user.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.')).take(30).collect();
    format!("{site}-{}-{}.mp4", if user.is_empty() { "post" } else { &user }, tag(link))
}

fn tag(link: &str) -> String {
    crate::control::sha256_hex(link.as_bytes())[..8].into()
}

/// What a file so named says of its link.
fn tag_in(name: &str) -> Option<&str> {
    let (whose, tag) = name.strip_suffix(".mp4")?.rsplit_once('-')?;
    let (site, user) = whose.split_once('-')?;
    (SITES.contains(&site) && !user.is_empty() && tag.len() == 8 && tag.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))).then_some(tag)
}

/// Whether a file is named as a card's video.
pub fn is_named(name: &str) -> bool {
    tag_in(name).is_some()
}

/// Whether a file is named as the video of a link's card, the link being in
/// `words`: for a bridge, which has no cards to compare with.
pub fn is_named_for(name: &str, words: &str) -> bool {
    let Some(tagged) = tag_in(name) else { return false };
    words.match_indices("https://").any(|(i, _)| {
        let mut link = words[i..].split(char::is_whitespace).next().unwrap_or_default();
        // A sentence's own marks may follow it.
        loop {
            if tag(link) == tagged {
                return true;
            }
            match link.char_indices().next_back().filter(|(_, c)| !c.is_alphanumeric()) {
                Some((end, _)) => link = &link[..end],
                None => return false,
            }
        }
    })
}

/// Whether a card's video loops without sound, as a GIF does.
pub fn loops(a: &Attachment) -> bool {
    a.gif || a.file_name.as_deref().is_some_and(|n| is_named(n) && n.split_once('-').is_some_and(|(site, _)| site == GIF))
}

fn video_in(m: &StoredMessage) -> Option<(&Attachment, &str)> {
    let [a] = &m.attachments[..] else { return None };
    Some((a, tag_in(a.file_name.as_deref()?)?))
}

/// When the message whose card a video sent then would be in was sent: just
/// before it. So a card has one video at most, and nothing between the two.
pub fn card_at(sent_at: u64) -> u64 {
    sent_at.saturating_sub(1)
}

/// When the video of the card in a message sent at `sent_at` goes.
pub fn video_at(sent_at: u64) -> u64 {
    sent_at + 1
}

/// Whether `m` could be a card's video, as far as it says itself: a reply
/// to its sender's own message just before it, with one file, named as one
/// is. By itself it's a message like any other: only [`belongs`] puts it in
/// a card.
pub fn may_belong(m: &StoredMessage) -> bool {
    video_in(m).is_some() && m.quote.as_ref().is_some_and(|q| q.author == m.author && q.sent_at == card_at(m.sent_at))
}

/// Whether `video` is drawn in `card`'s card and has no row of its own.
/// That hides a message, so it's only for what the card shows anyway: the
/// same sender's reply to their own message just before it, whose card is of
/// the same link, with nothing in it but that one video. (Once it's
/// deleted, [`StoredMessage::was_in_card`] says what it was.)
pub fn belongs(video: &StoredMessage, card: &StoredMessage) -> bool {
    let Some((a, tagged)) = video_in(video).filter(|_| may_belong(video)) else { return false };
    let alone = video.body.trim().is_empty()
        && a.content_type == "video/mp4"
        && !a.voice
        && !(video.deleted || video.edited || video.view_once)
        && video.sticker.is_none()
        && video.poll.is_none()
        && video.call.is_none()
        && video.special.is_none()
        && video.previews.is_empty();
    let answers = video.author == card.author && card_at(video.sent_at) == card.sent_at;
    alone && answers && !(card.deleted || card.view_once) && card.previews.first().is_some_and(|p| tag(&p.url) == tagged)
}

#[cfg(test)]
mod tests;
