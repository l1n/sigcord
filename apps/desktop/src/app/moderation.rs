//! Discord's moderation that Signal lacks: timeouts (from the member
//! context menu, with core's optional reason beside the lengths) and
//! slowmode (a countdown under the composer). Core enforces both; here we
//! show them, and say why a send or react failed.

use super::*;
use guild_core::ClientError;

#[cfg(test)]
mod ui_tests;

#[derive(Clone)]
pub(super) struct MemberMenu {
    pub aci: String,
    pub at: Point<Pixels>,
    /// Opened from the member list, where Profile opens their row.
    pub listed: bool,
    /// Showing Invite to Server's servers.
    pub inviting: bool,
    /// Time Out's reason box, made when the menu first draws it.
    pub reason: Option<Entity<gpui_kit::component::input::InputState>>,
}

/// What to tell the person when core refuses: core's words, as the phone's.
pub(super) fn error_text(e: &ClientError) -> String {
    e.user_text(crate::local_time::now_ms())
}

pub(super) fn menu_item(id: impl Into<ElementId>, label: impl Into<SharedString>, danger: bool) -> Stateful<Div> {
    let label = label.into();
    let name = label.clone();
    div()
        .id(id)
        .debug_selector(move || format!("menu-item-{name}"))
        // Two lines where another language's words are longer.
        .min_h(px(32.))
        .py_1()
        .px_2()
        .flex()
        .items_center()
        .rounded(px(4.))
        .text_color(if danger { t::danger() } else { t::text() })
        .cursor_pointer()
        .hover(move |s| if danger { s.bg(t::danger()).text_color(t::on_fill()) } else { s.bg(t::accent()).text_color(t::on_accent()) })
        .child(div().min_w_0().child(label.clone()))
        .says(label)
}

fn separator() -> Div {
    div().h(px(1.)).mx_1().my_0p5().bg(t::hover_strong())
}

impl GuildApp {
    /// Someone's menu, from the member list (`listed`) or anywhere else
    /// they're named.
    pub fn open_member_menu(&mut self, aci: String, listed: bool, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.copy_menu = None;
        self.chan_menu = None;
        self.cat_menu = None;
        self.user_card = None;
        self.member_menu = Some(MemberMenu { aci, at, listed, inviting: false, reason: None });
        cx.notify();
    }

    /// A right-click on someone's name or picture opens their menu, not
    /// that of the message around it. `who`: None for a webhook's or a
    /// bridge's post, whose name isn't a Signal person's: the message's
    /// menu opens there.
    pub(super) fn person_menu_on(who: Option<String>, cx: &mut Context<Self>) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
        // By hand, not `cx.listener`: what that returns holds on to `cx`'s
        // lifetime, which can't leave this function.
        let this = cx.weak_entity();
        move |ev: &MouseDownEvent, _: &mut Window, cx: &mut App| {
            let Some(aci) = who.clone() else { return };
            cx.stop_propagation();
            let at = ev.position;
            this.update(cx, |this, cx| this.open_member_menu(aci, false, at, cx)).ok();
        }
    }

    /// Until when (ms) we're timed out here, if we are.
    pub(super) fn my_timeout(&self) -> Option<u64> {
        self.tree.timed_out_until.filter(|u| *u > notify::now_ms())
    }

    pub(super) fn timeout(&mut self, who: Aci, secs: Option<u64>, cx: &mut Context<Self>) {
        let Some(sid) = self.server_id() else { return };
        let until = secs.map(|s| notify::now_ms() + s * 1000);
        // What was typed beside the lengths; core cleans it.
        let reason = self.member_menu.take().and_then(|m| m.reason).map(|r| r.read(cx).value().to_string()).unwrap_or_default();
        self.run(cx, move |c| async move { c.timeout_with_reason(&sid, &who, until, &reason).await });
        cx.notify();
    }

    /// Invite to Server's click, and core's answer to it.
    fn invite_to(&mut self, server: ServerId, who: Aci, cx: &mut Context<Self>) {
        let c = self.client.clone();
        let h = self.rt.spawn(async move { c.invite_told(&server, &who, true).await });
        cx.spawn(async move |this, cx| {
            let res = h.await;
            let _ = this.update(cx, |a, cx| match res {
                Ok(Ok(said)) => a.notify_done(said, cx),
                Ok(Err(e)) => a.notify_error(error_text(&e), cx),
                Err(_) => a.notify_error(guild_core::client_error::BROKE_OFF.text(), cx),
            });
        })
        .detach();
    }

    /// The shots: the menu of whoever wrote the newest message that isn't
    /// ours, as a right-click on their name opens it.
    #[allow(dead_code)]
    pub fn debug_person_menu(&mut self, inviting: bool, at: Point<Pixels>, cx: &mut Context<Self>) {
        let me = self.client.me().0;
        if let Some(aci) = self.messages.iter().rev().find(|m| m.author != me).map(|m| m.author.clone()) {
            self.open_member_menu(aci, false, at, cx);
            if let Some(m) = self.member_menu.as_mut() {
                m.inviting = inviting;
            }
        }
    }

    /// The shots: a reason typed in the open menu's box.
    #[allow(dead_code)]
    pub fn debug_timeout_reason(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(r) = self.member_menu.as_ref().and_then(|m| m.reason.clone()) {
            r.update(cx, |s, cx| s.set_value(text.to_string(), window, cx));
        }
    }

    /// Seconds until we may post in `ch` (0: now).
    pub(super) fn slowmode_left(&self, ch: &ChannelView) -> u32 {
        if ch.slowmode == 0 {
            return 0;
        }
        let from_tree = ch.slowmode_wait.saturating_sub(self.tree_at.elapsed().as_secs() as u32);
        // Our own last send, before the tree catches up with it.
        let from_send = match self.slow_sent.get(&ch.group) {
            Some(at) if !ch.slowmode_exempt => ch.slowmode.saturating_sub(at.elapsed().as_secs() as u32),
            _ => 0,
        };
        from_tree.max(from_send)
    }

    /// Slowmode holding a send from a composer in `group` (the channel's,
    /// or a thread's in it): true, saying how long, while the wait lasts.
    /// It holds the send, not what's typed or waiting above the box: the
    /// caller keeps both (guild_core::paste::upload_refusal). Else our
    /// wait starts now, before the tree catches up with the send.
    pub(super) fn slowmode_holds(&mut self, group: &str, cx: &mut Context<Self>) -> bool {
        let Some(ch) = self.tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.group == group).cloned() else { return false };
        let left = self.slowmode_left(&ch);
        if left > 0 {
            self.notify_error(error_text(&ClientError::Slowmode { wait: left }), cx);
            return true;
        }
        if ch.slowmode > 0 {
            self.slow_sent.insert(ch.group.clone(), Instant::now());
        }
        false
    }

    /// Under the composer, right: Discord's slowmode note and countdown,
    /// in core's words (guild_core::composer_note), the phone's too.
    pub(super) fn render_slowmode_note(&self, ch: &ChannelView) -> Option<AnyElement> {
        let note = guild_core::composer_note::slowmode_note(ch.slowmode, self.slowmode_left(ch), ch.slowmode_exempt)?;
        let selector = format!("slowmode-note-{}", note.text);
        Some(
            div()
                .id("slowmode")
                .debug_selector(move || selector.clone())
                .flex()
                .items_center()
                .gap_1()
                .text_color(if note.waiting { t::text() } else { t::muted() })
                .tooltip_text(note.tip)
                .child(tw::icon("timer", px(14.)).text_color(t::muted()))
                .child(SharedString::from(note.text))
                .into_any_element(),
        )
    }

    /// In place of the composer while we're timed out: core's words,
    /// naming the server (the phone's too).
    pub(super) fn render_timeout_gate(&self, ch: &ChannelView) -> Option<AnyElement> {
        if ch.kind == "dm" || self.selected_server == HOME {
            return None;
        }
        let until = self.my_timeout()?;
        Some(self.timeout_gate_el(until))
    }

    /// Core's gate for a timeout until `until`, in place of a composer
    /// (the channel's, or a thread's).
    pub(super) fn timeout_gate_el(&self, until: u64) -> AnyElement {
        let now = crate::local_time::now_ms();
        let gate = guild_core::composer_note::timeout_gate(crate::local_time::local(until), crate::local_time::local(now), crate::local_time::clock24(), &self.server_name());
        // Not translated: a name for the tests.
        let selector = format!("timeout-gate: {}", gate.body);
        div()
            .debug_selector(move || selector.clone())
            .rounded(px(8.))
            .bg(t::sidebar())
            .border_1()
            .border_color(t::border())
            .px_4()
            .py_3()
            .flex()
            .items_center()
            .gap_3()
            .child(div().size(px(36.)).flex_none().rounded_full().bg(t::hover_strong()).flex().items_center().justify_center().child(tw::icon("clock", px(18.)).text_color(t::warning())))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(SharedString::from(gate.title)))
                    .child(div().text_sm().text_color(t::muted()).child(SharedString::from(gate.body))),
            )
            .into_any_element()
    }

    /// A right-click on someone, from the member list, a message or a
    /// mention: core's rows (guild_core::person_menu), as the phone's
    /// sheets have them, then what each opens.
    pub(super) fn render_member_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.member_menu.clone()?;
        let who = Aci(menu.aci.clone());
        // Someone who wrote here may have left since, and Signal's chats
        // have no member list.
        let mv = self.members.sections.iter().flat_map(|s| s.members.iter()).find(|m| m.aci == menu.aci).cloned();
        let name = mv.as_ref().map(|m| m.name.clone()).unwrap_or_else(|| self.client.display_name(&who));
        let timed_out = mv.as_ref().and_then(|m| m.timed_out_until).filter(|u| *u > notify::now_ms());
        let can = self.client.member_actions(&ServerId(self.selected_server.clone()), &who);
        let mut items: Vec<AnyElement> = vec![];
        // Wider with Time Out's Reason box, so core's placeholder shows whole.
        let mut wide = 220.;
        let page = menu.inviting && !can.invite_to.is_empty();
        if page {
            items = self.invite_page(&who, &can.invite_to, cx);
        }
        for row in can.rows.iter().filter(|_| !page) {
            let i = items.len();
            let w2 = who.clone();
            let item = |id: &'static str| menu_item(id, row.label.clone(), row.danger);
            match row.key.as_str() {
                "profile" => {
                    let (listed, at) = (mv.is_some() && menu.listed, menu.at);
                    items.push(
                        item("mm-profile")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.member_menu = None;
                                if listed {
                                    this.selected_member = Some(w2.0.clone());
                                    cx.notify();
                                } else {
                                    this.user_card = None;
                                    this.show_user(w2.0.clone(), at, cx);
                                }
                            }))
                            .into_any_element(),
                    );
                }
                "message" => items.push(
                    item("mm-message")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.member_menu = None;
                            this.open_dm(w2.clone(), cx);
                        }))
                        .into_any_element(),
                ),
                "introduce" => items.push(
                    item("mm-introduce")
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.member_menu = None;
                            this.open_introduce(w2.clone(), w, cx);
                        }))
                        .into_any_element(),
                ),
                "invite" => items.push(
                    item("mm-invite")
                        .justify_between()
                        .child(tw::icon("chevron-right", px(16.)).text_color(t::muted()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(m) = this.member_menu.as_mut() {
                                m.inviting = true;
                            }
                            cx.notify();
                        }))
                        .into_any_element(),
                ),
                "buzz" => items.push(
                    item("mm-buzz")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.member_menu = None;
                            this.buzz_person(w2.clone(), cx);
                            cx.notify();
                        }))
                        .into_any_element(),
                ),
                "share_location" => items.push(item("mm-share-location").on_click(cx.listener(move |this, _, w, cx| this.share_location_with(w2.clone(), w, cx))).into_any_element()),
                "apps" => self.member_app_items(&who, &mut items, cx),
                "nickname" => items.push(
                    item("mm-nickname")
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.member_menu = None;
                            crate::forms::open_nickname(cx.entity(), this, w2.clone(), w, cx);
                            cx.notify();
                        }))
                        .into_any_element(),
                ),
                "transfer" => {
                    let name = name.clone();
                    items.push(
                        item("mm-transfer")
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.member_menu = None;
                                let Some(sid) = this.server_id() else { return };
                                crate::forms::confirm_transfer(cx.entity(), sid, w2.clone(), &name, &this.server_name(), w, cx);
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                // Both while they're timed out: Remove Timeout, and the
                // lengths to change it to.
                "untimeout" => items.push(item("mm-untimeout").on_click(cx.listener(move |this, _, _, cx| this.timeout(w2.clone(), None, cx))).into_any_element()),
                "timeout" => {
                    // Core's: "Time Out Ada", or "Change Timeout" while they are.
                    let head = guild_core::lang::capitals(&row.label).into_owned();
                    items.push(div().px_2().pt_1().pb_0p5().text_xs().font_weight(FontWeight::BOLD).text_color(t::faint()).child(SharedString::from(head)).into_any_element());
                    // Core's optional reason, where the length is picked: it
                    // goes with whichever length is clicked.
                    if let Some(field) = can.timeout_reason.clone() {
                        // An empty box's words are on one line: wider where
                        // another language's are longer than English's 32.
                        wide = 280. + 7.5 * field.placeholder.chars().count().saturating_sub(32).min(16) as f32;
                        let input = match menu.reason.clone() {
                            Some(i) => i,
                            None => {
                                let i = crate::forms::reason_input(window, cx, &field);
                                if let Some(m) = self.member_menu.as_mut() {
                                    m.reason = Some(i.clone());
                                }
                                i
                            }
                        };
                        items.push(
                            div()
                                .px_1()
                                .pb_1()
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                // A box of its own, like the DM filter's: the
                                // menu's background hides the input's border.
                                .child(div().rounded(px(4.)).bg(t::input_bg()).px_2().py_1().child(gpui_kit::component::input::Input::new(&input).appearance(false)))
                                .child(div().px_1().text_xs().font_weight(FontWeight::NORMAL).text_color(t::faint()).child(SharedString::from(field.hint)))
                                .into_any_element(),
                        );
                    }
                    // Core's lengths (guild_core::choices), the phone's too.
                    for (i, c) in guild_core::choices::timeout_choices().into_iter().enumerate() {
                        let (w2, secs) = (who.clone(), c.secs);
                        items.push(menu_item(("mm-timeout", i), c.label, false).on_click(cx.listener(move |this, _, _, cx| this.timeout(w2.clone(), secs, cx))).into_any_element());
                    }
                }
                // Kick and Ban ask first, in core's words, with an optional
                // reason for the audit log.
                "kick" | "ban" => {
                    let ban = row.key == "ban";
                    let ask = if ban { can.ban_confirm.clone() } else { can.kick_confirm.clone() };
                    let (Some(ask), Some(sid)) = (ask, self.server_id()) else { continue };
                    items.push(
                        item(if ban { "mm-ban" } else { "mm-kick" })
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.member_menu = None;
                                cx.notify();
                                let (who, sid, app) = (w2.clone(), sid.clone(), cx.entity());
                                crate::forms::confirm_with_reason(w, cx, ask.clone(), move |reason, _, cx| {
                                    let (who, sid) = (who.clone(), sid.clone());
                                    app.update(cx, |a, cx| {
                                        a.run(cx, move |c| async move { if ban { c.ban_with_reason(&sid, &who, &reason).await } else { c.kick_with_reason(&sid, &who, &reason).await } })
                                    });
                                });
                            }))
                            .into_any_element(),
                    );
                }
                "report" => items.push(
                    item("mm-report")
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.member_menu = None;
                            this.open_report_member(w2.clone(), w, cx);
                        }))
                        .into_any_element(),
                ),
                "block" => {
                    let blocked = can.blocked;
                    items.push(
                        item("mm-block")
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.member_menu = None;
                                this.set_blocked_ui(w2.clone(), !blocked, w, cx);
                            }))
                            .into_any_element(),
                    );
                }
                _ => {}
            }
            // A line above each part of the menu that drew something, and
            // until when they're timed out under the one that's about it.
            if row.first && i > 0 && items.len() > i {
                items.insert(i, separator().into_any_element());
                if let (Some(line), true) = (timed_out.and_then(crate::local_time::timed_out_line), matches!(row.key.as_str(), "untimeout" | "timeout")) {
                    items.insert(i + 1, div().px_2().pt_1().text_xs().text_color(t::faint()).child(SharedString::from(line)).into_any_element());
                }
            }
        }
        if !page {
            items.extend(self.copy_rows("mm-copy", &guild_core::engine::copy_ids::CopyTarget::User { aci: menu.aci.clone() }, cx));
        }
        let panel = div()
            .id("member-menu")
            .occlude()
            .w(px(wide))
            .p_1p5()
            .rounded(px(6.))
            .bg(t::menu())
            .border_1()
            .border_color(t::border())
            .shadow_lg()
            .flex()
            .flex_col()
            .gap_0p5()
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .closes(cx.listener(|this, _, _, cx| {
                this.member_menu = None;
                cx.notify();
            }))
            .child(div().px_2().pt_1().pb_1().text_xs().text_color(t::faint()).child(tw::line(&name, px(14.))))
            .children(items);
        Some(deferred(anchored().position(menu.at).snap_to_window_with_margin(px(8.)).child(narrow::within(panel, px(self.window_height())))).with_priority(2).into_any_element())
    }

    /// A bot's user commands: `/name @them`, where core says (in a
    /// server, into a channel that takes ours; on ourselves too).
    fn member_app_items(&mut self, who: &Aci, items: &mut Vec<AnyElement>, cx: &mut Context<Self>) {
        let in_server = self.selected_server != HOME;
        let apps = if guild_core::menu_words::apps_shown(in_server, self.current_channel().is_some_and(|c| c.can_send)) { self.menu_commands("user") } else { vec![] };
        if apps.is_empty() {
            return;
        }
        items.push(div().px_2().pt_1().pb_0p5().text_xs().font_weight(FontWeight::BOLD).text_color(t::faint()).words(guild_core::lang::capitals(guild_core::menu_words::APPS.text())).into_any_element());
        for (i, c) in apps.into_iter().enumerate() {
            let (w2, name) = (who.clone(), c.name.clone());
            let label = if c.description.is_empty() { format!("/{}", c.name) } else { c.description.clone() };
            items.push(
                menu_item(("mm-app", i), label, false)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.member_menu = None;
                        this.use_on_member(name.clone(), w2.clone(), cx);
                    }))
                    .into_any_element(),
            );
        }
    }

    /// Invite to Server's page, in the menu's place as the notification
    /// rows' are (notify_menu.rs): a row back, then core's servers. A
    /// click invites them as the server's Invite dialog does.
    fn invite_page(&mut self, who: &Aci, servers: &[guild_core::person_menu::InviteServer], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut v = vec![div()
            .id("mm-invite-back")
            .debug_selector(|| "mm-invite-back".into())
            .h(px(32.))
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .rounded(px(4.))
            .text_color(t::muted())
            .cursor_pointer()
            .hover(|s| s.bg(t::hover_strong()).text_color(t::text()))
            .child(tw::icon("chevron-left", px(16.)).text_color(t::muted()))
            .child(guild_core::person_menu::INVITE_TO_SERVER.text())
            .says(guild_core::person_menu::INVITE_TO_SERVER.text())
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(m) = this.member_menu.as_mut() {
                    m.inviting = false;
                }
                cx.notify();
            }))
            .into_any_element()];
        let mut list = div().id("mm-invite-list").max_h(px(320.)).overflow_y_scroll().flex().flex_col();
        for (i, s) in servers.iter().enumerate() {
            let (sid, w2) = (ServerId(s.id.clone()), who.clone());
            let label = s.icon_emoji.iter().map(|e| format!("{e} ")).collect::<String>() + &s.name;
            list = list.child(
                menu_item(("mm-invite-server", i), "", false).debug_selector({
                    let name = s.name.clone();
                    move || format!("invite-to-{name}")
                })
                .flex_none()
                .child(div().min_w(px(0.)).child(tw::line(&label, px(16.))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.member_menu = None;
                    this.invite_to(sid.clone(), w2.clone(), cx);
                    cx.notify();
                })),
            );
        }
        v.push(list.into_any_element());
        v
    }
}

#[cfg(test)]
mod tests {
    use super::error_text;
    use guild_core::automod::Reason;
    use guild_core::ClientError;

    /// Core's words (crate::client::refusal, vectors/user_text.json), as
    /// the phone shows them.
    #[test]
    fn refusals_are_cores_words() {
        assert_eq!(error_text(&ClientError::Slowmode { wait: 90 }), "Slowmode is on: you can send another message in 1m 30s.");
        assert_eq!(error_text(&ClientError::AutoMod { reason: Reason::Word { word: "owl*".into() } }), "Your message was blocked by AutoMod: it contains “owl”.");
        assert_eq!(error_text(&ClientError::AutoMod { reason: Reason::Mentions { count: 6 } }), "Blocked by AutoMod: too many mentions (6).");
    }
}
