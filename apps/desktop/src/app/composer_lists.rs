//! The lists a composer opens as you type: "/" commands and what one takes
//! (slash.rs), "@" (mention.rs) and ":" (emoji_suggest.rs). The channel's
//! composer, the open thread's (or post's), New Post's message and a
//! scheduled message being edited have them; one is typed in at a time, so
//! there's one of each list, and `lists_in` says whose they are.

use super::*;

/// Whose the open lists are.
#[derive(Clone, Default, PartialEq)]
pub(super) enum ListsIn {
    #[default]
    Chat,
    Thread,
    /// New Post's message, in its dialog (forum.rs): no "/" commands, as a
    /// post starts with a message.
    Post(WeakEntity<MessageBox>),
    /// A scheduled message being edited, in its dialog (scheduled.rs): no
    /// "/" commands either, which can't be scheduled. With the chat it's
    /// for, as Home lists every chat's.
    Scheduled(WeakEntity<MessageBox>, GroupId),
}

impl ListsIn {
    /// In a dialog: no "/" commands.
    fn dialog(&self) -> bool {
        matches!(self, ListsIn::Post(_) | ListsIn::Scheduled(..))
    }
}

impl GuildApp {
    /// The composer the lists are about.
    pub(super) fn list_box(&self) -> Entity<MessageBox> {
        match &self.lists_in {
            ListsIn::Chat => None,
            ListsIn::Thread => self.thread.as_ref().map(|t| t.composer.clone()),
            ListsIn::Post(b) | ListsIn::Scheduled(b, _) => b.upgrade(),
        }
        .unwrap_or_else(|| self.composer.clone())
    }

    /// The chat it writes in, whose people and emoji are offered.
    pub(super) fn list_chat(&self) -> Option<GroupId> {
        match &self.lists_in {
            ListsIn::Scheduled(_, g) => Some(*g),
            _ => self.selected_gid(),
        }
    }

    /// Something was typed in that composer: open, update or close them.
    pub(super) fn update_lists(&mut self, whose: ListsIn, cx: &mut Context<Self>) {
        if whose.dialog() {
            (self.slash, self.command_hint) = (None, None);
        }
        self.lists_in = whose;
        if !self.lists_in.dialog() {
            self.update_slash(cx);
        }
        self.update_mention(cx);
        self.update_emoji_popup(cx);
    }

    pub(super) fn close_lists(&mut self) {
        self.lists_in = ListsIn::Chat;
        self.mention = None;
        self.slash = None;
        self.emoji_popup = None;
        self.command_hint = None;
    }

    /// Whether that composer has a list the keyboard moves in.
    pub(super) fn list_open(&self, whose: &ListsIn) -> bool {
        self.lists_in == *whose && (self.slash.is_some() || self.mention.is_some() || self.emoji_popup.is_some())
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
    pub(super) fn pick_in_list(&mut self, whose: &ListsIn, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.list_open(whose) {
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
    pub(super) fn with_list_keys(&self, field: Div, whose: ListsIn, cx: &mut Context<Self>) -> Div {
        let of = whose.clone();
        let pick = move |this: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
            if this.pick_in_list(&of, w, cx) {
                cx.stop_propagation();
            }
        };
        let of = whose.clone();
        let step = move |this: &mut Self, delta: isize, cx: &mut Context<Self>| {
            if this.list_open(&of) {
                this.move_in_list(delta, cx);
                cx.stop_propagation();
            }
        };
        let (up, down, tab) = (step.clone(), step, pick.clone());
        field
            .capture_action(cx.listener(move |this, _: &MoveUp, _, cx| up(this, -1, cx)))
            .capture_action(cx.listener(move |this, _: &MoveDown, _, cx| down(this, 1, cx)))
            // Not Shift+Enter, which starts a line, nor an input method's.
            .capture_action(cx.listener(move |this, e: &Enter, w, cx| {
                if !e.shift && !this.list_box().read(cx).is_composing() {
                    pick(this, w, cx)
                }
            }))
            .capture_action(cx.listener(move |this, _: &IndentInline, w, cx| tab(this, w, cx)))
            .capture_action(cx.listener(move |this, _: &Escape, _, cx| {
                if this.list_open(&whose) {
                    this.close_lists();
                    cx.notify();
                    cx.stop_propagation();
                }
            }))
    }

    /// The one to show above that composer: never two at a time.
    pub(super) fn render_lists(&mut self, whose: &ListsIn, cx: &mut Context<Self>) -> Option<AnyElement> {
        // Over the chat, not in it (theme.rs).
        let _off = t::off_paper();
        if self.lists_in != *whose {
            return None;
        }
        self.render_slash_popup(cx).or_else(|| self.render_mention_popup(cx)).or_else(|| self.render_emoji_popup(cx)).or_else(|| self.render_command_hint(cx))
    }

    /// The rows of one, which scroll: as tall as Discord's, or what the
    /// window has over the box. All of a server's commands went off its top.
    pub(super) fn list_over_box(&self, scroll: &ScrollHandle) -> Stateful<Div> {
        div().id("list-over-box").debug_selector(|| "list-over-box".into()).max_h(self.list_height(440., 260.)).overflow_y_scroll().track_scroll(scroll).flex().flex_col().p_1()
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
        self.update_lists(ListsIn::Thread, cx);
    }
}
