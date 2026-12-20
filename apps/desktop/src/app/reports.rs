//! Reporting (see DESIGN.md, Reporting). Report Message (the message's
//! hover bar) and Report (a member's menu and card) go to the server's
//! moderators; they read and act on them in Reports (the server menu).
//! Report Spam (a request's bar, a plain chat's menu) tells Signal, as
//! Signal's own apps do.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _};
use guild_core::report::{Action, Reason, ReportAction, ReportAudience, ReportView, SpamTarget};

/// What a report is about.
#[derive(Clone)]
pub enum About {
    Message(MessageRef),
    Member(ServerId, Aci),
}

/// The report form: a reason, a note, and who will see it.
pub struct ReportForm {
    app: Entity<GuildApp>,
    about: About,
    audience: ReportAudience,
    reason: Option<String>,
    note: Entity<InputState>,
}

fn radio(on: bool) -> Div {
    div()
        .size(px(18.))
        .flex_none()
        .rounded_full()
        .border_2()
        .border_color(if on { t::accent() } else { t::muted() })
        .flex()
        .items_center()
        .justify_center()
        .when(on, |d| d.child(div().size(px(8.)).rounded_full().bg(t::accent())))
}

/// A tinted box for the safety texts.
fn notice_box(text: impl Into<SharedString>) -> Div {
    div().mt_2().px_3().py_2().rounded(px(6.)).bg(t::warning_tint()).border_1().border_color(t::warning()).text_sm().text_color(t::text()).child(text.into())
}

impl ReportForm {
    /// Pick a reason (the shots do).
    #[allow(dead_code)]
    pub fn debug_reason(&mut self, id: &str, cx: &mut Context<Self>) {
        self.reason = Some(id.to_string());
        cx.notify();
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(reason) = self.reason.as_deref().and_then(Reason::parse) else { return };
        let note = forms::value(&self.note, cx);
        let about = self.about.clone();
        self.app.update(cx, |a, cx| a.send_report(about, reason, note, cx));
        window.close_dialog(cx);
    }
}

impl Render for ReportForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let a = &self.audience;
        let mut col = div().flex().flex_col().gap_1();
        if matches!(self.about, About::Message(_)) && !a.quote.is_empty() {
            col = col.child(
                div()
                    .px_3()
                    .py_2()
                    .rounded(px(6.))
                    .bg(t::chat())
                    .border_1()
                    .border_color(t::border())
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(SharedString::from(a.member_name.clone())))
                    .child(div().text_color(t::text()).child(tw::line(&a.quote.chars().take(300).collect::<String>(), px(16.)))),
            );
        }
        col = col.child(forms::label("WHY ARE YOU REPORTING THIS?"));
        for (i, r) in a.reasons.iter().enumerate() {
            let on = self.reason.as_deref() == Some(r.id.as_str());
            let id = r.id.clone();
            col = col.child(
                div()
                    .id(("report-reason", i))
                    .h(px(34.))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_3()
                    .rounded(px(6.))
                    .bg(if on { t::selected() } else { t::sidebar() })
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(radio(on))
                    .child(div().text_sm().text_color(if on { t::text_strong() } else { t::text() }).child(SharedString::from(r.label.clone())))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.reason = Some(id.clone());
                        cx.notify();
                    })),
            );
        }
        let help = match self.reason.as_deref() {
            Some("minor_safety") => Some(a.minor_safety.clone()),
            Some("self_harm") => Some(a.self_harm.clone()),
            _ => None,
        };
        col = col.children(help.map(notice_box));
        col = col.child(forms::label("ANYTHING ELSE? (OPTIONAL)")).child(Input::new(&self.note));
        col = col.child(
            div()
                .id("report-audience")
                .mt_3()
                .flex()
                .gap_2()
                .items_start()
                .child(tw::icon("shield-check", px(16.)).text_color(if a.can_send { t::muted() } else { t::danger_text() }))
                .child(div().flex_1().min_w(px(0.)).text_xs().text_color(if a.can_send { t::muted() } else { t::danger_text() }).child(SharedString::from(a.text.clone()))),
        );
        let ready = self.reason.is_some() && a.can_send;
        col.child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .pt_3()
                .child(Button::new("report-cancel").ghost().label("Cancel").on_click(|_, w, cx| w.close_dialog(cx)))
                .child(Button::new("report-send").danger().label("Send Report").disabled(!ready).on_click(cx.listener(|this, _, w, cx| this.send(w, cx)))),
        )
    }
}

/// The moderators' Reports: newest open first, each with what they may do.
pub struct ReportsInbox {
    app: Entity<GuildApp>,
    sid: ServerId,
    _observe: Subscription,
}

impl ReportsInbox {
    /// One of core's actions on a report: asked first with core's question
    /// (and its Reason field, which goes with a time out, kick or ban to
    /// the audit log, as the member menu's does), or done at once.
    fn act(&mut self, v: &ReportView, a: &ReportAction, window: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = Action::parse(&a.id) else { return };
        let (app, sid, id) = (self.app.clone(), self.sid.clone(), v.id.clone());
        let go = move |reason: String, cx: &mut App| {
            let (sid, id) = (sid.clone(), id.clone());
            app.update(cx, |a, cx| a.run(cx, move |c| async move { c.act_on_report_with_reason(&sid, &id, action, None, &reason).await }));
        };
        let Some(ask) = a.confirm.clone() else { return go(String::new(), cx) };
        if ask.reason.is_some() {
            forms::confirm_with_reason(window, cx, ask, move |reason, _, cx| go(reason, cx));
        } else {
            // A deleted message shows what goes.
            let quote = (action == Action::Deleted && !v.quote.is_empty()).then(|| (v.member_name.clone(), v.quote.clone()));
            forms::confirm_asked(window, cx, ask, quote, move |_, cx| go(String::new(), cx));
        }
    }

    fn jump(&mut self, v: &ReportView, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(group), Some(sent_at)) = (v.group.clone(), v.sent_at) else { return };
        let Ok(g) = group_id(&group) else { return };
        let target = MessageRef { group: g, author: Aci(v.member.clone()), sent_at };
        let server = Some(v.server.clone());
        window.close_dialog(cx);
        self.app.update(cx, |a, cx| {
            a.go_to(server, group, None, window, cx);
            a.jump_to(&target, cx);
        });
    }

    fn card(&self, ix: usize, v: &ReportView, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = v.status.is_none();
        let what = match &v.channel {
            Some(ch) => format!("Message by {} in {ch}", v.member_name),
            None => format!("About {}", v.member_name),
        };
        let mut card = div()
            .id(("report", ix))
            .p_3()
            .rounded(px(8.))
            .bg(t::sidebar())
            .border_1()
            .border_color(if open { t::border() } else { t::hover_strong() })
            .flex()
            .flex_col()
            .gap_1()
            .when(!open, |d| d.opacity(0.7))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(tw::icon("flag", px(16.)).text_color(if open { t::danger_text() } else { t::muted() }))
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(SharedString::from(v.reason_label.clone())))
                    .child(div().flex_1())
                    .child(div().text_xs().text_color(t::faint()).child(SharedString::from(crate::local_time::when_label(v.at)))),
            )
            .child(div().text_sm().text_color(t::text()).child(SharedString::from(what)))
            .child(div().text_xs().text_color(t::muted()).child(SharedString::from(format!("Reported by {}", v.reporter_name))));
        if !v.quote.is_empty() || v.files > 0 {
            let files = (v.files > 0).then(|| format!("{} file{} (not sent with the report)", v.files, if v.files == 1 { "" } else { "s" }));
            card = card.child(
                div()
                    .mt_1()
                    .px_3()
                    .py_2()
                    .rounded(px(6.))
                    .bg(t::chat())
                    .border_l_2()
                    .border_color(t::hover_strong())
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .when(!v.quote.is_empty(), |d| d.child(div().text_sm().text_color(t::text()).child(tw::line(&v.quote.chars().take(300).collect::<String>(), px(16.)))))
                    .children(files.map(|f| div().text_xs().text_color(t::faint()).child(SharedString::from(f)))),
            );
        }
        if !v.note.is_empty() {
            card = card.child(div().mt_1().text_sm().italic().text_color(t::text()).child(SharedString::from(format!("“{}”", v.note))));
        }
        if open && !v.help.is_empty() {
            card = card.child(notice_box(v.help.clone()));
        }
        if let Some(status) = &v.status {
            return card.child(div().mt_1().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(t::green()).child(SharedString::from(status.clone())));
        }
        let mut row = div().mt_2().flex().flex_wrap().gap_2();
        if v.message_here {
            let v2 = v.clone();
            row = row.child(Button::new(("report-jump", ix)).small().ghost().label("Jump").on_click(cx.listener(move |this, _, w, cx| this.jump(&v2, w, cx))));
        }
        for a in &v.actions {
            let Some(action) = Action::parse(&a.id) else { continue };
            let (v2, a2) = (v.clone(), a.clone());
            let b = Button::new(SharedString::from(format!("report-{ix}-{}", a.id))).small().label(SharedString::from(a.label.clone()));
            // Red where core's question is (Delete, Kick, Ban:
            // `Confirm::danger`), as in the member panel.
            let b = match (action, a.confirm.as_ref().map(|c| c.danger)) {
                (Action::Dismissed, _) => b.ghost(),
                (_, Some(true)) => b.danger(),
                _ => b.primary(),
            };
            row = row.child(b.on_click(cx.listener(move |this, _, w, cx| this.act(&v2, &a2, w, cx))));
        }
        card.child(row)
    }
}

impl Render for ReportsInbox {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (reports, server) = {
            let a = self.app.read(cx);
            let name = a.client.servers().into_iter().find(|s| s.id == self.sid.0).map(|s| s.name).unwrap_or_default();
            (a.client.reports(&self.sid), name)
        };
        let mut list = div().id("reports-list").flex().flex_col().gap_2().max_h(px(520.)).overflow_y_scroll();
        if reports.is_empty() {
            list = list.child(
                div().py_6().flex().flex_col().items_center().gap_2().child(tw::icon("inbox", px(32.)).text_color(t::faint())).child(div().text_sm().text_color(t::muted()).child("No reports. You're all caught up.")),
            );
        }
        for (i, v) in reports.iter().enumerate() {
            list = list.child(self.card(i, v, cx));
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_xs().text_color(t::muted()).child(SharedString::from(format!(
                "What members of {server} reported. Only its moderators get reports, and see who sent each: Signal tells every app who sent a message. Other moderators see what you do here."
            ))))
            .child(list)
    }
}

impl GuildApp {
    /// Open the report form for a message.
    pub(super) fn open_report_message(&mut self, target: MessageRef, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<ReportForm>> {
        match self.client.report_message_audience(&target) {
            Ok(audience) => Some(self.open_report(About::Message(target), audience, "Report Message".into(), window, cx)),
            Err(e) => {
                self.notify_error(moderation::error_text(&e), cx);
                None
            }
        }
    }

    /// Open the report form for a member of the open server.
    pub(super) fn open_report_member(&mut self, who: Aci, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<ReportForm>> {
        let sid = self.server_id()?;
        match self.client.report_member_audience(&sid, &who) {
            Ok(audience) => {
                let title = format!("Report {}", audience.member_name);
                Some(self.open_report(About::Member(sid, who), audience, title, window, cx))
            }
            Err(e) => {
                self.notify_error(moderation::error_text(&e), cx);
                None
            }
        }
    }

    fn open_report(&mut self, about: About, audience: ReportAudience, title: String, window: &mut Window, cx: &mut Context<Self>) -> Entity<ReportForm> {
        let note = forms::input(window, cx, "What happened? Moderators see this.", "");
        let app = cx.entity();
        let form = cx.new(|_| ReportForm { app, about, audience, reason: None, note });
        let f = form.clone();
        window.open_dialog(cx, move |d, _, _| d.title(title.clone()).w(px(480.)).child(f.clone()));
        form
    }

    fn send_report(&mut self, about: About, reason: Reason, note: String, cx: &mut Context<Self>) {
        let c = self.client.clone();
        let h = self.rt.spawn(async move {
            match about {
                About::Message(m) => c.report_message(&m, reason, &note).await,
                About::Member(sid, who) => c.report_member(&sid, &who, reason, &note).await,
            }
        });
        cx.spawn(async move |this, cx| {
            let text = match h.await {
                Ok(Ok(sent)) => sent.text,
                Ok(Err(e)) => moderation::error_text(&e),
                Err(e) => e.to_string(),
            };
            let _ = this.update(cx, |a, cx| a.notify_error(text, cx));
        })
        .detach();
    }

    /// The moderators' Reports for the open server.
    pub(super) fn open_reports(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<ReportsInbox>> {
        let sid = self.server_id()?;
        let app = cx.entity();
        let inbox = cx.new(|cx| ReportsInbox { _observe: cx.observe(&app, |_, _, cx| cx.notify()), app, sid });
        let i = inbox.clone();
        window.open_dialog(cx, move |d, _, _| {
            d.title("Reports").w(px(560.)).child(i.clone()).footer(
                div().flex().justify_end().pt_3().child(Button::new("reports-done").primary().label("Done").on_click(|_, w, cx| w.close_dialog(cx))),
            )
        });
        Some(inbox)
    }

    /// The server menu's Reports, for its moderators, with how many wait.
    pub(super) fn reports_menu_item(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let sid = self.server_id()?;
        if !self.client.is_moderator(&sid) {
            return None;
        }
        let open = self.client.open_reports(&sid);
        Some(
            div()
                .id("menu-reports-row")
                .relative()
                .child(moderation::menu_item("menu-reports", "Reports", false).on_click(cx.listener(|this, _, w, cx| {
                    this.server_menu = false;
                    this.open_reports(w, cx);
                })))
                .when(open > 0, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top(px(8.))
                            .right(px(8.))
                            .h(px(16.))
                            .min_w(px(16.))
                            .px_1()
                            .rounded_full()
                            .bg(t::danger())
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(t::on_fill())
                            .child(SharedString::from(open.to_string())),
                    )
                })
                .into_any_element(),
        )
    }

    /// The message hover bar's flag: someone else's message in a server
    /// (core's `can_report`).
    pub(super) fn report_message_button(&mut self, ix: usize, target: &MessageRef, m: &MessageView, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !m.actions.can_report {
            return None;
        }
        let target = target.clone();
        Some(
            div()
                .id(("act-report", ix))
                .px_1p5()
                .py_0p5()
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|s| s.bg(t::hover_strong()))
                .tooltip_text("Report Message")
                .child(tw::icon("flag", px(18.)).text_color(t::muted()))
                .on_click(cx.listener(move |this, _, w, cx| {
                    this.open_report_message(target.clone(), w, cx);
                }))
                .into_any_element(),
        )
    }

    /// "Report" in a member's menu.
    pub(super) fn report_member_item(&mut self, who: &Aci, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.selected_server == HOME || *who == self.client.me() {
            return None;
        }
        let who = who.clone();
        Some(
            moderation::menu_item("mm-report", "Report", true)
                .on_click(cx.listener(move |this, _, w, cx| {
                    this.member_menu = None;
                    this.open_report_member(who.clone(), w, cx);
                }))
                .into_any_element(),
        )
    }

    /// The profile card's flag.
    pub(super) fn report_member_button(&mut self, who: &Aci, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if self.selected_server == HOME || *who == self.client.me() {
            return None;
        }
        let who = who.clone();
        let name = self.client.display_name(&who);
        Some(Self::icon_btn("user-card-report", "flag", format!("Report {name}"), false).size(px(36.)).bg(t::hover_strong()).on_click(cx.listener(move |this, _, w, cx| {
            this.user_card = None;
            this.open_report_member(who.clone(), w, cx);
        })))
    }

    /// Signal's Report Spam on a 1:1 chat or plain group: who it reports
    /// comes from the backend (in a group, whoever added us), then we ask.
    pub(super) fn report_spam_ui(&mut self, group: String, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(g) = group_id(&group) else { return };
        let c = self.client.clone();
        let h = self.rt.spawn(async move { c.spam_target(&g).await });
        cx.spawn_in(window, async move |this, cx| {
            let res = h.await;
            let _ = this.update_in(cx, |a, window, cx| match res {
                Ok(Ok(Some(t))) => a.confirm_report_spam(g, t, window, cx),
                Ok(Ok(None)) => a.notify_error("There's no one to report here: Signal doesn't say who added you to this group.", cx),
                Ok(Err(e)) => a.notify_error(moderation::error_text(&e), cx),
                Err(e) => a.notify_error(e.to_string(), cx),
            });
        })
        .detach();
    }

    /// Core's question on what spam_target found (`asks::report_spam_confirm`,
    /// the phone's too): Cancel, Report Spam, and Report Spam and Block.
    fn confirm_report_spam(&mut self, g: GroupId, t: SpamTarget, window: &mut Window, cx: &mut Context<Self>) {
        let app = cx.entity();
        let ask = guild_core::asks::report_spam_confirm(&t);
        let (title, body) = (SharedString::from(ask.title), SharedString::from(ask.body));
        let (report, block) = (SharedString::from(ask.report), SharedString::from(ask.report_and_block));
        let look = if ask.danger { ButtonVariant::Danger } else { ButtonVariant::Primary };
        window.open_dialog(cx, move |d, _, _| {
            let (a1, a2) = (app.clone(), app.clone());
            let go = move |app: &Entity<GuildApp>, block: bool, cx: &mut App| {
                app.update(cx, |a, cx| a.send_spam_report(g, block, cx));
            };
            d.title(title.clone()).w(px(460.)).child(div().text_color(t::text()).child(body.clone())).footer(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .pt_3()
                    .child(Button::new("spam-cancel").ghost().label("Cancel").on_click(|_, w, cx| w.close_dialog(cx)))
                    .child(Button::new("spam-report").label(report.clone()).on_click(move |_, w, cx| {
                        go(&a1, false, cx);
                        w.close_dialog(cx);
                    }))
                    .child(Button::new("spam-block").with_variant(look).label(block.clone()).on_click(move |_, w, cx| {
                        go(&a2, true, cx);
                        w.close_dialog(cx);
                    })),
            )
        });
    }

    fn send_spam_report(&mut self, g: GroupId, block: bool, cx: &mut Context<Self>) {
        let c = self.client.clone();
        let h = self.rt.spawn(async move { c.report_spam(&g, block).await });
        cx.spawn(async move |this, cx| {
            let text = match h.await {
                Ok(Ok(done)) => done.text,
                Ok(Err(e)) => moderation::error_text(&e),
                Err(e) => e.to_string(),
            };
            let _ = this.update(cx, |a, cx| a.notify_error(text, cx));
        })
        .detach();
    }

    /// "Report Spam" in a chat's menu, where core's `can_report_spam` says
    /// (a 1:1 chat or plain group, not Note to Self), as on the phone.
    pub(super) fn spam_menu_items(&mut self, group: &str, report_spam: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !report_spam {
            return vec![];
        }
        let g = group.to_string();
        vec![div()
            .id("chan-menu-spam")
            .h(px(32.))
            .px_2()
            .flex()
            .items_center()
            .rounded(px(4.))
            .text_color(t::danger())
            .cursor_pointer()
            .hover(|s| s.bg(t::danger()).text_color(t::on_fill()))
            .child("Report Spam")
            .on_click(cx.listener(move |this, _, w, cx| {
                this.chan_menu = None;
                this.report_spam_ui(g.clone(), w, cx);
            }))
            .into_any_element()]
    }

    // ---- the shots

    #[allow(dead_code)]
    pub fn debug_report_message(&mut self, author: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<ReportForm>> {
        let m = self.messages.iter().rev().find(|m| m.author_name == author && !m.deleted)?;
        let target = MessageRef { group: group_id(&m.group).ok()?, author: Aci(m.author.clone()), sent_at: m.sent_at };
        self.open_report_message(target, window, cx)
    }

    #[allow(dead_code)]
    pub fn debug_report_member(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<ReportForm>> {
        let who = self.debug_member_aci(name)?;
        self.open_report_member(who, window, cx)
    }

    #[allow(dead_code)]
    pub fn debug_reports(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<ReportsInbox>> {
        self.open_reports(window, cx)
    }

    #[allow(dead_code)]
    pub fn debug_report_spam(&mut self, chat: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ch) = self.tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.name == chat) {
            let g = ch.group.clone();
            self.report_spam_ui(g, window, cx);
        }
    }
}

impl ReportsInbox {
    /// Act on the newest open report (the shots do), past its question.
    #[allow(dead_code)]
    pub fn debug_act(&mut self, action: &str, cx: &mut Context<Self>) {
        let Some(action) = Action::parse(action) else { return };
        let Some(v) = self.app.read(cx).client.reports(&self.sid).into_iter().find(|v| v.status.is_none()) else { return };
        let (sid, id) = (self.sid.clone(), v.id);
        self.app.update(cx, |a, cx| a.run(cx, move |c| async move { c.act_on_report(&sid, &id, action, None).await }));
    }

    /// Press an action on the newest open report, opening its question
    /// as a click would (the shots do).
    #[allow(dead_code)]
    pub fn debug_press(&mut self, action: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(v) = self.app.read(cx).client.reports(&self.sid).into_iter().find(|v| v.status.is_none()) else { return };
        if let Some(a) = v.actions.iter().find(|a| a.id == action).cloned() {
            self.act(&v, &a, window, cx);
        }
    }
}
