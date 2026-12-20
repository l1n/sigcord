//! Discord's moderation that Signal lacks: timeouts (from the member
//! context menu, with core's optional reason beside the lengths) and
//! slowmode (a countdown under the composer). Core enforces both; here we
//! show them, and say why a send or react failed.

use super::*;
use guild_core::ClientError;

/// Discord's timeout choices.
pub(super) const TIMEOUTS: [(&str, u64); 6] = [
    ("60 Seconds", 60),
    ("5 Minutes", 300),
    ("10 Minutes", 600),
    ("1 Hour", 3_600),
    ("1 Day", 86_400),
    ("1 Week", 7 * 86_400),
];

#[derive(Clone)]
pub(super) struct MemberMenu {
    pub aci: String,
    pub at: Point<Pixels>,
    /// Time Out's reason box, made when the menu first draws it.
    pub reason: Option<Entity<gpui_kit::component::input::InputState>>,
}

/// What to tell the person when core refuses: core's words, as the phone's.
pub(super) fn error_text(e: &ClientError) -> String {
    e.user_text(crate::local_time::now_ms())
}

pub(super) fn menu_item(id: impl Into<ElementId>, label: impl Into<SharedString>, danger: bool) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(32.))
        .px_2()
        .flex()
        .items_center()
        .rounded(px(4.))
        .text_color(if danger { t::danger() } else { t::text() })
        .cursor_pointer()
        .hover(move |s| if danger { s.bg(t::danger()).text_color(t::on_fill()) } else { s.bg(t::accent()).text_color(t::on_accent()) })
        .child(label.into())
}

fn separator() -> Div {
    div().h(px(1.)).mx_1().my_0p5().bg(t::hover_strong())
}

impl GuildApp {
    pub fn open_member_menu(&mut self, aci: String, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.member_menu = Some(MemberMenu { aci, at, reason: None });
        cx.notify();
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
            Some(at) if !self.slowmode_exempt() => ch.slowmode.saturating_sub(at.elapsed().as_secs() as u32),
            _ => 0,
        };
        from_tree.max(from_send)
    }

    /// Channel managers aren't held by slowmode (core's rule).
    pub(super) fn slowmode_exempt(&self) -> bool {
        self.tree.can.manage_channels
    }

    /// Under the composer, right: Discord's slowmode note and countdown.
    pub(super) fn render_slowmode_note(&self, ch: &ChannelView) -> Option<AnyElement> {
        if ch.slowmode == 0 {
            return None;
        }
        let left = self.slowmode_left(ch);
        let tip = format!(
            "Members can send one message every {}{}",
            guild_core::fmt::long_duration(u64::from(ch.slowmode)),
            if self.slowmode_exempt() { ". You manage channels, so it doesn't hold you." } else { "." }
        );
        Some(
            div()
                .id("slowmode")
                .flex()
                .items_center()
                .gap_1()
                .text_color(if left > 0 { t::text() } else { t::muted() })
                .tooltip_text(tip)
                .child(tw::icon("timer", px(14.)).text_color(t::muted()))
                .child(SharedString::from(if left > 0 {
                    guild_core::fmt::short_duration(u64::from(left))
                } else if self.slowmode_exempt() {
                    "Slowmode is enabled, but you're exempt".to_string()
                } else {
                    "Slowmode is enabled".to_string()
                }))
                .into_any_element(),
        )
    }

    /// In place of the composer while we're timed out.
    pub(super) fn render_timeout_gate(&self, ch: &ChannelView) -> Option<AnyElement> {
        if ch.kind == "dm" || self.selected_server == HOME {
            return None;
        }
        let until = self.my_timeout()?;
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
                .child(div().size(px(36.)).flex_none().rounded_full().bg(t::hover_strong()).flex().items_center().justify_center().child(tw::icon("clock", px(18.)).text_color(t::warning())))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(SharedString::from(format!("You're timed out until {}", crate::local_time::when_label(until)))))
                        .child(div().text_sm().text_color(t::muted()).child(SharedString::from(format!("A moderator of {} timed you out. You can read, but not send messages or react.", self.server_name())))),
                )
                .into_any_element(),
        )
    }

    /// Right-click on a member: profile, message, timeout, block.
    pub(super) fn render_member_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.member_menu.clone()?;
        let mv = self.members.sections.iter().flat_map(|s| s.members.iter()).find(|m| m.aci == menu.aci).cloned()?;
        let who = Aci(mv.aci.clone());
        let is_me = who == self.client.me();
        let timed_out = mv.timed_out_until.filter(|u| *u > notify::now_ms());
        // Core's answer: below us, and never an administrator.
        let can = self.server_id().map(|sid| self.client.member_actions(&sid, &who)).unwrap_or_default();
        let can_timeout = if timed_out.is_some() { can.untimeout } else { can.timeout };
        let blocked = self.is_blocked(&who);
        let mut items: Vec<AnyElement> = vec![];
        // Wider with Time Out's Reason box, so core's placeholder shows whole.
        let mut wide = false;
        let aci = mv.aci.clone();
        items.push(
            menu_item("mm-profile", "Profile", false)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.member_menu = None;
                    this.selected_member = Some(aci.clone());
                    cx.notify();
                }))
                .into_any_element(),
        );
        if !is_me {
            let w2 = who.clone();
            items.push(
                menu_item("mm-message", "Message", false)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.member_menu = None;
                        this.open_dm(w2.clone(), cx);
                    }))
                    .into_any_element(),
            );
        }
        // A bot's user commands: `/name @them`.
        let apps = if self.current_channel().is_some_and(|c| c.can_send) { self.menu_commands("user") } else { vec![] };
        if !apps.is_empty() {
            items.push(separator().into_any_element());
            items.push(div().px_2().pt_1().pb_0p5().text_xs().font_weight(FontWeight::BOLD).text_color(t::faint()).child("APPS").into_any_element());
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
        if can_timeout {
            items.push(separator().into_any_element());
            if let Some(until) = timed_out {
                items.push(div().px_2().pt_1().text_xs().text_color(t::faint()).child(SharedString::from(format!("Timed out until {}", crate::local_time::when_label(until)))).into_any_element());
                let w2 = who.clone();
                items.push(menu_item("mm-untimeout", "Remove Timeout", true).on_click(cx.listener(move |this, _, _, cx| this.timeout(w2.clone(), None, cx))).into_any_element());
            } else {
                items.push(
                    div().px_2().pt_1().pb_0p5().text_xs().font_weight(FontWeight::BOLD).text_color(t::faint()).child(SharedString::from(format!("TIME OUT {}", mv.name.to_uppercase()))).into_any_element(),
                );
                // Core's optional reason, where the length is picked: it
                // goes with whichever length is clicked.
                if let Some(field) = can.timeout_reason.clone() {
                    wide = true;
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
                for (i, (label, secs)) in TIMEOUTS.iter().enumerate() {
                    let (w2, secs) = (who.clone(), *secs);
                    items.push(menu_item(("mm-timeout", i), *label, false).on_click(cx.listener(move |this, _, _, cx| this.timeout(w2.clone(), Some(secs), cx))).into_any_element());
                }
            }
        }
        if !is_me {
            items.push(separator().into_any_element());
            items.extend(self.report_member_item(&who, cx));
            let w2 = who.clone();
            items.push(
                menu_item("mm-block", if blocked { "Unblock" } else { "Block" }, !blocked)
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.member_menu = None;
                        this.set_blocked_ui(w2.clone(), !blocked, w, cx);
                    }))
                    .into_any_element(),
            );
        }
        let panel = div()
            .id("member-menu")
            .occlude()
            .w(px(if wide { 280. } else { 220. }))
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
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.member_menu = None;
                cx.notify();
            }))
            .child(div().px_2().pt_1().pb_1().text_xs().text_color(t::faint()).child(tw::line(&mv.name, px(14.))))
            .children(items);
        Some(deferred(anchored().position(menu.at).snap_to_window_with_margin(px(8.)).child(panel)).with_priority(2).into_any_element())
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
