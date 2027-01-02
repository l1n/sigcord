//! Mention autocomplete: typing `@` and the start of a name offers the
//! channel's members; picking one puts an "@Name" token in the composer,
//! sent as `<@aci>`. After them come @everyone, @here and roles, which go
//! in as plain "@Name " text (core finds them there).

use super::*;
use gpui_kit::component::input::InlineToken;
use guild_core::mention::MentionKind;

/// The open autocomplete: where its `@` is and what follows it.
pub(super) struct MentionPopup {
    /// Byte offset of the `@` in the composer.
    pub start: usize,
    pub query: String,
    pub selected: usize,
    pub scroll: ScrollHandle,
}

/// Someone or something that can be mentioned here: core's, as the
/// phone's list is (guild_core::mention).
pub(super) type Candidate = guild_core::mention::MentionCandidate;

/// How many the popup lists.
const LIMIT: usize = 12;

/// The `@query` just before the cursor, if the cursor is in one: core's
/// rule, which the phone asks too (in UTF-16 offsets).
use guild_core::mention::query_at;

impl GuildApp {
    /// Members of the chat being written in to offer, best matches first, then
    /// group mentions: core's rule, the same in every app.
    pub(super) fn mention_candidates(&self, query: &str) -> Vec<Candidate> {
        self.list_chat().map(|g| self.client.mention_candidates(&g, query, LIMIT)).unwrap_or_default()
    }

    /// After the composer changes: open, update or close the popup.
    pub(super) fn update_mention(&mut self, cx: &mut Context<Self>) {
        let (text, cursor, tokens) = {
            let s = self.list_box().read(cx);
            (s.value().to_string(), s.cursor(), s.tokens().iter().map(|t| t.range()).collect::<Vec<_>>())
        };
        let next = query_at(&text, cursor, &tokens).filter(|(_, q)| !self.mention_candidates(q).is_empty());
        self.mention = match (next, self.mention.take()) {
            (Some((start, query)), Some(old)) if old.start == start && old.query == query => Some(old),
            (Some((start, query)), _) => Some(MentionPopup { start, query, selected: 0, scroll: ScrollHandle::new() }),
            (None, _) => None,
        };
        cx.notify();
    }

    pub(super) fn move_mention(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(q) = self.mention.as_ref().map(|p| p.query.clone()) else { return };
        let n = self.mention_candidates(&q).len().max(1) as isize;
        if let Some(p) = self.mention.as_mut() {
            p.selected = ((p.selected as isize + delta).rem_euclid(n)) as usize;
            p.scroll.scroll_to_item(p.selected);
        }
        cx.notify();
    }

    /// Put the chosen member in the composer as an "@Name" token.
    pub(super) fn accept_mention(&mut self, pick: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.mention.take() else { return };
        let cands = self.mention_candidates(&p.query);
        let Some(c) = cands.get(pick.unwrap_or(p.selected)).or(cands.first()).cloned() else { return };
        let label = format!("@{}", c.name);
        self.list_box().update(cx, |s, cx| {
            let end = s.cursor().max(p.start);
            if c.is_group() {
                s.set_selected_range(p.start..end, cx);
                s.replace(format!("{label} "), window, cx);
            } else if s.replace_range_with_token(p.start..end, InlineToken::new(c.aci.clone(), label), window, cx).is_ok() {
                s.insert(" ", window, cx);
            }
            s.focus(window, cx);
        });
        self.mention = None;
        cx.notify();
    }

    /// The popup above the composer.
    pub(super) fn render_mention_popup(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.mention.as_ref()?;
        let (query, selected, scroll) = (p.query.clone(), p.selected, p.scroll.clone());
        let cands = self.mention_candidates(&query);
        if cands.is_empty() {
            return None;
        }
        let mut list = self.list_over_box(&scroll);
        for (i, c) in cands.into_iter().enumerate() {
            let on = i == selected;
            list = list.child(
                div()
                    .id(("mention-pick", i))
                    .flex_none()
                    .h(px(40.))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(4.))
                    .when(on, |d| d.bg(t::hover_strong()))
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(if c.is_group() {
                        div().size(px(24.)).flex_none().flex().items_center().justify_center().child(tw::icon(if c.kind == MentionKind::Role { "users" } else { "at-sign" }, px(18.)).text_color(t::role_color(c.color)))
                    } else {
                        self.face(&c.aci, &c.name, 24., cx)
                    })
                    .child(div().flex_1().min_w(px(0.)).text_color(t::role_color(c.color)).font_weight(FontWeight::MEDIUM).child(tw::line(&if c.is_group() { format!("@{}", c.name) } else { c.name.clone() }, px(16.))))
                    .when(!c.detail.is_empty(), |d| d.child(div().text_xs().text_color(t::muted()).child(SharedString::from(c.detail.clone()))))
                    .says_row(Role::ListBoxOption, guild_core::spoken::line([c.name.clone(), c.detail.clone()])).aria_selected(on)
                    .on_click(cx.listener(move |this, _, w, cx| this.accept_mention(Some(i), w, cx))),
            );
        }
        // Core's words, the phone's too.
        let title = guild_core::chat_words::mention_header(&query);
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
                .child(
                    div()
                        .px_3()
                        .py_1()
                        .border_t_1()
                        .border_color(t::border())
                        .text_xs()
                        .text_color(t::faint())
                        .child(guild_core::chat_pages::composer::WORDS.lists_keys.text()),
                )
                .into_any_element(),
        )
    }
}
