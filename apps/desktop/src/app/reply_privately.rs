//! Replying privately: a group's message answered in our 1:1 chat with who
//! wrote it (docs/design/private-replies.md).

use super::*;
use guild_core::views::QuotedIn;

#[cfg(test)]
mod ui_tests;

impl GuildApp {
    /// In a message's right-click menu, where its `can_reply_privately` says.
    pub(super) fn reply_privately_row(&mut self, r: MessageRef, cx: &mut Context<Self>) -> AnyElement {
        moderation::menu_item("message-reply-privately", guild_core::chat_words::REPLY_PRIVATELY.text(), false)
            .debug_selector(|| "message-reply-privately".into())
            .on_click(cx.listener(move |this, _, w, cx| this.reply_privately(&r, w, cx)))
            .into_any_element()
    }

    /// Opens the chat with the author, answering `r` in its composer.
    fn reply_privately(&mut self, r: &MessageRef, window: &mut Window, cx: &mut Context<Self>) {
        self.copy_menu = None;
        let in_thread = self.thread.iter().flat_map(|t| &t.messages);
        let Some(m) = self.messages.iter().chain(in_thread).find(|m| m.sent_at == r.sent_at && m.author == r.author.0) else { return };
        let reply = Reply::to(r.clone(), m);
        self.open_dm(r.author.clone(), cx);
        // It may not have opened (said already).
        if self.selected_gid().and_then(|g| guild_core::ids::dm_peer(&g)).as_ref() != Some(&r.author) {
            return;
        }
        self.reply = Some(reply);
        self.composer.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    /// A private reply's quote was clicked: go to the original, in its chat.
    pub(super) fn jump_to_quoted_in(&mut self, from: &QuotedIn, author: String, sent_at: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(group) = group_id(&from.group) else { return };
        let target = self.client.row_of(&MessageRef { group, author: Aci(author), sent_at });
        self.go_to(from.server.clone(), from.group.clone(), from.thread.clone(), window, cx);
        if from.thread.is_none() {
            self.jump_to(&target, cx);
        }
    }

    /// The newest message with `body`, answered privately (the shots).
    #[allow(dead_code)]
    pub fn debug_reply_privately(&mut self, body: &str, window: &mut Window, cx: &mut Context<Self>) {
        let m = self.messages.iter().rev().find(|m| m.body.contains(body) && m.actions.can_reply_privately);
        if let Some(r) = m.and_then(|m| self.message_ref(m)) {
            self.reply_privately(&r, window, cx);
        }
    }
}

/// After a quoted name: the chat it's from, if it's another.
pub(super) fn from_chat(from: Option<&QuotedIn>) -> Option<Div> {
    from.map(|f| div().flex_none().max_w(px(220.)).text_color(t::faint()).debug_selector(|| "quote-from".into()).child(tw::line(&f.name, px(14.))))
}
