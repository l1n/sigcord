//! Mark Unread on the computer (see DESIGN.md, Navigation: Mark Unread):
//! Discord's Alt+click on a message and its right-click menu's Mark
//! Unread, and Mark Unread in a channel's or chat's menu. Core decides
//! where each is offered (a message's and a chat's `can_mark_unread`),
//! moves the read position, and keeps the chat unread while it's open;
//! here the open chat's NEW line and bar are taken again so they start
//! at the message marked.

use super::*;

#[cfg(test)]
mod ui_tests;

impl GuildApp {
    /// Mark Unread on a message: it and what follows are unread again. In
    /// the open chat the NEW line and its bar move there, as Discord's do.
    pub(super) fn mark_unread_from(&mut self, r: &MessageRef, cx: &mut Context<Self>) {
        self.copy_menu = None;
        if let Err(e) = self.client.mark_unread(r) {
            self.notify_error(moderation::error_text(&e), cx);
            return;
        }
        if self.selected_gid() == Some(r.group) {
            self.retake_marker();
        }
        cx.notify();
    }

    /// The open chat's NEW line again, after Mark Unread moved its read
    /// position (as the one taken on opening, kept for the visit).
    fn retake_marker(&mut self) {
        let (Some(g), Some(group)) = (self.selected_gid(), self.selected_group.clone()) else { return };
        let Some(marker) = self.client.unread_marker(&g) else { return };
        // (While the newest aren't held, the message it's from is.)
        if !self.more_below() {
            self.held.limit = self.held.limit.max(marker.depth + unread::CONTEXT);
        }
        self.jumps.visit = Some(unread::Visit { group, marker, dismissed: false });
    }

    /// Mark Unread in a channel's or chat's menu.
    pub(super) fn mark_chat_unread(&mut self, group: &str, cx: &mut Context<Self>) {
        self.chan_menu = None;
        let done = group_id(group).map_err(|e| e.to_string()).and_then(|g| self.client.mark_chat_unread(&g).map_err(|e| moderation::error_text(&e)));
        if let Err(e) = done {
            self.notify_error(e, cx);
        }
        cx.notify();
    }

    /// The message menu's first row, where its `can_mark_unread` says.
    pub(super) fn mark_unread_row(&mut self, r: MessageRef, cx: &mut Context<Self>) -> AnyElement {
        moderation::menu_item("message-mark-unread", guild_core::app_words::MARK_UNREAD.text(), false)
            .debug_selector(|| "message-mark-unread".into())
            .on_click(cx.listener(move |this, _, _, cx| this.mark_unread_from(&r, cx)))
            .into_any_element()
    }

    /// A channel's or chat's menu: Mark Unread where Mark As Read isn't
    /// (its `can_mark_unread`).
    pub(super) fn chat_mark_unread_row(&mut self, group: String, cx: &mut Context<Self>) -> AnyElement {
        moderation::menu_item("chan-menu-unread", guild_core::app_words::MARK_UNREAD.text(), false)
            .debug_selector(|| "chan-menu-unread".into())
            .on_click(cx.listener(move |this, _, _, cx| this.mark_chat_unread(&group, cx)))
            .into_any_element()
    }

    /// Discord's Alt+click (⌥-click on a Mac) on a message: Mark Unread.
    pub(super) fn alt_click_marks_unread(&mut self, r: &MessageRef, ev: &MouseDownEvent, cx: &mut Context<Self>) -> bool {
        if ev.button != MouseButton::Left || !ev.modifiers.alt || ev.modifiers.platform || ev.modifiers.control || ev.modifiers.shift {
            return false;
        }
        self.mark_unread_from(r, cx);
        true
    }

    /// The shots: Alt+click on the newest message whose text has `body`.
    #[allow(dead_code)]
    pub fn debug_mark_unread(&mut self, body: &str, cx: &mut Context<Self>) {
        if let Some(r) = self.debug_message_ref(body) {
            self.mark_unread_from(&r, cx);
        }
    }

    /// The shots: the right-click menu of the newest message whose text
    /// has `body`.
    #[allow(dead_code)]
    pub fn debug_message_menu_of(&mut self, body: &str, at: Point<Pixels>, cx: &mut Context<Self>) {
        let m = self.messages.iter().rev().find(|m| m.body.contains(body)).map(|m| m.actions.can_mark_unread);
        if let (Some(r), Some(mark)) = (self.debug_message_ref(body), m) {
            self.open_message_menu(&r, mark, at, cx);
        }
    }

    /// The shots: Mark Unread in a channel's menu, by its name.
    #[allow(dead_code)]
    pub fn debug_mark_chat_unread(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(g) = self.debug_group_b64(name) {
            self.mark_chat_unread(&g, cx);
        }
    }

    fn debug_message_ref(&self, body: &str) -> Option<MessageRef> {
        let m = self.messages.iter().rev().find(|m| m.body.contains(body))?;
        Some(MessageRef { group: group_id(&m.group).ok()?, author: Aci(m.author.clone()), sent_at: m.sent_at })
    }
}
