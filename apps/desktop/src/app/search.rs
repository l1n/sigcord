//! Discord's search: a box in the channel header (this server, or
//! everything under Signal), results in a panel on the right, and a click
//! takes you to the message.

use super::*;

/// As many hits as the phone asks for (core's).
pub(super) const LIMIT: usize = guild_core::search::SHOWN;

/// What the options popup lists while the box is empty.
const OPTIONS: [(&str, &str); 5] = [
    ("from:", "name"),
    ("in:", "channel"),
    ("has:", "file, image, link, poll or sticker"),
    ("mentions:", "me"),
    ("\"…\"", "an exact phrase"),
];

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
        let scope_name = if scope.is_some() { self.server_name() } else { "Signal".into() };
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

    /// The header's search box.
    pub(super) fn render_search_box(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let focused = self.search_input.read(cx).focus_handle(cx).is_focused(window);
        let has_text = !self.search_input.read(cx).value().is_empty();
        let active = self.search.is_some() || has_text;
        div()
            .id("search-box")
            .flex_none()
            .w(px(if focused || active { 260. } else { 200. }))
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
            .child(div().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child("SEARCH OPTIONS"));
        for (k, v) in OPTIONS {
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
        let scope = if self.selected_server != HOME { format!("Searches {}.", self.server_name()) } else { "Searches all your Signal chats and servers.".into() };
        Some(col.child(div().pt_1().text_xs().text_color(t::faint()).child(SharedString::from(scope))).into_any_element())
    }

    /// The results, in place of the member list.
    pub(super) fn render_search_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (query, hits, loading, scope_name) = {
            let s = self.search.as_ref()?;
            (s.query.clone(), s.hits.clone(), s.loading, s.scope_name.clone())
        };
        let count = if loading { "Searching…".to_string() } else { guild_core::search::count_label(hits.len()) };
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
                    .child(div().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(SharedString::from(count)))
                    .child(div().text_xs().text_color(t::muted()).child(tw::line(&format!("“{query}” in {scope_name}"), px(14.)))),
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
                    .tooltip_text("Close")
                    .child(tw::icon("x", px(18.)).text_color(t::muted()))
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
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text()).child("No results found"))
                    .child(div().text_xs().text_color(t::muted()).child("Try other words, or fewer filters.")),
            );
        }
        let mut last_title = String::new();
        for (i, hit) in hits.into_iter().enumerate() {
            if hit.title != last_title {
                last_title = hit.title.clone();
                list = list.child(div().pt_1().px_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(tw::line(&hit.title, px(14.))));
            }
            let m = hit.message.clone();
            let extra = if let Some(p) = &m.poll {
                Some(("chart-bar", format!("Poll: {}", p.question)))
            } else if m.view_once {
                Some(("eye-off", "View-once media".to_string()))
            } else if let Some(s) = special::summary(&m) {
                Some(s)
            } else if m.sticker.is_some() {
                Some(("sticker", "Sticker".to_string()))
            } else if !m.attachments.is_empty() {
                Some(("paperclip", match (m.attachments.len(), m.attachments[0].file_name.clone()) {
                    (1, Some(name)) => name,
                    (1, None) => "1 attachment".into(),
                    (n, _) => format!("{n} attachments"),
                }))
            } else {
                None
            };
            let text = if m.poll.is_none() { self.render_text(&m, cx) } else { vec![] };
            let row_group: SharedString = format!("hit-{i}").into();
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
                    .child(self.row_face(&m, 36., dm::avatar(&m.author, &m.author_name, 36.), cx))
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
                            .child("Jump"),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.open_hit(&hit, cx))),
            );
        }
        Some(div().w(px(420.)).h_full().flex_none().flex().flex_col().bg(t::sidebar()).child(header).child(list).into_any_element())
    }
}
