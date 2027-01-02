//! The mute and notification rows of the computer's menus: a server's
//! (its menu and its icon's on the rail), a category's, a channel's and a
//! chat's. Which rows, their words and order, and what their pages offer
//! are core's (guild_core::notify_menu), as the phone's sheets draw them:
//! Mute … opens its lengths, Unmute … (with until when) unmutes at once,
//! Notification Settings opens the levels. Discord's are submenus; here a
//! row's page takes the menu's place, with a row back, as the menus'
//! other pages do.

use super::*;
use guild_core::notify_menu::{Entry, EntryKind, Place};

#[cfg(test)]
mod ui_tests;

impl GuildApp {
    /// Core's entries for `target` (a server's id, a category's
    /// `category_target`, or a chat's group), from its setting now.
    pub(super) fn notify_entries(&self, target: &str, place: &Place) -> Vec<Entry> {
        let s = self.client.notify_setting(target);
        let until = s.muted_until.filter(|t| *t != u64::MAX).map(crate::local_time::local);
        let now = crate::local_time::local(crate::local_time::now_ms());
        guild_core::notify_menu::entries(place, s.level, notify::muted_now(&s), until, now, crate::local_time::clock24())
    }

    /// The menu's rows for `target`, each named `{prefix}-notify-{i}`.
    /// A row with a page calls `open` with it (the menu shows it next);
    /// Unmute unmutes and closes the menus.
    pub(super) fn notify_rows(&mut self, prefix: &str, target: &str, place: &Place, open: impl Fn(&mut GuildApp, EntryKind) + Clone + 'static, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let entries = self.notify_entries(target, place);
        entries
            .into_iter()
            .enumerate()
            .map(|(i, e)| {
                let id = SharedString::from(format!("{prefix}-notify-{i}"));
                let row = moderation::menu_item(id, e.label.clone(), false);
                match e.kind {
                    EntryKind::Unmute => {
                        let tg = target.to_string();
                        row.h_auto()
                            .min_h(px(32.))
                            .py_1()
                            .flex_col()
                            .items_start()
                            .justify_center()
                            .children(e.note.map(|n| div().text_xs().text_color(t::faint()).child(SharedString::from(n))))
                            .on_click(cx.listener(move |this, _, _, cx| this.mute(&tg, None, cx)))
                            .into_any_element()
                    }
                    kind => {
                        let open = open.clone();
                        row.justify_between()
                            .child(tw::icon("chevron-right", px(16.)).text_color(t::muted()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                open(this, kind);
                                cx.notify();
                            }))
                            .into_any_element()
                    }
                }
            })
            .collect()
    }

    /// The page of `target`'s `page` row: a row back (its label), then its
    /// lengths or levels, each setting it and closing the menus, and the
    /// page's note.
    pub(super) fn notify_page(&mut self, prefix: &str, target: &str, place: &Place, page: EntryKind, back: impl Fn(&mut GuildApp) + 'static, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(e) = self.notify_entries(target, place).into_iter().find(|e| e.kind == page) else { return vec![] };
        let item = |id: SharedString, label: SharedString| {
            let selector = format!("notify-item-{label}");
            div()
                .id(id)
                .debug_selector(move || selector.clone())
                .min_h(px(32.))
                .px_2()
                .py_1()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .rounded(px(4.))
                .text_color(t::text())
                .cursor_pointer()
                .hover(|s| s.bg(t::accent()).text_color(t::on_accent()))
                // On two lines when it's long: what's beside it stays in.
                .child(div().flex_1().min_w(px(0.)).child(label.clone()))
                .says(label)
        };
        let back_selector = format!("{prefix}-notify-back");
        let mut v: Vec<AnyElement> = vec![div()
            .id(SharedString::from(back_selector.clone()))
            .debug_selector(move || back_selector.clone())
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
            .child(SharedString::from(e.label.clone()))
            .says(e.label.clone())
            .on_click(cx.listener(move |this, _, _, cx| {
                back(this);
                cx.notify();
            }))
            .into_any_element()];
        for (i, c) in e.lengths.into_iter().enumerate() {
            let (tg, dur) = (target.to_string(), c.secs.map(|s| s * 1000));
            v.push(item(format!("{prefix}-mute-{i}").into(), c.label.into()).on_click(cx.listener(move |this, _, _, cx| this.mute(&tg, Some(dur), cx))).into_any_element());
        }
        for (i, c) in e.levels.into_iter().enumerate() {
            let (tg, level, on) = (target.to_string(), c.level, c.on);
            v.push(
                item(format!("{prefix}-level-{i}").into(), c.label.into())
                    .child(
                        div()
                            .size(px(16.))
                            .flex_none()
                            .rounded_full()
                            .border_2()
                            .border_color(if on { t::text_strong() } else { t::muted() })
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(on, |d| d.child(div().size(px(6.)).rounded_full().bg(t::text_strong()))),
                    )
                    .aria_toggled(on.into())
                    .on_click(cx.listener(move |this, _, _, cx| this.set_level(&tg, level, cx)))
                    .into_any_element(),
            );
        }
        if let Some(note) = e.footnote {
            v.push(div().px_2().pt_1().pb_0p5().max_w(px(220.)).text_xs().text_color(t::faint()).child(SharedString::from(note)).into_any_element());
        }
        v
    }

    /// A chat's or channel's place, from the tree: a 1:1 chat named by who
    /// it's with, a server's channel with whether a category holds it.
    pub(super) fn chat_place(&self, group: &str, kind: &str) -> Place {
        let cat = self.tree.categories.iter().find(|c| c.channels.iter().any(|ch| ch.group == group));
        let ch = cat.and_then(|c| c.channels.iter().find(|ch| ch.group == group));
        Place {
            kind: kind.to_string(),
            name: ch.map(|c| c.name.clone()).unwrap_or_default(),
            note_to_self: ch.is_some_and(|c| c.note_to_self),
            in_category: cat.is_some_and(|c| c.id.is_some()) && !matches!(kind, "dm" | "group"),
        }
    }
}

pub(super) fn server_place() -> Place {
    Place { kind: "server".into(), ..Default::default() }
}

pub(super) fn category_place() -> Place {
    Place { kind: "category".into(), ..Default::default() }
}

impl GuildApp {
    /// The shots: the open menu's row page (or none).
    #[allow(dead_code)]
    pub fn debug_menu_page(&mut self, page: Option<EntryKind>, cx: &mut Context<Self>) {
        if let Some(m) = self.chan_menu.as_mut() {
            m.page = page;
        }
        if let Some(m) = self.cat_menu.as_mut() {
            m.page = page;
        }
        if let Some(m) = self.rail_menu.as_mut() {
            m.page = page;
        }
        if self.server_menu {
            self.server_menu_page = page;
        }
        cx.notify();
    }
}
