//! The number on the app's icon: the Mac's Dock, Android's launcher, the
//! iPhone's home screen (see DESIGN.md, The app badge). The desktop
//! counted it itself (its `dock_count`), and the phone had none; both read
//! it from here now, so it's the same number with the same rules.
//!
//! It's what the server rail badges: every unread message under Signal
//! (Home), leaving out muted and hidden chats, and mentions in servers,
//! muted or not, as Discord counts them. Android's launchers count what
//! the notifications say, so each chat's share ([`Engine::chat_badge`])
//! goes on its notification, and they add up to the whole.

use super::*;
use crate::views::ServerView;

/// The app's badge, from the rail's servers: Home's unread, and each
/// server's mentions.
pub fn count(servers: &[ServerView]) -> u32 {
    servers.iter().map(|s| if s.id == HOME { s.unread } else { s.mentions }).sum()
}

impl Engine {
    /// The badge, as [`count`] makes it of `servers_view`.
    pub fn app_badge(&self) -> u32 {
        count(&self.servers_view())
    }

    /// One chat's share of the badge: a Home chat's unread (none if it's
    /// muted or hidden), a server channel's mentions (where we're a
    /// member). They add up to [`Engine::app_badge`].
    pub fn chat_badge(&self, g: &GroupId) -> u32 {
        match self.locate(g) {
            Some((s, Some(_))) if s.manifest.is_member(&self.me) => self.mentions(g),
            Some(_) => 0,
            None if self.groups.contains_key(g) && !self.looks_like_control(g) && !self.app_group(g) && !self.is_muted(g) => self.unread(g),
            None => 0,
        }
    }
}
