//! Discord's app commands from menus, and bots' select menus.
//!
//! A message's hover bar has "Apps" when a bot in the server has message
//! commands: picking one sends `/name` as a reply to that message. A
//! member's right-click menu lists user commands: picking one sends
//! `/name @them`. Either way it's an ordinary message, so people on
//! Signal's own apps can use them too, by typing.
//!
//! A select menu under a bot's message opens its choices: one click sends
//! a single choice; with more allowed, tick them and send.
//!
//! A bot's answer for us alone (Discord's ephemeral reply) shows in its
//! channel with "Only you can see this · Dismiss message".

use super::*;
use guild_core::control::Button;

#[derive(Clone)]
pub(super) struct AppsMenu {
    pub target: MessageRef,
    pub at: Point<Pixels>,
}

#[derive(Clone)]
pub(super) struct SelectPopup {
    pub group: String,
    pub bot: String,
    pub sent_at: u64,
    pub menu: Button,
    pub picked: Vec<String>,
    pub at: Point<Pixels>,
}

/// A choice's or command's name, and a smaller line under it.
fn label(text: &str, detail: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w(px(0.))
        .child(tw::line(text, px(18.)))
        .when(!detail.is_empty(), |d| d.child(div().text_xs().text_color(t::faint()).child(tw::line(detail, px(14.)))))
}

fn item(id: impl Into<ElementId>, text: &str, detail: &str) -> Stateful<Div> {
    div()
        .id(id)
        .px_2()
        .py_1()
        .rounded(px(4.))
        .text_color(t::text())
        .cursor_pointer()
        .hover(|s| s.bg(t::accent()).text_color(t::on_accent()))
        .child(label(text, detail))
        .says(guild_core::spoken::line([text.to_string(), detail.to_string()]))
}

fn panel(id: &'static str, width: f32) -> Stateful<Div> {
    div()
        .id(id)
        .occlude()
        .w(px(width))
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
}

impl GuildApp {
    /// The server's commands used from menus: "message" or "user" ones.
    pub(super) fn menu_commands(&self, kind: &str) -> Vec<CommandView> {
        self.app_commands.iter().filter(|c| c.kind == kind).cloned().collect()
    }

    pub(super) fn open_apps_menu(&mut self, target: MessageRef, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.apps_menu = Some(AppsMenu { target, at });
        cx.notify();
    }

    /// Open the Apps menu on the newest message with that text (the shots do).
    #[allow(dead_code)]
    pub fn debug_apps_menu(&mut self, body: &str, at: Point<Pixels>, cx: &mut Context<Self>) {
        let hit = self.messages.iter().rev().find(|m| m.body == body).and_then(|m| Some(MessageRef { group: group_id(&m.group).ok()?, author: Aci(m.author.clone()), sent_at: m.sent_at }));
        if let Some(target) = hit {
            self.open_apps_menu(target, at, cx);
        }
    }

    pub(super) fn render_apps_menu(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.apps_menu.clone()?;
        let commands = self.menu_commands("message");
        let mut p = panel("apps-menu", 240.)
            .closes(cx.listener(|this, _, _, cx| {
                this.apps_menu = None;
                cx.notify();
            }))
            .child(div().px_2().pt_1().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::faint()).words("APPS"));
        for (i, c) in commands.into_iter().enumerate() {
            let (target, name) = (menu.target.clone(), c.name.clone());
            let label = if c.description.is_empty() { format!("/{}", c.name) } else { c.description.clone() };
            p = p.child(item(("apps-menu-item", i), &label, &format!("/{} · {}", c.name, c.bot_name)).on_click(cx.listener(move |this, _, _, cx| {
                this.apps_menu = None;
                let (target, name) = (target.clone(), name.clone());
                this.run(cx, move |c| async move { c.use_on_message(&target, &name).await.map(|_| ()) });
            })));
        }
        Some(deferred(anchored().position(menu.at).snap_to_window_with_margin(px(8.)).child(narrow::within(p, px(self.window_height())))).with_priority(2).into_any_element())
    }

    /// A user command on a member: `/name @them`.
    pub(super) fn use_on_member(&mut self, command: String, who: Aci, cx: &mut Context<Self>) {
        let Some(g) = self.selected_group.as_ref().and_then(|g| group_id(g).ok()) else { return };
        let text = format!("/{command} <@{}>", who.0);
        self.run(cx, move |c| async move { c.send_text(&g, &text, None).await.map(|_| ()) });
    }

    /// Under a bot's answer only we can see: say so, and offer to put it away.
    pub(super) fn render_ephemeral_note(&mut self, ix: usize, m: &MessageView, cx: &mut Context<Self>) -> AnyElement {
        let (group, bot, sent_at) = (m.group.clone(), Aci(m.author.clone()), m.sent_at);
        div()
            .mt_1()
            .flex()
            .items_center()
            .gap_1()
            .text_xs()
            .text_color(t::muted())
            .child(tw::icon("eye", px(14.)).text_color(t::muted()))
            .words(guild_core::server_words::people::WORDS.only_you.text())
            .child("·")
            .child(
                div()
                    .id(("dismiss-ephemeral", ix))
                    .text_color(t::link())
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .child(guild_core::server_words::people::WORDS.dismiss_message.text())
                    .says(guild_core::server_words::people::WORDS.dismiss_message.text())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Ok(g) = group_id(&group) {
                            this.client.dismiss_ephemeral(&g, &bot, sent_at);
                        }
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    // ----------------------------------------------------------- select menus

    pub(super) fn open_select(&mut self, group: String, bot: String, sent_at: u64, menu: Button, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.select_popup = Some(SelectPopup { group, bot, sent_at, menu, picked: vec![], at });
        cx.notify();
    }

    /// Open the newest select menu with that placeholder (the shots do).
    #[allow(dead_code)]
    pub fn debug_open_select(&mut self, label: &str, picked: &[&str], at: Point<Pixels>, cx: &mut Context<Self>) {
        let hit = self.messages.iter().rev().find_map(|m| m.buttons.iter().find(|b| b.is_select() && b.label == label).map(|b| (m.group.clone(), m.author.clone(), m.sent_at, b.clone())));
        if let Some((group, bot, sent_at, menu)) = hit {
            self.open_select(group, bot, sent_at, menu, at, cx);
            if let Some(s) = self.select_popup.as_mut() {
                s.picked = picked.iter().map(|p| p.to_string()).collect();
            }
        }
    }

    /// Send what's ticked in the open select menu (the shots do).
    #[allow(dead_code)]
    pub fn debug_send_select(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = self.select_popup.clone() {
            self.send_pick(&s, s.picked.clone(), cx);
        }
    }

    /// Use a message command from the open Apps menu (the shots do).
    #[allow(dead_code)]
    pub fn debug_use_app(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(menu) = self.apps_menu.take() {
            let name = name.to_string();
            self.run(cx, move |c| async move { c.use_on_message(&menu.target, &name).await.map(|_| ()) });
        }
        cx.notify();
    }

    fn send_pick(&mut self, s: &SelectPopup, values: Vec<String>, cx: &mut Context<Self>) {
        self.select_popup = None;
        let Ok(g) = group_id(&s.group) else { return };
        let (bot, sent_at, id) = (Aci(s.bot.clone()), s.sent_at, s.menu.id.clone());
        self.run(cx, move |c| async move { c.pick(&g, &bot, sent_at, &id, values).await });
        cx.notify();
    }

    pub(super) fn render_select_popup(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let s = self.select_popup.clone()?;
        let max = s.menu.max_picks();
        let single = max <= 1;
        let mut p = panel("select-popup", 320.).closes(cx.listener(|this, _, _, cx| {
            this.select_popup = None;
            cx.notify();
        }));
        if !single {
            // The rule's words are core's, as the phone's are.
            let rule = guild_core::views::message::select_rule(&s.menu);
            p = p.child(div().px_2().pt_1().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::faint()).words(rule.to_uppercase()));
        }
        for (i, o) in s.menu.options.iter().enumerate() {
            let on = s.picked.contains(&o.value);
            let (s2, value) = (s.clone(), o.value.clone());
            let row = if single {
                item(("select-option", i), &o.label, &o.description).on_click(cx.listener(move |this, _, _, cx| this.send_pick(&s2, vec![value.clone()], cx)))
            } else {
                let full = s.picked.len() >= max && !on;
                div()
                    .id(("select-option-row", i))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded(px(4.))
                    .when(full, |d| d.opacity(0.5))
                    .when(!full, |d| d.cursor_pointer().hover(|h| h.bg(t::hover_strong())))
                    .child(
                        div()
                            .size(px(18.))
                            .flex_none()
                            .rounded(px(4.))
                            .border_1()
                            .border_color(if on { t::accent() } else { t::faint() })
                            .when(on, |d| d.bg(t::accent()).flex().items_center().justify_center().child(tw::icon("check", px(14.)).text_color(gpui::white())))
                    )
                    .child(label(&o.label, &o.description).flex_1())
                    .when(!full, |d| {
                        d.says_row(Role::CheckBox, o.label.clone()).aria_toggled(on.into()).on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(sp) = this.select_popup.as_mut() {
                                if let Some(at) = sp.picked.iter().position(|v| v == &value) {
                                    sp.picked.remove(at);
                                } else {
                                    sp.picked.push(value.clone());
                                }
                            }
                            cx.notify();
                        }))
                    })
            };
            p = p.child(row);
        }
        if !single {
            let ok = s.menu.accepts(&s.picked);
            let s2 = s.clone();
            p = p.child(div().pt_1().flex().justify_end().child(
                div()
                    .id("select-send")
                    .h(px(32.))
                    .px_4()
                    .flex()
                    .items_center()
                    .rounded(px(4.))
                    .bg(t::accent())
                    .text_color(gpui::white())
                    .child(guild_core::server_words::people::WORDS.send_picks.text())
                    .says(guild_core::server_words::people::WORDS.send_picks.text())
                    .when(!ok, |d| d.opacity(0.5).cursor_not_allowed())
                    .when(ok, |d| d.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| this.send_pick(&s2, s2.picked.clone(), cx)))),
            ));
        }
        Some(deferred(anchored().position(s.at).snap_to_window_with_margin(px(8.)).child(narrow::within(p, px(self.window_height())))).with_priority(2).into_any_element())
    }
}
