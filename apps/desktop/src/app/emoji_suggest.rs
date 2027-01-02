//! Emoji suggestions: typing `:fi` in the composer offers 🔥 and the
//! server's own, and so does `+:fi`, which reacts to the newest message
//! once sent. What opens them, what's offered and what picking one puts in
//! the box are core's (guild_core::emoji::complete), as on the phone.

use super::*;
use guild_core::emoji::complete::{header, query_at, Suggestion, SUGGESTIONS};

/// The open list: where its `:` is in the composer (bytes), what's typed
/// after it, what that offers, and the highlighted row.
pub(super) struct EmojiPopup {
    start: usize,
    query: String,
    pub list: Vec<Suggestion>,
    pub selected: usize,
    pub scroll: ScrollHandle,
}

impl GuildApp {
    /// After the composer changes: open, update or close the list.
    pub(super) fn update_emoji_popup(&mut self, cx: &mut Context<Self>) {
        let (text, cursor, tokens) = {
            let s = self.list_box().read(cx);
            (s.value().to_string(), s.cursor(), s.tokens().iter().map(|t| t.range()).collect::<Vec<_>>())
        };
        let old = self.emoji_popup.take();
        let next = query_at(&text, cursor, &tokens).zip(self.list_chat());
        self.emoji_popup = next.and_then(|((start, query), g)| match old {
            Some(old) if old.start == start && old.query == query => Some(old),
            _ => {
                let list = self.client.emoji_suggestions(&g, &query, SUGGESTIONS);
                (!list.is_empty()).then_some(EmojiPopup { start, query, list, selected: 0, scroll: ScrollHandle::new() })
            }
        });
        cx.notify();
    }

    pub(super) fn move_emoji(&mut self, delta: isize, cx: &mut Context<Self>) {
        if let Some(p) = self.emoji_popup.as_mut() {
            p.selected = (p.selected as isize + delta).rem_euclid(p.list.len() as isize) as usize;
            p.scroll.scroll_to_item(p.selected);
        }
        cx.notify();
    }

    /// Put the chosen emoji in place of what's typed of its name.
    pub(super) fn accept_emoji(&mut self, pick: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.emoji_popup.take() else { return };
        let Some(e) = p.list.get(pick.unwrap_or(p.selected)).cloned() else { return };
        self.list_box().update(cx, |s, cx| {
            s.set_selected_range(p.start..p.start + 1 + p.query.len(), cx);
            s.replace(e.insert, window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    /// The list above the composer.
    pub(super) fn render_emoji_popup(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.emoji_popup.as_ref()?;
        let (title, rows, selected, scroll) = (header(&p.query), p.list.clone(), p.selected, p.scroll.clone());
        let mut list = self.list_over_box(&scroll);
        for (i, e) in rows.into_iter().enumerate() {
            list = list.child(
                div()
                    .id(("emoji-suggestion", i))
                    .flex_none()
                    .debug_selector(move || format!("emoji-suggestion-{i}"))
                    .h(px(32.))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(4.))
                    .when(i == selected, |d| d.bg(t::hover_strong()))
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(self.emoji_el(&e.picture, px(20.), cx))
                    .child(div().flex_1().min_w(px(0.)).truncate().text_color(t::text()).child(SharedString::from(e.label.clone())))
                    .says_row(Role::ListBoxOption, e.label.clone()).aria_selected(i == selected)
                    .on_click(cx.listener(move |this, _, w, cx| this.accept_emoji(Some(i), w, cx))),
            );
        }
        Some(
            div()
                .w_full()
                .rounded(px(8.))
                .bg(t::sidebar())
                .border_1()
                .border_color(t::border())
                .shadow_lg()
                .flex()
                .flex_col()
                .child(div().px_3().pt_2().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(SharedString::from(title)))
                .child(list)
                .into_any_element(),
        )
    }
}
