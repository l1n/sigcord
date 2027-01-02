//! Explored: where we've been, uncovered on the map like a scratch card,
//! with the countries, regions and cities in it, months to look back on
//! (recap.rs) and totals compared with friends. The words and numbers are
//! core's (guild_core::friend_map::explored).

use crate::says::{Says as _, Words as _};
use super::recap::Card;
use super::*;
use gpui_kit::component::switch::Switch;
use guild_core::friend_map::explored::{CompareRow, ExploredView, Named, Stat};

/// Squares at the zooms they come at (guild_core's Cells, and fog).
pub(super) type Layers = Vec<(u8, Vec<(u32, u32)>)>;
/// The numbers are read again this often while they're on screen.
const AGAIN: Duration = Duration::from_secs(5);

pub(super) struct Explored {
    view: ExploredView,
    read: Instant,
    /// The list that's open: "countries", "regions" or "cities".
    open: Option<&'static str>,
    pub(super) recap: Option<Card>,
}

pub(super) fn stats(all: &[Stat]) -> Div {
    div().flex().flex_wrap().gap_x_4().gap_y_1().children(all.iter().map(|s| {
        div().child(div().text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words(s.value.clone())).child(note(s.label.clone()))
    }))
}

impl MapScreen {
    pub(super) fn open_explored(&mut self, cx: &mut Context<Self>) {
        self.come_back_here();
        self.to_page(Tab::Explored, cx);
        self.client.map_set_offset(crate::local_time::offset_at(guild_core::ids::now_ms()));
        let view = self.client.map_explored();
        if let Some((lat, lon, zoom)) = view.most {
            self.act(Act::Go { lat, lon, zoom: Some(zoom) }, cx);
        }
        self.explored = Some(Explored { view, read: Instant::now(), open: None, recap: None });
    }

    pub(super) fn explored_again(&mut self) {
        let client = self.client.clone();
        if let Some(e) = self.explored.as_mut().filter(|e| e.read.elapsed() > AGAIN) {
            (e.view, e.read) = (client.map_explored(), Instant::now());
        }
    }

    /// Explored has the map to itself.
    pub(super) fn exploring(&self) -> bool {
        self.explored.is_some() && self.quiet() && self.player.is_none()
    }

    /// Where the fog is lifted in `part` of the world (left, top, right,
    /// bottom, in shares of it), drawn at `zoom`; None: there's no fog.
    pub(super) fn fog_over(&self, part: [f64; 4], zoom: f64) -> Option<Layers> {
        let of = |z: u8| {
            let n = (1u64 << z) as f64;
            let at = |v: f64| (v * n).floor().clamp(0.0, n - 1.0) as u32;
            // Over the date line: the whole way round.
            let (x0, x1) = if part[0] < 0.0 || part[2] > 1.0 { (0, n as u32 - 1) } else { (at(part[0]), at(part[2])) };
            (x0, at(part[1]), x1, at(part[3]))
        };
        let foot = guild_core::friend_map::footprint::ZOOM;
        if self.exploring() {
            let z = (zoom + 4.0).round().clamp(4.0, 17.0) as u8;
            let (x0, y0, x1, y1) = of(z);
            let c = self.client.map_explored_cells(z, x0, y0, x1, y1);
            return Some(vec![(c.z, c.cells), (foot, c.coarse)]);
        }
        self.fog.then(|| {
            let (x0, y0, x1, y1) = of(foot);
            if (x1 - x0) as u64 * (y1 - y0) as u64 > 400_000 {
                return vec![];
            }
            vec![(foot, self.client.map_footprint(x0, y0, x1, y1))]
        })
    }

    pub(super) fn render_explored(&mut self, cx: &mut Context<Self>) -> Div {
        let Some(e) = &self.explored else { return div() };
        let (v, open) = (e.view.clone(), e.open);
        let mut col = div().debug_selector(|| "map-explored".into()).flex().flex_col().gap_2().child(note(v.empty.unwrap_or(v.intro)));
        if v.empty.is_none() {
            col = col.child(stats(&v.stats)).children(v.around.clone().map(|a| div().text_sm().text_color(t::text()).words(a)));
        }
        let world = v.most.map(|(_, lon, _)| lon).unwrap_or(0.0);
        col = col.child(div().flex().child(Button::new("map-explored-world").small().outline().label(v.world).on_click(cx.listener(move |s, _, _, cx| s.act(Act::Go { lat: 20.0, lon: world, zoom: Some(2.0) }, cx)))));
        if v.empty.is_none() {
            // A month's card is a picture with words in it, and a browser
            // gives us no font to draw them with (recap.rs).
            if !v.months.is_empty() && !cfg!(target_arch = "wasm32") {
                let mut months = div().flex().flex_wrap().gap_1();
                for (i, m) in v.months.iter().enumerate() {
                    let id = m.id;
                    months = months.child(
                        div()
                            .id(("map-month", i))
                            .debug_selector(move || format!("map-month-{i}"))
                            .px_2()
                            .py_1()
                            .rounded(px(12.))
                            .bg(t::chip())
                            .text_xs()
                            .text_color(t::text_strong())
                            .cursor_pointer()
                            .hover(|s| s.bg(t::hover_strong()))
                            .child(SharedString::from(m.name.clone()))
                            .says(m.name.clone())
                            .on_click(cx.listener(move |s, _, _, cx| s.open_recap(id, cx))),
                    );
                }
                col = col.child(heading(v.recap)).child(months);
            }
            for (id, title, names) in [("countries", P.countries, &v.countries), ("regions", P.regions, &v.regions), ("cities", P.cities, &v.cities)] {
                col = col.children(self.render_names_seen(id, title, names, open == Some(id), cx));
            }
        }
        // Friends to compare with, those who chose us too in order.
        col = col.child(heading(v.compare.title)).child(note(v.compare.intro));
        if v.compare.rows.len() < 2 {
            col = col.child(note(v.compare.nobody));
        } else {
            for (i, r) in v.compare.rows.iter().enumerate() {
                let who = r.aci.clone().or(v.compare.me.clone()).unwrap_or_default();
                let face = self.face(&who, &r.name, 28., cx);
                let switch = r.aci.is_some().then(|| self.compare_switch(("map-compare", i), r, cx));
                col = col.child(
                    div()
                        .debug_selector(move || format!("map-compare-{i}"))
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().w(px(16.)).flex_none().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words(r.rank.map(|n| n.to_string()).unwrap_or_default()))
                        .child(face)
                        .child(div().flex_1().min_w_0().child(div().truncate().text_color(t::text_strong()).words(r.name.clone())).when(!r.line.is_empty(), |d| d.child(note(r.line.clone()))))
                        .children(switch),
                );
            }
        }
        if v.empty.is_none() {
            col = col.child(div().flex().child(Button::new("map-forget").small().ghost().label(v.forget).on_click(cx.listener(move |_, _, window, cx| {
                let map = cx.entity();
                let q = guild_core::admin_view::Confirm { title: v.forget.into(), body: v.forget_ask.into(), action: P.forget.to_string(), danger: true, ..Default::default() };
                crate::forms::confirm_asked(window, cx, q, None, move |_, cx| {
                    map.update(cx, |s, cx| {
                        s.client.map_clear_footprint();
                        s.open_explored(cx);
                    });
                });
            }))));
        }
        let (text, url) = v.credit;
        col.child(credit(text, url).text_xs())
    }

    fn render_names_seen(&self, id: &'static str, title: guild_core::lang::Word, names: &[Named], open: bool, cx: &mut Context<Self>) -> Option<Div> {
        if names.is_empty() {
            return None;
        }
        let title = pages::counted(title.text(), names.len());
        let head = div()
            .id(id)
            .flex()
            .items_center()
            .gap_1()
            .cursor_pointer()
            .text_color(t::text_strong())
            .child(tw::icon(if open { "chevron-down" } else { "chevron-right" }, px(14.)).text_color(t::muted()))
            .child(SharedString::from(title.clone()))
            .says(title)
            .on_click(cx.listener(move |s, _, _, cx| {
                if let Some(e) = s.explored.as_mut() {
                    e.open = (!open).then_some(id);
                }
                cx.notify();
            }));
        let list = open.then(|| {
            div().pl_4().flex().flex_col().gap_1().children(names.iter().map(|n| {
                let flag = if n.icon.is_empty() { div().w(px(20.)).into_any_element() } else { tw::emoji(&n.icon, px(20.)) };
                div().flex().items_center().gap_2().child(flag).child(div().min_w_0().child(div().text_sm().words(n.name.clone())).when(!n.line.is_empty(), |d| d.child(note(n.line.clone()))))
            }))
        });
        Some(div().child(head).children(list))
    }

    fn compare_switch(&self, id: (&'static str, usize), r: &CompareRow, cx: &mut Context<Self>) -> Div {
        let who = r.aci.clone().unwrap_or_default();
        div().flex_none().child(Switch::new(id).accessibility_label(r.name.clone()).checked(r.on).on_click(cx.listener(move |s, on: &bool, _, cx| {
            let (c, who, on) = (s.client.clone(), who.clone(), *on);
            let to = who.clone();
            s.run(cx, async move { c.map_compare(&to, on).await; Ok(()) }, move |s, _, cx| {
                if let Some(e) = s.explored.as_mut() {
                    e.view = s.client.map_explored();
                }
                s.load_compare(&who, cx);
            });
        })))
    }

    /// Our totals beside a friend's, for their card. Off the drawing: it
    /// counts all we've explored.
    pub(super) fn load_compare(&mut self, who: &Aci, cx: &mut Context<Self>) {
        if self.selected.as_ref() != Some(who) {
            return;
        }
        let (c, who) = (self.client.clone(), who.clone());
        let h = self.rt.handle().spawn_blocking(move || {
            let v = c.map_explored().compare;
            v.rows.into_iter().find(|r| r.aci.as_ref() == Some(&who)).map(|r| (v.one, r))
        });
        cx.spawn(async move |this, cx| {
            let r = h.await.ok().flatten();
            let _ = this.update(cx, |s, cx| {
                s.compare = r;
                cx.notify();
            });
        })
        .detach();
    }

    /// Comparing with one friend, on their card.
    pub(super) fn render_compare(&self, who: &Aci, cx: &mut Context<Self>) -> Option<Div> {
        let (title, r) = self.compare.as_ref().filter(|(_, r)| r.aci.as_ref() == Some(who))?;
        Some(
            div()
                .debug_selector(|| "map-card-compare".into())
                .flex()
                .items_center()
                .gap_2()
                .px_1()
                .py_1()
                .child(tw::icon("compass", px(16.)).text_color(t::muted()))
                .child(div().flex_1().min_w_0().child(div().text_color(t::text_strong()).child(*title)).when(!r.line.is_empty(), |d| d.child(note(r.line.clone()))))
                .child(self.compare_switch(("map-card-compare", 0), r, cx)),
        )
    }
}
