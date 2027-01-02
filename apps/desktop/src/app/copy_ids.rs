//! Developer Mode on the computer (see DESIGN.md, Developer Mode): what
//! core's `copy_items` offers, drawn at the foot of each right-click menu
//! (a server's, a category's, a channel's or chat's, a member's) and on the
//! cards that stand in for one (someone's card, a custom emoji's, a sticker
//! pack's). A message, a thread or a forum post had no menu: a right-click
//! opens one with only these (a message's has Mark Unread and Forward
//! first, from mark_unread.rs and forward.rs). Each item puts its text on the clipboard and
//! closes the menu; nothing else happens to it.

use super::*;
use gpui_kit::component::switch::Switch;
use guild_core::engine::copy_ids::{CopyItem, CopyTarget};

#[cfg(test)]
mod ui_tests;

/// A menu of only what core offers to copy, where nothing else has one.
#[derive(Clone)]
pub(super) struct CopyMenu {
    pub title: Option<String>,
    pub items: Vec<CopyItem>,
    pub at: Point<Pixels>,
    /// A message's menu: Mark Unread first, where its `can_mark_unread`
    /// says (mark_unread.rs).
    pub mark_unread: Option<MessageRef>,
    /// A message's menu, on one with reactions: View Reactions (people.rs).
    pub reactions: Option<MessageRef>,
    /// A message's menu: Forward, where its `can_forward` says (forward.rs).
    pub forward: Option<MessageRef>,
    /// A message's menu: Reply Privately, where its `can_reply_privately`
    /// says (reply_privately.rs).
    pub privately: Option<MessageRef>,
}

fn line() -> Div {
    div().h(px(1.)).mx_1().my_0p5().bg(t::hover_strong())
}

impl GuildApp {
    /// Core's items for `target` as menu rows, below a line (none when it
    /// offers nothing).
    pub(super) fn copy_rows(&mut self, id: &'static str, target: &CopyTarget, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let items = self.client.copy_items(target);
        if items.is_empty() {
            return vec![];
        }
        let mut rows = vec![line().into_any_element()];
        rows.extend(self.copy_item_rows(id, items, cx));
        rows
    }

    /// The rows themselves: a message's text first, then the ids below a
    /// line of their own.
    fn copy_item_rows(&mut self, id: &'static str, items: Vec<CopyItem>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = vec![];
        let mut after_text = false;
        for (i, item) in items.into_iter().enumerate() {
            if item.id && after_text {
                rows.push(line().into_any_element());
            }
            after_text = !item.id;
            let text = item.text;
            let selector = format!("copy-row-{}", item.label);
            rows.push(
                moderation::menu_item((id, i), item.label, false)
                    .debug_selector(move || selector.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        crate::copied::copy(text.clone(), crate::copied::What::Text, cx);
                        this.close_copy_menus(cx);
                    }))
                    .into_any_element(),
            );
        }
        rows
    }

    /// Every menu an item can be in, and the cards.
    fn close_copy_menus(&mut self, cx: &mut Context<Self>) {
        self.copy_menu = None;
        self.chan_menu = None;
        self.cat_menu = None;
        self.server_menu = false;
        self.server_menu_page = None;
        self.rail_menu = None;
        self.member_menu = None;
        self.user_card = None;
        self.viewing.emoji = None;
        cx.notify();
    }

    /// A right-click on something with no menu of its own: a menu with
    /// core's items, if it offers any (a message's text, or Developer
    /// Mode's ids).
    pub(super) fn open_copy_menu(&mut self, title: Option<String>, target: CopyTarget, at: Point<Pixels>, cx: &mut Context<Self>) {
        let items = self.client.copy_items(&target);
        if items.is_empty() {
            return;
        }
        self.chan_menu = None;
        self.cat_menu = None;
        self.member_menu = None;
        self.copy_menu = Some(CopyMenu { title, items, at, mark_unread: None, reactions: None, forward: None, privately: None });
        cx.notify();
    }

    /// A message's right-click: Mark Unread (`mark_unread`, from its
    /// `can_mark_unread`) and Forward, then its text and ids.
    pub(super) fn open_message_menu(&mut self, m: &MessageRef, mark_unread: bool, at: Point<Pixels>, cx: &mut Context<Self>) {
        let target = CopyTarget::Message { group: m.group.to_base64(), author: m.author.0.clone(), sent_at: m.sent_at };
        let items = self.client.copy_items(&target);
        let reactions = self.messages.iter().any(|x| x.sent_at == m.sent_at && x.author == m.author.0 && !x.reactions.is_empty()).then(|| m.clone());
        let in_thread = self.thread.iter().flat_map(|t| &t.messages);
        let may = self.messages.iter().chain(in_thread).filter(|x| x.sent_at == m.sent_at && x.author == m.author.0).map(|x| &x.actions);
        let forward = may.clone().any(|a| a.can_forward).then(|| m.clone());
        let privately = may.clone().any(|a| a.can_reply_privately).then(|| m.clone());
        if !mark_unread && reactions.is_none() && forward.is_none() && privately.is_none() && items.is_empty() {
            return;
        }
        self.chan_menu = None;
        self.cat_menu = None;
        self.member_menu = None;
        self.copy_menu = Some(CopyMenu { title: None, items, at, mark_unread: mark_unread.then(|| m.clone()), reactions, forward, privately });
        cx.notify();
    }

    /// A thread's or forum post's right-click, from the threads list, a
    /// thread's chip, or a forum.
    pub(super) fn open_thread_menu(&mut self, tv: &ThreadView, at: Point<Pixels>, cx: &mut Context<Self>) {
        let target = CopyTarget::Thread { group: tv.group.clone(), thread: tv.id.clone() };
        self.open_copy_menu(Some(tv.name.clone()), target, at, cx);
    }

    pub(super) fn render_copy_menu(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.copy_menu.clone()?;
        let rows = self.copy_item_rows("copy-menu-item", menu.items.clone(), cx);
        let mut mark_unread: Vec<AnyElement> = menu.mark_unread.clone().map(|r| self.mark_unread_row(r, cx)).into_iter().collect();
        mark_unread.extend(menu.privately.clone().map(|r| self.reply_privately_row(r, cx)));
        mark_unread.extend(menu.forward.clone().map(|r| self.forward_row(r, cx)));
        mark_unread.extend(menu.reactions.clone().and_then(|r| self.view_reactions_row(&r, cx)));
        // A line between them and what's copied.
        if !mark_unread.is_empty() && !rows.is_empty() {
            mark_unread.push(line().into_any_element());
        }
        let panel = div()
            .id("copy-menu")
            .occlude()
            .w(px(232.))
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
                this.copy_menu = None;
                cx.notify();
            }))
            .children(menu.title.as_deref().map(|t| div().px_2().pt_1().pb_1().text_xs().text_color(t::faint()).child(tw::line(t, px(14.)))))
            .children(mark_unread)
            .children(rows);
        Some(deferred(anchored().position(menu.at).snap_to_window_with_margin(px(8.)).child(narrow::within(panel, px(self.window_height())))).with_priority(2).into_any_element())
    }

    pub(super) fn set_developer_mode(&mut self, on: bool, cx: &mut Context<Self>) {
        self.client.set_developer_mode(on);
        cx.notify();
    }

    /// The shots and tests: the newest message with text's menu, as a
    /// right-click on it opens.
    #[allow(dead_code)]
    pub fn debug_message_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let newest = self.messages.iter().rev().find(|m| !m.body.is_empty() && m.sending.is_none() && !m.ephemeral);
        if let Some((r, mark)) = newest.and_then(|m| Some((MessageRef { group: group_id(&m.group).ok()?, author: Aci(m.author.clone()), sent_at: m.sent_at }, m.actions.can_mark_unread))) {
            self.open_message_menu(&r, mark, at, cx);
        }
    }

    #[allow(dead_code)]
    pub fn debug_developer_mode(&mut self, on: bool, cx: &mut Context<Self>) {
        self.set_developer_mode(on, cx);
    }
}

/// User Settings → Advanced: Developer Mode.
pub fn settings_section(app: Entity<GuildApp>, on: bool) -> Div {
    let w = guild_core::server_words::people::WORDS;
    div()
        .flex()
        .flex_col()
        .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(w.advanced_heading.text()))
        .child(
            div()
                .pt_1()
                .pb_4()
                .flex()
                .items_start()
                .gap_4()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(div().text_color(t::text_strong()).child(w.developer_mode.text()))
                        .child(div().text_sm().text_color(t::muted()).child(w.developer_note.text())),
                )
                .child(div().flex_none().debug_selector(|| "developer-mode".into()).child(Switch::new("developer-mode").accessibility_label(w.developer_mode.text()).checked(on).on_click(move |on: &bool, _, cx| {
                    let on = *on;
                    app.update(cx, |a, cx| a.set_developer_mode(on, cx));
                }))),
        )
}
