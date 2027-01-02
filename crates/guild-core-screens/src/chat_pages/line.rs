//! The phone's way to the pages' lines with a name or a number in them: by
//! the line's key, with its parts.

use super::{bots, calls, composer, emoji, gifs, group, home, location, map, media, message, posts, stickers, stories, voice};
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
    /// As spans, the name bold. `text`: what stands for their message
    /// (`MessageView::in_a_line`).
    Replying {
        name: String,
        #[serde(default)]
        text: String,
    },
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
    /// The phone in a 1:1 chat.
    Call { name: String },
    IsMuted { name: String },
    TheirScreen { name: String },
    StartingCall { members: usize },
    InCall { n: usize },
    InVoice { n: usize, short: bool },
    OnStage { speaking: usize, listening: usize },
    /// A voice channel nobody is in, or a stage.
    NoOneThere { stage: bool },
    /// The bar that leads back to a call, for a screen reader.
    BackToCall { call: String, status: String },
    StartedBy { name: String, site: String },
    CallNotJoined { why: String },
    CallNeedsMic { ios: bool },
    CallNeedsCamera { ios: bool },
    /// The button to the stories: how many have one you haven't seen.
    Stories { unseen: usize },
    /// Under a story; none for none.
    StoryReplies { n: usize },
    StoryTextBackground { now: String },
    StoryNotSent { why: String },
    StoryNotReplied { why: String },
    StoryNotReacted { why: String },
    StoryNotDeleted { why: String },
    MapVisit { when: String, minutes: Option<u64> },
    MapCounted { heading: String, n: usize },
    WhereWhileOpen { demo: bool },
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
            Line::Replying { name, text } => json!(composer::replying(name, text)),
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
            Line::Call { name } => json!(calls::call(name)),
            Line::IsMuted { name } => json!(calls::is_muted(name)),
            Line::TheirScreen { name } => json!(calls::their_screen(name)),
            Line::StartingCall { members } => json!(calls::starting(*members)),
            Line::InCall { n } => json!(calls::in_call(*n)),
            Line::InVoice { n, short: true } => json!(calls::in_voice_short(*n)),
            Line::InVoice { n, short: false } => json!(calls::in_voice(*n)),
            Line::OnStage { speaking, listening } => json!(calls::on_stage(*speaking, *listening)),
            Line::NoOneThere { stage } => json!(calls::empty(*stage)),
            Line::BackToCall { call, status } => json!(calls::back_to_it(call, status)),
            Line::StartedBy { name, site } => json!(calls::started_by(name, site)),
            Line::CallNotJoined { why } => json!(calls::not_joined(why)),
            Line::CallNeedsMic { ios } => json!(calls::needs_mic(*ios)),
            Line::CallNeedsCamera { ios } => json!(calls::needs_camera(*ios)),
            Line::Stories { unseen } => json!(stories::button(*unseen)),
            Line::StoryReplies { n } => json!(stories::replies(*n).unwrap_or_default()),
            Line::StoryTextBackground { now } => json!(stories::text_background(now)),
            Line::StoryNotSent { why } => json!(stories::not_sent(why)),
            Line::StoryNotReplied { why } => json!(stories::not_replied(why)),
            Line::StoryNotReacted { why } => json!(stories::not_reacted(why)),
            Line::StoryNotDeleted { why } => json!(stories::not_deleted(why)),
            Line::MapVisit { when, minutes } => json!(map::visit(when, *minutes)),
            Line::MapCounted { heading, n } => json!(map::counted(heading, *n)),
            Line::WhereWhileOpen { demo } => json!(location::while_open(*demo)),
        }
    }
}
