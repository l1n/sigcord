//! Carries out what's typed in a composer that isn't a plain message:
//! Discord's `+:emoji:` and `s/old/new` (`crate::typed_shortcut`), then
//! "/" commands (slash_builtin.rs). Both apps send such text here, with
//! the message that was newest on screen as they did.

use super::{CResult, Client, ClientError, SlashOutcome};
use crate::control::ReactionEmoji;
use crate::emoji::complete::{suggest, Suggestion};
use crate::ids::{Aci, GroupId, MessageRef, ServerId};
use crate::typed_shortcut::{self as ts, Shortcut, Wanted};
use crate::views::MessageView;
use serde::Deserialize;

/// The newest row on screen when Send was pressed. The shortcuts act on
/// what the person saw, not on a message that arrived on the way here.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Seen {
    pub author: String,
    pub sent_at: u64,
    /// It already said it was deleted.
    #[serde(default)]
    pub deleted: bool,
}

impl From<&MessageView> for Seen {
    fn from(m: &MessageView) -> Seen {
        Seen { author: m.author.clone(), sent_at: m.sent_at, deleted: m.deleted }
    }
}

/// The composer something was typed in.
#[derive(Clone, Debug)]
pub struct TypedIn {
    pub group: GroupId,
    /// A thread's or post's composer: its server and id.
    pub thread: Option<(ServerId, String)>,
    /// None in an empty chat.
    pub seen: Option<Seen>,
}

impl Client {
    /// Send what's typed: a shortcut acts and posts nothing; a "/" command
    /// runs ([`Client::run_command`]); anything else goes as a message. A
    /// refusal means nothing was done, and the text stays.
    pub async fn run_typed(&self, at: &TypedIn, text: &str, reply_to: Option<&MessageRef>, confirmed: bool) -> CResult<SlashOutcome> {
        if reply_to.is_none() {
            match ts::parse(text) {
                Some(Shortcut::React(wanted)) => {
                    // No such emoji here: it goes as typed.
                    if let Some(emoji) = self.wanted_emoji(&at.group, wanted) {
                        self.react_to_newest(at, emoji).await?;
                        return Ok(SlashOutcome::Acted);
                    }
                }
                Some(Shortcut::Replace { old, new }) => {
                    self.edit_newest(at, &old, &new).await?;
                    return Ok(SlashOutcome::Acted);
                }
                None => {}
            }
        }
        match &at.thread {
            Some((server, id)) => {
                let (g, target) = self.thread_target(server, id, reply_to)?;
                self.run_command_at(&g, true, text, Some(&target), confirmed).await
            }
            None => self.run_command(&at.group, text, reply_to, confirmed).await,
        }
    }

    /// The composer's suggestions for `:query` in `group`: its server's own
    /// emoji first, then standard ones.
    pub fn emoji_suggestions(&self, group: &GroupId, query: &str, limit: usize) -> Vec<Suggestion> {
        let custom = self.server_of_group(group).map(|s| self.emoji(&s.0)).unwrap_or_default();
        suggest(query, &custom, limit)
    }

    /// By the rules a message's `:name:` goes by: the server's own first.
    fn wanted_emoji(&self, group: &GroupId, wanted: Wanted) -> Option<ReactionEmoji> {
        match wanted {
            Wanted::Emoji(e) => Some(ReactionEmoji::Unicode(e)),
            Wanted::Name(n) => {
                let ours = self.server_of_group(group).and_then(|s| self.manifest(&s)).is_some_and(|m| m.emoji_named(&n).is_some());
                if ours {
                    return Some(ReactionEmoji::Custom(n));
                }
                crate::emoji::unicode_shortcode(&n).map(|e| ReactionEmoji::Unicode(e.into()))
            }
        }
    }

    /// The composer's messages up to the newest one seen, oldest first.
    fn seen_messages(&self, at: &TypedIn) -> CResult<Vec<MessageView>> {
        let Some(seen) = &at.seen else { return Ok(vec![]) };
        let mut list = match &at.thread {
            Some((server, id)) => self.thread_messages(server, id),
            None => self.messages(&at.group, crate::limits::MESSAGE_PAGE, None),
        };
        let gone = || ClientError::Invalid(ts::GONE.into());
        let i = list.iter().rposition(|m| m.author == seen.author && m.sent_at == seen.sent_at).ok_or_else(gone)?;
        // Deleted since: the one before it isn't what they meant.
        if list[i].deleted && !seen.deleted {
            return Err(gone());
        }
        list.truncate(i + 1);
        // Discord shows no deleted messages; here their lines are passed over.
        list.retain(|m| !m.deleted);
        Ok(list)
    }

    async fn react_to_newest(&self, at: &TypedIn, emoji: ReactionEmoji) -> CResult<()> {
        let list = self.seen_messages(at)?;
        let m = list.last().ok_or_else(|| ClientError::Invalid(ts::NOTHING_TO_REACT_TO.into()))?;
        let target = MessageRef { group: at.group, author: Aci(m.author.clone()), sent_at: m.sent_at };
        if !m.actions.can_react {
            // Why the chat doesn't take one, if it's the chat.
            self.may_react(&target, true)?;
            return Err(ClientError::Invalid(ts::CANT_REACT.into()));
        }
        // One already there stays: this only ever adds.
        self.react(&target, emoji, true).await
    }

    async fn edit_newest(&self, at: &TypedIn, old: &str, new: &str) -> CResult<()> {
        let no = |why: String| Err(ClientError::Invalid(why.into()));
        let list = self.seen_messages(at)?;
        // A webhook's or followed post goes under our account but isn't ours.
        let Some(m) = list.iter().rev().find(|m| m.is_me && m.call.is_none() && m.webhook.is_none() && m.crosspost.is_none()) else {
            return no(ts::NOTHING_TO_EDIT.text().into());
        };
        let target = MessageRef { group: at.group, author: self.me(), sent_at: m.sent_at };
        self.not_yet_sent(&target)?;
        if !m.actions.can_edit {
            if self.inner.engine.lock().unwrap().in_archived_thread(&target) {
                return Err(ClientError::ThreadArchived);
            }
            return no(ts::CANT_EDIT.text().into());
        }
        let source = if m.source.is_empty() { &m.body } else { &m.source };
        // `:tada:` typed here is the 🎉 it became there.
        let manifest = self.server_of_group(&at.group).and_then(|s| self.manifest(&s));
        let expanded = crate::emoji::expand_shortcodes(old, manifest.as_ref());
        let Some(text) = ts::replace_first(source, old, new).or_else(|| ts::replace_first(source, &expanded, new)) else {
            return no(ts::not_in_it(old));
        };
        if text.trim().is_empty() {
            return no(ts::WOULD_BE_EMPTY.text().into());
        }
        if text.trim_end() == source.trim_end() {
            return Ok(());
        }
        self.edit_message(&at.group, target.sent_at, &text).await
    }
}
