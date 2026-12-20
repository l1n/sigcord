//! The emoji we use and our quick reactions (see DESIGN.md, Recent emoji
//! and quick reactions): counted as we react and send, kept in emoji.json
//! beside the data, never sent anywhere. The pickers' Frequently Used and
//! every quick-reaction row (a message's, a call's, a story's) ask here.

use super::*;
use crate::emoji_use::{EmojiUse, QuickReactions, RecentEmoji, Used};
use std::path::Path;

impl Client {
    /// The pickers' Frequently Used, best first, at most `limit`: standard
    /// emoji anywhere, and `in_server`'s own emoji there only, while it
    /// still has them.
    pub fn recent_emoji(&self, limit: usize, in_server: Option<&ServerId>) -> Vec<RecentEmoji> {
        let server = in_server.filter(|s| s.0 != crate::HOME);
        // The manifest only when some of its emoji were used (pickers ask
        // every frame they're open).
        let manifest = server.filter(|s| self.with_emoji_use(|u| u.has_server(s))).and_then(|s| self.manifest(s));
        self.with_emoji_use(|u| u.recent(limit, server, manifest.as_ref(), now_ms()))
    }

    /// The quick reactions: a message's long-press row and hover bar, the
    /// first of them for a double tap.
    pub fn quick_reactions(&self) -> Vec<String> {
        self.quick_reaction_info().emoji
    }

    /// The quick reactions and where they come from (Signal, chosen here,
    /// or Signal's defaults), for Customize Reactions.
    pub fn quick_reaction_info(&self) -> QuickReactions {
        let signal = self.signal_reactions();
        self.with_emoji_use(|u| u.quick(&signal))
    }

    /// Choose the quick reactions (six different emoji). Kept on this
    /// device only: our backends can read Signal's storage but never write
    /// it, so the phone keeps its own list, and a change there wins again.
    pub fn set_quick_reactions(&self, emoji: Vec<String>) -> CResult<()> {
        let signal = self.signal_reactions();
        self.with_emoji_use(|u| u.choose_quick(&emoji, &signal)).map_err(ClientError::Invalid)?;
        self.save_emoji_use()
    }

    /// Back to the account's quick reactions from Signal, or its defaults.
    pub fn reset_quick_reactions(&self) -> CResult<()> {
        self.with_emoji_use(|u| u.reset_quick());
        self.save_emoji_use()
    }

    /// A call's reaction bar: the quick reactions, less any that's a
    /// soundboard sound (that reaction would play it for everyone).
    pub fn call_reactions(&self) -> Vec<String> {
        let sounds: Vec<&str> = crate::soundboard::SOUNDS.iter().map(|s| s.emoji).collect();
        self.quick_reactions().into_iter().filter(|e| !sounds.contains(&e.as_str())).collect()
    }

    /// A reaction we added somewhere the core doesn't see it go (a story's,
    /// say), in `in_server` if it was in one. Messages' reactions count by
    /// themselves. One of the quick reactions doesn't count: Signal leaves
    /// those out of its recents, as they're a tap away already.
    pub fn note_reaction_used(&self, emoji: &ReactionEmoji, in_server: Option<&ServerId>) {
        if let ReactionEmoji::Unicode(s) = emoji {
            let base = crate::emoji_use::canonical(s);
            if base.is_some() && self.quick_reactions().iter().any(|q| crate::emoji_use::canonical(q) == base) {
                return;
            }
        }
        let server = in_server.filter(|s| s.0 != crate::HOME);
        if let Some(u) = Used::reaction(emoji, server) {
            self.note_used(&[u]);
        }
    }

    /// A reaction we added to a message.
    pub(super) fn note_reaction(&self, target: &MessageRef, emoji: &ReactionEmoji) {
        let server = self.server_of_group(&target.group);
        self.note_reaction_used(emoji, server.as_ref());
    }

    /// The emoji in a text we're sending (its body as it goes out).
    pub(super) fn note_text(&self, group: &GroupId, body: &str) {
        let server = self.server_of_group(group).filter(|s| s.0 != crate::HOME);
        let manifest = server.as_ref().and_then(|s| self.manifest(s));
        let uses = Used::in_text(body, server.as_ref(), manifest.as_ref());
        if !uses.is_empty() {
            self.note_used(&uses);
        }
    }

    fn note_used(&self, uses: &[Used]) {
        if self.with_emoji_use(|u| u.note(uses, now_ms())) {
            if let Err(e) = self.save_emoji_use() {
                tracing::warn!("recent emoji: {e}");
            }
        }
    }

    /// The account's quick reactions in Signal, as last read.
    fn signal_reactions(&self) -> Vec<String> {
        self.inner.engine.lock().unwrap().chat_organisation().preferred_reactions.clone()
    }

    /// No data folder (the demo, tests): kept in memory only.
    fn emoji_use_path(&self) -> Option<std::path::PathBuf> {
        self.inner.opts.data_dir.as_ref().map(|d| d.join("emoji.json"))
    }

    fn with_emoji_use<T>(&self, f: impl FnOnce(&mut EmojiUse) -> T) -> T {
        let mut u = self.inner.emoji_use.lock().unwrap();
        let state = u.get_or_insert_with(|| self.emoji_use_path().map(|p| read_emoji_use(&p)).unwrap_or_default());
        f(state)
    }

    fn save_emoji_use(&self) -> CResult<()> {
        let Some(path) = self.emoji_use_path() else { return Ok(()) };
        let body = self.with_emoji_use(|u| serde_json::to_vec(u).expect("emoji use to json"));
        let io = |e: std::io::Error| ClientError::Io(e.to_string());
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, body).map_err(io)?;
        std::fs::rename(&tmp, &path).map_err(io)
    }
}

fn read_emoji_use(path: &Path) -> EmojiUse {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
