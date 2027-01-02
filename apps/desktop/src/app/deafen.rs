//! Discord's Deafen in calls (the headphones by Mute, or Ctrl/⌘+Shift+D):
//! nothing of the call is heard, the soundboard included, and our
//! microphone goes off too; undeafening gives it back as it was. Core
//! keeps both for the call we're in (`MuteState`, in its call state), and
//! the engine is told what changed. Only an engine that can silence a call has the button:
//! both of ours can (the demo's, and Signal calls' through our patched
//! RingRTC in third_party/ringrtc).
//!
//! Signal's calls carry no "deafened" for the others to see, so only we
//! see the crossed-out headphones by our name.

use super::*;
use guild_core::calls::MuteState;
use guild_core::chat_pages::calls::WORDS;

/// The Deafen button: its icon and what it says.
pub(super) fn deafen_look(deafened: bool) -> (&'static str, &'static str) {
    if deafened {
        ("headphone-off", WORDS.undeafen.text())
    } else {
        ("headphones", WORDS.deafen.text())
    }
}

impl GuildApp {
    /// Our Mute and Deafen in the call we're in: a 1:1 call once placed or
    /// answered, else a group's (both core's: `group_input`).
    pub(super) fn our_mute(&self) -> Option<MuteState> {
        match self.call.state.direct.live.as_ref() {
            Some(l) if l.ours() => Some(l.mute),
            _ => self.call.state.live.as_ref().map(|l| l.mute),
        }
    }

    /// We're deafened in the call we're in.
    pub(super) fn deafened(&self) -> bool {
        self.our_mute().is_some_and(|m| m.deafened())
    }

    /// The engine can silence a call, so Deafen shows.
    pub(super) fn can_deafen(&self) -> bool {
        self.call.engine.as_ref().is_some_and(|e| e.can_deafen())
    }

    /// Deafen or undeafen (the button, or the key): core gives it to the
    /// call that's ours, and the engine hears what changed.
    pub(super) fn toggle_deafen(&mut self, cx: &mut Context<Self>) {
        if self.our_mute().is_none() || !self.can_deafen() {
            return;
        }
        self.group_input(guild_core::calls::CallInput::ToggleDeafen, cx);
    }

    /// Deafen or undeafen (the shots do).
    #[allow(dead_code)]
    pub fn debug_deafen(&mut self, cx: &mut Context<Self>) {
        self.toggle_deafen(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui's glob exports its own `test`; we want Rust's.
    use core::prelude::v1::test;

    #[test]
    fn the_button_shows_what_a_press_does() {
        assert_eq!(deafen_look(false), ("headphones", "Deafen"));
        assert_eq!(deafen_look(true), ("headphone-off", "Undeafen"));
    }
}
