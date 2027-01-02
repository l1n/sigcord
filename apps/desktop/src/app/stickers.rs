//! Stickers on the desktop (see DESIGN.md, Stickers): the picker (one
//! scroll of packs, scroll.rs; search, a big preview on hover, managing
//! packs), stickers in the chat at 160 px whose click opens their pack (the
//! pack view, drawn from guild-core's `StickerPackView`, as the phone's
//! sticker_pack.dart draws it), and the images behind them.
//!
//! Images are decoded off the UI thread at the size they're drawn (not
//! Signal's 512 px), kept in a bounded cache, and animated by a clock of
//! our own: GPUI's `img` asks for every display frame while any animated
//! image is laid out, which redraws the whole app 60-120 times a second,
//! on screen or not. Ours wakes the window only when a sticker that's
//! actually on screen is due its next frame.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::Sizable as _;
use guild_core::client::{ShelfPack, ShelfSource};
use guild_core::views::sticker_pack::{PackAction, StickerPackView};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

/// How big a sticker shows in the chat, as Discord and Signal show them.
pub(super) const CHAT_SIZE: f32 = 160.;
/// Pixels decoded for the chat, the preview and the card (2× for Retina).
pub(super) const LARGE: u32 = 320;
/// Pixels decoded for the picker's grid and tabs.
const SMALL: u32 = 128;
/// Decoded frames kept in memory; the least recently drawn go first.
const ART_BUDGET: usize = 96 << 20;

/// The screenshots' perf run animates with the window in the background.
pub static ANIMATE_UNFOCUSED: AtomicBool = AtomicBool::new(false);

/// A sticker decoded at one size: one single-frame image per frame, so we
/// pick the frame, not GPUI.
pub(super) struct StickerArt {
    pub(super) frames: Vec<Arc<RenderImage>>,
    /// Each frame's time on screen (ms) and the loop's length.
    delays: Vec<u32>,
    total: u32,
    pub(super) bytes: usize,
}

impl StickerArt {
    /// The frame to show `elapsed` into the loop, and how long until the next.
    pub(super) fn frame_at(&self, elapsed: Duration) -> (usize, Option<Duration>) {
        if self.frames.len() < 2 || self.total == 0 {
            return (0, None);
        }
        let mut t = (elapsed.as_millis() % self.total as u128) as u32;
        for (i, d) in self.delays.iter().enumerate() {
            if t < *d {
                return (i, Some(Duration::from_millis((d - t) as u64)));
            }
            t -= d;
        }
        (0, Some(Duration::from_millis(1)))
    }
}

/// A sticker's frames at `px` (guild_core::sticker_art, off the UI thread)
/// as GPUI images.
pub(super) fn decode_art(bytes: &[u8], px: u32) -> Result<StickerArt, String> {
    let mut out = StickerArt { frames: vec![], delays: vec![], total: 0, bytes: 0 };
    for f in guild_core::sticker_art::decode(bytes, px, true)? {
        out.bytes += f.pixels.len();
        out.delays.push(f.delay_ms);
        out.total += f.delay_ms;
        let buf = image::RgbaImage::from_raw(f.width, f.height, f.pixels).ok_or("bad frame")?;
        out.frames.push(Arc::new(RenderImage::new(vec![image::Frame::from_parts(buf, 0, 0, image::Delay::from_numer_denom_ms(f.delay_ms, 1))])));
    }
    Ok(out)
}

type ArtKey = (String, u32, u32);

/// Wakes the window when an animated sticker on screen is due its next
/// frame: the soonest of them, one timer at a time.
pub(super) struct AnimClock {
    epoch: Instant,
    next: Cell<Option<Instant>>,
    view: Cell<Option<EntityId>>,
    /// Where the chat's stopped as the picker opened ([`GuildApp::chat_stop`]).
    stop: Cell<Option<Duration>>,
    /// Wakes so far, and animated stickers placed on screen (the perf run counts them).
    wakes: Cell<u64>,
    shown: Cell<u64>,
}

impl AnimClock {
    fn wake_at(self: &Rc<Self>, at: Instant, window: &mut Window, cx: &mut App) {
        if self.next.get().is_some_and(|n| n <= at) {
            return;
        }
        self.next.set(Some(at));
        let (me, view) = (self.clone(), self.view.get());
        window
            .spawn(cx, async move |cx| {
                cx.background_executor().timer(at.saturating_duration_since(Instant::now())).await;
                if me.next.get() != Some(at) {
                    return;
                }
                me.next.set(None);
                me.wakes.set(me.wakes.get() + 1);
                let _ = cx.update(|_, cx| match view {
                    Some(v) => cx.notify(v),
                    None => cx.refresh_windows(),
                });
            })
            .detach();
    }
}

pub(super) struct StickerUi {
    art: HashMap<ArtKey, (Arc<StickerArt>, Instant)>,
    art_bytes: usize,
    loading: HashSet<ArtKey>,
    failed: HashSet<ArtKey>,
    clock: Rc<AnimClock>,
    pub(super) shelf: Vec<ShelfPack>,
    pub(super) shelf_at: Option<Instant>,
    sections: scroll::Sections,
    /// Managing packs, in the scroll's place.
    manage: bool,
    query: Entity<InputState>,
    link: Entity<InputState>,
    /// The search results and the query they're for.
    found: Option<(String, Vec<Sticker>)>,
    search_seq: u64,
    hover: Option<Sticker>,
    /// The pack view, while it's open.
    pack: Option<PackOpen>,
}

/// An open pack view: what core says of the pack (None while it's asked),
/// the sticker under the pointer, and the grid's scroll.
pub(super) struct PackOpen {
    pack: PackRef,
    marked: Option<u32>,
    view: Option<StickerPackView>,
    hover: Option<Sticker>,
    grid: ScrollHandle,
    copied: bool,
    /// Seen in the open server, so it can be added to it. Not for a pack
    /// the sticker maker just published: the maker's own list adds it to
    /// any server (DESIGN.md, Making sticker packs).
    here: bool,
}

impl StickerUi {
    pub(super) fn pack_open(&self) -> bool {
        self.pack.is_some()
    }

    /// Its search box has the keyboard (keys.rs: the picker keys still work
    /// there).
    pub(super) fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.query.read(cx).focus_handle(cx).is_focused(window)
    }

    pub(super) fn new(window: &mut Window, cx: &mut Context<GuildApp>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(guild_core::picker::WORDS.search_stickers.text()));
        cx.subscribe_in(&query, window, |this: &mut GuildApp, _, ev: &InputEvent, _, cx| {
            if let InputEvent::Change = ev {
                this.sticker_search(cx);
            }
        })
        .detach();
        let link = cx.new(|cx| InputState::new(window, cx).placeholder("https://signal.art/addstickers/#pack_id=…"));
        cx.subscribe_in(&link, window, |this: &mut GuildApp, link, ev: &InputEvent, window, cx| {
            if crate::forms::entered(link, ev, cx) {
                this.open_pack_link(window, cx);
            }
        })
        .detach();
        StickerUi {
            art: HashMap::new(),
            art_bytes: 0,
            loading: HashSet::new(),
            failed: HashSet::new(),
            clock: Rc::new(AnimClock { epoch: Instant::now(), next: Cell::new(None), view: Cell::new(None), stop: Cell::new(None), wakes: Cell::new(0), shown: Cell::new(0) }),
            shelf: vec![],
            shelf_at: None,
            sections: Default::default(),
            manage: false,
            query,
            link,
            found: None,
            search_seq: 0,
            hover: None,
            pack: None,
        }
    }
}

impl GuildApp {
    /// A sticker's frames at `px`, fetched and decoded the first time.
    fn sticker_art(&mut self, pack: &PackRef, id: u32, px: u32, cx: &mut Context<Self>) -> Option<Arc<StickerArt>> {
        let key = (pack.pack_id.clone(), id, px);
        if let Some((art, used)) = self.stickers.art.get_mut(&key) {
            *used = Instant::now();
            return Some(art.clone());
        }
        if self.stickers.failed.contains(&key) || !self.stickers.loading.insert(key.clone()) {
            return None;
        }
        self.stickers.clock.view.set(Some(cx.entity_id()));
        let (c, pack) = (self.client.clone(), pack.clone());
        let fetch = self.rt.spawn(async move { c.sticker_image(&pack, id).await });
        cx.spawn(async move |this, cx| {
            let bytes = match fetch.await {
                Ok(Ok(b)) => Ok(b),
                Ok(Err(e)) => Err(e.to_string()),
                Err(e) => Err(e.to_string()),
            };
            let t = Instant::now();
            let art = match bytes {
                Ok(b) => cx.background_spawn(async move { decode_art(&b, px) }).await,
                Err(e) => Err(e),
            };
            let ms = t.elapsed().as_millis();
            let _ = this.update(cx, |app, cx| {
                app.stickers.loading.remove(&key);
                match art {
                    Ok(art) => {
                        tracing::debug!("sticker {}/{} at {px} px: {} frames, {} KB, decoded in {ms} ms", key.0, key.1, art.frames.len(), art.bytes / 1024);
                        app.stickers.art_bytes += art.bytes;
                        app.stickers.art.insert(key, (Arc::new(art), Instant::now()));
                        app.trim_sticker_art(cx);
                    }
                    Err(e) => {
                        tracing::warn!("sticker {}/{}: {e}", key.0, key.1);
                        app.stickers.failed.insert(key);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        None
    }

    /// Over budget: drop what was drawn longest ago (not in the last two
    /// seconds, so nothing on screen), freeing its GPU textures too.
    fn trim_sticker_art(&mut self, cx: &mut Context<Self>) {
        self.sticker_art_to(ART_BUDGET, cx);
    }

    pub(super) fn sticker_art_to(&mut self, most: usize, cx: &mut Context<Self>) {
        let s = &mut self.stickers;
        while s.art_bytes > most {
            let Some((key, used)) = s.art.iter().min_by_key(|(_, (_, u))| *u).map(|(k, (_, u))| (k.clone(), *u)) else { break };
            if used.elapsed() < Duration::from_secs(2) {
                break;
            }
            if let Some((art, _)) = s.art.remove(&key) {
                s.art_bytes -= art.bytes;
                for f in &art.frames {
                    cx.drop_image(f.clone(), None);
                }
            }
        }
    }

    /// A sticker at `size`: its current frame; blank while it loads, its
    /// emoji if it can't be had.
    pub(crate) fn sticker_face(&mut self, pack: &PackRef, id: u32, emoji: &str, size: Pixels, px: u32, cx: &mut Context<Self>) -> AnyElement {
        self.sticker_face_at(None, pack, id, emoji, size, px, cx)
    }

    /// As [`Self::sticker_face`]; with `stop`, held at where that time finds it.
    #[allow(clippy::too_many_arguments)]
    fn sticker_face_at(&mut self, stop: Option<Duration>, pack: &PackRef, id: u32, emoji: &str, size: Pixels, px: u32, cx: &mut Context<Self>) -> AnyElement {
        match self.sticker_art(pack, id, px, cx) {
            Some(art) => self.art_el(art, size, stop),
            None if self.stickers.failed.contains(&(pack.pack_id.clone(), id, px)) => {
                let inner = if emoji.is_empty() { tw::icon("sticker", size * 0.5).text_color(t::faint()).into_any_element() } else { tw::emoji(emoji, size * 0.6) };
                div().size(size).flex().items_center().justify_center().child(inner).into_any_element()
            }
            None => div().size(size).into_any_element(),
        }
    }

    /// The frame due now. Animated and on screen, it asks for a wake-up at
    /// its next frame (checked as it's placed, so one scrolled away or
    /// under the fold asks nothing).
    fn art_el(&self, art: Arc<StickerArt>, size: Pixels, stop: Option<Duration>) -> AnyElement {
        let clock = self.stickers.clock.clone();
        let still = super::burst::reduced_motion();
        let (frame, next) = match stop {
            _ if still => (0, None),
            Some(at) => (art.frame_at(at).0, None),
            None => art.frame_at(clock.epoch.elapsed()),
        };
        let pic = img(ImageSource::Render(art.frames[frame].clone())).size(size).object_fit(ObjectFit::Contain);
        let Some(next) = next else { return div().size(size).child(pic).into_any_element() };
        let waker = canvas(
            move |bounds, window, cx| {
                let shown = window.content_mask().bounds.intersects(&bounds);
                if shown && (super::in_front(window) || ANIMATE_UNFOCUSED.load(Ordering::Relaxed)) {
                    clock.shown.set(clock.shown.get() + 1);
                    clock.wake_at(Instant::now() + next, window, cx);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        div().relative().size(size).child(pic).child(waker).into_any_element()
    }

    /// The chat's stickers hold still while the sticker picker is open, so
    /// what moves is what's being chosen from (the phone's too): where.
    fn chat_stop(&self) -> Option<Duration> {
        let (clock, open) = (&self.stickers.clock, matches!(self.composer_picker, Some(ComposerPicker::Stickers(_))));
        clock.stop.set(open.then(|| clock.stop.get().unwrap_or_else(|| clock.epoch.elapsed())));
        clock.stop.get()
    }

    /// A sticker in a message: 160 px, no bubble; a click opens its pack
    /// with it marked, as Signal's does ([Self::open_sticker_pack]).
    pub(super) fn sticker_in_chat(&mut self, ix: usize, st: &Sticker, cx: &mut Context<Self>) -> AnyElement {
        let face = self.sticker_face_at(self.chat_stop(), &st.pack, st.sticker_id, &st.emoji, px(CHAT_SIZE), LARGE, cx);
        let s = st.clone();
        let tag = format!("chat-sticker-{}-{}", st.pack.pack_id, st.sticker_id);
        div()
            .id(("chat-sticker", ix))
            .debug_selector(move || tag.clone())
            .mt_1()
            .cursor_pointer()
            .child(face)
            .says(guild_core::spoken::sticker(&st.emoji))
            .on_click(cx.listener(move |this, _, _, cx| this.open_sticker_pack(s.pack.clone(), Some(s.sticker_id), cx)))
            .into_any_element()
    }

    pub(super) fn send_sticker(&mut self, sticker: Sticker, cx: &mut Context<Self>) {
        self.stickers.hover = None;
        self.send_picked(cx, move |c, place, to| async move {
            match place {
                composer_tools::Into::Chat(g) => c.start_sticker_reply(&g, sticker, to.as_ref()).await,
                composer_tools::Into::Thread(server, thread) => c.start_sticker_in_thread(&server, &thread, sticker, to.as_ref()).await,
            }
        });
    }

    /// The shelf and the scroll again, at most every few seconds while the
    /// picker is open: the phone may have sent a newly installed pack.
    fn load_shelf(&mut self, cx: &mut Context<Self>) {
        if self.stickers.shelf_at.is_some_and(|at| at.elapsed() < Duration::from_secs(5)) {
            return;
        }
        self.stickers.shelf_at = Some(Instant::now());
        if !self.stickers.sections.reading {
            self.load_sticker_sections(cx);
        }
        let (c, server) = (self.client.clone(), self.server_id());
        let h = self.rt.spawn(async move { c.sticker_shelf(server.as_ref()).await });
        cx.spawn(async move |this, cx| {
            let Ok(shelf) = h.await else { return };
            let _ = this.update(cx, |app, cx| {
                if app.stickers.shelf != shelf {
                    app.stickers.shelf = shelf;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn sticker_search(&mut self, cx: &mut Context<Self>) {
        let q = self.stickers.query.read(cx).value().trim().to_string();
        self.stickers.search_seq += 1;
        if q.is_empty() {
            self.stickers.found = None;
            cx.notify();
            return;
        }
        let seq = self.stickers.search_seq;
        let (c, server, q2) = (self.client.clone(), self.server_id(), q.clone());
        let h = self.rt.spawn(async move { c.search_stickers(server.as_ref(), &q2).await });
        cx.spawn(async move |this, cx| {
            let Ok(found) = h.await else { return };
            let _ = this.update(cx, |app, cx| {
                if app.stickers.search_seq == seq {
                    app.stickers.found = Some((q, found));
                    app.stickers.sections.found_at.set_offset(point(px(0.), px(0.)));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The composer's sticker picker.
    pub(super) fn render_sticker_picker(&mut self, cx: &mut Context<Self>) -> AnyElement {
        // Over the chat, not in it (theme.rs).
        let _off = t::off_paper();
        self.load_shelf(cx);
        let searching = self.stickers.found.clone().filter(|_| !self.stickers.query.read(cx).value().trim().is_empty());
        let tabs = self.render_sticker_strip(searching.is_some(), cx);
        let list = self.stickers.sections.list.clone();
        let body: AnyElement = match (searching, list) {
            (Some((_, found)), _) if found.is_empty() => div().h(self.stickers_height()).p_4().text_sm().text_color(t::muted()).words(guild_core::picker::WORDS.no_stickers.text()).into_any_element(),
            (Some((_, found)), _) => self.render_sticker_scroll(vec![scroll::results(found)], self.stickers.sections.found_at.clone(), cx),
            _ if self.stickers.manage => self.render_sticker_manage(cx),
            (None, None) => div().h(self.stickers_height()).into_any_element(),
            (None, Some(list)) if !list.is_empty() => self.render_sticker_scroll(list, self.stickers.sections.at.clone(), cx),
            (None, Some(_)) => div()
                .h(self.stickers_height())
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .px_6()
                .child(tw::icon("sticker", px(40.)).text_color(t::faint()))
                .child(div().text_color(t::text_strong()).font_weight(FontWeight::BOLD).words("No stickers yet"))
                .child(
                    div()
                        .text_sm()
                        .text_center()
                        .text_color(t::muted())
                        .words("Sticker packs you install in Signal show here, from your phone. Click a sticker someone sent to add its pack, or add one by its link in Manage."),
                )
                .into_any_element(),
        };

        // The sticker under the pointer, big, as Discord's picker shows it.
        let preview: AnyElement = match self.stickers.hover.clone() {
            Some(s) => {
                let face = self.sticker_face(&s.pack, s.sticker_id, &s.emoji, px(112.), LARGE, cx);
                let title = self.stickers.sections.list.iter().flatten().find(|p| p.pack.as_ref() == Some(&s.pack)).map(|p| p.title.clone()).unwrap_or_default();
                let name = guild_core::emoji::shortcode_of(&s.emoji).map(|c| format!(":{c}:")).unwrap_or_default();
                div()
                    .id("sticker-preview")
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(face)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().flex().items_center().gap_1p5().child(tw::emoji(&s.emoji, px(22.))).child(div().text_sm().text_color(t::text_strong()).words(name)))
                            .child(div().text_xs().text_color(t::muted()).words(title))
                            .child(div().text_xs().text_color(t::faint()).words("Click to send")),
                    )
                    .into_any_element()
            }
            None => div()
                .h(px(112.))
                .flex()
                .items_center()
                .gap_2()
                .text_sm()
                .text_color(t::faint())
                .child(tw::icon("sticker", px(18.)))
                .words("Point at a sticker to see it big. Click to send.")
                .into_any_element(),
        };

        div()
            .id("sticker-picker")
            .occlude()
            .w(px(436.))
            .rounded(px(8.))
            .bg(t::sidebar())
            .border_1()
            .border_color(t::border())
            .shadow_lg()
            .flex()
            .flex_col()
            .child(div().px_2().pt_2().child(Input::new(&self.stickers.query).cleanable(true)))
            .child(tabs)
            .child(div().border_t_1().border_color(t::border()).child(body))
            // (A low window has no room for it.)
            .when(self.window_height() >= 620., |d| d.child(div().border_t_1().border_color(t::border()).px_3().py_2().child(preview)))
            .into_any_element()
    }

    /// Manage: the server's packs (admins can reorder and remove the ones
    /// they added) and ours (reorder, remove), and adding one by its link.
    fn render_sticker_manage(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let shelf = self.stickers.shelf.clone();
        let manage_server = self.tree.can.manage_emoji;
        let server = self.server_id();
        let mut list = div().id("sticker-manage").h(self.stickers_height()).overflow_y_scroll().px_3().pb_2().flex().flex_col().gap_1();
        // Making our own (app/sticker_maker.rs).
        list = list.child(div().pt_2().debug_selector(|| "stk-create".into()).child(Button::new("stk-create").small().primary().label("Create sticker pack").on_click(cx.listener(|this, _, w, cx| this.open_sticker_maker(w, cx)))));
        for (section, source) in [("THIS SERVER'S", ShelfSource::Server), ("YOURS, IN EVERY CHAT", ShelfSource::Mine)] {
            let rows: Vec<(usize, ShelfPack)> = shelf.iter().filter(|p| p.source == source).cloned().enumerate().collect();
            if rows.is_empty() {
                continue;
            }
            list = list.child(div().pt_2().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(section));
            let n = rows.len();
            for (i, p) in rows {
                let cover = self.sticker_face(&p.pack, p.cover, "", px(32.), SMALL, cx);
                let can = source == ShelfSource::Mine || (manage_server && server.is_some());
                let what = match (source, p.emoji) {
                    (ShelfSource::Server, true) => "Holds this server's emoji",
                    (ShelfSource::Server, false) => "Added for everyone here",
                    (ShelfSource::Mine, _) => "Installed in your Signal",
                };
                let key = format!("{}-{}", if source == ShelfSource::Mine { "m" } else { "s" }, i);
                let mut row = div()
                    .id(SharedString::from(format!("stk-manage-{key}")))
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_1()
                    .rounded(px(6.))
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(cover)
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(div().text_sm().text_color(t::text_strong()).words(p.title.clone()))
                            .child(div().text_xs().text_color(t::muted()).words(what)),
                    );
                if can {
                    let (up, down, gone) = (p.pack.clone(), p.pack.clone(), p.pack.clone());
                    let sid = server.clone();
                    row = row
                        .when(i > 0, |r| {
                            r.child(Button::new(SharedString::from(format!("stk-up-{key}"))).xsmall().ghost().label("↑").tooltip("Move up").on_click(
                                cx.listener(move |this, _, _, cx| this.move_sticker_pack(source, &up, -1, cx)),
                            ))
                        })
                        .when(i + 1 < n, |r| {
                            r.child(Button::new(SharedString::from(format!("stk-down-{key}"))).xsmall().ghost().label("↓").tooltip("Move down").on_click(
                                cx.listener(move |this, _, _, cx| this.move_sticker_pack(source, &down, 1, cx)),
                            ))
                        })
                        .when(!p.emoji, |r| {
                            r.child(Button::new(SharedString::from(format!("stk-rm-{key}"))).xsmall().ghost().label("Remove").on_click(cx.listener(move |this, _, _, cx| {
                                let pack = gone.clone();
                                match (source, sid.clone()) {
                                    (ShelfSource::Mine, _) => this.run(cx, move |c| async move { c.install_sticker_pack(&pack, false).await }),
                                    (ShelfSource::Server, Some(sid)) => this.run(cx, move |c| async move { c.remove_sticker_pack(&sid, &pack.pack_id).await }),
                                    _ => {}
                                }
                                this.stickers.shelf.retain(|p| p.pack != gone || p.source != source);
                                this.stickers.shelf_at = None;
                                cx.notify();
                            })))
                        });
                }
                list = list.child(row);
            }
        }
        if shelf.is_empty() {
            list = list.child(div().pt_4().text_sm().text_color(t::muted()).words("No sticker packs yet."));
        }
        list = list
            .child(div().pt_3().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words("ADD A PACK BY ITS LINK"))
            .child(
                div().flex().gap_2().child(div().flex_1().child(Input::new(&self.stickers.link).aria_label("The pack's link"))).child(div().debug_selector(|| "stk-add-link".into()).child(Button::new("stk-add-link").small().primary().label("Open").on_click(cx.listener(
                    |this, _, window, cx| this.open_pack_link(window, cx),
                )))),
            )
            .child(div().text_xs().text_color(t::faint()).words("Opens the pack. Add puts it in your Signal's stickers, on all your devices."));
        list.into_any_element()
    }

    /// Open, and Enter in the box: the pasted link's pack, as a click on one
    /// of its stickers does. Add is there.
    fn open_pack_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pack) = PackRef::from_link(&self.stickers.link.read(cx).value()) else {
            self.notify_error("That isn't a Signal sticker pack link (https://signal.art/addstickers/#pack_id=…&pack_key=…)", cx);
            return;
        };
        self.stickers.link.update(cx, |s, cx| s.set_value("", window, cx));
        self.composer_picker = None;
        self.open_sticker_pack(pack, None, cx);
    }

    /// Move a pack one place up (-1) or down (1) on its shelf.
    fn move_sticker_pack(&mut self, source: ShelfSource, pack: &PackRef, by: i32, cx: &mut Context<Self>) {
        let mut ids: Vec<String> = self.stickers.shelf.iter().filter(|p| p.source == source).map(|p| p.pack.pack_id.clone()).collect();
        let Some(i) = ids.iter().position(|id| *id == pack.pack_id) else { return };
        let j = (i as i32 + by).clamp(0, ids.len() as i32 - 1) as usize;
        ids.swap(i, j);
        match source {
            ShelfSource::Mine => {
                if let Err(e) = self.client.set_sticker_order(ids.clone()) {
                    self.notify_error(e.to_string(), cx);
                }
            }
            ShelfSource::Server => {
                let Some(sid) = self.server_id() else { return };
                // The manifest's list counts packs the shelf may not show.
                let to = self.manifest.as_ref().map(|m| m.sticker_packs.iter().position(|p| p.pack.pack_id == ids[j]).unwrap_or(j)).unwrap_or(j);
                let id = pack.pack_id.clone();
                self.run(cx, move |c| async move { c.move_sticker_pack(&sid, &id, to).await });
            }
        }
        // Shown moved at once; the next read of the shelf confirms it.
        let shelf = &mut self.stickers.shelf;
        let (a, b) = (shelf.iter().position(|p| p.source == source && p.pack.pack_id == ids[i]), shelf.iter().position(|p| p.source == source && p.pack.pack_id == ids[j]));
        if let (Some(a), Some(b)) = (a, b) {
            shelf.swap(a, b);
        }
        self.stickers.shelf_at = None;
        cx.notify();
    }

    // ---------------------------------------------------------- the pack view

    /// Open `pack`'s view (Signal's sticker pack preview), with the sticker
    /// `marked` marked and scrolled to: a click on a sticker in a message,
    /// or a pack link. What it shows and offers is asked of core.
    pub(crate) fn open_sticker_pack(&mut self, pack: PackRef, marked: Option<u32>, cx: &mut Context<Self>) {
        self.open_pack(pack, marked, true, cx);
    }

    /// A pack the sticker maker just published, outside any server.
    pub(super) fn open_made_sticker_pack(&mut self, pack: PackRef, cx: &mut Context<Self>) {
        self.open_pack(pack, None, false, cx);
    }

    fn open_pack(&mut self, pack: PackRef, marked: Option<u32>, here: bool, cx: &mut Context<Self>) {
        self.viewing.emoji = None;
        self.stickers.pack = Some(PackOpen { pack, marked, view: None, hover: None, grid: ScrollHandle::new(), copied: false, here });
        self.load_sticker_pack(cx);
        cx.notify();
    }

    pub(super) fn close_sticker_pack(&mut self, cx: &mut Context<Self>) {
        if self.stickers.pack.take().is_some() {
            cx.notify();
        }
    }

    /// Ask core for the open pack's view (again, for Try again).
    fn load_sticker_pack(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.stickers.pack.as_mut() else { return };
        open.view = None;
        let (c, pack, marked, here) = (self.client.clone(), open.pack.clone(), open.marked, open.here);
        let server = self.server_id().filter(|_| here);
        let h = self.rt.spawn(async move { c.sticker_pack_view(&pack, server.as_ref(), marked).await });
        cx.spawn(async move |this, cx| {
            let Ok(view) = h.await else { return };
            let _ = this.update(cx, |app, cx| {
                let Some(open) = app.stickers.pack.as_mut().filter(|o| o.pack == view.pack) else { return };
                if let Some(i) = view.marked {
                    open.grid.scroll_to_item(i);
                }
                open.view = Some(view);
                cx.notify();
            });
        })
        .detach();
    }

    /// One of the view's buttons: the view closes, core does it, and its
    /// words for what was done show.
    fn act_on_sticker_pack(&mut self, action: PackAction, cx: &mut Context<Self>) {
        let Some(open) = self.stickers.pack.take() else { return };
        self.stickers.shelf_at = None;
        let (c, server) = (self.client.clone(), self.server_id().filter(|_| open.here));
        let h = self.rt.spawn(async move { c.act_on_sticker_pack(&open.pack, action, server.as_ref()).await });
        cx.spawn(async move |this, cx| {
            let words = match h.await {
                Ok(Ok(w)) => w,
                Ok(Err(e)) => moderation::error_text(&e),
                Err(e) => e.to_string(),
            };
            let _ = this.update(cx, |app, cx| {
                app.stickers.shelf_at = None;
                app.notify_error(words, cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn copy_pack_link(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.stickers.pack.as_mut() else { return };
        let Some(link) = open.view.as_ref().map(|v| v.link.clone()) else { return };
        crate::copied::copy(link, crate::copied::What::Link, cx);
        open.copied = true;
        let pack = open.pack.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = this.update(cx, |app, cx| {
                if let Some(o) = app.stickers.pack.as_mut().filter(|o| o.pack == pack) {
                    o.copied = false;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// The pack view, over the window: its head (the sticker under the
    /// pointer big, else the marked one or the cover; title; summary), its
    /// stickers with the marked one ringed, and the buttons core gives.
    pub(super) fn render_sticker_pack(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.stickers.pack.as_ref()?;
        let (pack, view, hover, grid, copied, marked) = (open.pack.clone(), open.view.clone(), open.hover.clone(), open.grid.clone(), open.copied, open.marked);
        let shown = hover.clone().or_else(|| view.as_ref().and_then(|v| v.marked_sticker().cloned()));
        let cover = shown.as_ref().map(|s| s.sticker_id).or(view.as_ref().map(|v| v.cover)).or(marked);
        let face = match cover {
            Some(id) => self.sticker_face(&pack, id, shown.as_ref().map(|s| s.emoji.as_str()).unwrap_or(""), px(112.), LARGE, cx),
            None => div().size(px(112.)).into_any_element(),
        };
        // Under the title: the pointed-at sticker's emoji, as the picker's
        // preview shows it, else the pack's summary.
        let under: AnyElement = match &hover {
            Some(s) if !s.emoji.is_empty() => {
                let name = guild_core::emoji::shortcode_of(&s.emoji).map(|c| format!(":{c}:")).unwrap_or_default();
                div().flex().items_center().gap_1p5().child(tw::emoji(&s.emoji, px(20.))).child(div().text_sm().text_color(t::muted()).words(name)).into_any_element()
            }
            _ => div().text_sm().text_color(t::muted()).words(view.as_ref().map(|v| v.summary.clone()).unwrap_or_default()).into_any_element(),
        };
        let title = view.as_ref().map(|v| v.title.clone()).unwrap_or_default();
        let head = div()
            .flex()
            .items_center()
            .gap_4()
            .p_4()
            .child(div().flex_none().child(face))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words_line(&title, px(22.)))
                    .child(under),
            )
            .child(
                div()
                    .id("sticker-pack-close")
                    .flex_none()
                    .self_start()
                    .size(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(tw::icon("x", px(16.)).text_color(t::muted()))
                    .says_tip("Close (Esc)")
                    .on_click(cx.listener(|this, _, _, cx| this.close_sticker_pack(cx))),
            );
        let body: AnyElement = match &view {
            None => note_box("Loading…"),
            Some(v) if v.error.is_some() => div()
                .h(px(160.))
                .p_6()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .child(div().text_sm().text_center().text_color(t::muted()).words(v.error.clone().unwrap_or_default()))
                .child(Button::new("stk-pack-retry").small().label("Try again").on_click(cx.listener(|this, _, _, cx| this.load_sticker_pack(cx))))
                .into_any_element(),
            Some(v) => {
                let mut g = div().id("sticker-pack-grid").max_h(self.list_height(336., 220.)).overflow_y_scroll().track_scroll(&grid).px_3().py_2().flex().flex_row().flex_wrap().content_start();
                for (i, st) in v.stickers.iter().enumerate() {
                    let on = v.marked == Some(i);
                    let face = self.sticker_face(&st.pack, st.sticker_id, &st.emoji, px(64.), SMALL, cx);
                    let h = st.clone();
                    g = g.child(
                        div()
                            .id(("stk-pack-cell", i))
                            .debug_selector(move || format!("stk-pack-cell-{i}"))
                            .size(px(84.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(8.))
                            .when(on, |d| d.bg(t::hover_strong()).border_2().border_color(t::accent()))
                            .when(!on, |d| d.hover(|s| s.bg(t::hover_strong())))
                            .child(face)
                            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                                let Some(o) = this.stickers.pack.as_mut() else { return };
                                if *over {
                                    o.hover = Some(h.clone());
                                } else if o.hover.as_ref() == Some(&h) {
                                    o.hover = None;
                                }
                                cx.notify();
                            })),
                    );
                }
                g.into_any_element()
            }
        };
        let mut buttons = div().flex().flex_wrap().items_center().gap_2().px_4().py_3().border_t_1().border_color(t::border());
        for (i, b) in view.iter().flat_map(|v| v.actions.clone()).enumerate() {
            let action = b.action;
            let mut btn = Button::new(("stk-pack-act", i)).small().label(b.label.clone()).on_click(cx.listener(move |this, _, _, cx| this.act_on_sticker_pack(action, cx)));
            if b.primary {
                btn = btn.primary();
            }
            buttons = buttons.child(div().debug_selector(move || format!("stk-pack-act-{i}")).child(btn));
        }
        if view.as_ref().is_some_and(|v| !v.link.is_empty()) {
            buttons = buttons.child(div().flex_1()).child(
                Button::new("stk-pack-copy")
                    .small()
                    .ghost()
                    .label(if copied { "Copied" } else { "Copy link" })
                    .tooltip("The pack's signal.art link")
                    .on_click(cx.listener(|this, _, _, cx| this.copy_pack_link(cx))),
            );
        }
        // Developer Mode's id, beside the link (copy_ids.rs).
        let ids = self.client.copy_items(&guild_core::engine::copy_ids::CopyTarget::StickerPack { pack_id: pack.pack_id.clone() });
        for (i, item) in ids.into_iter().enumerate() {
            let text = item.text;
            buttons = buttons.child(Button::new(("stk-pack-id", i)).small().ghost().label(item.label).on_click(move |_, _, cx| crate::copied::copy(text.clone(), crate::copied::What::Text, cx)));
        }
        let card = div()
            .id("sticker-pack")
            .over()
            .aria_label("Sticker pack")
            .debug_selector(|| "sticker-pack".into())
            .w(px(480.))
            .rounded(px(8.))
            .bg(t::modal())
            .border_1()
            .border_color(t::border())
            .shadow_lg()
            .occlude()
            .flex()
            .flex_col()
            // Spoken: what's in it.
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(head)
            .child(div().border_t_1().border_color(t::border()).child(body))
            .child(buttons);
        // The window dims behind it, in the theme's own colour; a click
        // there closes it.
        let mut dim = t::rail();
        dim.a = 0.72;
        let scrim = div()
            .id("sticker-pack-scrim")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(dim)
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            // Spoken: Close, in it, and Esc.
            .on_click(cx.listener(|this, _, _, cx| this.close_sticker_pack(cx)))
            .child(card);
        Some(deferred(scrim).with_priority(3).into_any_element())
    }

    // ---------------------------------------------------------- screenshots

    /// Stickers decoded so far (the perf run).
    #[allow(dead_code)]
    pub fn debug_sticker_images_loaded(&self) -> usize {
        self.stickers.art.len()
    }
    /// Times the animation clock woke the window, and the decoded frames' size (MB).
    #[allow(dead_code)]
    pub fn debug_sticker_stats(&self) -> (u64, f64, u64) {
        (self.stickers.clock.wakes.get(), self.stickers.art_bytes as f64 / (1 << 20) as f64, self.stickers.clock.shown.get())
    }
    #[allow(dead_code)]
    pub fn debug_scroll_messages_top(&mut self, cx: &mut Context<Self>) {
        self.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }
    /// How far down the chat's list is, and how long it is.
    #[allow(dead_code)]
    pub fn debug_chat_place(&self) -> (Pixels, Pixels) {
        (self.scroll.offset().y, self.scroll.max_offset().y)
    }
    /// Point at sticker `i` of the pack called `title`, scrolled to.
    #[allow(dead_code)]
    pub fn debug_sticker_hover(&mut self, title: &str, i: u32, cx: &mut Context<Self>) {
        if let Some(s) = self.stickers.sections.list.iter().flatten().find(|s| s.title == title).cloned() {
            self.jump_to_stickers(&s.key, cx);
            self.stickers.hover = s.stickers.into_iter().flatten().find(|s| s.sticker_id == i);
        }
        cx.notify();
    }
    /// Every frame of one sticker at full size against `decode_art` at the
    /// sizes we draw.
    #[allow(dead_code)]
    pub fn debug_decode_compare(bytes: &[u8]) -> String {
        // The quickest of three each: others' builds share this machine.
        let best = |f: &dyn Fn()| {
            (0..3)
                .map(|_| {
                    let t = Instant::now();
                    f();
                    t.elapsed().as_secs_f64() * 1000.0
                })
                .fold(f64::MAX, f64::min)
        };
        let full_ms = best(&|| drop(guild_core::sticker_art::decode(bytes, 4096, true)));
        let large_ms = best(&|| drop(decode_art(bytes, LARGE)));
        let small_ms = best(&|| drop(decode_art(bytes, SMALL)));
        let (large, small) = (decode_art(bytes, LARGE), decode_art(bytes, SMALL));
        let (Ok(large), Ok(small)) = (large, small) else { return "didn't decode".into() };
        let (w, h) = media::image_dims(bytes).unwrap_or((0, 0));
        let full = large.frames.len() * (w * h * 4) as usize;
        let mb = |b: usize| b as f64 / (1 << 20) as f64;
        format!(
            "{} frames of {w}x{h}: whole {full_ms:.1} ms, {:.1} MB; now {large_ms:.1} ms for {LARGE} px ({:.1} MB), {small_ms:.1} ms for {SMALL} px ({:.2} MB), both off the UI thread",
            large.frames.len(),
            mb(full),
            mb(large.bytes),
            mb(small.bytes)
        )
    }
    #[allow(dead_code)]
    pub fn debug_sticker_view(&mut self, which: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.stickers.hover = None;
        match which {
            "manage" => self.stickers.manage = true,
            "recents" => self.jump_to_stickers("recent", cx),
            q => {
                self.stickers.manage = false;
                self.stickers.query.update(cx, |s, cx| s.set_value(q.to_string(), window, cx));
                self.sticker_search(cx);
            }
        }
        cx.notify();
    }
    /// Open the pack of the last sticker in the chat, as a click on it does.
    #[allow(dead_code)]
    pub fn debug_sticker_pack(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = self.messages.iter().rev().find_map(|m| m.sticker.clone()) {
            self.open_sticker_pack(s.pack, Some(s.sticker_id), cx);
        }
        cx.notify();
    }
    /// Point at the open pack's sticker `i`.
    #[allow(dead_code)]
    pub fn debug_sticker_pack_hover(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(o) = self.stickers.pack.as_mut() {
            o.hover = o.view.as_ref().and_then(|v| v.stickers.get(i).cloned());
        }
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_sticker_pack_view(&self) -> Option<StickerPackView> {
        self.stickers.pack.as_ref().and_then(|o| o.view.clone())
    }
    #[allow(dead_code)]
    pub fn debug_close_sticker_pack(&mut self, cx: &mut Context<Self>) {
        self.close_sticker_pack(cx);
    }
    /// Whether a pack view is open, and the sticker pointed at in it.
    #[allow(dead_code)]
    pub fn debug_sticker_pack_hovered(&self) -> Option<Option<u32>> {
        self.stickers.pack.as_ref().map(|o| o.hover.as_ref().map(|s| s.sticker_id))
    }
}

mod scroll;

fn note_box(text: &'static str) -> AnyElement {
    div().h(px(300.)).p_4().text_sm().text_color(t::muted()).words(text).into_any_element()
}

#[cfg(test)]
mod ui_tests;

#[cfg(test)]
mod tests {
    use super::*;
    // gpui's glob exports its own `test`; we want Rust's.
    use core::prelude::v1::test;

    #[test]
    fn decodes_animated_stickers_at_the_size_drawn() {
        let apng = guild_core::png::bouncing_emoji(512, 0xFF6B6B, guild_core::png::Face::Smile, 6);
        let art = decode_art(&apng, SMALL).unwrap();
        assert_eq!(art.frames.len(), 6);
        assert_eq!(art.delays, vec![80; 6]);
        assert_eq!(art.bytes, 6 * 128 * 128 * 4, "decoded at 128 px, not 512");
        // A still one is one frame; a small one isn't enlarged.
        let png = guild_core::png::draw_emoji(64, 0x3D5AFE, guild_core::png::Face::Star);
        let art = decode_art(&png, LARGE).unwrap();
        assert_eq!((art.frames.len(), art.bytes), (1, 64 * 64 * 4));
        assert!(decode_art(b"not an image", SMALL).is_err());
    }

    #[test]
    fn frames_follow_the_clock() {
        let apng = guild_core::png::bouncing_emoji(16, 0xFF6B6B, guild_core::png::Face::Smile, 4);
        let art = decode_art(&apng, SMALL).unwrap();
        assert_eq!(art.total, 320);
        assert_eq!(art.frame_at(Duration::from_millis(0)), (0, Some(Duration::from_millis(80))));
        assert_eq!(art.frame_at(Duration::from_millis(170)), (2, Some(Duration::from_millis(70))));
        assert_eq!(art.frame_at(Duration::from_millis(330)), (0, Some(Duration::from_millis(70))), "it loops");
        let still = decode_art(&guild_core::png::draw_emoji(16, 0, guild_core::png::Face::Star), SMALL).unwrap();
        assert_eq!(still.frame_at(Duration::from_secs(9)), (0, None), "a still one never asks for a wake-up");
    }
}
