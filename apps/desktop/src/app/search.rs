//! Discord's search: a box in the channel header (this server, or
//! everything under Signal), results in a panel on the right, and a click
//! takes you to the message.

use super::*;
use guild_core::chat_pages::find::{self, WORDS as W};

/// As many hits as the phone asks for (core's).
pub(super) const LIMIT: usize = guild_core::search::SHOWN;

pub(super) struct Search {
    pub query: String,
    pub hits: Vec<SearchHit>,
    pub loading: bool,
    /// Where it looked: a server's name, or "Signal".
    pub scope_name: String,
    seq: u64,
}

impl GuildApp {
    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {
        let query = self.search_input.read(cx).value().trim().to_string();
        if query.is_empty() {
            self.search = None;
            cx.notify();
            return;
        }
        let scope = (self.selected_server != HOME).then(|| self.selected_server.clone());
        let scope_name = guild_core::search::scope_name(scope.is_some().then(|| self.server_name()).as_deref());
        self.search_seq += 1;
        let seq = self.search_seq;
        self.search = Some(Search { query: query.clone(), hits: vec![], loading: true, scope_name, seq });
        self.selected_member = None;
        let c = self.client.clone();
        let h = self.rt.spawn(async move { c.search(&query, scope.as_deref(), LIMIT).await });
        cx.spawn(async move |this, cx| {
            let hits = h.await.unwrap_or_default();
            let _ = this.update(cx, |a, cx| {
                if let Some(s) = a.search.as_mut().filter(|s| s.seq == seq) {
                    s.hits = hits;
                    s.loading = false;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search = None;
        self.search_input.update(cx, |s, cx| s.set_value("", window, cx));
        cx.notify();
    }

    fn open_hit(&mut self, hit: &SearchHit, cx: &mut Context<Self>) {
        self.navigate(hit.server.clone(), hit.message.group.clone(), cx);
        if let Some(r) = self.message_ref(&hit.message) {
            self.jump_to(&r, cx);
        }
    }

    /// Being typed in, or showing what it found.
    pub(super) fn search_box_open(&self, window: &Window, cx: &App) -> bool {
        let st = self.search_input.read(cx);
        self.search.is_some() || !st.value().is_empty() || st.focus_handle(cx).is_focused(window)
    }

    /// The header's search box.
    pub(super) fn render_search_box(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let focused = self.search_input.read(cx).focus_handle(cx).is_focused(window);
        let has_text = !self.search_input.read(cx).value().is_empty();
        let active = self.search.is_some() || has_text;
        if self.tight_header() && !self.search_box_open(window, cx) {
            // A button, till it's wanted.
            return Self::icon_btn("search-box", "search", W.search.text(), false).on_click(cx.listener(|this, _, window, cx| this.search_input.update(cx, |s, cx| s.focus(window, cx)))).into_any_element();
        }
        div()
            .id("search-box")
            .flex_none()
            .debug_selector(|| "search-box".into())
            .w(if focused || active { self.open_search_width() } else { px(200.) })
            .h(px(28.))
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .rounded(px(4.))
            .bg(t::rail())
            .text_sm()
            .capture_action(cx.listener(|this, _: &Escape, w, cx| {
                this.close_search(w, cx);
                cx.stop_propagation();
            }))
            .child(div().flex_1().min_w(px(0.)).child(Input::new(&self.search_input).appearance(false)))
            .child(if active {
                div()
                    .id("search-clear")
                    .cursor_pointer()
                    .child(tw::icon("x", px(16.)).text_color(t::muted()))
                    .says(guild_core::button_words::CLOSE.text())
                    .on_click(cx.listener(|this, _, w, cx| this.close_search(w, cx)))
                    .into_any_element()
            } else {
                tw::icon("search", px(16.)).text_color(t::muted()).into_any_element()
            })
            .into_any_element()
    }

    /// Discord's "search options" popup, while the box is focused and empty.
    pub(super) fn render_search_options(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let st = self.search_input.read(cx);
        if !st.focus_handle(cx).is_focused(window) || !st.value().is_empty() {
            return None;
        }
        let mut col = div()
            .absolute()
            .top(px(44.))
            .right(px(16.))
            .w(px(320.))
            .p_3()
            .rounded(px(6.))
            .bg(t::menu())
            .border_1()
            .border_color(t::border())
            .shadow_lg()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(W.options.text()));
        // Core's options, the phone's help too.
        for o in guild_core::search::options() {
            let (k, v) = (o.key, o.example);
            col = col.child(
                div()
                    .h(px(28.))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .rounded(px(4.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(k))
                    .child(div().text_color(t::muted()).child(v)),
            );
        }
        // Core's words, the phone's help too.
        let scope = guild_core::search::scope_note((self.selected_server != HOME).then(|| self.server_name()).as_deref());
        Some(col.child(div().pt_1().text_xs().text_color(t::faint()).words(scope)).into_any_element())
    }

    /// The results, in place of the member list.
    pub(super) fn render_search_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (query, hits, loading, scope_name) = {
            let s = self.search.as_ref()?;
            (s.query.clone(), s.hits.clone(), s.loading, s.scope_name.clone())
        };
        let count = if loading { W.searching.to_string() } else { guild_core::search::count_label(hits.len()) };
        let header = div()
            .h(px(48.))
            .px_4()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(t::border())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(div().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words(count))
                    .child(div().text_xs().text_color(t::muted()).words_line(&find::query_in(&query, &scope_name), px(14.))),
            )
            .child(
                div()
                    .id("search-close")
                    .size(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(tw::icon("x", px(18.)).text_color(t::muted()))
                    .says_tip(guild_core::button_words::CLOSE.text())
                    .on_click(cx.listener(|this, _, w, cx| this.close_search(w, cx))),
            );
        let mut list = div().id("search-results").flex_1().overflow_y_scroll().p_3().flex().flex_col().gap_2();
        if !loading && hits.is_empty() {
            list = list.child(
                div()
                    .pt_12()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .child(tw::icon("search-x", px(48.)).text_color(t::faint()))
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text()).words(guild_core::search::NO_RESULTS.text()))
                    .child(div().text_xs().text_color(t::muted()).words(guild_core::search::NO_RESULTS_NOTE.text())),
            );
        }
        let mut last_title = String::new();
        for (i, hit) in hits.into_iter().enumerate() {
            if hit.title != last_title {
                last_title = hit.title.clone();
                list = list.child(div().pt_1().px_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words_line(&hit.title, px(14.)));
            }
            let m = hit.message.clone();
            // Core's words (the inbox's preview), the phone's too; the icon
            // is ours.
            let extra = hit.preview.clone().map(|p| (preview_icon(&m), p));
            let text = if m.poll.is_none() { self.render_text(&m, cx) } else { vec![] };
            let row_group: SharedString = format!("hit-{i}").into();
            let said = says::message(&m);
            list = list.child(
                div()
                    .id(("hit", i))
                    .group(row_group.clone())
                    .relative()
                    .p_3()
                    .rounded(px(6.))
                    .bg(t::chat())
                    .border_1()
                    .border_color(t::border())
                    .flex()
                    .gap_3()
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(self.row_face(&m, 36., cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .items_baseline()
                                    .gap_2()
                                    .child(webhook_face::row_name(&m))
                                    .child(div().text_xs().text_color(t::faint()).child(SharedString::from(crate::local_time::when_label(m.sent_at)))),
                            )
                            .child(div().flex().flex_row().flex_wrap().items_center().text_color(t::text()).children(text))
                            .children(extra.map(|(icon, label)| {
                                div().pt_0p5().flex().items_center().gap_1().text_xs().text_color(t::muted()).child(tw::icon(icon, px(14.)).text_color(t::muted())).child(SharedString::from(label))
                            })),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(8.))
                            .right(px(8.))
                            .px_2()
                            .py_0p5()
                            .rounded(px(4.))
                            .bg(t::rail())
                            .text_xs()
                            .text_color(t::text())
                            .invisible()
                            .group_hover(row_group, |s| s.visible())
                            .child(W.jump.text()),
                    )
                    .says(said)
                    .on_click(cx.listener(move |this, _, _, cx| this.open_hit(&hit, cx))),
            );
        }
        Some(div().debug_selector(|| "search-panel".into()).w(self.side_width(narrow::Side::Search)).h_full().flex_none().flex().flex_col().bg(t::sidebar()).child(header).child(list).into_any_element())
    }
}

/// The icon beside a hit's preview line, by what the message has.
fn preview_icon(m: &MessageView) -> &'static str {
    if m.deleted {
        "trash"
    } else if m.poll.is_some() {
        "chart-bar"
    } else if m.view_once {
        "eye-off"
    } else if let Some((icon, _)) = special::summary(m) {
        icon
    } else if m.sticker.is_some() {
        "sticker"
    } else {
        "paperclip"
    }
}
