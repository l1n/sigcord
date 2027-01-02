//! Search in the emoji pickers (the composer's and the reaction picker), as
//! Discord's: the box at the top has the keyboard as soon as a picker
//! opens, and while it holds a query the results take the tabs' place.
//! ↑ ↓ ← → move the highlight, Enter picks it, and Esc clears the query,
//! then closes the picker. Pointing at an emoji highlights it too, and the
//! footer names the highlighted one. guild-core ranks
//! ([`guild_core::emoji::search`]), as it does for the phone.

use super::*;
use gpui_kit::component::input::{MoveLeft, MoveRight};
use guild_core::emoji::{cached_catalog, search, CatalogEntry, Found, SEARCH_LIMIT};
use guild_core::chat_pages::emoji;

/// Cells in a row of the picker's grid (it's 9 × 40 px wide).
const COLUMNS: usize = 9;

pub(super) struct EmojiSearch {
    input: Entity<InputState>,
    /// The picker the box last had the keyboard for. Another one, or a
    /// reopened one, starts empty.
    open: Option<PickTarget>,
    /// The box still holds the last picker's query, until it's cleared
    /// just after this frame: no results from it meanwhile.
    stale: bool,
    hits: Vec<Hit>,
    /// What `hits` were found for: the query, the server and how many emoji
    /// it has (none outside a server, as the picker shows none there).
    hits_for: Option<(String, String, usize)>,
    highlight: usize,
    grid: ScrollHandle,
}

#[derive(Clone)]
struct Hit {
    pick: ReactionEmoji,
    face: Face,
    /// `:shortcode:` or `:name:` (else the Unicode name), as the picker's
    /// tooltips say.
    label: String,
}

#[derive(Clone)]
enum Face {
    Standard(CatalogEntry),
    /// One of the server's: a [`Segment::Custom`].
    Custom(Segment),
}

/// An arrow key in the results.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arrow {
    Up,
    Down,
    Left,
    Right,
}

impl EmojiSearch {
    pub(super) fn new(window: &mut Window, cx: &mut Context<GuildApp>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(guild_core::picker::WORDS.search_emoji.text()));
        cx.subscribe_in(&input, window, |this: &mut GuildApp, _, ev: &InputEvent, _, cx| {
            if let InputEvent::Change = ev {
                this.emoji_search.highlight = 0;
                this.emoji_search.grid.set_offset(point(px(0.), px(0.)));
                cx.notify();
            }
        })
        .detach();
        EmojiSearch { input, open: None, stale: false, hits: vec![], hits_for: None, highlight: 0, grid: ScrollHandle::new() }
    }

    /// Its box has the keyboard (keys.rs: the picker keys still work there).
    pub(super) fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.input.read(cx).focus_handle(cx).is_focused(window)
    }
}

/// Where the highlight goes from `at` among `n` results, a row being
/// [`COLUMNS`] wide. It stays put at an edge; ↓ into a short last row
/// lands on its last emoji.
fn step(at: usize, n: usize, arrow: Arrow) -> usize {
    if n == 0 {
        return 0;
    }
    let at = at.min(n - 1);
    match arrow {
        Arrow::Left => at.saturating_sub(1),
        Arrow::Right => (at + 1).min(n - 1),
        Arrow::Up => at.checked_sub(COLUMNS).unwrap_or(at),
        Arrow::Down if (n - 1) / COLUMNS > at / COLUMNS => (at + COLUMNS).min(n - 1),
        Arrow::Down => at,
    }
}

/// The query as the no-match line shows it: not too long.
fn quoted(q: &str) -> String {
    let mut s: String = q.chars().take(32).collect();
    if q.chars().count() > 32 {
        s.push('…');
    }
    format!("“{s}”")
}

impl GuildApp {
    /// The emoji picker on screen now, if any: a message's reaction
    /// picker, else the composer's.
    fn open_emoji_picker(&self) -> Option<PickTarget> {
        let sticker = self.maker.as_ref().and_then(|m| m.emoji_for.clone()).map(PickTarget::Sticker);
        sticker.or(self.picker_for.clone().map(PickTarget::React)).or(self.composer_picker.and_then(|p| if let ComposerPicker::Emoji(at) = p { Some(PickTarget::Composer(at)) } else { None }))
    }

    /// From the window's render: a picker that closes leaves an empty box,
    /// and one that opens gets the keyboard, so typing searches at once.
    pub(super) fn sync_emoji_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.open_emoji_picker();
        if open == self.emoji_search.open {
            return;
        }
        self.emoji_search.open = open.clone();
        self.emoji_search.stale = !self.emoji_search.input.read(cx).value().is_empty();
        // Not while drawing: the box empties and takes focus just after.
        cx.defer_in(window, move |this, window, cx| {
            this.clear_emoji_query(window, cx);
            this.emoji_search.stale = false;
            if open.is_some() {
                this.emoji_search.input.update(cx, |s, cx| s.focus(window, cx));
            }
            cx.notify();
        });
    }

    /// An empty box, and the highlight back at the start.
    fn clear_emoji_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.emoji_search.input.update(cx, |s, cx| {
            if !s.value().is_empty() {
                s.set_value("", window, cx);
            }
        });
        self.emoji_search.highlight = 0;
        self.emoji_search.grid.set_offset(point(px(0.), px(0.)));
    }

    fn emoji_query(&self, cx: &App) -> String {
        self.emoji_search.input.read(cx).value().trim().to_string()
    }

    /// Whether `target`'s picker shows search results rather than its tabs.
    pub(super) fn emoji_searching(&self, target: &PickTarget, cx: &App) -> bool {
        self.emoji_search.open.as_ref() == Some(target) && !self.emoji_search.stale && !self.emoji_query(cx).replace(':', "").trim().is_empty()
    }

    /// The results for the query, found again only when it (or the
    /// server's emoji) changed.
    fn emoji_hits(&mut self, cx: &App) -> &[Hit] {
        let q = self.emoji_query(cx);
        let in_server = self.selected_server != HOME;
        let custom: &[Segment] = if in_server { &self.server_emoji } else { &[] };
        let key = (q, self.selected_server.clone(), custom.len());
        if self.emoji_search.hits_for.as_ref() != Some(&key) {
            self.emoji_search.hits = search(&key.0, custom, cached_catalog(), SEARCH_LIMIT)
                .into_iter()
                .map(|f| match f {
                    Found::Custom(seg) => {
                        let name = match seg {
                            Segment::Custom { name, .. } => name.clone(),
                            _ => String::new(),
                        };
                        Hit { pick: ReactionEmoji::Custom(name.clone()), face: Face::Custom(seg.clone()), label: format!(":{name}:") }
                    }
                    Found::Standard(e) => Hit {
                        pick: ReactionEmoji::Unicode(e.emoji.clone()),
                        label: e.shortcode.as_ref().map(|c| format!(":{c}:")).unwrap_or_else(|| e.name.clone()),
                        face: Face::Standard(e.clone()),
                    },
                })
                .collect();
            self.emoji_search.hits_for = Some(key);
        }
        &self.emoji_search.hits
    }

    fn hit_face(&mut self, hit: &Hit, size: Pixels, cx: &mut Context<Self>) -> AnyElement {
        match &hit.face {
            Face::Standard(e) => tw::emoji_files(&e.emoji, &e.files, size),
            Face::Custom(seg) => self.emoji_el(seg, size, cx),
        }
    }

    fn emoji_search_arrow(&mut self, arrow: Arrow, cx: &mut Context<Self>) {
        let n = self.emoji_hits(cx).len();
        let to = step(self.emoji_search.highlight, n, arrow);
        if to != self.emoji_search.highlight {
            self.emoji_search.highlight = to;
            // The heading is the grid's first child.
            self.emoji_search.grid.scroll_to_item(to + 1);
            cx.notify();
        }
    }

    /// Enter: the highlighted emoji, as a click on it.
    fn emoji_search_pick(&mut self, target: &PickTarget, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.emoji_search.highlight;
        if let Some(hit) = self.emoji_hits(cx).get(at).cloned() {
            self.picked(target, hit.pick, window, cx);
        }
    }

    /// Esc: the query goes first, then the picker, and the composer has
    /// the keyboard again.
    fn emoji_search_escape(&mut self, target: &PickTarget, window: &mut Window, cx: &mut Context<Self>) {
        if !self.emoji_search.input.read(cx).value().is_empty() {
            self.clear_emoji_query(window, cx);
        } else {
            match target {
                PickTarget::React(_) => self.picker_for = None,
                PickTarget::Composer(_) => self.composer_picker = None,
                PickTarget::Sticker(_) => {
                    if let Some(m) = self.maker.as_mut() {
                        m.emoji_for = None;
                    }
                }
            }
            let at = if let PickTarget::Composer(at) = target { *at } else { paste::Stage::Channel };
            self.box_at(at).update(cx, |s, cx| s.focus(window, cx));
        }
        cx.notify();
    }

    /// The picker's top row: the box, then (reacting) Super and Customize
    /// Reactions.
    pub(super) fn render_emoji_search_box(&mut self, ix: usize, target: &PickTarget, in_server: bool, cx: &mut Context<Self>) -> AnyElement {
        let react = matches!(target, PickTarget::React(_));
        let mut row = div().flex().items_center().gap_1().px_2().pt_2().pb_1();
        // Only the picker it's for draws the box (a second one can't share it).
        if self.emoji_search.open.as_ref() == Some(target) {
            let input = self.emoji_search.input.clone();
            let has_text = !input.read(cx).value().is_empty();
            let (t_enter, t_esc) = (target.clone(), target.clone());
            row = row.child(
                div()
                    .id(("pick-search", ix))
                    .flex_1()
                    .min_w(px(0.))
                    .h(px(32.))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .rounded(px(4.))
                    .bg(t::input_bg())
                    // While there are results the arrows, Enter and Esc
                    // drive them, not the text.
                    .capture_action(cx.listener(|this, _: &MoveUp, _, cx| this.emoji_search_key(Arrow::Up, cx)))
                    .capture_action(cx.listener(|this, _: &MoveDown, _, cx| this.emoji_search_key(Arrow::Down, cx)))
                    .capture_action(cx.listener(|this, _: &MoveLeft, _, cx| this.emoji_search_key(Arrow::Left, cx)))
                    .capture_action(cx.listener(|this, _: &MoveRight, _, cx| this.emoji_search_key(Arrow::Right, cx)))
                    .capture_action(cx.listener(move |this, _: &Enter, w, cx| {
                        if this.emoji_searching(&t_enter, cx) {
                            cx.stop_propagation();
                            this.emoji_search_pick(&t_enter, w, cx);
                        }
                    }))
                    .capture_action(cx.listener(move |this, _: &Escape, w, cx| {
                        cx.stop_propagation();
                        this.emoji_search_escape(&t_esc, w, cx);
                    }))
                    .child(div().flex_1().min_w(px(0.)).child(Input::new(&input).appearance(false)))
                    .child(if has_text {
                        div()
                            .id(("pick-search-clear", ix))
                            .cursor_pointer()
                            .child(tw::icon("x", px(16.)).text_color(t::muted()))
                            .says_tip(guild_core::picker::WORDS.clear_search.text())
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.clear_emoji_query(w, cx);
                                this.emoji_search.input.update(cx, |s, cx| s.focus(w, cx));
                                cx.notify();
                            }))
                            .into_any_element()
                    } else {
                        tw::icon("search", px(16.)).text_color(t::muted()).into_any_element()
                    }),
            );
        } else {
            row = row.child(div().flex_1());
        }
        if react && in_server {
            row = row.child(self.render_super_toggle(ix, cx));
        }
        if react {
            row = row.child(self.render_customize_button(ix, cx));
        }
        row.into_any_element()
    }

    /// An arrow key in the box: the highlight moves while there are results;
    /// otherwise it's the text's.
    fn emoji_search_key(&mut self, arrow: Arrow, cx: &mut Context<Self>) {
        let Some(target) = self.emoji_search.open.clone() else { return };
        if self.emoji_searching(&target, cx) && !self.emoji_hits(cx).is_empty() {
            cx.stop_propagation();
            self.emoji_search_arrow(arrow, cx);
        }
    }

    /// The picker while searching: the box, the results (or none), and the
    /// highlighted emoji's name.
    pub(super) fn render_emoji_results(&mut self, search_box: AnyElement, ix: usize, target: PickTarget, cx: &mut Context<Self>) -> Div {
        let q = self.emoji_query(cx);
        let hits = self.emoji_hits(cx).to_vec();
        let at = self.emoji_search.highlight.min(hits.len().saturating_sub(1));
        let frame = div().w(px(COLUMNS as f32 * 40. + 20.)).rounded(px(8.)).bg(t::sidebar()).border_1().border_color(t::border()).shadow_lg().occlude().flex().flex_col().child(search_box);
        if hits.is_empty() {
            return frame.child(
                div()
                    .h(self.list_height(320., 175.) + px(45.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .px_6()
                    .border_t_1()
                    .border_color(t::border())
                    .child(tw::icon("search-x", px(40.)).text_color(t::faint()))
                    .child(div().text_color(t::text_strong()).font_weight(FontWeight::BOLD).text_center().words(emoji::none_match(&quoted(&q))))
                    .child(div().text_sm().text_center().text_color(t::muted()).words(emoji::WORDS.none_note.text())),
            );
        }
        let mut grid = div()
            .id(("pick-found", ix))
            .h(self.list_height(320., 175.))
            .overflow_y_scroll()
            .track_scroll(&self.emoji_search.grid)
            .px_2()
            .pb_2()
            .border_t_1()
            .border_color(t::border())
            .flex()
            .flex_row()
            .flex_wrap()
            .content_start()
            .child(div().w_full().px_1().pt_2().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(emoji::results(&quoted(&q))));
        for (i, hit) in hits.iter().enumerate() {
            let face = self.hit_face(hit, px(32.), cx);
            let (target, pick) = (target.clone(), hit.pick.clone());
            grid = grid.child(
                div()
                    .id(("pick-hit", ix * 1000 + i))
                    .size(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .when(i == at, |d| d.bg(t::hover_strong()))
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(face)
                    // As Discord's: pointing at one highlights it.
                    .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                        if *on && this.emoji_search.highlight != i {
                            this.emoji_search.highlight = i;
                            cx.notify();
                        }
                    }))
                    .tooltip_text(hit.label.clone())
                    .says(guild_core::spoken::emoji(&hit.pick))
                    .on_click(cx.listener(move |this, _, w, cx| this.picked(&target, pick.clone(), w, cx))),
            );
        }
        let hit = &hits[at];
        let big = self.hit_face(hit, px(28.), cx);
        let detail = match &hit.face {
            Face::Standard(e) if hit.label != e.name => e.name.clone(),
            Face::Standard(_) => String::new(),
            Face::Custom(_) => self.servers.iter().find(|s| s.id == self.selected_server).map(|s| emoji::from_server(&s.name)).unwrap_or_default(),
        };
        let footer = div()
            .h(px(44.))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .border_t_1()
            .border_color(t::border())
            .child(big)
            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).words(hit.label.clone()))
            .child(div().flex_1().min_w(px(0.)).truncate().text_xs().text_color(t::muted()).words(detail));
        frame.child(grid).child(footer)
    }

    /// Where the search stands, for the screenshots' log after keys.
    #[allow(dead_code)]
    pub fn debug_emoji_search_state(&mut self, window: &Window, cx: &mut Context<Self>) -> String {
        let open = match &self.emoji_search.open {
            Some(PickTarget::Composer(_)) => "composer's",
            Some(PickTarget::React(_)) => "reaction",
            Some(PickTarget::Sticker(_)) => "sticker's",
            None => "no",
        };
        let focused = self.emoji_search.input.read(cx).focus_handle(cx).is_focused(window);
        let query = self.emoji_search.input.read(cx).value().to_string();
        let n = self.emoji_hits(cx).len();
        let at = self.emoji_search.highlight;
        let label = self.emoji_search.hits.get(at).map(|h| h.label.clone()).unwrap_or_default();
        // Not translated: for the tests.
        format!("{open} picker, box focused {focused}, query {query:?}, {n} results, highlight {at} {label}, composer {:?}", self.composer.read(cx).value())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui's glob exports its own `test`; we want Rust's.
    use core::prelude::v1::test;

    #[test]
    fn arrows_move_through_the_grid_and_stop_at_its_edges() {
        // 20 results: rows of 9, 9 and 2.
        assert_eq!(step(0, 20, Arrow::Right), 1);
        assert_eq!(step(0, 20, Arrow::Left), 0, "the first stays");
        assert_eq!(step(19, 20, Arrow::Right), 19, "the last stays");
        assert_eq!(step(8, 20, Arrow::Right), 9, "→ wraps to the next row");
        assert_eq!(step(3, 20, Arrow::Down), 12);
        assert_eq!(step(12, 20, Arrow::Down), 19, "↓ into the short last row lands on its last");
        assert_eq!(step(19, 20, Arrow::Down), 19);
        assert_eq!(step(12, 20, Arrow::Up), 3);
        assert_eq!(step(3, 20, Arrow::Up), 3, "the top row stays");
        assert_eq!(step(5, 6, Arrow::Down), 5, "one row: nowhere to go");
        assert_eq!(step(40, 20, Arrow::Left), 18, "a stale highlight comes back in range");
        assert_eq!(step(0, 0, Arrow::Down), 0);
    }

    #[test]
    fn a_long_query_is_cut_in_the_no_match_line() {
        assert_eq!(quoted("zzqx"), "“zzqx”");
        assert_eq!(quoted(&"a".repeat(40)), format!("“{}…”", "a".repeat(32)));
    }
}
