//! The bridge's JSON lines, one object per line each way, as Fletcher's
//! beeperbridge sidecar speaks them:
//!
//! * a request: `{"id": 7, "op": "post", "data": {...}}`
//! * its answer: `{"re": 7, "ok": {...}}` or `{"re": 7, "err": "why"}`
//!
//! Either side sends requests; an `id` asks for an answer. Discord ids are
//! numbers or strings of digits (Python sends numbers; anything that went
//! through JavaScript has strings), and go out as strings.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// One line from Fletcher.
#[derive(Debug, PartialEq)]
pub enum Line {
    /// Something to do (and answer, if it has an id).
    Request { id: Option<u64>, op: String, data: Value },
    /// The answer to one of ours.
    Answer { re: u64, result: Result<Value, String> },
}

pub fn parse_line(line: &str) -> Result<Line, String> {
    let v: Value = serde_json::from_str(line.trim()).map_err(|e| format!("not JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    if let Some(re) = o.get("re") {
        let re = re.as_u64().ok_or("re isn't a number")?;
        let result = match o.get("err").filter(|e| !e.is_null()) {
            Some(e) => Err(e.as_str().map(String::from).unwrap_or_else(|| e.to_string())),
            None => Ok(o.get("ok").cloned().unwrap_or(Value::Null)),
        };
        return Ok(Line::Answer { re, result });
    }
    let op = o.get("op").and_then(Value::as_str).ok_or("no op")?.to_string();
    let id = match o.get("id") {
        None | Some(Value::Null) => None,
        Some(i) => Some(i.as_u64().ok_or("id isn't a number")?),
    };
    Ok(Line::Request { id, op, data: o.get("data").cloned().unwrap_or(Value::Object(Default::default())) })
}

pub fn request(id: Option<u64>, op: &str, data: Value) -> String {
    let mut o = serde_json::json!({"op": op, "data": data});
    if let Some(i) = id {
        o["id"] = i.into();
    }
    o.to_string()
}

pub fn answer(re: u64, result: Result<Value, String>) -> String {
    match result {
        Ok(v) => serde_json::json!({"re": re, "ok": v}).to_string(),
        Err(e) => serde_json::json!({"re": re, "err": e}).to_string(),
    }
}

/// A Discord id (snowflake), given as a number or a string.
pub fn snowflake<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum N {
        Num(u64),
        Str(String),
    }
    match N::deserialize(d)? {
        N::Num(n) => Ok(n),
        N::Str(s) => s.trim().parse().map_err(serde::de::Error::custom),
    }
}

fn opt_snowflake<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    #[derive(Deserialize)]
    struct W(#[serde(deserialize_with = "snowflake")] u64);
    Ok(Option::<W>::deserialize(d)?.map(|w| w.0))
}

/// Discord's ids have the time since then.
const EPOCH_MS: u64 = 1_420_070_400_000;

/// When a Discord id was made (ms since 1970).
pub fn snowflake_ms(id: u64) -> u64 {
    (id >> 22) + EPOCH_MS
}

/// The first id of that time.
pub fn snowflake_at(ms: u64) -> u64 {
    ms.saturating_sub(EPOCH_MS) << 22
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Guild {
    #[serde(deserialize_with = "snowflake")]
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Category {
    #[serde(deserialize_with = "snowflake")]
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub position: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Channel {
    #[serde(deserialize_with = "snowflake")]
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub topic: String,
    #[serde(default, deserialize_with = "opt_snowflake")]
    pub category: Option<u64>,
    #[serde(default)]
    pub position: i32,
    /// "text", "news", "forum" or "media"; others aren't mirrored.
    #[serde(default = "text")]
    pub kind: String,
    /// @everyone can't read it on Discord.
    #[serde(default)]
    pub private: bool,
    #[serde(default)]
    pub nsfw: bool,
    /// Attaching: the server's channel it goes to (a name, any case, or an
    /// id), rather than the one named as it is.
    #[serde(default)]
    pub target: Option<String>,
}

fn text() -> String {
    "text".into()
}

/// `mirror`: make or update the guild's server, with these categories
/// and channels (others are left as they are).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Mirror {
    pub guild: Guild,
    #[serde(default)]
    pub categories: Vec<Category>,
    #[serde(default)]
    pub channels: Vec<Channel>,
    /// Turn the server's invite link on for whoever has it (a server the
    /// bridge made; an attached one's link is its admins').
    #[serde(default)]
    pub invite: bool,
    /// Bridge into this existing server (its name, any case, or its id)
    /// rather than make one (see `attach.rs`). Remembered once attached.
    #[serde(default)]
    pub attach: Option<String>,
    /// Attaching: make the channels the server hasn't got.
    #[serde(default = "yes")]
    pub create: bool,
}

/// `roles`: all the guild's roles that are people's, and who reads each
/// bridged channel. The whole picture each time, so one that got lost is made
/// up for by the next. No `Debug`: who reads what stays out of the log.
#[derive(Clone, Default, PartialEq, Deserialize)]
pub struct Roles {
    #[serde(deserialize_with = "snowflake")]
    pub guild: u64,
    pub roles: Vec<RoleIn>,
    /// A channel left out stays as it is.
    #[serde(default)]
    pub channels: Vec<ReadersIn>,
    /// Make those again that were deleted on sigcord (an admin asked).
    #[serde(default)]
    pub remake: bool,
    /// The linked people Fletcher looked up. None: one that doesn't link.
    #[serde(default)]
    pub people: Option<Vec<PersonIn>>,
}

/// Somebody linked, on Discord.
#[derive(Clone, Default, PartialEq, Deserialize)]
pub struct PersonIn {
    #[serde(deserialize_with = "snowflake")]
    pub id: u64,
    /// In the guild; someone who left has none of its roles.
    pub here: bool,
    #[serde(default)]
    pub roles: Vec<Snowflake>,
    /// Of the channels that aren't for everyone, those they read, by a role
    /// or by themselves.
    #[serde(default)]
    pub reads: Vec<Snowflake>,
}

/// `link`: somebody on Discord wants a code (links.rs). No `Debug`, as of
/// the next two: who's linked stays out of the log.
#[derive(Clone, Default, PartialEq, Deserialize)]
pub struct Link {
    #[serde(deserialize_with = "snowflake")]
    pub guild: u64,
    pub guild_name: String,
    #[serde(deserialize_with = "snowflake")]
    pub user: u64,
    /// The account's own name, which nobody else has.
    pub user_name: String,
}

#[derive(Clone, Default, PartialEq, Deserialize)]
pub struct Unlink {
    #[serde(deserialize_with = "snowflake")]
    pub guild: u64,
    #[serde(deserialize_with = "snowflake")]
    pub user: u64,
}

#[derive(Clone, Default, PartialEq, Deserialize)]
pub struct Links {
    #[serde(deserialize_with = "snowflake")]
    pub guild: u64,
}

#[derive(Clone, Default, PartialEq, Deserialize)]
pub struct RoleIn {
    #[serde(deserialize_with = "snowflake")]
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub color: u32,
    #[serde(default)]
    pub position: i32,
    #[serde(default)]
    pub hoist: bool,
    #[serde(default)]
    pub mentionable: bool,
}

/// Who reads a channel on Discord: everyone, or whoever has one of these
/// roles (each enough by itself), none of them known to us left out.
#[derive(Clone, Default, PartialEq, Deserialize)]
pub struct ReadersIn {
    #[serde(deserialize_with = "snowflake")]
    pub id: u64,
    #[serde(default)]
    pub everyone: bool,
    #[serde(default)]
    pub roles: Vec<Snowflake>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Author {
    #[serde(default, deserialize_with = "snowflake")]
    pub id: u64,
    pub name: String,
    /// Which picture they have (Discord's avatar hash): a new one is sent
    /// once, with `persona`.
    #[serde(default)]
    pub avatar: Option<String>,
}

/// A Discord thread a message is in.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct ThreadRef {
    #[serde(deserialize_with = "snowflake")]
    pub id: u64,
    pub name: String,
}

/// A file to send with a live post: a local path Fletcher wrote.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct FileIn {
    pub path: String,
    /// Its Discord id, what it's called there, and whether it's a voice
    /// message. An older Fletcher doesn't say.
    #[serde(default, deserialize_with = "opt_snowflake")]
    pub id: Option<u64>,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub voice: bool,
}

/// A link's card on a live post (cards.rs): Discord's embed of it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct CardIn {
    /// As it's written in the post.
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// A file Fletcher wrote, and removes after.
    #[serde(default)]
    pub picture: Option<String>,
}

/// `card_video`: the video of the card of a post of ours, an MP4 Fletcher
/// wrote at `path`, and removes after.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct CardVideoIn {
    /// The post's Discord id.
    #[serde(deserialize_with = "snowflake")]
    pub id: u64,
    /// The card's link.
    pub url: String,
    pub path: String,
    #[serde(default)]
    pub gif: bool,
    #[serde(default)]
    pub private: Option<bool>,
}

/// A file that isn't sent: a line that links to it on Discord.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LinkIn {
    pub filename: String,
    #[serde(default)]
    pub size: u64,
    pub url: String,
}

/// One of a copied message's files: its Discord id, and the link that stands
/// for it if it wasn't uploaded.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct FileRef {
    #[serde(deserialize_with = "snowflake")]
    pub id: u64,
    #[serde(flatten)]
    pub link: LinkIn,
}

/// `file`: one of a copied message's files, to upload before the message is
/// copied. Fletcher wrote it at `path`, and removes it after.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct UploadIn {
    /// The attachment's Discord id, and its message's.
    #[serde(deserialize_with = "snowflake")]
    pub id: u64,
    #[serde(deserialize_with = "snowflake")]
    pub message: u64,
    pub path: String,
    /// What it's called on Discord.
    #[serde(default)]
    pub filename: String,
    /// A voice message.
    #[serde(default)]
    pub voice: bool,
}

/// `files`: messages about to be copied.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct FilesOf {
    pub messages: Vec<Snowflake>,
}

/// `post`: a new Discord message, as its author.
/// `private`, here and in [`Edit`] and [`History`]: whether the channel is, on
/// Discord, as this goes out (roles.rs); None from an older Fletcher.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Post {
    #[serde(deserialize_with = "snowflake")]
    pub channel: u64,
    #[serde(default)]
    pub thread: Option<ThreadRef>,
    #[serde(deserialize_with = "snowflake")]
    pub id: u64,
    pub author: Author,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub files: Vec<FileIn>,
    /// Files too big to send, as links.
    #[serde(default)]
    pub links: Vec<LinkIn>,
    #[serde(default, deserialize_with = "opt_snowflake")]
    pub reply_to: Option<u64>,
    /// Not with files: Signal's Android app would hide them.
    #[serde(default)]
    pub card: Option<CardIn>,
    /// Its stickers. In `content` each is a line in words as well
    /// (`guild_core::bridge::sticker_words`), for those we can't send.
    #[serde(default)]
    pub stickers: Vec<StickerRef>,
    #[serde(default)]
    pub private: Option<bool>,
}

/// A sticker on a post: any of Discord's.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct StickerRef {
    #[serde(deserialize_with = "snowflake")]
    pub id: u64,
    pub name: String,
    /// Another guild's picture, a file as a post's are: it goes with the post
    /// if it isn't a sticker here.
    #[serde(default)]
    pub path: Option<String>,
}

/// `edit`: its text, and its card, are now this.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Edit {
    #[serde(deserialize_with = "snowflake")]
    pub id: u64,
    pub author: Author,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub links: Vec<LinkIn>,
    /// All of its files, for a copied message: those it hasn't got keep
    /// their links.
    #[serde(default)]
    pub files: Vec<FileRef>,
    /// What card it has now; none if it has none.
    #[serde(default)]
    pub card: Option<CardIn>,
    /// The text with what the card says in it, for a copied message, which
    /// takes none.
    #[serde(default)]
    pub in_words: Option<String>,
    /// As in a [`Post`].
    #[serde(default)]
    pub stickers: Vec<StickerRef>,
    #[serde(default)]
    pub private: Option<bool>,
}

/// `delete`, `react`, and `reactions`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Target {
    #[serde(deserialize_with = "snowflake")]
    pub id: u64,
    /// `react`: the emoji (a guild emoji as `<:name:id>`), who, and
    /// whether they took it back.
    #[serde(default)]
    pub emoji: String,
    #[serde(default, deserialize_with = "snowflake")]
    pub user: u64,
    #[serde(default)]
    pub remove: bool,
    /// `react`: the real emoji to take for a custom one that has no picture
    /// here. An older Fletcher asks again with that by itself.
    #[serde(default)]
    pub near: Option<String>,
}

/// `persona`: the picture for an author (a local file, ≤ 1 MB).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Persona {
    #[serde(deserialize_with = "snowflake")]
    pub guild: u64,
    pub author: Author,
    pub path: String,
}

/// One copied message.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct HistoryItem {
    #[serde(deserialize_with = "snowflake")]
    pub id: u64,
    pub author: Author,
    #[serde(default)]
    pub content: String,
    /// When it was posted (ms); its id's time if missing.
    #[serde(default)]
    pub at: Option<u64>,
    /// Its files, given with `file` before this (those that could be).
    #[serde(default)]
    pub files: Vec<FileRef>,
    /// Files as links, from a Fletcher that doesn't give them.
    #[serde(default)]
    pub links: Vec<LinkIn>,
    #[serde(default, deserialize_with = "opt_snowflake")]
    pub reply_to: Option<u64>,
    #[serde(default)]
    pub edited: bool,
}

/// `history`: a batch of a channel's (or one of its threads') past,
/// oldest first. `done` once the channel and its threads are all in.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct History {
    #[serde(deserialize_with = "snowflake")]
    pub channel: u64,
    #[serde(default)]
    pub thread: Option<ThreadRef>,
    #[serde(default)]
    pub items: Vec<HistoryItem>,
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub private: Option<bool>,
}

/// `unmirror`: stop bridging these channels, or (none given) the guild.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Unmirror {
    #[serde(deserialize_with = "snowflake")]
    pub guild: u64,
    #[serde(default)]
    pub channels: Vec<Snowflake>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct Snowflake(#[serde(deserialize_with = "snowflake")] pub u64);

/// One of a guild's custom emoji (`emoji_sync`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct EmojiIn {
    #[serde(deserialize_with = "snowflake")]
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub animated: bool,
    /// False once the guild lost the boost it needed: Discord keeps it,
    /// but nobody can use it, so it's left out.
    #[serde(default = "yes")]
    pub available: bool,
    #[serde(flatten)]
    pub picture: Picture,
    /// The real emoji official Signal shows in its place; guessed from
    /// the name if not given.
    #[serde(default)]
    pub fallback: Option<String>,
}

/// One of a guild's stickers (`emoji_sync`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct StickerIn {
    #[serde(deserialize_with = "snowflake")]
    pub id: u64,
    pub name: String,
    /// Discord's `tags`: the emoji it stands for, or its name.
    #[serde(default)]
    pub emoji: String,
    /// "png", "apng", "gif" or "lottie" (which Signal can't show).
    #[serde(default)]
    pub format: String,
    #[serde(default = "yes")]
    pub available: bool,
    #[serde(flatten)]
    pub picture: Picture,
}

/// A picture, needed only for an id the bridge hasn't placed yet (Discord
/// never changes an emoji's or sticker's picture; a new one is a new id):
/// a file Fletcher wrote (left for it to delete), or base64.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Picture {
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub image: Option<String>,
}

fn yes() -> bool {
    true
}

/// `emoji_sync`: the guild's emoji and stickers, all of them. A list left
/// out is left as it is, so each can follow its own Discord event.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct EmojiSync {
    #[serde(deserialize_with = "snowflake")]
    pub guild: u64,
    #[serde(default)]
    pub emoji: Option<Vec<EmojiIn>>,
    #[serde(default)]
    pub stickers: Option<Vec<StickerIn>>,
    /// And other guilds' that came up in its messages, all that are wanted,
    /// the last used first; by itself, without the other two.
    #[serde(default)]
    pub guests: Option<Vec<GuestIn>>,
}

/// An emoji or a sticker of another guild (`emoji_sync`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct GuestIn {
    #[serde(deserialize_with = "snowflake")]
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub sticker: bool,
    #[serde(default)]
    pub animated: bool,
    #[serde(default)]
    pub fallback: Option<String>,
    #[serde(flatten)]
    pub picture: Picture,
}

/// A file from Signal, written for Fletcher to upload (and then delete).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct FileOut {
    pub path: String,
    pub filename: String,
    pub content_type: String,
    pub size: u64,
}

pub fn id_str(id: u64) -> String {
    id.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lines_both_ways() {
        assert_eq!(
            parse_line(r#"{"id": 3, "op": "status"}"#).unwrap(),
            Line::Request { id: Some(3), op: "status".into(), data: json!({}) }
        );
        assert_eq!(parse_line(r#"{"op": "post", "data": {"a": 1}}"#).unwrap(), Line::Request { id: None, op: "post".into(), data: json!({"a": 1}) });
        assert_eq!(parse_line(r#"{"re": 9, "ok": {"id": "12"}}"#).unwrap(), Line::Answer { re: 9, result: Ok(json!({"id": "12"})) });
        assert_eq!(parse_line(r#"{"re": 9, "err": "Forbidden: 403"}"#).unwrap(), Line::Answer { re: 9, result: Err("Forbidden: 403".into()) });
        assert_eq!(parse_line(r#"{"re": 9, "ok": null, "err": null}"#).unwrap(), Line::Answer { re: 9, result: Ok(Value::Null) });
        for bad in ["", "nope", "[1]", r#"{"data": {}}"#, r#"{"id": "x", "op": "a"}"#, r#"{"re": "x"}"#] {
            assert!(parse_line(bad).is_err(), "{bad:?}");
        }
        let back = parse_line(&request(Some(4), "message", json!({"content": "hi"}))).unwrap();
        assert_eq!(back, Line::Request { id: Some(4), op: "message".into(), data: json!({"content": "hi"}) });
        assert_eq!(parse_line(&answer(4, Err("no".into()))).unwrap(), Line::Answer { re: 4, result: Err("no".into()) });
    }

    #[test]
    fn requests_parse() {
        // Snowflakes beyond 2^53 survive, as numbers or strings.
        let p: Post = serde_json::from_value(json!({
            "channel": 1234567890123456789u64, "id": "1234567890123456790",
            "author": {"id": 42, "name": "Dee", "avatar": "a_ff"},
            "content": "hi", "reply_to": "1234567890123456700",
            "thread": {"id": 77, "name": "Plans"}, "files": [{"path": "/tmp/x.png"}]
        }))
        .unwrap();
        assert_eq!((p.channel, p.id, p.reply_to), (1234567890123456789, 1234567890123456790, Some(1234567890123456700)));
        assert_eq!((p.author.name.as_str(), p.author.avatar.as_deref(), p.thread.unwrap().id), ("Dee", Some("a_ff"), 77));
        let m: Mirror = serde_json::from_value(json!({
            "guild": {"id": "1", "name": "G"},
            "categories": [{"id": 2, "name": "Text", "position": 0}],
            "channels": [{"id": 3, "name": "general", "category": 2}, {"id": 4, "name": "news", "kind": "news", "category": null, "private": true}]
        }))
        .unwrap();
        assert_eq!((m.channels[0].kind.as_str(), m.channels[0].category, m.channels[1].category, m.channels[1].private), ("text", Some(2), None, true));
        assert_eq!((m.attach.as_deref(), m.create, m.channels[0].target.as_deref()), (None, true, None), "a server of its own, as before");
        let a: Mirror = serde_json::from_value(json!({"guild": {"id": 1, "name": "G"}, "attach": "Lantern Hall", "create": false, "channels": [{"id": 3, "name": "lobby", "target": "Town Square"}]})).unwrap();
        assert_eq!((a.attach.as_deref(), a.create, a.channels[0].target.as_deref()), (Some("Lantern Hall"), false, Some("Town Square")));
        let h: History = serde_json::from_value(json!({"channel": 3, "items": [{"id": 5, "author": {"name": "Eve"}, "content": "x", "links": [{"filename": "a.pdf", "size": 9, "url": "https://x/a.pdf"}]}], "done": false})).unwrap();
        assert_eq!((h.items[0].author.id, h.items[0].at, h.items[0].links[0].size), (0, None, 9));
        let e: EmojiSync = serde_json::from_value(json!({
            "guild": "1",
            "emoji": [{"id": "1234567890123456789", "name": "Pog", "path": "/x/1.png"}, {"id": 2, "name": "dance", "animated": true, "available": false, "image": "iVBO", "fallback": "💃"}]
        }))
        .unwrap();
        let list = e.emoji.unwrap();
        assert_eq!((list[0].id, list[0].available, list[0].picture.path.as_deref(), e.stickers), (1234567890123456789, true, Some("/x/1.png"), None));
        assert_eq!((list[1].animated, list[1].available, list[1].picture.image.as_deref(), list[1].fallback.as_deref()), (true, false, Some("iVBO"), Some("💃")));
        let u: Unmirror = serde_json::from_value(json!({"guild": 1, "channels": ["3", 4]})).unwrap();
        assert_eq!(u.channels, [Snowflake(3), Snowflake(4)]);
        assert!(serde_json::from_value::<Post>(json!({"channel": "x", "id": 1, "author": {"name": "a"}})).is_err());
        assert!(serde_json::from_value::<Post>(json!({"channel": -1, "id": 1, "author": {"name": "a"}})).is_err());
        // 2015-01-01 is Discord's epoch.
        assert_eq!(snowflake_ms(0), 1_420_070_400_000);
        assert_eq!(snowflake_ms(175928847299117063), 1_462_015_105_796);
    }
}
