//! Recent emoji and quick reactions on the desktop (see DESIGN.md, Recent
//! emoji and quick reactions): the hover bar's quick reactions, the
//! picker's Frequently Used, and Customize Reactions. The lists are the
//! core's, the same on the phones.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::WindowExt as _;
use guild_core::emoji::{catalog, category_name, CatalogEntry, CATEGORIES};
use guild_core::emoji_use::{QuickSource, RecentEmoji};
use std::sync::LazyLock;

impl GuildApp {
    /// The hover bar's quick reactions, before Add Reaction, as Signal's
    /// row of six: a click puts one on, or takes ours back.
    pub(super) fn quick_bar(&mut self, ix: usize, mref: &MessageRef, m: &MessageView, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let words = guild_core::spoken::words();
        let mut bar: Vec<AnyElement> = self
            .client
            .quick_reactions()
            .into_iter()
            .enumerate()
            .map(|(qi, e)| {
                let emoji = ReactionEmoji::Unicode(e.clone());
                let mine = m.reactions.iter().any(|r| r.me && r.emoji == emoji);
                let target = mref.clone();
                let tip = guild_core::emoji::shortcode_of(&e).map(|c| format!(":{c}:")).unwrap_or_else(|| e.clone());
                div()
                    .id(("act-quick", ix * 10 + qi))
                    .px_1()
                    .py_0p5()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .when(mine, |d| d.bg(t::chip_me()))
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(tw::emoji(&e, px(18.)))
                    .tooltip_text(tip)
                    .says(if mine { words.take_back } else { words.react_with }.replace("{}", &e))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_reaction(target.clone(), emoji.clone(), !mine, cx)))
                    .into_any_element()
            })
            .collect();
        // A line between them and the actions.
        bar.push(div().w(px(1.)).my_1().mx_0p5().bg(t::border()).into_any_element());
        bar
    }

    /// The picker's Frequently Used: standard emoji, and this server's own
    /// in it.
    pub(super) fn picker_recents(&self) -> Vec<RecentEmoji> {
        let server = (self.selected_server != HOME).then(|| ServerId(self.selected_server.clone()));
        self.client.recent_emoji(guild_core::emoji_use::PICKER_RECENT, server.as_ref())
    }

    /// One of them in the picker's grid, drawn as it shows in messages.
    pub(super) fn recent_face(&mut self, r: &RecentEmoji, size: Pixels, cx: &mut Context<Self>) -> AnyElement {
        match r {
            RecentEmoji::Unicode { emoji, files, .. } => tw::emoji_files(emoji, files, size),
            RecentEmoji::Custom { .. } => self.emoji_el(&r.segment(), size, cx),
        }
    }

    /// The reaction picker's pencil: Customize Reactions.
    pub(super) fn render_customize_button(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id(("pick-customize", ix))
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .cursor_pointer()
            .hover(|s| s.bg(t::hover_strong()))
            .child(tw::icon("pencil", px(18.)).text_color(t::muted()))
            .says_tip("Customize Reactions")
            .on_click(cx.listener(|this, _, w, cx| this.open_customize_reactions(w, cx)))
            .into_any_element()
    }

    /// Signal's Customize Reactions: pick a slot, then its emoji; Reset
    /// goes back to the account's own (or Signal's defaults).
    pub(super) fn open_customize_reactions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.picker_for = None;
        self.composer_picker = None;
        let info = self.client.quick_reaction_info();
        let editor = cx.new(|_| QuickEditor { slots: info.emoji, source: info.source, selected: 0, category: 1 });
        let app = cx.entity();
        window.open_dialog(cx, move |d, _, _| {
            let (e2, app2) = (editor.clone(), app.clone());
            let app3 = app.clone();
            let save = Button::new("quick-save").primary().label("Save").on_click(move |_, w, cx| {
                let slots = e2.read(cx).slots.clone();
                app2.update(cx, |a, cx| match a.client.set_quick_reactions(slots) {
                    Ok(()) => cx.notify(),
                    Err(e) => a.notify_error(e.to_string(), cx),
                });
                w.close_dialog(cx);
            });
            let reset = Button::new("quick-reset").ghost().label("Reset").on_click(move |_, w, cx| {
                app3.update(cx, |a, cx| match a.client.reset_quick_reactions() {
                    Ok(()) => cx.notify(),
                    Err(e) => a.notify_error(e.to_string(), cx),
                });
                w.close_dialog(cx);
            });
            d.title("Customize Reactions").w(px(420.)).child(editor.clone()).footer(
                div()
                    .flex()
                    .gap_2()
                    .pt_3()
                    .child(reset)
                    .child(div().flex_1())
                    .child(Button::new("quick-cancel").ghost().label("Cancel").on_click(|_, w, cx| w.close_dialog(cx)))
                    .child(save),
            )
        });
    }

    /// The screenshots' use of a few emoji: Frequently Used fills.
    #[allow(dead_code)]
    pub fn debug_use_emoji(&mut self, cx: &mut Context<Self>) {
        let server = (self.selected_server != HOME).then(|| ServerId(self.selected_server.clone()));
        let custom = self.server_emoji.iter().find_map(|s| match s {
            Segment::Custom { name, .. } => Some(name.clone()),
            _ => None,
        });
        let mut uses: Vec<(ReactionEmoji, usize)> = ["🦉", "🎉", "🔥", "👀", "🙏", "🍕", "✅", "🥳"].iter().zip([5, 4, 3, 2, 2, 1, 1, 1]).map(|(e, n)| (ReactionEmoji::Unicode(e.to_string()), n)).collect();
        uses.extend(custom.map(|n| (ReactionEmoji::Custom(n), 3)));
        for (e, n) in uses {
            for _ in 0..n {
                self.client.note_reaction_used(&e, server.as_ref());
            }
        }
        cx.notify();
    }

    #[allow(dead_code)]
    pub fn debug_customize_reactions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_customize_reactions(window, cx);
    }
}

/// Customize Reactions' state: the six slots and which one a pick fills.
pub struct QuickEditor {
    slots: Vec<String>,
    source: QuickSource,
    selected: usize,
    /// The emoji grid's category (1-based, as the picker's tabs).
    category: usize,
}

impl QuickEditor {
    /// Into the chosen slot; one already in another slot swaps over, so
    /// all six stay different. Then on to the next slot.
    fn pick(&mut self, e: String) {
        if let Some(other) = self.slots.iter().position(|s| *s == e) {
            self.slots.swap(other, self.selected);
        } else if let Some(s) = self.slots.get_mut(self.selected) {
            *s = e;
        }
        self.selected = (self.selected + 1) % self.slots.len().max(1);
    }
}

impl Render for QuickEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        static CATALOG: LazyLock<Vec<CatalogEntry>> = LazyLock::new(catalog);
        const TAB_ICONS: [&str; 8] = ["face-slightly-smiling", "leaf", "pizza", "gamepad-2", "plane", "lightbulb", "heart", "flag"];
        let note = match self.source {
            QuickSource::Signal => "From your Signal account.",
            QuickSource::Here => "Chosen on this computer.",
            QuickSource::Default => "Signal's defaults.",
        };
        let mut slots = div().flex().justify_center().gap_2().pt_1().pb_2();
        for (i, e) in self.slots.iter().enumerate() {
            let on = self.selected == i;
            slots = slots.child(
                div()
                    .id(("quick-slot", i))
                    .size(px(48.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .border_2()
                    .border_color(if on { t::accent() } else { t::border() })
                    .bg(t::chip())
                    .cursor_pointer()
                    .child(tw::emoji(e, px(28.)))
                    .says_tab(e.clone(), on)
                    .on_click(cx.listener(move |q, _, _, cx| {
                        q.selected = i;
                        cx.notify()
                    })),
            );
        }
        let mut tabs = div().flex().gap_0p5().py_1().border_b_1().border_color(t::border());
        for (k, icon) in TAB_ICONS.iter().enumerate() {
            let on = self.category == k + 1;
            tabs = tabs.child(
                div()
                    .id(("quick-tab", k))
                    .size(px(30.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(t::hover_strong()))
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(tw::icon(icon, px(18.)).text_color(if on { t::text_strong() } else { t::muted() }))
                    .says_tip(category_name(CATEGORIES[k]))
                    .on_click(cx.listener(move |q, _, _, cx| {
                        q.category = k + 1;
                        cx.notify()
                    })),
            );
        }
        let cat = CATEGORIES[self.category.clamp(1, CATEGORIES.len()) - 1];
        let mut grid = div().id("quick-grid").h(px(220.)).overflow_y_scroll().pt_1().flex().flex_row().flex_wrap().content_start();
        for (n, e) in CATALOG.iter().filter(|e| e.category == cat).enumerate() {
            let emoji = e.emoji.clone();
            grid = grid.child(
                div()
                    .id(("quick-pick", n))
                    .size(px(36.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(tw::emoji_files(&e.emoji, &e.files, px(26.)))
                    .says_tip(e.shortcode.as_ref().map(|c| format!(":{c}:")).unwrap_or_else(|| e.name.clone()))
                    .on_click(cx.listener(move |q, _, _, cx| {
                        q.pick(emoji.clone());
                        cx.notify()
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .child(div().text_sm().text_color(t::muted()).words("Pick a reaction, then the emoji to put in its place. They show when you hover a message and in calls."))
            .child(slots)
            .child(div().pb_2().text_xs().text_color(t::faint()).words(format!(
                "{note} Saved on this computer only: sigcord can't change the list your phone keeps in Signal yet, and a change there takes over again."
            )))
            .child(tabs)
            .child(grid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui's glob exports its own `test`; we want Rust's.
    use core::prelude::v1::test;

    #[test]
    fn a_pick_fills_the_slot_and_keeps_all_six_different() {
        let mut q = QuickEditor { slots: ["❤️", "👍", "👎", "😂", "😮", "😢"].map(String::from).to_vec(), source: QuickSource::Default, selected: 0, category: 1 };
        q.pick("🦉".into());
        assert_eq!((q.slots[0].as_str(), q.selected), ("🦉", 1));
        // 😢 is in slot 5 already: the two swap.
        q.pick("😢".into());
        assert_eq!((q.slots[1].as_str(), q.slots[5].as_str(), q.selected), ("😢", "👍", 2));
        q.selected = 5;
        q.pick("🎉".into());
        assert_eq!(q.selected, 0, "round to the first");
    }
}
