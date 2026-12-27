//! App lock's turns, as the app takes them (docs/design/app-lock.md; the
//! lock itself is crate::app_lock). It goes on behind the lock, where
//! nothing of it is drawn: messages come in, what's being sent is sent, a
//! call goes on. But nobody sees it: nothing's read, and nothing plays.

use super::*;
use crate::app_lock::said;
use guild_core::calls::screen::{CallScreen, Names, Place, Press as Button};
use guild_core::calls::{Card, CallInput};
use guild_core::notify_buttons::{press, Press};

impl GuildApp {
    /// Follow the lock, from the start.
    pub(super) fn watch_lock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.behind_lock = crate::app_lock::locked();
        crate::app_lock::follow(window, cx, Self::lock_turned);
        if !self.behind_lock {
            // From a run that ended while it was locked, and no lock now.
            self.replies_back(window, cx);
        }
    }

    /// Unlocked: each reply that waited is in its own chat's box, whatever
    /// opens.
    fn replies_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (group, text) in self.client.take_replies() {
            self.draft_add(&group.to_base64(), &text, window, cx);
        }
    }

    fn lock_turned(&mut self, open: Option<crate::app_lock::Open>, say: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let was = std::mem::replace(&mut self.behind_lock, crate::app_lock::locked());
        let away = !self.window_active;
        self.window_active = in_front(window);
        if self.behind_lock && !was {
            // A view-once picture's one view ends; stories don't run on.
            let once = self.viewing.open.as_ref().is_some_and(|v| v.once());
            if once {
                self.close_viewer(cx);
            }
            if self.stories.open.is_some() {
                self.close_stories(cx);
            }
            self.hold_playing();
            self.voice_left(cx);
            // Like an event's reminder: it can't be changed quietly.
            super::map_toast::take_down(cx);
        }
        if self.behind_lock != was {
            // What's up says less now, or all of it again.
            self.on_notifications(vec![], cx);
            cx.notify();
        }
        if was && !self.behind_lock {
            self.replies_back(window, cx);
        }
        if let Some(open) = open {
            open(self, window, cx);
        }
        if was && !self.behind_lock && away && self.chat_in_sight() {
            self.back_in_sight(false, cx);
        }
        if let Some(say) = say {
            self.notify_error(say, cx);
        }
    }

    /// A notification, or one of its buttons, was pressed while it's
    /// locked: that waits. Ours have no buttons then; one from before it
    /// locked may.
    pub(super) fn pressed_locked(&mut self, resp: SystemNotificationResponse, window: &mut Window, cx: &mut Context<Self>) {
        let typed = notify::take_typed(&resp.tag);
        let to_write = |group: String| -> crate::app_lock::Open {
            Box::new(move |app, window, cx| {
                app.arrive(&group, window, cx);
                app.composer.update(cx, |s, cx| s.focus(window, cx));
            })
        };
        let open: crate::app_lock::Open = match press(&resp.tag, resp.action_id.as_deref(), typed) {
            // Not sent for whoever has the computer: it's in that chat's box
            // after, whatever is pressed next (`replies_back`).
            Press::Send { group, text } => {
                if let Ok(g) = group_id(&group) {
                    self.client.keep_reply(&g, &text);
                }
                to_write(group)
            }
            Press::MarkRead(_) => return,
            Press::Reply(group) => to_write(group),
            Press::Open(tag) => Box::new(move |app, window, cx| app.arrive(&tag, window, cx)),
        };
        crate::app_lock::hold(open, cx);
        cx.activate(true);
        window.activate_window();
    }

    /// The call on the lock: core's screen for it, as a phone's lock screen
    /// has. (No Speaker: a computer has the one.)
    pub fn lock_call(&self) -> Option<CallScreen> {
        let state = &self.call.state;
        let mut names = Names::default();
        let rings = state.ring_card();
        for who in state.direct.live.iter().map(|l| &l.peer).chain(rings.iter().map(|r| &r.from)) {
            names.people.insert(who.0.clone(), self.client.display_name(who));
        }
        for g in state.live.iter().map(|l| &l.group).chain(rings.iter().map(|r| &r.group)) {
            let (place, server, _) = self.call_place(g);
            names.places.insert(g.to_base64(), Place { place, server });
        }
        let mut s = state.call_screen(&names, false, guild_core::ids::now_ms())?;
        s.buttons.retain(|b| b.id != Button::Speaker);
        Some(s)
    }

    /// A button of [`lock_call`](Self::lock_call)'s.
    pub fn lock_press(&mut self, what: Button, cx: &mut Context<Self>) {
        let ring = (self.call.state.card() == Some(Card::Ring)).then(|| self.call.state.ring_card().map(|r| r.group.clone())).flatten();
        match (what, ring) {
            (Button::Decline, Some(group)) => self.group_input(CallInput::DeclineRing { group }, cx),
            // Joined where we are: its chat is behind the lock.
            (Button::Join, Some(group)) => self.join_group_call(group, cx),
            (Button::Accept, None) => self.accept_call(cx),
            (Button::Decline, None) => self.hang_up(cx),
            (Button::Mute, _) => self.group_input(CallInput::ToggleMute, cx),
            (Button::Hangup, _) if self.call.state.direct.live.as_ref().is_some_and(|l| l.ours()) => self.hang_up(cx),
            (Button::Hangup, _) => self.leave_group_call(cx),
            (Button::Speaker | Button::Join | Button::Accept, _) => {}
        }
    }

    /// The voice message or video playing is held where it is.
    fn hold_playing(&mut self) {
        if !self.playing.as_mut().is_none_or(|p| p.hold()) {
            self.playing = None;
        }
        if let Some(s) = self.playback.showing.as_ref() {
            s.player.pause();
        }
    }
}

/// The call, above the lock.
pub fn call_card(app: &Entity<GuildApp>, call: CallScreen) -> AnyElement {
    const RED: (u32, u32) = (0xda373c, 0xa12828);
    const GREEN: (u32, u32) = (0x248046, 0x1a6334);
    const GREY: (u32, u32) = (0x4e5058, 0x6d6f78);
    let buttons = call.buttons.into_iter().map(|b| {
        let (id, icon, (bg, hover)) = match b.id {
            Button::Decline => ("app-lock-decline", "phone-off", RED),
            Button::Hangup => ("app-lock-hangup", "phone-off", RED),
            Button::Accept => ("app-lock-accept", "phone", GREEN),
            Button::Join => ("app-lock-join", "phone", GREEN),
            Button::Mute if b.on => ("app-lock-mute", "mic-off", GREY),
            Button::Mute | Button::Speaker => ("app-lock-mute", "mic", GREY),
        };
        let (app, what) = (app.clone(), b.id);
        call_ui::answer_btn(id, icon, b.label, rgb(bg), rgb(hover))
            .debug_selector(move || id.into())
            .role(Role::Button)
            .aria_label(b.label)
            .on_click(move |_, _, cx| app.update(cx, |a, cx| a.lock_press(what, cx)))
    });
    div()
        .debug_selector(|| "app-lock-call".into())
        .w(px(320.))
        .p_6()
        .rounded(px(12.))
        .bg(t::menu())
        .border_1()
        .border_color(t::border())
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .child(said("app-lock-caller", call.title.clone()).text_xl().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(tw::line(&call.title, px(24.))))
        .child(said("app-lock-call-status", call.status.clone()).text_sm().text_color(if call.bad { t::danger_text() } else { t::muted() }).child(SharedString::from(call.status)))
        .child(div().pt_3().flex().gap_10().children(buttons))
        .into_any_element()
}

#[cfg(feature = "screenshot")]
impl GuildApp {
    pub fn debug_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<safety::UserSettings> {
        safety::open_user_settings(cx.entity(), window, cx)
    }
}

#[cfg(feature = "screenshot")]
impl safety::UserSettings {
    /// Down to App lock.
    pub fn debug_show_app_lock(&mut self, cx: &mut Context<Self>) {
        self.scroll.scroll_to_top_of_item(9);
        cx.notify();
    }
}
