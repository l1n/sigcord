//! The phone's way to the pages' lines with a name or a number in them: by
//! the line's key, with its parts.

use super::{bots, composer, emoji, gifs, group, home, media, message, posts, stickers, voice};
use crate::emoji_use::QuickSource;
use crate::lang;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "line", rename_all = "snake_case")]
pub enum Line {
    /// Add People's title.
    AddPeople { group: String },
    AddPack { server: String },
    PackAdded { pack: String, server: String },
    /// What's in a pack, and whose it is.
    StickerPack { count: usize, author: String },
    /// By the emoji it stands for, for a screen reader.
    Sticker { emoji: String },
    /// What a custom emoji is: `server`, if it's one of ours.
    CustomEmoji { server: Option<String> },
    /// Where the phone's quick reactions are from.
    QuickNote { source: QuickSource },
    /// The way to a GIPHY key, over its box.
    GifKeyAbout,
    GifPrivacy,
    Gif { title: String },
    SaveFile { file: String },
    ShareFile { file: String },
    Picture { name: String },
    Video { name: String, length: Option<String> },
    Nth { at: usize, of: usize },
    NotSaved { file: String, why: String },
    Files { n: usize },
    NotOpened { link: String },
    NamedThere { name: String },
    /// As spans, the name bold.
    Replying { name: String },
    NotPasted { why: Option<String> },
    VoiceSized { size: String },
    VoiceSizedSaid { size: String },
    VoiceNotPlayed { why: String },
    VoiceNotRecorded { why: String },
    Disappearing { secs: u32 },
    Slowmode { secs: u32 },
    Commands { typed: String },
    GoesTo { app: String },
    /// As spans, the option's name bold.
    Option { name: String, kind: String, about: String },
    /// Why a command can't be sent yet.
    CommandProblem { command: String, problem: String },
    FormFrom { bot: String, server: String },
    FormIn { channel: String },
    /// An activity's card.
    Activity { app: String, site: String },
    UnderThread { channel: String, archived: bool },
}

impl Line {
    /// The words: a string, or for a line with bold names its spans.
    pub fn said(&self) -> Value {
        match self {
            Line::AddPeople { group: g } => json!(group::add_title(g)),
            Line::AddPack { server } => json!(stickers::add_title(server)),
            Line::PackAdded { pack, server } => json!(stickers::added(pack, server)),
            Line::StickerPack { count, author } => json!(crate::views::sticker_pack::summary(*count, author)),
            Line::Sticker { emoji } => json!(crate::spoken::sticker(emoji)),
            Line::CustomEmoji { server } => json!(emoji::about(server.as_deref())),
            Line::QuickNote { source } => json!(emoji::quick_note(*source, true)),
            Line::GifKeyAbout => json!(lang::Line::marked(&gifs::about()).plain()),
            Line::Gif { title } => json!(gifs::named(title)),
            Line::GifPrivacy => json!(gifs::privacy_whole()),
            Line::SaveFile { file } => json!(media::save(file)),
            Line::ShareFile { file } => json!(media::share(file)),
            Line::Picture { name } => json!(media::picture(name)),
            Line::Video { name, length } => json!(media::video(name, length.as_deref())),
            Line::Nth { at, of } => json!(media::nth(*at, *of)),
            Line::NotSaved { file, why } => json!(media::not_saved(file, why)),
            Line::Files { n } => json!(media::files(*n)),
            Line::NotOpened { link } => json!(message::not_opened(link)),
            Line::NamedThere { name } => json!(message::named_there(name)),
            Line::Replying { name } => json!(composer::replying(name)),
            Line::NotPasted { why } => json!(composer::not_pasted(why.as_deref())),
            Line::VoiceSized { size } => json!(voice::sized(size)),
            Line::VoiceSizedSaid { size } => json!(voice::sized_said(size)),
            Line::VoiceNotPlayed { why } => json!(voice::not_played(why)),
            Line::VoiceNotRecorded { why } => json!(voice::not_recorded(why)),
            Line::Disappearing { secs } => json!(home::disappearing_short(*secs)),
            Line::Slowmode { secs } => json!(home::slowmode_short(*secs)),
            Line::Commands { typed } => json!(bots::heading(typed)),
            Line::GoesTo { app } => json!(bots::goes_to(app)),
            Line::Option { name, kind, about } => json!(bots::option(name, kind, about)),
            Line::CommandProblem { command, problem } => json!(lang::because(&format!("/{command}"), problem)),
            Line::FormFrom { bot, server } => json!(bots::form_from(bot, server)),
            Line::FormIn { channel } => json!(bots::form_in(channel)),
            Line::Activity { app, site } => json!(bots::activity(app, site)),
            Line::UnderThread { channel, archived } => json!(posts::under_thread(channel, *archived)),
        }
    }
}
