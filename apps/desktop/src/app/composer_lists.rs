//! The lists a composer opens as you type: "/" commands and what one takes
//! (slash.rs), "@" (mention.rs) and ":" (emoji_suggest.rs). The channel's
//! composer and the open thread's (or post's) both have them; one is typed
//! in at a time, so there's one of each list, and `lists_in_thread` says
//! whose they are.

use super::*;

impl GuildApp {
    /// The composer the lists are about.
    pub(super) fn list_box(&self) -> Entity<MessageBox> {
        self.thread.as_ref().filter(|_| self.lists_in_thread).map_or(&self.composer, |t| &t.composer).clone()
    }

    /// Something was typed in that composer: open, update or close them.
    pub(super) fn update_lists(&mut self, in_thread: bool, cx: &mut Context<Self>) {
        self.lists_in_thread = in_thread;
        self.update_slash(cx);
        self.update_mention(cx);
        self.update_emoji_popup(cx);
    }

    pub(super) fn close_lists(&mut self) {
        self.lists_in_thread = false;
        self.mention = None;
        self.slash = None;
        self.emoji_popup = None;
        self.command_hint = None;
    }

    /// Whether that composer has a list the keyboard moves in.
    pub(super) fn list_open(&self, in_thread: bool) -> bool {
        self.lists_in_thread == in_thread && (self.slash.is_some() || self.mention.is_some() || self.emoji_popup.is_some())
    }

    fn move_in_list(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.slash.is_some() {
            self.move_slash(delta, cx)
        } else if self.mention.is_some() {
            self.move_mention(delta, cx)
        } else {
            self.move_emoji(delta, cx)
        }
    }

    /// Enter or Tab: take the highlighted row. False if no list is open.
    pub(super) fn pick_in_list(&mut self, in_thread: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.list_open(in_thread) {
            return false;
        }
        if self.slash.is_some() {
            self.accept_slash(None, window, cx)
        } else if self.mention.is_some() {
            self.accept_mention(None, window, cx)
        } else {
            self.accept_emoji(None, window, cx)
        }
        true
    }

    /// Around a composer's box: while a list is open, arrows, Tab, Enter
    /// and Escape drive it instead of the text.
    pub(super) fn with_list_keys(&self, field: Div, in_thread: bool, cx: &mut Context<Self>) -> Div {
        let pick = move |this: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
            if this.pick_in_list(in_thread, w, cx) {
                cx.stop_propagation();
            }
        };
        let step = move |this: &mut Self, delta: isize, cx: &mut Context<Self>| {
            if this.list_open(in_thread) {
                this.move_in_list(delta, cx);
                cx.stop_propagation();
            }
        };
        field
            .capture_action(cx.listener(move |this, _: &MoveUp, _, cx| step(this, -1, cx)))
            .capture_action(cx.listener(move |this, _: &MoveDown, _, cx| step(this, 1, cx)))
            // Not Shift+Enter, which starts a line, nor an input method's.
            .capture_action(cx.listener(move |this, e: &Enter, w, cx| {
                if !e.shift && !this.list_box().read(cx).is_composing() {
                    pick(this, w, cx)
                }
            }))
            .capture_action(cx.listener(move |this, _: &IndentInline, w, cx| pick(this, w, cx)))
            .capture_action(cx.listener(move |this, _: &Escape, _, cx| {
                if this.list_open(in_thread) {
                    this.close_lists();
                    cx.notify();
                    cx.stop_propagation();
                }
            }))
    }

    /// The one to show above that composer: never two at a time.
    pub(super) fn render_lists(&mut self, in_thread: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.lists_in_thread != in_thread {
            return None;
        }
        self.render_slash_popup(cx).or_else(|| self.render_mention_popup(cx)).or_else(|| self.render_emoji_popup(cx)).or_else(|| self.render_command_hint(cx))
    }

    /// A command missing what it takes stays in the box, as on Discord,
    /// with core's words for what's missing.
    pub(super) fn command_unfinished(&mut self, text: &str, in_thread: bool, cx: &mut Context<Self>) -> bool {
        let Some(h) = self.selected_gid().and_then(|g| self.client.command_hint_at(&g, in_thread, text)).filter(|h| !h.hint.problem.is_empty()) else { return false };
        self.notify_error(format!("/{}: {}", h.name, h.hint.problem), cx);
        true
    }

    /// Type into the open thread's composer as if by hand (the shots do).
    #[allow(dead_code)]
    pub fn debug_type_in_thread(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.thread.as_ref() else { return };
        message_box::put(&t.composer.clone(), text.to_string(), window, cx);
        self.update_lists(true, cx);
    }
}
