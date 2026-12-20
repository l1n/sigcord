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
    pub input: Entity<InputState>,
    pub text: String,
    pub files: Vec<PendingFile>,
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
            .child(div().size(px(80.)).rounded_full().bg(t::sidebar()).flex().items_center().justify_center().child(div().text_size(px(26.)).font_weight(FontWeight::BOLD).text_color(t::danger_text()).child("18+")))
            .child(div().text_xl().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(tw::line(&format!("#{name} is age-restricted"), px(22.))))
            .child(div().max_w(px(420.)).text_center().text_color(t::muted()).child("This channel is age-restricted. Are you 18 or older?"))
            .child(div().max_w(px(420.)).text_center().text_xs().text_color(t::faint()).child("Nobody checks: you're telling this app, which then shows age-restricted channels on this device. The regular Signal app shows the group as usual."))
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
                Ok(Ok(_)) => {
                    if a.automod_block.as_ref().is_some_and(|b| b.group == group && b.thread == thread) {
                        a.automod_block = None;
                        cx.notify();
                    }
                }
                Ok(Err(e @ guild_core::ClientError::AutoMod { .. })) => {
                    let text = moderation::error_text(&e);
                    // Back in the box, unless they've started typing again.
                    if restore.input.read(cx).value().trim().is_empty() {
                        let content = a.source_to_content(&restore.text);
                        restore.input.update(cx, |s, cx| s.set_value(content, w, cx));
                    }
                    if thread.is_none() && a.pending_files.is_empty() && a.selected_group.as_ref() == Some(&group) {
                        a.pending_files = restore.files;
                    } else if let Some(t) = a.thread.as_mut().filter(|t| thread.as_ref() == Some(&t.id) && t.files.is_empty()) {
                        t.files = restore.files;
                    }
                    a.automod_block = Some(AutoModBlock { group, thread, text });
                    cx.notify();
                }
                Ok(Err(e)) => a.notify_error(moderation::error_text(&e), cx),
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
                        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(tw::line(&b.text, px(18.))))
                        .child(div().text_sm().text_color(t::muted()).child("It's back in the box so you can change it."))
                        .child(div().pt_0p5().flex().items_center().gap_1().text_xs().text_color(t::faint()).child(tw::icon("eye", px(12.)).text_color(t::faint())).child("Only you can see this")),
                )
                .child(
                    div()
                        .id("automod-dismiss")
                        .px_1()
                        .cursor_pointer()
                        .text_color(t::muted())
                        .hover(|s| s.text_color(t::text_strong()))
                        .child("✕")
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
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child("Pick your channels and roles"))
                        .child(div().text_sm().text_color(t::muted()).child(SharedString::from(format!("{} asks a few questions before you post.", self.server_name())))),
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
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child("Read and agree to the rules"))
                        .child(div().text_sm().text_color(t::muted()).child(SharedString::from(format!("{} asks members to agree to its rules before they post.", self.server_name())))),
                )
                .child(Button::new("read-rules").primary().label("Read Rules").on_click(cx.listener(|this, _, w, cx| this.open_rules(w, cx))))
                .into_any_element(),
        )
    }

    /// The rules, with Agree while we haven't.
    pub(super) fn open_rules(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.server_id() else { return };
        let rules = self.tree.rules.clone();
        let must = self.must_agree();
        let server = self.server_name();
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
                        .child(div().size(px(24.)).flex_none().rounded_full().bg(t::accent()).flex().items_center().justify_center().text_xs().font_weight(FontWeight::BOLD).text_color(t::on_accent()).child(SharedString::from((i + 1).to_string())))
                        .child(div().flex_1().min_w(px(0.)).text_sm().text_color(t::text()).child(tw::line(r, px(18.)))),
                );
            }
            if rules.is_empty() {
                list = list.child(div().text_sm().text_color(t::muted()).child("This server has no rules."));
            }
            let body = div()
                .flex()
                .flex_col()
                .gap_3()
                .child(div().text_sm().text_color(t::muted()).child(if must { "Read these before you post. Agreeing is shared with the server's admins." } else { "You've agreed to these." }))
                .child(div().id("rules-list").max_h(px(360.)).overflow_y_scroll().child(list));
            let (app2, sid2) = (app.clone(), sid.clone());
            let footer = div().flex().justify_end().gap_2().pt_3();
            let footer = if must {
                footer.child(Button::new("rules-cancel").ghost().label("Not Now").on_click(|_, w, cx| w.close_dialog(cx))).child(Button::new("rules-agree").primary().label("I've Read and Agree").on_click(move |_, w, cx| {
                    let sid = sid2.clone();
                    app2.update(cx, |a, cx| a.run(cx, move |c| async move { c.agree_to_rules(&sid).await }));
                    w.close_dialog(cx);
                }))
            } else {
                footer.child(Button::new("rules-close").primary().label("Close").on_click(|_, w, cx| w.close_dialog(cx)))
            };
            d.title(SharedString::from(format!("{server} Rules"))).w(px(520.)).child(body).footer(footer)
        });
    }
}
