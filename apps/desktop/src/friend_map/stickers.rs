//! Stickers on the map (guild_core::friend_map::stickers, whose words,
//! sizes and places these are): drawn under the pins, dragged if they're
//! ours, put up from a spot's or a friend's card.

use super::*;
use guild_core::friend_map::stickers::{editor, At, Shelf, ShelfArt, StickerView};

/// A sticker's side in the list, the grid and its card.
const ROW: f32 = 28.0;
const CELL: f32 = 40.0;
/// Pixels of the picture decoded, for any size it's drawn at.
const DECODE: u32 = 320;

pub(super) struct State {
    putting: Option<Putting>,
    search: Entity<InputState>,
    /// The one whose card is open: whose, and its id.
    open: Option<(Option<Aci>, u32)>,
    drag: Option<Drag>,
    /// What there is to choose from, the shelf that's open, and the search
    /// they answer.
    shelves: Vec<Shelf>,
    shelf: usize,
    query: String,
}

struct Putting {
    at: At,
    /// The friend whose pin it goes by.
    pin: Option<String>,
    to: BTreeSet<Aci>,
    art: Option<ShelfArt>,
}

/// A press on a sticker: a click opens it, a drag moves it if it may.
struct Drag {
    of: (Option<Aci>, u32),
    movable: bool,
    last: Point<Pixels>,
    moved: f64,
    at: (f64, f64),
}

impl State {
    pub(super) fn new(search: Entity<InputState>) -> Self {
        State { putting: None, search, open: None, drag: None, shelves: vec![], shelf: 0, query: String::new() }
    }

    /// Close the open one's card. False: there was none.
    pub(super) fn close(&mut self) -> bool {
        self.open.take().is_some()
    }

    /// Put none up after all. False: we weren't.
    pub(super) fn stop_putting(&mut self) -> bool {
        self.putting.take().is_some()
    }
}

fn key(s: &StickerView) -> (Option<Aci>, u32) {
    (s.from.clone(), s.id)
}

impl MapScreen {
    /// The editor, for a spot or by a friend's pin (with their name).
    pub(super) fn put_sticker(&mut self, at: At, pin: Option<String>, cx: &mut Context<Self>) {
        self.stickers.putting = Some(Putting { at, pin, to: BTreeSet::new(), art: None });
        self.stickers.open = None;
        (self.picked, self.trip_pick) = (None, None);
        self.panel_scroll.set_offset(point(px(0.), px(0.)));
        self.load_shelves(cx);
        cx.notify();
    }

    /// What the search box asks for (everything, when it's empty).
    pub(super) fn load_shelves(&mut self, cx: &mut Context<Self>) {
        let query = self.stickers.search.read(cx).value().to_string();
        if self.stickers.putting.is_none() && self.slot.is_none() {
            return;
        }
        self.stickers.query = query.clone();
        let (c, q) = (self.client.clone(), query.clone());
        self.run(cx, async move { Ok(c.map_sticker_shelf(&q).await) }, move |s, shelves, _| {
            if s.stickers.query == query {
                (s.stickers.shelves, s.stickers.shelf) = (shelves, 0);
            }
        });
    }

    fn place_sticker(&mut self, cx: &mut Context<Self>) {
        let Some(Putting { at, to, art: Some(art), .. }) = self.stickers.putting.take() else { return };
        let c = self.client.clone();
        self.run(cx, async move { c.map_place_sticker(at, art.art(), to, 100).await }, |s, id, _| {
            s.said = None;
            s.stickers.open = Some((None, id));
        });
    }

    fn open_sticker(&mut self, of: (Option<Aci>, u32), cx: &mut Context<Self>) {
        self.select(None, cx);
        self.picked = None;
        self.stickers.open = Some(of);
        cx.notify();
    }

    /// The pointer moved with a sticker held. False: none is.
    pub(super) fn drag_sticker(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) -> bool {
        let (w, h) = self.size();
        let cam = self.stage.camera;
        let Some(d) = self.stickers.drag.as_mut() else { return false };
        let (dx, dy) = (f64::from(e.position.x - d.last.x), f64::from(e.position.y - d.last.y));
        d.last = e.position;
        d.moved += dx.abs() + dy.abs();
        if d.movable {
            let (x, y) = cam.to_screen(d.at.0, d.at.1, w, h);
            d.at = cam.from_screen(x + dx, y + dy, w, h);
            cx.notify();
        }
        true
    }

    /// Let go of it. False: none was held.
    pub(super) fn drop_sticker(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(d) = self.stickers.drag.take() else { return false };
        if d.moved < 4.0 {
            self.open_sticker(d.of, cx);
        } else if d.movable {
            let (c, id, (lat, lon)) = (self.client.clone(), d.of.1, d.at);
            // Held there until core says so, a moment from now.
            for s in self.view.stickers.iter_mut().filter(|s| key(s) == d.of) {
                (s.lat, s.lon) = (Some(lat), Some(lon));
            }
            self.run(cx, async move { c.map_move_sticker(id, lat, lon).await }, |_, _, _| {});
        }
        true
    }

    pub(super) fn sticker_art(&mut self, emoji: &str, files: &[String], sticker: &Option<guild_core::Sticker>, size: f32, cx: &mut Context<Self>) -> AnyElement {
        match sticker {
            None => tw::emoji_files(emoji, files, px(size)),
            Some(s) => self
                .app
                .update(cx, |a, cx| a.sticker_face(&s.pack, s.sticker_id, &s.emoji, px(size), DECODE, cx))
                .unwrap_or_else(|_| div().size(px(size)).into_any_element()),
        }
    }

    /// On the map, under the pins.
    pub(super) fn render_stickers(&mut self, w: f64, h: f64, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = vec![];
        if w <= 0.0 {
            return out;
        }
        let cam = self.stage.camera;
        for (i, s) in self.view.stickers.clone().into_iter().enumerate() {
            let of = key(&s);
            let held = self.stickers.drag.as_ref().filter(|d| d.of == of && d.movable).map(|d| d.at);
            let Some(at) = held.or(s.lat.zip(s.lon)) else { continue };
            let (x, y) = cam.to_screen(at.0, at.1, w, h);
            let (x, y, half) = (x as f32 + s.dx, y as f32 + s.dy, s.px / 2.0);
            if x + half < 0.0 || y + half < 0.0 || x - half > w as f32 || y - half > h as f32 {
                continue;
            }
            let art = self.sticker_art(&s.emoji, &s.files, &s.sticker, s.px, cx);
            let open = self.stickers.open.as_ref() == Some(&of);
            let movable = s.movable;
            out.push(
                div()
                    .id(("map-sticker", i))
                    .debug_selector(move || format!("map-sticker-{i}"))
                    .absolute()
                    .left(px(x - half - 2.0))
                    .top(px(y - half - 2.0))
                    .p(px(1.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(if open { t::accent() } else { gpui_kit::transparent_black().into() })
                    .cursor(if movable { CursorStyle::PointingHand } else { CursorStyle::Arrow })
                    .child(art)
                    // Not occluding: the map hears the drag and the drop.
                    .on_mouse_down(MouseButton::Left, cx.listener(move |m, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        // Whatever glides stops under it.
                        m.act(Act::Pan { dx: 0.0, dy: 0.0 }, cx);
                        m.stickers.drag = Some(Drag { of: of.clone(), movable, last: e.position, moved: 0.0, at });
                    }))
                    .into_any_element(),
            );
        }
        out
    }

    /// The open one's card: whose, for how long, and what can be done.
    pub(super) fn render_sticker_card(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let of = self.stickers.open.clone()?;
        let s = self.view.stickers.iter().find(|s| key(s) == of)?.clone();
        let art = self.sticker_art(&s.emoji, &s.files, &s.sticker, CELL, cx);
        let id = s.id;
        let mut sizes = div().flex().gap_1();
        for (i, z) in s.sizes.iter().enumerate() {
            let size = z.size;
            sizes = sizes.child(div().debug_selector(move || format!("map-sticker-size-{i}")).child(Button::new(("map-sticker-size", i)).small().label(z.label).when(z.chosen, |b| b.primary()).when(!z.chosen, |b| b.outline()).on_click(cx.listener(move |m, _, _, cx| {
                let c = m.client.clone();
                m.run(cx, async move { c.map_size_sticker(id, size).await }, |_, _, _| {});
            }))));
        }
        let from = s.from.clone();
        let remove = Button::new("map-sticker-remove").small().outline().label(s.remove).on_click(cx.listener(move |m, _, _, cx| {
            m.stickers.open = None;
            let c = m.client.clone();
            match from.clone() {
                Some(f) => {
                    c.map_hide_sticker(&f, id);
                    m.reload(cx);
                }
                None => m.run(cx, async move { c.map_remove_sticker(id).await }, |_, _, _| {}),
            }
        }));
        let app = self.app.clone();
        let pack = s.sticker.clone().map(|st| {
            Button::new("map-sticker-pack").small().ghost().label(s.pack_label).on_click(move |_, _, cx| {
                // The pack's view is the app's, over the map.
                let _ = app.update(cx, |a, cx| a.open_sticker_pack(st.pack.clone(), Some(st.sticker_id), cx));
            })
        });
        Some(
            div()
                .debug_selector(|| "map-sticker-card".into())
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(art)
                        .child(div().flex_1().min_w_0().flex().flex_col().child(div().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(SharedString::from(s.title.clone()))).child(note(s.detail.clone())))
                        .child(Button::new("map-sticker-close").xsmall().ghost().label(WORDS.close).on_click(cx.listener(|m, _, _, cx| {
                            m.stickers.open = None;
                            cx.notify();
                        }))),
                )
                .children(s.hint.map(note))
                .when(!s.sizes.is_empty(), |d| d.child(sizes))
                .child(div().flex().gap_2().child(div().debug_selector(|| "map-sticker-remove".into()).child(remove)).children(pack.map(|p| div().debug_selector(|| "map-sticker-pack".into()).child(p)))),
        )
    }

    /// The panel's list, with those whose pin isn't on the map.
    pub(super) fn render_sticker_list(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        if self.view.stickers.is_empty() {
            return None;
        }
        let mut col = div().flex().flex_col().child(section(self.view.sticker_words.section.to_uppercase()));
        for (i, s) in self.view.stickers.clone().into_iter().enumerate() {
            let art = self.sticker_art(&s.emoji, &s.files, &s.sticker, ROW, cx);
            let (of, pos) = (key(&s), s.lat.zip(s.lon));
            col = col.child(
                div()
                    .id(("map-sticker-row", i))
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_1()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|d| d.bg(t::hover_strong()))
                    .when(self.stickers.open.as_ref() == Some(&of), |d| d.bg(t::selected()))
                    .child(art)
                    .child(div().flex_1().min_w_0().flex().flex_col().child(div().truncate().text_color(t::text_strong()).child(SharedString::from(s.title.clone()))).child(note(s.detail.clone())))
                    .on_click(cx.listener(move |m, _, _, cx| {
                        if let Some((lat, lon)) = pos {
                            m.go(lat, lon, cx);
                        }
                        m.open_sticker(of.clone(), cx);
                    })),
            );
        }
        Some(col)
    }

    /// The shelves of emoji and stickers, and the search over them; `on`
    /// has the one clicked.
    pub(super) fn render_shelves(&mut self, chosen: Option<&ShelfArt>, on: Rc<dyn Fn(&mut MapScreen, ShelfArt, &mut Context<MapScreen>)>, cx: &mut Context<Self>) -> Div {
        let (shelves, shelf, query) = (self.stickers.shelves.clone(), self.stickers.shelf, self.stickers.query.clone());
        let mut tabs = div().flex().flex_wrap().gap_1();
        for (i, s) in shelves.iter().enumerate() {
            tabs = tabs.child(
                div()
                    .id(("map-shelf", i))
                    .px_2()
                    .py_0p5()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .text_xs()
                    .text_color(if i == shelf { t::text_strong() } else { t::muted() })
                    .when(i == shelf, |d| d.bg(t::hover_strong()))
                    .hover(|d| d.bg(t::hover_strong()))
                    .child(SharedString::from(s.title.clone()))
                    .on_click(cx.listener(move |m, _, _, cx| {
                        m.stickers.shelf = i;
                        cx.notify();
                    })),
            );
        }
        let mut grid = div().flex().flex_wrap();
        for (i, a) in shelves.get(shelf).map(|s| s.art.clone()).unwrap_or_default().into_iter().enumerate() {
            let art = self.sticker_art(&a.emoji, &a.files, &a.sticker, CELL - 12.0, cx);
            grid = grid.child(
                div()
                    .id(("map-art", i))
                    .debug_selector(move || format!("map-art-{i}"))
                    .size(px(CELL))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(chosen == Some(&a), |d| d.bg(t::accent()))
                    .when(chosen != Some(&a), |d| d.hover(|d| d.bg(t::hover_strong())))
                    .child(art)
                    .on_click({
                        let on = on.clone();
                        cx.listener(move |m, _, _, cx| {
                        on(m, a.clone(), cx);
                        cx.notify();
                    })
                    }),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(Input::new(&self.stickers.search).small())
            .child(tabs)
            .child(div().id("map-art-grid").max_h(px(172.)).overflow_y_scroll().child(grid))
            .when(shelves.is_empty() && !query.trim().is_empty(), |d| d.child(note(editor(None).none)))
    }

    /// Putting one up: what, for whom, and what they'll see.
    pub(super) fn render_putting(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let p = self.stickers.putting.as_ref()?;
        let e = editor(p.pin.as_deref());
        let (pin, to, chosen) = (p.pin.is_some(), p.to.clone(), p.art.clone());
        let friends = self.view.sticker_friends.clone();
        let cancel = Button::new("map-sticker-cancel").small().ghost().label("Cancel").on_click(cx.listener(|s, _, _, cx| {
            s.stickers.putting = None;
            cx.notify();
        }));
        let col = div().flex().flex_col().gap_2().child(div().text_color(t::text_strong()).child(SharedString::from(e.title)));
        if friends.is_empty() {
            return Some(col.child(note(e.nobody)).child(div().flex().child(cancel)));
        }
        let mut col = col.child(self.render_shelves(
            chosen.as_ref(),
            Rc::new(|m: &mut MapScreen, a, _: &mut Context<MapScreen>| {
                if let Some(p) = m.stickers.putting.as_mut() {
                    p.art = Some(a);
                }
            }),
            cx,
        ));
        if !pin {
            for (i, f) in friends.into_iter().enumerate() {
                let aci = f.aci.clone();
                col = col.child(div().debug_selector(move || format!("map-sticker-to-{i}")).child(gpui_kit::component::checkbox::Checkbox::new(("map-sticker-to", i)).label(f.name).checked(to.contains(&f.aci)).on_click(cx.listener(move |s, v: &bool, _, cx| {
                    if let Some(p) = s.stickers.putting.as_mut() {
                        if *v {
                            p.to.insert(aci.clone());
                        } else {
                            p.to.remove(&aci);
                        }
                    }
                    cx.notify();
                }))));
            }
        }
        let ready = chosen.is_some() && (pin || !to.is_empty());
        Some(col.child(note(e.note)).child(div().flex().gap_2().child(div().debug_selector(|| "map-sticker-go".into()).child(Button::new("map-sticker-go").small().primary().label(e.action).disabled(!ready).on_click(cx.listener(|s, _, _, cx| s.place_sticker(cx))))).child(cancel)))
    }
}

/// For the screenshots and tests.
#[cfg_attr(not(feature = "screenshot"), allow(dead_code))]
impl MapScreen {
    pub fn debug_put_sticker(&mut self, lat: f64, lon: f64, cx: &mut Context<Self>) {
        self.select(None, cx);
        self.put_sticker(At::Spot(lat, lon), None, cx);
        if let Some(p) = self.stickers.putting.as_mut() {
            p.to = self.view.sticker_friends.iter().map(|f| f.aci.clone()).take(1).collect();
        }
    }

    /// The editor's art chosen, as a click on the first would.
    pub fn debug_choose_art(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.stickers.putting.as_mut() {
            p.art = self.stickers.shelves.first().and_then(|s| s.art.first().cloned());
        }
        cx.notify();
    }

    /// The first one of ours (or of a friend's), opened.
    pub fn debug_open_sticker(&mut self, mine: bool, cx: &mut Context<Self>) {
        self.stickers.putting = None;
        if let Some((of, Some(lat), Some(lon))) = self.view.stickers.iter().find(|s| s.mine == mine).map(|s| (key(s), s.lat, s.lon)) {
            self.go(lat, lon, cx);
            self.open_sticker(of, cx);
        }
    }
}

#[cfg(test)]
mod ui_tests;
