//! AutoMod and rules screening in the chat: the inline "blocked by
//! AutoMod" note (the text goes back in the box), flagged messages hidden
//! behind a click, and the "agree to the rules" gate with its dialog.
//! Their settings pages are in `settings.rs`.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::WindowExt as _;

/// A send AutoMod refused, shown above the composer it came from.
#[derive(Clone, Debug)]
pub(super) struct AutoModBlock {
    pub group: String,
    /// The thread panel's composer, or the channel's.
    pub thread: Option<String>,
    /// Core's words for why (`ClientError::user_text`).
    pub text: String,
}

/// What a refused send puts back: the box, the text as typed, its files.
pub(super) struct Restore {
    pub input: Entity<MessageBox>,
    pub text: String,
    pub files: Vec<PendingFile>,
    /// The reply bar it went with: the channel's, or the thread's.
    pub reply: Option<Reply>,
    pub thread_reply: Option<(MessageRef, String)>,
}

/// Which `revealed` entry opens a flagged message (spoiler runs count up from 0).
const FLAG_RUN: usize = usize::MAX;

impl GuildApp {
    /// An age-restricted channel we haven't confirmed our age for: asked
    /// in place of its messages (core shows none until we answer).
    pub(super) fn render_age_gate(&mut self, ch: &ChannelView, cx: &mut Context<Self>) -> AnyElement {
        let name = ch.name.clone();
        div()
            .id("age-gate")
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .px_8()
            .child(div().size(px(80.)).rounded_full().bg(t::sidebar()).flex().items_center().justify_center().child(div().text_size(px(26.)).font_weight(FontWeight::BOLD).text_color(t::danger_text()).words("18+")))
            .child(div().text_xl().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words_line(&format!("#{name} is age-restricted"), px(22.)))
            .child(div().max_w(px(420.)).text_center().text_color(t::muted()).words("This channel is age-restricted. Are you 18 or older?"))
            .child(div().max_w(px(420.)).text_center().text_xs().text_color(t::faint()).words("Nobody checks: you're telling this app, which then shows age-restricted channels on this device. The regular Signal app shows the group as usual."))
            .child(
                div()
                    .pt_2()
                    .flex()
                    .gap_2()
                    .child(Button::new("age-back").ghost().label("Back").on_click(cx.listener(|this, _, w, cx| this.leave_age_gate(w, cx))))
                    .child(Button::new("age-continue").primary().label("Continue").on_click(cx.listener(|this, _, _, cx| this.confirm_age(cx)))),
            )
            .into_any_element()
    }

    pub(super) fn confirm_age(&mut self, cx: &mut Context<Self>) {
        self.client.confirm_age();
        self.reload_tree();
        self.reload_messages();
        self.scroll.scroll_to_bottom();
        cx.notify();
    }

    /// Back: to the channel we came from (as ⌘[ would), or the first one
    /// we can read.
    fn leave_age_gate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = |g: &String| self.tree.categories.iter().flat_map(|c| c.channels.iter()).any(|c| &c.group == g && c.joined && !c.age_gate);
        if self.nav.history.previous().is_some_and(|p| p.server == self.selected_server && open(&p.group)) {
            self.go_history(true, window, cx);
            return;
        }
        let back = self.tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.joined && !c.age_gate && c.kind != "voice").map(|c| c.group.clone());
        match back {
            Some(g) => self.select_channel(g, cx),
            None => {
                self.selected_group = None;
                cx.notify()
            }
        }
    }

    /// A send from that composer went: AutoMod's last words there are old.
    pub(super) fn send_went(&mut self, group: &str, thread: Option<&String>, cx: &mut Context<Self>) {
        if self.automod_block.as_ref().is_some_and(|b| b.group == group && b.thread.as_ref() == thread) {
            self.automod_block = None;
            cx.notify();
        }
    }

    /// Refused, by AutoMod or otherwise (a timeout, no permission): what
    /// was typed and staged comes back, as on the phone; only AutoMod's
    /// words show inline.
    pub(super) fn send_refused(&mut self, e: guild_core::ClientError, group: String, thread: Option<String>, restore: Option<Restore>, w: &mut Window, cx: &mut Context<Self>) {
        let text = moderation::error_text(&e);
        // Another chat has the box now (app/drafts.rs).
        if restore.is_some() && thread.is_none() && self.selected_group.as_ref() != Some(&group) {
            if let Some(r) = restore {
                self.draft_back(&group, &r.text, r.files);
            }
        } else if let Some(restore) = restore {
            // Back in the box, unless they've started typing again.
            if restore.input.read(cx).value().trim().is_empty() {
                let content = self.source_to_content(&restore.text);
                message_box::put(&restore.input, content, w, cx);
            }
            if thread.is_none() && self.selected_group.as_ref() == Some(&group) {
                if self.pending_files.is_empty() {
                    self.pending_files = restore.files;
                }
                if self.reply.is_none() {
                    self.reply = restore.reply;
                }
            } else if let Some(t) = self.thread.as_mut().filter(|t| thread.as_ref() == Some(&t.id)) {
                if t.files.is_empty() {
                    t.files = restore.files;
                }
                if t.reply.is_none() {
                    t.reply = restore.thread_reply;
                }
            } else if let Some(id) = &thread {
                self.thread_draft_back(id, restore.input, restore.files);
            }
        }
        if matches!(e, guild_core::ClientError::AutoMod { .. }) {
            self.automod_block = Some(AutoModBlock { group, thread, text });
        } else {
            self.notify_error(text, cx);
        }
        cx.notify();
    }

    /// [`Self::run`] for a send: AutoMod's refusal shows inline and hands
    /// the text back; a later send that goes through clears it.
    pub(super) fn run_send<F, T>(&mut self, window: &mut Window, cx: &mut Context<Self>, group: String, thread: Option<String>, restore: Restore, f: impl FnOnce(Client) -> F)
    where
        F: std::future::Future<Output = Result<T, guild_core::ClientError>> + Send + 'static,
        T: Send + 'static,
    {
        let h = self.rt.spawn(f(self.client.clone()));
        cx.spawn_in(window, async move |this, cx| {
            let res = h.await;
            let _ = this.update_in(cx, |a, w, cx| match res {
                Ok(Ok(_)) => a.send_went(&group, thread.as_ref(), cx),
                Ok(Err(e)) => a.send_refused(e, group, thread, Some(restore), w, cx),
                Err(e) => a.notify_error(e.to_string(), cx),
            });
        })
        .detach();
    }

    /// Discord's ephemeral "blocked by AutoMod" line, above the composer.
    pub(super) fn render_automod_note(&self, group: &str, thread: Option<&str>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let b = self.automod_block.as_ref().filter(|b| b.group == group && b.thread.as_deref() == thread)?;
        Some(
            div()
                .mb_2()
                .px_3()
                .py_2()
                .rounded(px(8.))
                .bg(t::danger_tint())
                .border_1()
                .border_color(t::danger())
                .flex()
                .items_start()
                .gap_3()
                .child(div().pt_0p5().child(tw::icon("shield-alert", px(20.)).text_color(t::danger_text())))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).words_line(&b.text, px(18.)))
                        .child(div().text_sm().text_color(t::muted()).words("It's back in the box so you can change it."))
                        .child(div().pt_0p5().flex().items_center().gap_1().text_xs().text_color(t::faint()).child(tw::icon("eye", px(12.)).text_color(t::faint())).words("Only you can see this")),
                )
                .child(
                    div()
                        .id("automod-dismiss")
                        .px_1()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(t::hover_strong()))
                        .child(tw::icon("x", px(14.)).text_color(t::muted()))
                        .says("Dismiss")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.automod_block = None;
                            cx.notify()
                        })),
                )
                .into_any_element(),
        )
    }

    /// A flagged message until it's clicked open: Signal's own apps don't
    /// filter, so it arrived anyway.
    pub(super) fn flagged_hidden(&self, m: &MessageView) -> bool {
        m.flagged && !self.revealed.contains(&(m.group.clone(), m.sent_at, FLAG_RUN))
    }

    pub(super) fn render_flagged(&self, ix: usize, m: &MessageView, cx: &mut Context<Self>) -> AnyElement {
        let key = (m.group.clone(), m.sent_at, FLAG_RUN);
        div()
            .id(("flagged", ix))
            .flex()
            .items_center()
            .gap_1p5()
            .px_2()
            .py_1()
            .rounded(px(4.))
            .bg(t::sidebar())
            .border_1()
            .border_color(t::border())
            .cursor_pointer()
            .text_sm()
            .text_color(t::muted())
            .hover(|s| s.text_color(t::text_strong()).border_color(t::faint()))
            .child(tw::icon("shield-alert", px(14.)).text_color(t::warning()))
            .child("Flagged by AutoMod, click to show")
            .says("Flagged by AutoMod, click to show")
            .on_click(cx.listener(move |this, _, _, cx| {
                this.revealed.insert(key.clone());
                cx.notify()
            }))
            .into_any_element()
    }

    /// Shown after a revealed flagged message's text.
    pub(super) fn flagged_mark(&self, ix: usize, m: &MessageView) -> Option<AnyElement> {
        (m.flagged && !self.flagged_hidden(m)).then(|| {
            div().id(("flag-mark", ix)).ml_1().tooltip_text("Flagged by AutoMod").child(tw::icon("shield-alert", px(14.)).text_color(t::faint())).into_any_element()
        })
    }

    /// Whether this server wants us to agree to its rules before posting.
    pub(super) fn must_agree(&self) -> bool {
        self.selected_server != HOME && self.tree.must_agree
    }

    /// In place of the composer until we've agreed to the rules.
    /// Required onboarding questions not yet answered: posting waits.
    pub(super) fn render_onboard_gate(&self, ch: &ChannelView, cx: &mut Context<Self>) -> Option<AnyElement> {
        if ch.kind == "dm" || self.selected_server == HOME || !self.tree.must_onboard {
            return None;
        }
        Some(
            div()
                .rounded(px(8.))
                .bg(t::sidebar())
                .border_1()
                .border_color(t::border())
                .px_4()
                .py_3()
                .flex()
                .items_center()
                .gap_3()
                .child(div().size(px(36.)).flex_none().rounded_full().bg(t::hover_strong()).flex().items_center().justify_center().child(tw::icon("signpost", px(18.)).text_color(t::link())))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).words("Pick your channels and roles"))
                        .child(div().text_sm().text_color(t::muted()).words(format!("{} asks a few questions before you post.", self.server_name()))),
                )
                .child(Button::new("onboard-start").primary().label("Get Started").on_click(cx.listener(|this, _, w, cx| this.open_onboarding(w, cx))))
                .into_any_element(),
        )
    }

    /// Discord's Channels & Roles: the onboarding questions, answered or not.
    pub(super) fn open_onboarding(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.server_id() else { return };
        self.server_menu = false;
        self.onboard_offered.insert(sid.0.clone());
        let (view, server) = (self.client.onboarding(&sid), self.server_name());
        crate::onboarding::open_flow(cx.entity(), sid, view, server, window, cx);
    }

    /// Answers sent: the roles, channels and posting they give show.
    pub fn onboarding_done(&mut self, cx: &mut Context<Self>) {
        self.reload_tree();
        self.reload_messages();
        cx.notify();
    }

    /// Offer onboarding once a session per server: required or optional,
    /// unanswered, and we don't run the server.
    pub(super) fn maybe_offer_onboarding(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.server_id() else { return };
        if self.onboard_offered.contains(&sid.0) || self.tree.can.manage_server {
            return;
        }
        let view = self.client.onboarding(&sid);
        if view.questions.is_empty() || view.done {
            return;
        }
        self.onboard_offered.insert(sid.0.clone());
        cx.defer_in(window, |this, w, cx| this.open_onboarding(w, cx));
    }

    pub(super) fn render_rules_gate(&self, ch: &ChannelView, cx: &mut Context<Self>) -> Option<AnyElement> {
        if ch.kind == "dm" || !self.must_agree() {
            return None;
        }
        Some(
            div()
                .rounded(px(8.))
                .bg(t::sidebar())
                .border_1()
                .border_color(t::border())
                .px_4()
                .py_3()
                .flex()
                .items_center()
                .gap_3()
                .child(div().size(px(36.)).flex_none().rounded_full().bg(t::hover_strong()).flex().items_center().justify_center().child(tw::icon("list-checks", px(18.)).text_color(t::link())))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        // Core's words, the phone's too.
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).words(guild_core::rules_words::BAR_TITLE))
                        .child(div().text_sm().text_color(t::muted()).words(guild_core::rules_words::bar_text(&self.server_name()))),
                )
                .child(Button::new("read-rules").primary().label(guild_core::rules_words::READ_RULES).on_click(cx.listener(|this, _, w, cx| this.open_rules(w, cx))))
                .into_any_element(),
        )
    }

    /// The rules, with Agree while we haven't.
    pub(super) fn open_rules(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.server_id() else { return };
        let rules = self.tree.rules.clone();
        let must = self.must_agree();
        // Core's words, the phone's too.
        let (w, title) = (guild_core::rules_words::words(), guild_core::rules_words::sheet_title(&self.server_name()));
        let app = cx.entity();
        window.open_dialog(cx, move |d, _, _| {
            let mut list = div().flex().flex_col().gap_2();
            for (i, r) in rules.iter().enumerate() {
                list = list.child(
                    div()
                        .flex()
                        .items_start()
                        .gap_3()
                        .p_3()
                        .rounded(px(6.))
                        .bg(t::sidebar())
                        .child(div().size(px(24.)).flex_none().rounded_full().bg(t::accent()).flex().items_center().justify_center().text_xs().font_weight(FontWeight::BOLD).text_color(t::on_accent()).words((i + 1).to_string()))
                        .child(div().flex_1().min_w(px(0.)).text_sm().text_color(t::text()).words_line(r, px(18.))),
                );
            }
            if rules.is_empty() {
                list = list.child(div().text_sm().text_color(t::muted()).words(w.empty));
            }
            let body = div()
                .flex()
                .flex_col()
                .gap_3()
                .child(div().text_sm().text_color(t::muted()).child(if must { w.must } else { w.agreed }))
                .child(div().id("rules-list").max_h(px(360.)).overflow_y_scroll().child(list));
            let (app2, sid2) = (app.clone(), sid.clone());
            let footer = div().flex().justify_end().gap_2().pt_3();
            let footer = if must {
                footer.child(Button::new("rules-cancel").ghost().label(w.not_now).on_click(|_, w, cx| w.close_dialog(cx))).child(Button::new("rules-agree").primary().label(w.agree).on_click(move |_, w, cx| {
                    let sid = sid2.clone();
                    app2.update(cx, |a, cx| a.run(cx, move |c| async move { c.agree_to_rules(&sid).await }));
                    w.close_dialog(cx);
                }))
            } else {
                footer.child(Button::new("rules-close").primary().label(w.close).on_click(|_, w, cx| w.close_dialog(cx)))
            };
            d.title(SharedString::from(title.clone())).w(px(520.)).child(body).footer(footer)
        });
    }
}
