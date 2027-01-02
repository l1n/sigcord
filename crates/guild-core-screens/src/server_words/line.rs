//! The lines with a name or a number in them, as the phone asks for them
//! (`sg_pure`'s `server_line`): each is a function of its page's, which
//! the computer calls.

use super::{automod, channel, commands, discovery, emoji, follows, invites, onboarding, overview, people, reports, roles, rules, webhooks};
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "line", rename_all = "snake_case")]
pub enum Line {
    // Discover.
    Listed { server: String, channel: String, vanity: Option<String> },
    AppListed { added: Vec<String>, server: String, channel: String },
    Activity { name: String },
    AddTo { server: String },
    AskedToJoin { server: String },
    AppAsked { app: String, server: String },
    AppAdded { app: String },
    AppRemoved { app: String },
    AppNotAdded { app: String, why: String },
    TagsHeading { n: usize },
    WithVanity { name: String },
    Posted { server: String, channel: String },
    NothingListed { apps: bool, searching: bool },

    // Invites.
    MadeBy { name: String },
    VanitySaved { name: String },
    VanityOn { name: String, host: String },
    JoinHint,
    JoinExamples,
    JoinButton { server: bool, approval: bool },
    JoinedNotice { server: String },
    RequestsNote,
    NoRequests { mode: String },
    WasLetIn { name: String },
    WasTurnedDown { name: String },
    ShareText { server: Option<String>, link: String },

    // Server settings.
    Questions { n: usize },
    Waiting { n: usize },
    SlowmodeNote { secs: u64 },
    DirectorySet { name: String, on: bool },
    RoleLine { n: usize, editable: bool },
    MentionNote,
    EmojiHeading { n: usize },
    EmojiTaken { name: String },
    EmojiUnusable { why: String },
    PackLine { holds_emoji: bool, id: String },
    NotAPack,
    CommandsRemoved { name: String },
    ListSize { words: usize },
    OwnerActs { name: String },
    NthRule { n: usize },
    RulesIntro,
    WebhooksIntro { hosted: bool },
    ViewHost { name: String },

    // Onboarding.
    RequiredNote { n: usize },
    QuestionsOf { have: usize, most: usize },
    AnswersHeading { n: usize },
    Pick { multiple: bool, required: bool },
    PickNow { multiple: bool, required: bool },
    Step { n: usize, total: usize },
    WhatFor { server: String },
    Welcome { server: String },
    OnboardingBar { server: String },

    // Following, reports, and members.
    FollowTitle { channel: String },
    FollowAbout { channel: String },
    FollowInto { target: String, mine: bool, by: String },
    ReportWhat { name: String, channel: Option<String> },
    ReportedBy { name: String },
    ReportedFiles { n: usize },
    ReportNote { text: String },
    TimeOutTitle { name: String },
}

impl Line {
    /// A line, or a few under names of their own.
    pub fn said(&self) -> serde_json::Value {
        use serde_json::json;
        match self {
            Line::Listed { server, channel, vanity } => json!(discovery::listed(server, channel, vanity.as_deref())),
            Line::AppListed { added, server, channel } => json!(discovery::app_listed(added, server, channel)),
            Line::Activity { name } => json!(discovery::activity(name)),
            Line::AddTo { server } => json!(discovery::add_to(server)),
            Line::AskedToJoin { server } => json!(discovery::asked_to_join(server)),
            Line::AppAsked { app, server } => json!(discovery::app_asked(app, server)),
            Line::AppAdded { app } => json!(discovery::app_added(app)),
            Line::AppRemoved { app } => json!(discovery::app_removed(app)),
            Line::AppNotAdded { app, why } => json!(discovery::app_not_added(app, why)),
            Line::TagsHeading { n } => json!(discovery::tags_heading(*n)),
            Line::WithVanity { name } => json!(discovery::with_vanity(name)),
            Line::Posted { server, channel } => json!(discovery::posted(server, channel)),
            Line::NothingListed { apps, searching } => json!(discovery::empty(*apps, *searching)),

            Line::MadeBy { name } => json!(invites::made_by(name)),
            Line::VanitySaved { name } => json!(invites::vanity_saved(name)),
            Line::VanityOn { name, host } => json!(invites::vanity_on(name, host)),
            Line::JoinHint => json!(invites::join_hint()),
            Line::JoinExamples => json!(invites::join_examples()),
            Line::JoinButton { server, approval } => json!(invites::join_button(*server, *approval)),
            Line::JoinedNotice { server } => json!(invites::joined_notice(server)),
            Line::RequestsNote => json!(invites::requests_note()),
            Line::NoRequests { mode } => json!(invites::no_requests(mode)),
            Line::WasLetIn { name } => json!(invites::was_let_in(name)),
            Line::WasTurnedDown { name } => json!(invites::was_turned_down(name)),
            Line::ShareText { server, link } => json!(invites::share_text(server.as_deref(), link)),

            Line::Questions { n } => json!(overview::questions(*n)),
            Line::Waiting { n } => json!(overview::waiting(*n)),
            Line::SlowmodeNote { secs } => json!(channel::slowmode(*secs)),
            Line::DirectorySet { name, on } => json!(channel::directory_set(name, *on)),
            Line::RoleLine { n, editable } => json!(roles::line(*n, *editable)),
            Line::MentionNote => json!(roles::mention_note()),
            Line::EmojiHeading { n } => json!(emoji::heading(*n)),
            Line::EmojiTaken { name } => json!(emoji::taken(name)),
            Line::EmojiUnusable { why } => json!(emoji::unusable(why)),
            Line::PackLine { holds_emoji, id } => json!(emoji::pack_line(*holds_emoji, id)),
            Line::CommandsRemoved { name } => json!(commands::removed(name)),
            Line::NotAPack => json!(emoji::not_a_pack()),
            Line::ListSize { words } => json!(automod::list_size(*words)),
            Line::OwnerActs { name } => json!(automod::owner_acts(name)),
            Line::NthRule { n } => json!(rules::nth(*n)),
            Line::RulesIntro => json!(rules::intro_and_none()),
            Line::WebhooksIntro { hosted } => json!(webhooks::intro(*hosted)),
            Line::ViewHost { name } => json!(webhooks::view_host(name)),

            Line::RequiredNote { n } => json!(onboarding::required_note(*n)),
            Line::QuestionsOf { have, most } => json!(onboarding::questions_of(*have, *most)),
            Line::AnswersHeading { n } => json!(onboarding::answers_heading(*n)),
            Line::Pick { multiple, required } => json!(onboarding::pick(*multiple, *required)),
            Line::PickNow { multiple, required } => json!(onboarding::pick_now(*multiple, *required)),
            Line::Step { n, total } => json!(onboarding::step(*n, *total)),
            Line::WhatFor { server } => json!(onboarding::what_for(server)),
            Line::Welcome { server } => json!(onboarding::welcome(server)),
            Line::OnboardingBar { server } => json!(onboarding::bar_text(server)),

            Line::FollowTitle { channel } => json!(follows::title(channel)),
            Line::FollowAbout { channel } => json!(follows::about(channel)),
            Line::FollowInto { target, mine, by } => json!(follows::into(target, *mine, by)),
            Line::ReportWhat { name, channel } => json!(reports::what(name, channel.as_deref())),
            Line::ReportedBy { name } => json!(reports::by(name)),
            Line::ReportedFiles { n } => json!(reports::files(*n)),
            Line::ReportNote { text } => json!(reports::note(text)),
            Line::TimeOutTitle { name } => json!(people::time_out_title(name)),
        }
    }
}
