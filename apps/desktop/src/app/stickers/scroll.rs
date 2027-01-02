//! The sticker picker's one scroll (docs/design/expression-panel.md): titled
//! sections, core's (`sticker_sections`), and a strip above that follows it
//! and jumps, as the phone's section_scroll.dart. Each pack was a tab of its
//! own here.
//!
//! Every row's height is known before anything loads, so where a section
//! starts is worked out: a jump lands on it, a pack whose list comes late
//! above what's shown moves nothing, and only the rows on screen are drawn
//! (or fetched).

use super::*;
use guild_core::picker::{SectionKind, StickerSection, WORDS};

const COLUMNS: usize = 5;
const CELL: f32 = 83.;
const TITLE: f32 = 28.;
/// How tall the scroll is, where the window has room.
const VIEW: f32 = 300.;

/// What the scroll shows, and what's known of the packs in it.
#[derive(Default)]
pub(super) struct Sections {
    /// None: not asked yet.
    pub(super) list: Option<Vec<StickerSection>>,
    /// Packs whose list couldn't be read; a click tries again.
    failed: HashSet<String>,
    /// The newest load: an older one's answers are dropped.
    load: u64,
    /// It's still reading packs: on a slow connection the next reload waits.
    pub(super) reading: bool,
    server: Option<ServerId>,
    pub(super) at: ScrollHandle,
    strip: ScrollHandle,
    /// Jumped to by the strip: it stays the current one, even where the
    /// scroll ends before it reaches the top, until the wheel turns.
    jumped: Option<String>,
    /// The strip's lit one, last drawn.
    current: Option<String>,
    /// A search's results, from the top.
    pub(super) found_at: ScrollHandle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    Title,
    /// Up to [`COLUMNS`] stickers from this one.
    Cells(usize),
    /// Its list is on its way.
    Blank,
    Failed,
}

struct Row {
    section: usize,
    at: f32,
    height: f32,
    what: What,
}

struct Layout {
    rows: Vec<Row>,
    /// Where each section's title is.
    starts: Vec<f32>,
    height: f32,
}

impl Layout {
    fn new(sections: &[StickerSection], failed: &HashSet<String>) -> Self {
        let mut l = Layout { rows: vec![], starts: vec![], height: 0. };
        for (section, s) in sections.iter().enumerate() {
            l.starts.push(l.height);
            let mut add = |what, height| {
                l.rows.push(Row { section, at: l.height, height, what });
                l.height += height;
            };
            add(What::Title, TITLE);
            match &s.stickers {
                Some(list) => (0..list.len()).step_by(COLUMNS).for_each(|i| add(What::Cells(i), CELL)),
                None if failed.contains(&s.key) => add(What::Failed, 40.),
                None => add(What::Blank, CELL),
            }
        }
        l
    }

    /// The section shown this far down.
    fn section_at(&self, top: f32) -> usize {
        self.starts.iter().rposition(|s| *s <= top + 1.).unwrap_or(0)
    }

    /// How far down section `i` is shown from, with `view` of it seen.
    fn jump(&self, i: usize, view: f32) -> f32 {
        self.starts[i].min(self.height - view).max(0.)
    }

    /// `top` of `old`'s, where what was shown there is now.
    fn keep(&self, sections: &[StickerSection], old: &Layout, was: &[StickerSection], top: f32) -> f32 {
        if top <= 0. || was.is_empty() {
            return top;
        }
        let i = old.section_at(top);
        sections.iter().position(|s| s.key == was[i].key).map_or(top, |n| top + self.starts[n] - old.starts[i])
    }
}

impl Sections {
    /// What's on screen stays where it is as `f` changes what's there.
    fn change(&mut self, f: impl FnOnce(&mut Self)) {
        let was = self.list.clone().unwrap_or_default();
        let old = Layout::new(&was, &self.failed);
        f(self);
        let list = self.list.as_deref().unwrap_or_default();
        let top = Layout::new(list, &self.failed).keep(list, &old, &was, top_of(&self.at));
        go(&self.at, top);
    }
}

fn top_of(h: &ScrollHandle) -> f32 {
    -f32::from(h.offset().y)
}

fn go(h: &ScrollHandle, top: f32) {
    h.set_offset(point(px(0.), px(-top)));
}

impl GuildApp {
    /// Read the sections again: they're drawn from what this device has, and
    /// a pack never read here is then asked for, each filling its own place.
    pub(super) fn load_sticker_sections(&mut self, cx: &mut Context<Self>) {
        let s = &mut self.stickers.sections;
        s.load += 1;
        let load = s.load;
        s.reading = true;
        let (c, server, rt) = (self.client.clone(), self.server_id(), self.rt.clone());
        cx.spawn(async move |this, cx| {
            let c2 = c.clone();
            let Ok(list) = rt.spawn(async move { c2.sticker_sections(server.as_ref()).await }).await else { return };
            let unread: Vec<_> = list.iter().filter(|s| s.stickers.is_none()).filter_map(|s| s.pack.clone()).collect();
            let ours = |a: &GuildApp| a.stickers.sections.load == load;
            if !this.update(cx, |a, cx| ours(a) && a.show_sticker_sections(list, cx)).unwrap_or(false) {
                return;
            }
            for pack in unread {
                let skip = this.update(cx, |a, _| a.stickers.sections.failed.contains(&pack.pack_id)).unwrap_or(true);
                if skip {
                    continue;
                }
                let (c, p) = (c.clone(), pack.clone());
                let read = rt.spawn(async move { c.sticker_pack(&p).await }).await;
                let going = this.update(cx, |a, cx| {
                    if !ours(a) {
                        return false;
                    }
                    let Some(mut list) = a.stickers.sections.list.clone() else { return false };
                    match read {
                        Ok(Ok(info)) => {
                            if let Some(s) = list.iter_mut().find(|s| s.key == pack.pack_id) {
                                s.stickers = Some(info.stickers.into_iter().map(|s| Sticker { pack: pack.clone(), sticker_id: s.id, emoji: s.emoji }).collect());
                            }
                            a.show_sticker_sections(list, cx)
                        }
                        _ => {
                            a.stickers.sections.change(|s| {
                                s.failed.insert(pack.pack_id.clone());
                            });
                            cx.notify();
                            true
                        }
                    }
                });
                if !going.unwrap_or(false) {
                    return;
                }
            }
            let _ = this.update(cx, |a, _| {
                if ours(a) {
                    a.stickers.sections.reading = false;
                }
            });
        })
        .detach();
    }

    /// `list` in the scroll. True: go on.
    fn show_sticker_sections(&mut self, list: Vec<StickerSection>, cx: &mut Context<Self>) -> bool {
        if self.stickers.sections.list.as_ref() != Some(&list) {
            self.stickers.sections.change(|s| s.list = Some(list));
            cx.notify();
        }
        true
    }

    /// The picker opens: packs that failed are asked for again.
    pub(in crate::app) fn sticker_picker_opens(&mut self) {
        self.stickers.shelf_at = None;
        let server = self.server_id();
        let s = &mut self.stickers.sections;
        s.failed.clear();
        s.reading = false;
        // Another server's were for there.
        if s.server != server {
            *s = Sections { server, load: s.load + 1, ..Default::default() };
        }
    }

    pub(super) fn jump_to_stickers(&mut self, key: &str, cx: &mut Context<Self>) {
        let view = f32::from(self.stickers_height());
        let s = &mut self.stickers.sections;
        let list = s.list.as_deref().unwrap_or_default();
        if let Some(i) = list.iter().position(|x| x.key == key) {
            go(&s.at, Layout::new(list, &s.failed).jump(i, view));
            s.jumped = Some(key.to_string());
        }
        self.stickers.manage = false;
        cx.notify();
    }

    /// The strip: each section's picture, the one shown lit; Manage at the end.
    pub(super) fn render_sticker_strip(&mut self, searching: bool, cx: &mut Context<Self>) -> Div {
        let s = &self.stickers.sections;
        let list = s.list.clone().unwrap_or_default();
        let shown = Layout::new(&list, &s.failed).section_at(top_of(&s.at));
        let current = s.jumped.clone().filter(|k| list.iter().any(|x| &x.key == k)).or_else(|| list.get(shown).map(|x| x.key.clone()));
        let manage = self.stickers.manage;
        if self.stickers.sections.current != current {
            if let Some(i) = list.iter().position(|x| Some(&x.key) == current.as_ref()) {
                self.stickers.sections.strip.scroll_to_item(i);
            }
            self.stickers.sections.current = current.clone();
        }
        let cell = |id: ElementId, on: bool, tip: String| {
            div()
                .id(id)
                .size(px(36.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .when(on, |d| d.bg(t::hover_strong()))
                .hover(|s| s.bg(t::hover_strong()))
                .says_tip(tip).aria_selected(on)
        };
        let mut strip = div().id("sticker-strip").flex_1().min_w(px(0.)).flex().items_center().gap_1().overflow_x_scroll().track_scroll(&self.stickers.sections.strip);
        for (i, s) in list.into_iter().enumerate() {
            let face = match (&s.pack, s.cover) {
                (Some(p), Some(cover)) => self.sticker_face(p, cover, "", px(28.), SMALL, cx),
                _ => tw::icon("clock", px(20.)).text_color(t::muted()).into_any_element(),
            };
            let (key, tag) = (s.key.clone(), format!("stk-strip-{}", s.key));
            let on = !manage && !searching && current.as_ref() == Some(&s.key);
            strip = strip.child(cell(("stk-strip", i).into(), on, s.title).debug_selector(move || tag.clone()).child(face).on_click(cx.listener(move |this, _, window, cx| {
                this.stickers.query.update(cx, |q, cx| q.set_value("", window, cx));
                this.stickers.found = None;
                this.jump_to_stickers(&key, cx);
            })));
        }
        div().flex().items_center().gap_1().px_2().py_1p5().child(strip).child(
            cell("stk-tab-manage".into(), manage, WORDS.manage.text().into()).child(tw::icon("settings", px(18.)).text_color(t::muted())).on_click(cx.listener(|this, _, _, cx| {
                this.stickers.manage = true;
                cx.notify();
            })),
        )
    }

    pub(super) fn stickers_height(&self) -> Pixels {
        self.list_height(VIEW, 175.)
    }

    /// The scroll itself: of core's sections, or a search's results.
    pub(super) fn render_sticker_scroll(&mut self, list: Vec<StickerSection>, handle: ScrollHandle, cx: &mut Context<Self>) -> AnyElement {
        let l = Layout::new(&list, &self.stickers.sections.failed);
        // A row beyond each edge, to be there as it's scrolled to.
        let (from, to) = (top_of(&handle) - CELL, top_of(&handle) + f32::from(self.stickers_height()) + CELL);
        let mut all = div().relative().w_full().h(px(l.height));
        for r in l.rows.iter().filter(|r| r.at + r.height > from && r.at < to) {
            let s = &list[r.section];
            let row = div().absolute().left_0().top(px(r.at)).w_full().h(px(r.height)).flex();
            all = all.child(match r.what {
                What::Title => row.px_1().pt_2().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(div().min_w(px(0.)).truncate().words(s.title.clone())),
                What::Blank => row.children((0..COLUMNS).map(|_| div().size(px(CELL)).p_2().child(div().size_full().rounded(px(12.)).bg(t::hover())))),
                What::Failed => {
                    let key = s.key.clone();
                    row.child(
                        div()
                            .id(SharedString::from(format!("stk-retry-{key}")))
                            .px_1()
                            .text_sm()
                            .text_color(t::link())
                            .cursor_pointer()
                            .hover(|s| s.underline())
                            .child(guild_core::chat_pages::stickers::WORDS.pack_failed.text())
                            .says(guild_core::chat_pages::stickers::WORDS.pack_failed.text())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.stickers.sections.change(|s| {
                                    s.failed.remove(&key);
                                });
                                this.load_sticker_sections(cx);
                                cx.notify();
                            })),
                    )
                }
                What::Cells(first) => {
                    let list = s.stickers.iter().flatten().enumerate().skip(first).take(COLUMNS);
                    let cells: Vec<_> = list.map(|(i, st)| self.sticker_cell(format!("{}-{i}", s.key), st, cx)).collect();
                    row.children(cells)
                }
            });
        }
        div()
            .id("sticker-grid")
            .debug_selector(|| "sticker-grid".into())
            .h(self.stickers_height())
            .px_2()
            .overflow_y_scroll()
            .track_scroll(&handle)
            .on_scroll(cx.listener(|this, _, _, cx| {
                this.stickers.sections.jumped = None;
                cx.notify();
            }))
            .child(all)
            .into_any_element()
    }

    /// One sticker: big in the preview while pointed at, sent by a click.
    fn sticker_cell(&mut self, key: String, st: &Sticker, cx: &mut Context<Self>) -> Stateful<Div> {
        let face = self.sticker_face(&st.pack, st.sticker_id, &st.emoji, px(64.), SMALL, cx);
        let (send, hover, tag) = (st.clone(), st.clone(), format!("stk-cell-{key}"));
        div()
            .id(SharedString::from(tag.clone()))
            .debug_selector(move || tag.clone())
            .size(px(CELL))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|s| s.bg(t::hover_strong()))
            .child(face)
            .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                if *on {
                    this.stickers.hover = Some(hover.clone());
                } else if this.stickers.hover.as_ref() == Some(&hover) {
                    this.stickers.hover = None;
                }
                cx.notify();
            }))
            .says(guild_core::spoken::sticker(&st.emoji))
            .on_click(cx.listener(move |this, _, _, cx| this.send_sticker(send.clone(), cx)))
    }
}

/// What a search found, as the one section there is.
pub(super) fn results(found: Vec<Sticker>) -> StickerSection {
    StickerSection { key: "results".into(), kind: SectionKind::Pack, title: WORDS.results.text().into(), pack: None, cover: None, stickers: Some(found) }
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui's glob exports its own `test`; we want Rust's.
    use core::prelude::v1::test;

    fn section(key: &str, count: Option<u32>) -> StickerSection {
        let pack = PackRef { pack_id: key.into(), pack_key: "k".into() };
        let stickers = count.map(|n| (0..n).map(|id| Sticker { pack: pack.clone(), sticker_id: id, emoji: "🦉".into() }).collect());
        StickerSection { key: key.into(), kind: SectionKind::Pack, title: key.into(), pack: Some(pack), cover: Some(0), stickers }
    }

    #[test]
    fn rows_are_placed_before_anything_loads() {
        let failed = HashSet::from(["gone".to_string()]);
        let l = Layout::new(&[section("a", Some(7)), section("late", None), section("gone", None), section("b", Some(1))], &failed);
        let what: Vec<What> = l.rows.iter().map(|r| r.what).collect();
        assert_eq!(what, [What::Title, What::Cells(0), What::Cells(5), What::Title, What::Blank, What::Title, What::Failed, What::Title, What::Cells(0)]);
        assert_eq!(l.starts, [0., 194., 305., 373.]);
        assert_eq!(l.height, 373. + 28. + 83.);
        assert_eq!([0., 193.5, 200., 400.].map(|t| l.section_at(t)), [0, 1, 1, 3]);
        assert_eq!(l.jump(1, VIEW), 184., "no further than the end");
        assert_eq!(l.jump(1, 230.), 194., "all the way, with less seen at once");
        assert_eq!(Layout::new(&[], &failed).section_at(0.), 0);
    }

    #[test]
    fn a_late_list_above_moves_nothing_on_screen() {
        let was = [section("a", None), section("b", Some(20))];
        let now = [section("new", Some(5)), section("a", Some(20)), section("b", Some(20))];
        let (old, l) = (Layout::new(&was, &HashSet::new()), Layout::new(&now, &HashSet::new()));
        let top = old.starts[1] + 50.;
        assert_eq!(l.keep(&now, &old, &was, top), l.starts[2] + 50.);
        assert_eq!(l.keep(&now, &old, &was, 0.), 0., "at the top it stays at the top");
        assert_eq!(l.keep(&now[..1], &Layout::new(&was, &HashSet::new()), &was, 5.), 5., "its section is gone");
    }
}
