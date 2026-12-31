//! The quick switcher (⌘K, Ctrl+K elsewhere), as Discord's: find a server,
//! channel, voice channel, thread or person by name, narrowed with `#`,
//! `!`, `*` or `@`. guild-core ranks ([`guild_core::switcher`]) and keeps
//! what was opened lately (`Client::note_visit`), so the phone's agrees;
//! the keys are in [`super::keys`].

use super::*;
use guild_core::switcher::{empty_words, parse, Scope, SwitchItem, SwitchKind, SHOWN};

pub struct Switcher {
    pub input: Entity<InputState>,
    pub results: Vec<SwitchItem>,
    pub selected: usize,
    scroll: ScrollHandle,
    _sub: Subscription,
}

impl GuildApp {
    pub(super) fn open_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Where would you like to go?"));
        let sub = cx.subscribe_in(&input, window, |this: &mut Self, _, ev: &InputEvent, _, cx| {
            if let InputEvent::Change = ev {
                this.refresh_switcher(cx);
            }
        });
        input.update(cx, |s, cx| s.focus(window, cx));
        self.nav.switcher = Some(Switcher { input, results: vec![], selected: 0, scroll: ScrollHandle::new(), _sub: sub });
        self.refresh_switcher(cx);
    }

    pub(super) fn close_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.nav.switcher.take().is_some() {
            self.composer.update(cx, |s, cx| s.focus(window, cx));
            cx.notify();
        }
    }

    fn refresh_switcher(&mut self, cx: &mut Context<Self>) {
        let Some(query) = self.nav.switcher.as_ref().map(|s| s.input.read(cx).value().to_string()) else { return };
        // What's open now isn't where we'd go back to.
        let open: Vec<&str> = [self.selected_group.as_deref(), self.thread.as_ref().map(|t| t.id.as_str())].into_iter().flatten().collect();
        let results = self.client.quick_switch(&query, &open, SHOWN);
        if let Some(sw) = self.nav.switcher.as_mut() {
            sw.results = results;
            sw.selected = 0;
            sw.scroll.scroll_to_item(0);
        }
        cx.notify();
    }

    /// The switcher open with `query` typed (screenshots).
    #[allow(dead_code)]
    pub fn debug_switcher(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.nav.switcher.is_none() {
            self.open_switcher(window, cx);
        }
        if let Some(input) = self.nav.switcher.as_ref().map(|s| s.input.clone()) {
            let q = query.to_string();
            input.update(cx, |s, cx| s.set_value(q, window, cx));
        }
        self.refresh_switcher(cx);
    }

    #[allow(dead_code)]
    pub fn debug_close_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_switcher(window, cx);
    }

    pub(super) fn move_switcher(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(sw) = self.nav.switcher.as_mut() else { return };
        let n = sw.results.len() as isize;
        if n > 0 {
            sw.selected = (sw.selected as isize + by).rem_euclid(n) as usize;
            sw.scroll.scroll_to_item(sw.selected);
            cx.notify();
        }
    }

    /// Go to the selected result (or result `ix`) and close.
    pub(super) fn pick_switcher(&mut self, ix: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.nav.switcher.as_ref().and_then(|s| s.results.get(ix.unwrap_or(s.selected)).cloned()) else { return };
        self.nav.switcher = None;
        self.composer.update(cx, |s, cx| s.focus(window, cx));
        self.jump(item, window, cx);
        cx.notify();
    }

    fn jump(&mut self, it: SwitchItem, window: &mut Window, cx: &mut Context<Self>) {
        match (it.kind, it.group.clone()) {
            (SwitchKind::Server, _) => {
                if self.selected_server != it.id {
                    self.select_server(it.id.clone(), cx);
                }
            }
            // Someone we've no chat with yet: start one.
            (SwitchKind::Person, None) => self.open_dm(Aci(it.id.clone()), cx),
            // One visit for ⌘[, the thread included.
            (_, Some(group)) => {
                let thread = (it.kind == SwitchKind::Thread).then(|| it.id.clone());
                self.go_to(it.server.clone(), group, thread, window, cx);
            }
            (_, None) => {}
        }
    }

    pub(super) fn render_switcher(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let sw = self.nav.switcher.as_ref()?;
        let (input, results, selected, scroll) = (sw.input.clone(), sw.results.clone(), sw.selected, sw.scroll.clone());
        let query = input.read(cx).value().to_string();
        let (scope, words) = parse(&query);
        let idle = scope == Scope::All && words.is_empty();
        // In a low window, higher up and less of the list at once.
        let top = (self.window_height() - 512.).clamp(16., 96.);
        let mut list = div().id("switcher-list").flex().flex_col().max_h(self.list_height(380., top + 148.)).overflow_y_scroll().track_scroll(&scroll);
        if idle && !results.is_empty() {
            list = list.child(div().px_2().pt_1().pb_1p5().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words("RECENT AND UNREAD"));
        }
        if results.is_empty() {
            list = list.child(div().py_6().flex().justify_center().text_color(t::muted()).child(empty_words(&query)));
        }
        for (i, it) in results.iter().enumerate() {
            let lead = self.switch_icon(it, cx);
            let attention = it.mentions > 0 || (it.unread > 0 && !it.muted);
            let on = i == selected;
            let name = it.name.clone();
            list = list.child(
                div()
                    .id(("switch", i))
                    .flex_none()
                    .h(px(38.))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(t::hover_strong()))
                    .when(!on, |d| d.hover(|s| s.bg(t::hover())))
                    .on_mouse_move(cx.listener(move |this, _, _, cx| {
                        if let Some(sw) = this.nav.switcher.as_mut().filter(|s| s.selected != i) {
                            sw.selected = i;
                            cx.notify();
                        }
                    }))
                    .says_row(Role::ListBoxOption, it.spoken.clone()).aria_selected(on)
                    .on_click(cx.listener(move |this, _, w, cx| this.pick_switcher(Some(i), w, cx)))
                    .child(lead)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .text_color(if on || attention { t::text_strong() } else { t::text() })
                            .when(attention, |d| d.font_weight(FontWeight::SEMIBOLD))
                            .child(tw::line(&name, px(16.))),
                    )
                    .when(it.mentions > 0, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .h(px(16.))
                                .min_w(px(16.))
                                .px_1()
                                .rounded_full()
                                .bg(t::danger())
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(t::on_fill())
                                .child(SharedString::from(it.mentions.to_string())),
                        )
                    })
                    .when(it.mentions == 0 && it.unread > 0 && !it.muted, |d| d.child(div().flex_none().size(px(8.)).rounded_full().bg(t::unread())))
                    .when(!it.context.is_empty(), |d| {
                        d.child(div().flex_none().max_w(px(220.)).overflow_hidden().text_xs().text_color(t::faint()).child(tw::line(&it.context, px(14.))))
                    }),
            );
        }
        // The window dims behind it, in the theme's own colour.
        let mut dim = t::rail();
        dim.a = 0.72;
        Some(
            div()
                .id("switcher-scrim")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .bg(dim)
                .occlude()
                .flex()
                .flex_col()
                .items_center()
                .pt(px(top))
                // Spoken: Esc.
                .on_click(cx.listener(|this, _, w, cx| this.close_switcher(w, cx)))
                .child(
                    div()
                        .id("switcher")
                        .w(px(560.))
                        .max_w(relative(1.))
                        .p_4()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .rounded(px(8.))
                        .bg(t::modal())
                        .border_1()
                        .border_color(t::border())
                        .shadow_lg()
                        .occlude()
                        // Spoken: what's in it.
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .h(px(44.))
                                .px_3()
                                .flex()
                                .items_center()
                                .rounded(px(6.))
                                .bg(t::rail())
                                .text_base()
                                .child(div().flex_1().min_w(px(0.)).child(Input::new(&input).appearance(false))),
                        )
                        .child(list)
                        .child(
                            div()
                                .text_xs()
                                .text_color(t::muted())
                                .child(SharedString::from("PROTIP: Start searches with @, #, ! or * to narrow results: people, channels, voice channels or servers.")),
                        ),
                )
                .into_any_element(),
        )
    }

    /// A result's picture: the server's icon, the channel's kind, a face.
    fn switch_icon(&mut self, it: &SwitchItem, cx: &mut Context<Self>) -> AnyElement {
        let glyph = |name: &str| div().size(px(22.)).flex_none().flex().items_center().justify_center().child(tw::icon(name, px(18.)).text_color(t::muted())).into_any_element();
        match it.kind {
            SwitchKind::Server => {
                let label: AnyElement = match it.icon.clone() {
                    Some(e) if guild_core::emoji::is_emoji_grapheme(&e) => tw::emoji(&e, px(14.)),
                    other => div().child(SharedString::from(other.unwrap_or_else(|| initials(&it.name)))).into_any_element(),
                };
                div()
                    .size(px(22.))
                    .flex_none()
                    .rounded(px(7.))
                    .bg(t::chat())
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(10.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t::text_strong())
                    .child(label)
                    .into_any_element()
            }
            // Core's icon for its kind, as the channel list's.
            SwitchKind::Channel | SwitchKind::Voice => glyph(super::channel_icons::of(&it.channel_kind, false)),
            SwitchKind::Thread => glyph(super::channel_icons::of("thread", false)),
            SwitchKind::Group | SwitchKind::Person => match it.group.clone() {
                Some(g) => self.chat_face(&g, &it.name, it.note_to_self, 22., cx).flex_none().into_any_element(),
                None => self.face(&it.id, &it.name, 22., cx).flex_none().into_any_element(),
            },
        }
    }
}
