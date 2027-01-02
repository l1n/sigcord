//! The panel over the map's left side: friends and the search, and in
//! their place whatever's open: a friend's card (card.rs), a sticker, what
//! we share and with whom, our places, the footprint, the map's settings.

use crate::says::{Says as _, Words as _};
use super::pins::{battery, doing_icon, ring_color};
use super::*;
use guild_core::friend_map::shape::AskKind;
use guild_core::map_stage::look::{self, WORDS};
use guild_core::map_stage::search::{search, Found};
use guild_map::palette::{self, Palette};

/// How wide it is on a map `w` wide.
pub(super) fn width(w: f64) -> f64 {
    if w < 760.0 { 264.0 } else { 320.0 }
}

/// Room round it.
pub(super) const GAP: f64 = 12.0;

/// How much of a row what's shared may take, beside whom it's with; longer,
/// it's on two lines.
pub(super) const BESIDE: f32 = 0.6;

/// A line of a page that does something.
pub(super) fn row(id: &'static str, icon: &'static str, label: impl Into<SharedString>) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .debug_selector(move || id.into())
        .flex()
        .items_center()
        .gap_2()
        .px_1()
        .py_1p5()
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|s| s.bg(t::hover_strong()))
        .child(tw::icon(icon, px(16.)).text_color(t::muted()))
        .child(div().flex_1().min_w_0().text_color(t::text_strong()).child(label.clone()))
        .says(label)
}

fn small_button(id: &'static str, icon: &'static str, tip: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .size(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|s| s.bg(t::hover_strong()))
        .says_tip(tip)
        .child(tw::icon(icon, px(17.)).text_color(t::text()))
}

/// A palette as a scrap of its map: land, water, green and a street.
fn swatch(p: &Palette) -> Div {
    let of = |c: u32| paint::map_color(c, p);
    div()
        .relative()
        .w_full()
        .h(px(40.))
        .rounded(px(6.))
        .overflow_hidden()
        .bg(of(guild_map::style::LAND))
        .child(div().absolute().left_0().bottom_0().w_full().h(px(12.)).bg(of(guild_map::style::WATER)))
        .child(div().absolute().right_0().top_0().w(px(22.)).h(px(16.)).bg(of(0xC3E6A6FF)))
        .child(div().absolute().left_0().top(px(11.)).w_full().h(px(5.)).bg(of(0xFFE7A3FF)))
        .child(div().absolute().left(px(18.)).top_0().w(px(3.)).h(px(28.)).bg(of(0xFFFFFEFF)))
}

impl MapScreen {
    pub(super) fn to_page(&mut self, page: Tab, cx: &mut Context<Self>) {
        self.select(None, cx);
        (self.tab, self.editing, self.picks, self.said) = (page, None, None, None);
        (self.explored, self.seen, self.slot) = (None, None, None);
        self.close_pick = None;
        self.panel_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    /// Someone from a search: to share with, or (`asking`) to ask.
    fn pick_someone(&mut self, asking: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.asking = asking;
        self.find_person.update(cx, |i, cx| {
            i.set_value("", window, cx);
            i.focus(window, cx);
        });
        self.find_people(cx);
        self.panel_scroll.set_offset(point(px(0.), px(0.)));
    }

    pub(super) fn render_panel(&mut self, w: f64, h: f64, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let said = self.said.as_ref().map(|(text, err)| div().pb_2().text_sm().text_color(if *err { t::danger_text() } else { t::green() }).words(text.clone()));
        self.open_ticks(window, cx);
        let trip = self.render_trip(cx);
        let body = self.render_putting(cx).map(|d| d.into_any_element());
        let body = body.or_else(|| self.trip_pick.clone().map(|(dest, to)| self.render_trip_pick(dest, to, cx).into_any_element()));
        let body = body.or_else(|| self.render_sticker_card(cx).map(|d| d.into_any_element()));
        let body = body.or_else(|| self.render_card(window, cx).map(|d| d.into_any_element()));
        let body = body.unwrap_or_else(|| self.render_page(cx).into_any_element());
        lifted(div().rounded(px(14.)).bg(t::modal()), 16.)
            .id("map-panel")
            .debug_selector(|| "map-panel".into())
            .absolute()
            .left(px(GAP as f32))
            .top(px(GAP as f32))
            .w(px(width(w) as f32))
            .max_h(px((h - 2.0 * GAP).max(120.0) as f32))
            .occlude()
            .overflow_y_scroll()
            .track_scroll(&self.panel_scroll)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .p_3()
            .flex()
            .flex_col()
            .children(trip)
            .children(said)
            .child(body)
    }

    fn render_page(&mut self, cx: &mut Context<Self>) -> Div {
        let title: SharedString = match self.tab {
            Tab::Friends => return self.render_friends(cx),
            Tab::Sharing => WORDS.sharing.text().into(),
            Tab::Places => WORDS.places.text().into(),
            Tab::Footprint => WORDS.footprint.text().into(),
            Tab::Settings => WORDS.settings.text().into(),
            Tab::Explored => WORDS.explored.text().into(),
            Tab::Recap => self.recap_title(),
            Tab::Closest => WORDS.closest.text().into(),
            Tab::Listening => WORDS.listening.text().into(),
            Tab::SeenAs => self.seen.as_ref().map(|s| s.title.clone()).unwrap_or_default().into(),
            Tab::Favourites => self.view.burst_rules.quick_title.into(),
            Tab::Gates => self.view.gates.title.into(),
        };
        let head = div()
            .flex()
            .items_center()
            .gap_1()
            .pb_1()
            .child(small_button("map-page-back", "arrow-left", WORDS.close.text()).on_click(cx.listener(|s, _, _, cx| {
                s.back(cx);
            })))
            .child(div().min_w_0().text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words(title));
        let page = match self.tab {
            Tab::Sharing => {
                let col = self.render_sharing(cx);
        let off = Button::new("map-turn-off").ghost().small().label("Turn Off the Friend Map").on_click(cx.listener(|s, _, _, cx| s.enable(false, cx)));
        col.child(div().pt_4().child(off)).when(self.view.source, |d| d.child(note("Turning it off stops all sharing and tells your friends' maps.")))
            }
            Tab::Places => self.render_places(cx),
            Tab::Footprint => self.render_footprint(cx),
            Tab::Explored => self.render_explored(cx),
            Tab::Recap => self.render_recap(cx),
            Tab::Closest => self.render_closest(cx),
            Tab::Listening => self.render_listening(cx),
            Tab::SeenAs => self.render_seen_page(cx),
            Tab::Favourites => self.render_favourites(cx),
            Tab::Gates => self.render_gates(cx),
            _ => self.render_settings(cx),
        };
        div().flex().flex_col().child(head).child(page)
    }

    fn render_friends(&mut self, cx: &mut Context<Self>) -> Div {
        let head = div()
            .flex()
            .items_center()
            .child(div().flex_1().text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words(WORDS.title.text()))
            .child(small_button("map-sharing", "share-2", WORDS.sharing.text()).on_click(cx.listener(|s, _, _, cx| s.to_page(Tab::Sharing, cx))))
            .child(small_button("map-settings", "layers", WORDS.settings.text()).on_click(cx.listener(|s, _, _, cx| s.to_page(Tab::Settings, cx))))
            .child(small_button("map-close", "x", WORDS.back.text()).on_click(cx.listener(|s, _, _, cx| s.leave(cx))));
        let mut col = div().flex().flex_col().gap_1().child(head).child(div().py_1().debug_selector(|| "map-search".into()).child(Input::new(&self.find).small()));
        let query = self.find.read(cx).value().to_string();
        let looking = !query.trim().is_empty();
        let found = search(&self.view, &query, guild_core::ids::now_ms());
        if found.is_empty() && looking {
            return col.child(note(WORDS.none.text()));
        }
        let (friends, places): (Vec<Found>, Vec<Found>) = found.into_iter().partition(|f| f.kind == "friend");
        if friends.is_empty() && !looking {
            col = col.child(div().text_color(t::text_strong()).words(WORDS.nobody.text())).child(note(WORDS.invite.text()));
            col = col.child(div().pt_1().flex().child(Button::new("map-invite").small().primary().label(WORDS.sharing.text()).on_click(cx.listener(|s, _, _, cx| s.to_page(Tab::Sharing, cx)))));
        }
        if looking && !friends.is_empty() {
            col = col.child(heading(WORDS.friends.text()));
        }
        for (i, f) in friends.into_iter().enumerate() {
            col = col.children(self.render_friend_row(i, &f, cx));
        }
        if looking && !places.is_empty() {
            col = col.child(heading(WORDS.your_places.text()));
            for (i, p) in places.into_iter().enumerate() {
                let icon = p.place.map_or("map-pin", place_icon);
                col = col.child(
                    div()
                        .id(("map-found-place", i))
                        .debug_selector(move || format!("map-found-place-{i}"))
                        .flex()
                        .items_center()
                        .gap_2()
                        .p_1()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|s| s.bg(t::hover_strong()))
                        .child(tw::icon(icon, px(16.)).text_color(t::muted()))
                        .child(div().flex_1().min_w_0().child(div().truncate().text_color(t::text_strong()).child(SharedString::from(p.name.clone()))).child(note(p.line.clone())))
                        .says(guild_core::spoken::line([p.name.clone(), p.line.clone()]))
                        .on_click(cx.listener(move |s, _, _, cx| s.go_found(&p, cx))),
                );
            }
        }
        col
    }

    /// Enter in the search box, or a click on what it found.
    pub(super) fn go_found(&mut self, f: &Found, cx: &mut Context<Self>) {
        match (f.kind, f.lat.zip(f.lon)) {
            ("friend", _) => self.select(Some(Aci(f.id.clone())), cx),
            (_, Some((lat, lon))) => self.go(lat, lon, cx),
            _ => {}
        }
    }

    pub(super) fn go_first(&mut self, cx: &mut Context<Self>) {
        let query = self.find.read(cx).value().to_string();
        if let Some(f) = search(&self.view, &query, guild_core::ids::now_ms()).first().filter(|_| !query.trim().is_empty()) {
            self.go_found(f, cx);
        }
    }

    fn render_friend_row(&mut self, i: usize, found: &Found, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let f = self.friend(&found.id)?.clone();
        let l = look::friend(&f, guild_core::ids::now_ms());
        let face = self.face(&f.aci, &f.name, 36.0, cx);
        let (aci, name) = (f.aci.clone(), f.name.clone());
        // What they're doing, and how far; else how far and how fresh.
        let line = match (&f.status, f.distance_m) {
            (Some(s), Some(m)) => guild_core::lang::facts([s.line.clone(), distance(m)]),
            _ => l.line.clone(),
        };
        Some(
            div()
                .id(("map-friend", i))
                .debug_selector(move || format!("map-friend-{name}"))
                .flex()
                .items_center()
                .gap_2()
                .p_1()
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|s| s.bg(t::hover_strong()))
                .child(div().p(px(2.)).rounded_full().bg(ring_color(&f)).child(face))
                .child(
                    div().flex_1().min_w_0().flex().flex_col().child(div().text_color(t::text_strong()).font_weight(FontWeight::MEDIUM).truncate().child(SharedString::from(f.name.clone()))).child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .children(f.status.as_ref().map(|s| tw::icon(doing_icon(s.icon), px(11.)).text_color(t::muted())))
                            // Wrapped, not cut: how far is at its end.
                            .child(div().min_w_0().text_xs().text_color(t::muted()).child(SharedString::from(line.clone()))),
                    ),
                )
                .children(l.battery.as_ref().map(battery))
                .says(guild_core::spoken::line([f.name.clone(), line]))
                .on_click(cx.listener(move |s, _, _, cx| s.select(Some(aci.clone()), cx))),
        )
    }

    fn render_settings(&mut self, cx: &mut Context<Self>) -> Div {
        let words = self.view.play_words;
        if let Some(picks) = self.picks.clone().filter(|_| self.asking) {
            let empty = picks.is_empty().then_some(self.view.pick_words.empty.text());
            let mut rows = vec![];
            for (i, p) in picks.into_iter().enumerate() {
                let face = self.face(&p.aci, &p.name, 28.0, cx);
                rows.push(
                    people_picker::person_row(("map-ask", i), face, &p.name, p.detail.as_deref())
                        .debug_selector(move || format!("map-ask-{i}"))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.picks = None;
                            s.ask(p.aci.clone(), AskKind::Location, cx);
                        }))
                        .into_any_element(),
                );
            }
            return div().flex().flex_col().gap_1().child(note(words.ask_someone.text())).child(people_picker::picker("map-asks", &self.find_person, rows, empty));
        }
        let dark = t::is_dark();
        let auto = palette::chosen(palette::AUTO, dark);
        let choices = std::iter::once((palette::AUTO, WORDS.colours_auto.text(), auto)).chain(palette::palettes().into_iter().map(|p| (p.id, p.label.text(), p)));
        let mut colours = div().flex().flex_wrap().gap_2();
        for (id, label, p) in choices {
            let on = self.colours == id;
            colours = colours.child(
                div()
                    .id(id)
                    .debug_selector(move || format!("map-colours-{id}"))
                    .w(px(64.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .cursor_pointer()
                    .child(div().w_full().p(px(2.)).rounded(px(9.)).border_2().border_color(if on { t::accent() } else { alpha(t::border(), 0.6) }).child(swatch(&p)))
                    .child(div().text_xs().text_color(if on { t::text_strong() } else { t::muted() }).child(label))
                    .says_tab(label, on)
                    .on_click(cx.listener(move |s, _, _, cx| s.choose_colours(id, cx))),
            );
        }
        let mut col = div()
            .flex()
            .flex_col()
            .child(heading(WORDS.colours.text()))
            .child(colours)
            .child(div().pt_2())
            .child(row("map-to-sharing", "share-2", WORDS.sharing.text()).on_click(cx.listener(|s, _, _, cx| s.to_page(Tab::Sharing, cx))))
            .child(row("map-to-gates", "shield", self.view.gates.title).on_click(cx.listener(|s, _, _, cx| s.to_page(Tab::Gates, cx))))
            .child(row("map-to-places", "map-pin", WORDS.places.text()).on_click(cx.listener(|s, _, _, cx| s.to_page(Tab::Places, cx))))
            .child(row("map-to-footprint", "footprints", WORDS.footprint.text()).on_click(cx.listener(|s, _, _, cx| s.to_page(Tab::Footprint, cx))))
            .child(row("map-to-explored", "globe", WORDS.explored.text()).on_click(cx.listener(|s, _, _, cx| s.open_explored(cx))))
            .child(row("map-your-story", "clock", words.your_story.text()).on_click(cx.listener(|s, _, _, cx| {
                let story = s.client.map_story(None);
                s.play(story, Some(0), cx);
            })))
            .child(row("map-to-closest", "heart", WORDS.closest.text()).on_click(cx.listener(|s, _, _, cx| s.to_page(Tab::Closest, cx))))
            .child(row("map-to-listening", "music", WORDS.listening.text()).on_click(cx.listener(|s, _, _, cx| s.to_page(Tab::Listening, cx))))
            .child(row("map-to-favourites", "sticker", self.view.burst_rules.quick_title).on_click(cx.listener(|s, _, _, cx| s.to_page(Tab::Favourites, cx))))
            .child(row("map-ask-someone", "hand", words.ask_someone.text()).on_click(cx.listener(|s, _, window, cx| s.pick_someone(true, window, cx))));
        // Friends we said may not ask us again.
        if !self.view.refused.is_empty() {
            col = col.child(heading(words.refused.text()));
        }
        for (i, p) in self.view.refused.clone().into_iter().enumerate() {
            let face = self.face(&p.aci, &p.name, 24.0, cx);
            col = col.child(div().flex().items_center().gap_2().py_1().child(face).child(div().flex_1().min_w_0().truncate().words(p.name.clone())).child(Button::new(("map-allow", i)).xsmall().ghost().label(words.allow.text()).on_click(cx.listener(move |s, _, _, cx| {
                s.client.map_allow_asks(&p.aci);
                s.reload(cx);
            }))));
        }
        col.children(self.render_sticker_list(cx))
    }

    /// On my way, under way.
    fn render_trip(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let trip = self.view.trip.clone()?;
        let mut line = format!("On my way to {}", trip.name);
        if let Some(d) = trip.distance_m {
            line += &format!(" · {} as the crow flies", distance(d));
        }
        let to: Vec<String> = trip.to.iter().map(|p| p.name.clone()).collect();
        Some(
            div()
                .p_3()
                .rounded(px(8.))
                .bg(t::accent_tint())
                .flex()
                .flex_col()
                .gap_1()
                .child(div().flex().items_center().gap_2().child(tw::icon("navigation", px(16.)).text_color(t::link())).child(div().text_color(t::text_strong()).words(line)))
                .children(trip.eta_s.map(|s| note(format!("{}, at your recent pace", eta(s)))))
                .child(note(format!("{} can follow you precisely until you arrive.", to.join(", "))))
                .child(div().pt_1().child(Button::new("map-end-trip").small().outline().label("End On My Way").on_click(cx.listener(|s, _, _, cx| s.end_trip(cx))))),
        )
    }

    /// Whom we share with, and what; and choosing someone else to.
    fn render_sharing(&mut self, cx: &mut Context<Self>) -> Div {
        let pick_words = self.view.pick_words.clone();
        let mut col = div().flex().flex_col().child(heading(pick_words.section.text()));
        // Only one of our devices sends our location: a phone, unless this
        // Mac is chosen.
        if !self.view.source {
            // A build that can't look up where it is says so in core's
            // words, instead of a button that would send nothing. The demo
            // makes its location up, so it keeps the button everywhere.
            let os = guild_core::desktop_os::DesktopOs::current();
            let gap = if DEMO.load(Ordering::SeqCst) { None } else { os.missing(guild_core::desktop_os::Feature::Location) };
            let (chosen_there, stops) = match os {
                guild_core::desktop_os::DesktopOs::Mac => (
                    guild_core::tr!("Your phone sends your location, and who sees it is chosen there. This Mac sends nothing and doesn't look up where it is."),
                    guild_core::tr!("Your phone then stops, and this Mac carries on with the same friends."),
                ),
                _ => (
                    guild_core::tr!("Your phone sends your location, and who sees it is chosen there. This computer sends nothing and doesn't look up where it is."),
                    guild_core::tr!("Your phone then stops, and this computer carries on with the same friends."),
                ),
            };
            // Whom this device knows we share with may still be buzzed.
            let mut rows = vec![];
            for (i, p) in self.view.shares.clone().into_iter().enumerate() {
                if let Some(buzz) = self.buzz_beside(i, &p, cx) {
                    let face = self.face(&p.aci, &p.name, 24.0, cx);
                    rows.push(div().flex().items_center().gap_2().py_1().px_1().child(face).child(div().flex_1().min_w_0().truncate().text_color(t::text_strong()).words(p.name.clone())).child(buzz));
                }
            }
            return col
                .child(
                    div()
                        .p_3()
                        .rounded(px(8.))
                        .bg(t::chip())
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().flex().items_center().gap_2().child(tw::icon("smartphone", px(16.)).text_color(t::muted())).child(div().text_color(t::text_strong()).words("Shared from another of your devices")))
                        .child(note(chosen_there))
                        .when_some(gap.clone(), |d, gap| d.child(note(gap)))
                        .when(gap.is_none(), |d| {
                            let label = if cfg!(target_os = "macos") { "Share My Location from This Mac" } else { "Share My Location from This Computer" };
                            d.child(Button::new("map-source-here").small().primary().label(label).on_click(cx.listener(|s, _, _, cx| s.set_source(true, cx))))
                                .child(note(stops))
                        }),
                )
                .children(rows);
        }
        // Why nothing's sent, if so: our phone has stopped, so it must be
        // said. (The demo's location is made up; only its shot has one.)
        let why = *WHY.lock().unwrap_or_else(|e| e.into_inner());
        if !DEMO.load(Ordering::SeqCst) || why.is_some() {
            let os = guild_core::desktop_os::DesktopOs::current();
            let says = match why {
                None => note(format!("Sent from {} (your phone doesn't send it).", os.this_one())),
                Some(w) => note(w.words(os)).flex_1().min_w_0().text_color(t::text()).debug_selector(move || format!("map-no-location-{w:?}")),
            };
            col = col.child(
                div()
                    .pb_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(says)
                    .child(Button::new("map-source-off").small().ghost().label("Stop").on_click(cx.listener(|s, _, _, cx| s.set_source(false, cx)))),
            );
        }
        // Someone else: the people picker, in this panel, in the place
        // of the list while it's open.
        let toggle = Button::new("map-share-someone").small().outline().label(pick_words.open.text()).on_click(cx.listener(|s, _, window, cx| {
            if s.picks.take().is_none() {
                s.pick_someone(false, window, cx);
            }
            cx.notify();
        }));
        let someone = div().debug_selector(|| "map-share-someone".into()).child(toggle);
        if let Some(picks) = self.picks.clone().filter(|_| !self.asking) {
            let empty = picks.is_empty().then_some(pick_words.empty.text());
            let mut rows = vec![];
            for (i, p) in picks.into_iter().enumerate() {
                let face = self.face(&p.aci, &p.name, 28.0, cx);
                rows.push(
                    people_picker::person_row(("map-pick", i), face, &p.name, p.line.as_deref())
                        .debug_selector(move || format!("map-pick-{i}"))
                        .on_click(cx.listener(move |s, _, _, cx| s.share_with(&p.aci, cx)))
                        .into_any_element(),
                );
            }
            return col.child(div().flex().child(someone)).child(people_picker::picker("map-picks", &self.find_person, rows, empty).pt_2());
        }
        // Those they get something from now, and whose settings are open.
        let mut rows: Vec<(Pick, Option<ShareView>)> = self.view.shares.iter().filter(|s| s.on).map(|s| (Pick { aci: s.aci.clone(), name: s.name.clone(), detail: s.detail.clone(), line: None }, Some(s.clone()))).collect();
        if let Some(p) = &self.editing {
            let listed = rows.iter().position(|(r, _)| r.aci == p.aci);
            if self.fresh || listed.is_none() {
                let row = listed.map(|i| rows.remove(i)).unwrap_or_else(|| (p.clone(), None));
                let name = row.0.name.to_lowercase();
                let at = if self.fresh { 0 } else { rows.iter().position(|(r, _)| r.name.to_lowercase() > name).unwrap_or(rows.len()) };
                rows.insert(at, row);
            }
        }
        if rows.is_empty() {
            col = col.child(note(pick_words.nobody.text()));
        }
        for (i, (p, share)) in rows.into_iter().enumerate() {
            let on = share.is_some();
            let label = match &share {
                Some(s) => words::share_label(&s.mode, s.until, guild_core::ids::now_ms()),
                None => words::share_label("off", None, 0),
            };
            let open = self.editing.as_ref().is_some_and(|e| e.aci == p.aci);
            let who = p.clone();
            let face = self.face(&p.aci, &p.name, 24.0, cx);
            let buzz = share.as_ref().and_then(|s| self.buzz_beside(i, s, cx));
            let name = p.name.clone();
            col = col.child(
                div()
                    .id(("map-share", i))
                    .debug_selector(move || format!("map-share-{name}"))
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .px_1()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .when(open, |d| d.bg(t::selected()))
                    .child(face)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().text_color(t::text_strong()).child(SharedString::from(p.name.clone())))
                            .children(p.detail.clone().map(|d| note(d).truncate()))
                            .children(match share.as_ref().and_then(|s| s.went.clone()) {
                                Some(w) => Some(div().debug_selector(|| "map-share-went".into()).child(note(w))),
                                // Its editor is right under it: turned on or
                                // off, that doesn't move from the pointer.
                                None => open.then(|| div().child(note("\u{a0}"))),
                            })
                            // (Open, the editor says it.)
                            .children(share.as_ref().filter(|_| !open).and_then(|s| s.rule.clone()).map(|w| div().debug_selector({
                                let name = p.name.clone();
                                move || format!("map-share-rule-{name}")
                            }).child(note(w)))),
                    )
                    .child(div().flex_none().max_w(relative(BESIDE)).text_right().text_xs().text_color(if on { t::green() } else { t::faint() }).child(SharedString::from(label.clone())))
                    .children(buzz)
                    .says(guild_core::spoken::line([p.name.clone(), label])).aria_expanded(open)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let shut = s.editing.as_ref().is_some_and(|e| e.aci == who.aci);
                        (s.editing, s.fresh) = ((!shut).then(|| who.clone()), false);
                        cx.notify();
                    })),
            );
            if open {
                col = col.child(self.render_share_editor(&p.aci, cx));
            }
        }
        col.child(div().pt_2().flex().child(someone))
    }

    fn render_share_editor(&mut self, who: &Aci, cx: &mut Context<Self>) -> Div {
        let share = self.share_of(who);
        let mode = share.mode;
        let me = self.view.me.as_ref().map(|m| (m.lat, m.lon));
        // Core's editor: the modes, what each shows, how long, the extras
        // each allows (the phone's too).
        let now = crate::local_time::local(guild_core::ids::now_ms());
        let probes = guild_core::when::midnight_probes(now).map(crate::local_time::local);
        let e = guild_core::friend_map::share_editor::editor(mode.map_or("off", |m| m.as_str()), share.until, now, me.is_some(), &probes);
        let mut modes = div().flex().flex_wrap().gap_1();
        for (i, choice) in e.modes.iter().enumerate() {
            let (aci, base) = (who.clone(), share.clone());
            let m = match choice.mode.as_str() {
                "precise" => Some(ShareMode::Precise),
                "approximate" => Some(ShareMode::Approximate),
                "frozen" => Some(ShareMode::Frozen),
                "ghost" => Some(ShareMode::Ghost),
                _ => None,
            };
            modes = modes.child(
                one_of(Button::new(("map-mode", i)), choice.chosen)
                    .debug_selector(move || format!("map-mode-{i}"))
                    .small()
                    .label(SharedString::from(choice.label.clone()))
                    .disabled(!choice.enabled)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        // Frozen: where we are now, until changed.
                        let next = Share { mode: m, frozen: if m == Some(ShareMode::Frozen) { me } else { None }, ..base.clone() };
                        s.set_share(aci.clone(), next, cx);
                    })),
            );
        }
        let mut col = div().ml_8().mb_2().p_2().rounded(px(6.)).bg(t::sidebar()).flex().flex_col().gap_2().child(modes);
        // As tall as the longest of them, whichever mode's it is: what's
        // under it stays where it is.
        let longest = e.modes.iter().map(|m| guild_core::friend_map::share_editor::explain(&m.mode)).max_by_key(|x| x.len()).unwrap_or_default();
        col = col.child(div().relative().child(div().text_xs().invisible().child(longest)).child(note(e.explain.clone()).absolute().inset_0()));
        if !e.how_long.is_empty() {
            let mut how_long = div().flex().flex_wrap().gap_1();
            for (i, h) in e.how_long.iter().enumerate() {
                let (aci, base, until) = (who.clone(), share.clone(), h.until);
                how_long = how_long.child(
                    Button::new(("map-until", i))
                        .debug_selector(move || format!("map-until-{i}"))
                        .small()
                        .label(SharedString::from(h.label.clone()))
                        .when(h.chosen, |b| b.primary())
                        .when(!h.chosen, |b| b.ghost())
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.set_share(aci.clone(), Share { until, ..base.clone() }, cx);
                        })),
                );
            }
            col = col.child(how_long);
            let (a1, a2) = (who.clone(), who.clone());
            let (s1, s2) = (share.clone(), share.clone());
            col = col
                .child(
                    gpui_kit::component::checkbox::Checkbox::new("map-place-names")
                        .label(SharedString::from(e.place_names.label.clone()))
                        .checked(share.place_names)
                        .disabled(!e.place_names.enabled)
                        .on_click(cx.listener(move |s, v: &bool, _, cx| {
                            let mut n = s1.clone();
                            n.place_names = *v;
                            s.set_share(a1.clone(), n, cx);
                        })),
                )
                .child(
                    gpui_kit::component::checkbox::Checkbox::new("map-weather")
                        .label(SharedString::from(e.weather.label.clone()))
                        .checked(share.weather)
                        .disabled(!e.weather.enabled)
                        .on_click(cx.listener(move |s, v: &bool, _, cx| {
                            let mut n = s2.clone();
                            n.weather = *v;
                            s.set_share(a2.clone(), n, cx);
                        })),
                );
        }
        col.children(self.render_person_rules(who, &share, cx))
    }

    fn render_trip_pick(&mut self, dest: TripDest, to: BTreeSet<Aci>, cx: &mut Context<Self>) -> Div {
        let name = match &dest {
            // Ours are kept in English, as friends get them.
            TripDest::Place { name, .. } => guild_core::friend_map::places::said(name).into_owned(),
            TripDest::Friend { name, .. } => name.clone(),
        };
        let ask = self.trip_ask.as_ref().filter(|(of, _)| of == &(dest, to.clone())).map(|a| a.1.clone());
        let col = div().flex().flex_col().gap_1().child(div().text_color(t::text_strong()).words(format!("On my way to {name}"))).child(note("Who should know? They'll see you precisely until you arrive or stop."));
        if let Some(ask) = ask {
            return col.child(self.render_trip_ask(ask, cx));
        }
        col.child(self.render_ticks(cx)).child(
            div()
                .pt_1()
                .flex()
                .gap_2()
                .child(Button::new("map-trip-go").debug_selector(|| "map-trip-go".into()).small().primary().label("Start").disabled(to.is_empty()).on_click(cx.listener(|s, _, _, cx| s.start_trip(cx))))
                .child(Button::new("map-trip-cancel").small().ghost().label("Cancel").on_click(cx.listener(|s, _, _, cx| {
                    s.trip_pick = None;
                    cx.notify();
                }))),
        )
    }

    fn render_places(&mut self, cx: &mut Context<Self>) -> Div {
        let mut col = div().flex().flex_col().child(note("Right-click the map to save a place. Friends see a place's name only if you allow it for them."));
        for (i, p) in self.view.places.clone().into_iter().enumerate() {
            let icon = match p.kind {
                PlaceKind::Home => "house",
                PlaceKind::Work => "briefcase",
                PlaceKind::Custom => "map-pin",
            };
            let (id, lat, lon) = (p.id.clone(), p.lat, p.lon);
            col = col.child(
                div()
                    .id(("map-place", i))
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .px_1()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(tw::icon(icon, px(16.)).text_color(t::muted()))
                    .child(div().flex_1().text_color(t::text_strong()).child(SharedString::from(p.said.clone())))
                    .child(Button::new(("map-place-go", i)).xsmall().ghost().label("On my way").on_click(cx.listener({
                        let name = p.name.clone();
                        move |s, _, _, cx| {
                            s.trip_pick = Some((TripDest::Place { name: name.clone(), lat, lon }, BTreeSet::new()));
                            cx.notify();
                        }
                    })))
                    .child(Button::new(("map-place-rm", i)).xsmall().ghost().label("Remove").on_click(cx.listener(move |s, _, _, cx| {
                        s.client.map_remove_place(&id);
                        s.reload(cx);
                    })))
                    .says(p.said.clone())
                    .on_click(cx.listener(move |s, _, _, cx| s.go(lat, lon, cx))),
            );
        }
        col = col.child(section("RECENT VISITS")).child(note("Worked out on this device from where you stay ten minutes or more. Never sent."));
        let visits = self.client.map_visits(20);
        if visits.is_empty() {
            col = col.child(note("None yet."));
        }
        for v in visits {
            let when = match v.end {
                Some(e) => format!("{} · {} min", crate::app::fmt_when_pub(v.start), (e.saturating_sub(v.start)) / 60_000),
                None => format!("Since {}", crate::app::fmt_when_pub(v.start)),
            };
            col = col.child(div().py_1().flex().flex_col().child(div().text_color(t::text()).words(v.place.unwrap_or_else(|| "Unnamed spot".into()))).child(note(when)));
        }
        col.child(div().pt_3().child(Button::new("map-clear-visits").small().ghost().label("Clear Visits").on_click(cx.listener(|s, _, _, cx| {
            s.client.map_clear_visits(None);
            s.reload(cx);
        }))))
    }

    fn render_footprint(&mut self, cx: &mut Context<Self>) -> Div {
        let f = self.view.footprint.clone();
        let around = match (f.around_explored, f.around_total) {
            (Some(e), Some(t)) if t > 0 => Some(format!("{:.1}% of the area around you explored", e as f64 * 100.0 / t as f64)),
            _ => None,
        };
        let fog = self.fog;
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(note("The streets you've been to, kept on this device only. Never sent."))
            .child(div().pt_2().text_2xl().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words(format!("{:.2} km²", f.km2)))
            .child(note(format!("{} squares of about 1 ha explored", f.cells)))
            .children(around.map(|a| div().text_sm().text_color(t::green()).words(a)))
            .child(
                div()
                    .pt_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(gpui_kit::component::switch::Switch::new("map-fog").accessibility_label(WORDS.footprint_show.text()).checked(fog).on_click(cx.listener(|s, on: &bool, _, cx| {
                        s.fog = *on;
                        cx.notify();
                    })))
                    .child(div().text_sm().words(WORDS.footprint_show.text())),
            )
            .child(div().pt_3().child(Button::new("map-clear-footprint").small().ghost().label("Clear Footprint").on_click(cx.listener(|s, _, _, cx| {
                s.client.map_clear_footprint();
                s.reload(cx);
            }))))
    }
}
