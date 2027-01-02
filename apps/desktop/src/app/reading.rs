//! When the open chat is read (DESIGN.md, Navigation: When a chat is read),
//! and coming to a chat from outside (docs/design/notifications.md, What a
//! tap opens). Core has the rule and the setting
//! (`engine/read_at_newest.rs`); here it hears where the list is.

use super::*;
use guild_core::client::OpenRead;

/// The open chat waiting for its newest message to be read (in `Jumps`: a
/// chat opened starts afresh).
#[derive(Default)]
pub(super) struct Waiting {
    /// Core said it waits.
    on: bool,
    /// Frames until the list is where it was last sent.
    placing: u8,
    /// It has been above its newest message since it opened.
    away: bool,
}

impl GuildApp {
    /// The open chat's messages show: read them. Not while the window isn't
    /// in front, or under the map: the chat isn't seen then, so what comes
    /// stays unread, without read receipts, and notifies, as on the phone.
    pub(super) fn read_shown(&mut self) {
        let Some(g) = self.selected_gid().filter(|_| self.chat_in_sight()) else { return };
        self.jumps.waiting.on = self.client.read_open(&g, false) == OpenRead::Waits;
    }

    /// While drawing, with the list as the last frame left it (`moved`:
    /// about to be sent somewhere, which shows a frame later): a chat that
    /// waits is read once its newest message is in view.
    pub(super) fn read_at_newest(&mut self, moved: bool, window: &mut Window, cx: &mut Context<Self>) {
        let w = &mut self.jumps.waiting;
        if !w.on {
            return;
        }
        if moved {
            w.placing = 2;
        }
        if w.placing > 0 {
            w.placing -= 1;
            cx.on_next_frame(window, |_, _, cx| cx.notify());
            return;
        }
        if !self.is_at_bottom() {
            self.jumps.waiting.away = true;
            return;
        }
        let Some(g) = self.selected_gid().filter(|_| self.chat_in_sight()) else { return };
        self.jumps.waiting.on = false;
        // Scrolled there: the bar has nothing left to offer.
        if self.client.read_open(&g, true) == OpenRead::Read && self.jumps.waiting.away {
            if let Some(v) = self.jumps.visit.as_mut() {
                v.dismissed = true;
            }
        }
    }

    /// The chat is in sight again (the window in front, the map left):
    /// what came meanwhile is read, its NEW line taken first. At the newest
    /// the list goes to that line; scrolled up it stays. `to_line`: its
    /// notification was clicked, which goes there anyway.
    pub(super) fn back_in_sight(&mut self, to_line: bool, cx: &mut Context<Self>) {
        let (Some(g), Some(group)) = (self.selected_gid(), self.selected_group.clone()) else { return };
        let at_newest = self.is_at_bottom();
        let mut fresh = false;
        if let Some(marker) = self.client.back_to_chat(&g) {
            let same = self.jumps.visit.take().filter(|v| v.group == group && v.marker.author == marker.author && v.marker.sent_at == marker.sent_at);
            fresh = same.is_none();
            // Scrolled up, what's read there stays, and the line is on the
            // way down.
            if at_newest || to_line {
                self.reach(marker.depth, marker.sent_at);
            }
            self.jumps.visit = Some(unread::Visit { group, marker, dismissed: same.is_some_and(|v| v.dismissed) });
        }
        if fresh {
            self.reload_messages();
        } else {
            self.read_shown();
        }
        // Unless something else was asked for (a chat just opened).
        let line = self.new_line_at().map(|ix| unread::Want::Item(self.item_of(ix)));
        if to_line {
            self.jumps.want = Some(line.unwrap_or(unread::Want::Bottom));
        } else if fresh && at_newest && line.is_some() {
            self.jumps.want = line;
        }
        self.notification_seen(cx);
        cx.notify();
    }

    /// A notification was clicked, ours or the system's: what it's for,
    /// with what was open over the chat closed (it had opened out of sight
    /// under a picture). Dialogs stay: the chat shows around them, and
    /// they may hold words.
    pub(super) fn arrive(&mut self, tag: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_viewer(cx);
        self.close_stories(cx);
        self.close_switcher(window, cx);
        self.nav.inbox = None;
        self.viewing.emoji = None;
        self.call.view = None;
        self.open_notified(tag, cx);
        let Some(group) = guild_core::notify_fold::tag_chat(tag).filter(|g| self.selected_group.as_deref() == Some(*g)) else { return };
        let Ok(group) = group_id(group) else { return };
        // Reactions to a message of ours: to that one.
        let ours = guild_core::notify_fold::tag_message(tag).map(|(_, at)| at);
        // It, or the chat's newest message, may be in a thread, which the
        // chat doesn't show.
        let Some(t) = self.client.notified_thread(&group, ours) else {
            if let Some(sent_at) = ours {
                self.jump_to(&MessageRef { group, author: self.client.me(), sent_at }, cx);
            }
            return;
        };
        self.open_thread(t.thread, window, cx);
        self.show_in_thread(MessageRef { group, author: Aci(t.author), sent_at: t.sent_at }, window, cx);
    }

    /// The thread just opened, at one of its messages, flashed. Opening it
    /// scrolls it to its end this frame; the message is lined up after that.
    pub(super) fn show_in_thread(&mut self, target: MessageRef, window: &mut Window, cx: &mut Context<Self>) {
        cx.on_next_frame(window, move |this, _, cx| {
            let found = this.thread.as_ref().map(|t| unread::find_quote(&t.messages, &target.author.0, target.sent_at));
            match (found, this.thread.as_ref()) {
                (Some(unread::QuoteJump::Here(i)), Some(t)) => {
                    t.scroll.scroll_to_top_of_item(unread::thread_item(i));
                    t.hold.to(&target.author.0, target.sent_at);
                    this.flash = Some((target, Instant::now()));
                }
                _ => this.notify_error(guild_core::chat_pages::message::WORDS.not_in_thread.text(), cx),
            }
            cx.notify();
        });
        cx.notify();
    }

    fn set_read_at_newest(&mut self, on: bool, cx: &mut Context<Self>) {
        self.client.set_read_at_newest(on);
        self.read_shown();
        cx.notify();
    }
}

/// Privacy & Safety's switch for when a chat is read, in core's words.
pub fn settings_section(app: Entity<GuildApp>, on: bool) -> Div {
    let w = guild_core::chat_words::words();
    div()
        .flex()
        .flex_col()
        .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(guild_core::chat_pages::message::WORDS.reading.text()))
        .child(
            div()
                .pt_1()
                .pb_4()
                .flex()
                .items_start()
                .gap_4()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(div().text_color(t::text_strong()).words(w.read_at_newest.text()))
                        .child(div().text_sm().text_color(t::muted()).words(w.read_at_newest_note.text())),
                )
                .child(div().flex_none().debug_selector(|| "read-at-newest".into()).child(gpui_kit::component::switch::Switch::new("read-at-newest").accessibility_label(w.read_at_newest.text()).checked(on).on_click(move |on: &bool, _, cx| {
                    let on = *on;
                    app.update(cx, |a, cx| a.set_read_at_newest(on, cx));
                }))),
        )
}
