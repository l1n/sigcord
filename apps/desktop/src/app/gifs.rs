//! The composer's GIF picker: favourite GIFs (Discord's starred GIFs),
//! kept on this device, and GIF search through GIPHY with the user's own
//! API key (off until one is set, in Privacy & Safety).

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::{Disableable as _, Sizable as _};
use guild_core::gif_words;
use guild_core::gifsearch::FoundGif;
use guild_core::views::GifView;

/// How long typing rests before we search.
const DEBOUNCE: Duration = Duration::from_millis(300);
/// GIPHY's page size: a shorter page is the last.
const PAGE: usize = guild_core::gifsearch::LIMIT as usize;
/// The width of a grid column.
const CELL_W: f32 = 172.;

/// Search state: the field, the results so far, and their previews.
pub(super) struct GifSearch {
    /// The Search tab is showing (else Favourites).
    pub(super) on_search: bool,
    query: Entity<InputState>,
    results: Vec<FoundGif>,
    /// The query the results are for (None: not asked yet).
    shown_for: Option<String>,
    loading: bool,
    /// The last page came back short.
    done: bool,
    error: Option<String>,
    /// Bumped by each keystroke and each new search; stale answers drop.
    seq: u64,
    /// Preview GIFs by URL (None: still fetching; Err: it didn't come).
    previews: HashMap<String, Option<Result<Held, ()>>>,
    /// Found GIFs saved to favourites from here (their stars stay lit).
    saved: HashSet<String>,
    scroll: ScrollHandle,
}

impl GifSearch {
    /// Its box has the keyboard (keys.rs: the picker keys still work there).
    pub(super) fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.query.read(cx).focus_handle(cx).is_focused(window)
    }

    pub(super) fn new(window: &mut Window, cx: &mut Context<GuildApp>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(guild_core::picker::WORDS.search_gifs));
        cx.subscribe_in(&query, window, |this: &mut GuildApp, _, ev: &InputEvent, _, cx| match ev {
            InputEvent::Change => this.gif_typed(cx),
            InputEvent::PressEnter { .. } => {
                this.gif.seq += 1;
                this.gif_fetch(true, cx)
            }
            _ => {}
        })
        .detach();
        GifSearch { on_search: false, query, results: vec![], shown_for: None, loading: false, done: false, error: None, seq: 0, previews: HashMap::new(), saved: HashSet::new(), scroll: ScrollHandle::new() }
    }
}

/// Core's reasons as a sentence: a capital, and a full stop.
fn sentence(e: &guild_core::ClientError) -> String {
    let s = match e {
        guild_core::ClientError::Invalid(why) => why.clone(),
        other => other.to_string(),
    };
    let mut c = s.chars();
    let mut out: String = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

/// A result's height in a column: its own shape, within reason.
fn cell_h(g: &FoundGif) -> f32 {
    if g.width == 0 || g.height == 0 {
        return 120.;
    }
    (CELL_W * g.height as f32 / g.width as f32).clamp(72., 240.)
}

/// Results into two columns, each to the shorter (a masonry, as Discord).
fn columns(gifs: &[FoundGif]) -> [Vec<usize>; 2] {
    let (mut cols, mut h) = ([vec![], vec![]], [0f32, 0f32]);
    for (i, g) in gifs.iter().enumerate() {
        let c = if h[1] < h[0] { 1 } else { 0 };
        cols[c].push(i);
        h[c] += cell_h(g) + 8.;
    }
    cols
}

/// The key for "saved here" stars: one attachment of one message.
fn key(m: &MessageView, ai: usize) -> String {
    format!("{}:{}:{}:{ai}", m.group, m.author, m.sent_at)
}

impl GuildApp {
    /// A GIF attachment with a star beside it (on hover; lit once saved)
    /// that saves it. Beside, not over: small GIFs would vanish under it.
    pub(super) fn with_gif_star(&mut self, ix: usize, ai: usize, m: &MessageView, el: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let Some(r) = self.message_ref(m) else { return el };
        let saved = self.gifs_saved.contains(&key(m, ai));
        let k = key(m, ai);
        let group: SharedString = format!("gif-{ix}-{ai}").into();
        div()
            .flex()
            .items_start()
            .gap_1()
            .group(group.clone())
            .child(el)
            .child(
                div()
                    .id(("gif-star", ix * 100 + ai))
                    .mt_1()
                    .size(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .bg(t::sidebar())
                    .border_1()
                    .border_color(t::border())
                    .cursor_pointer()
                    .when(!saved, |d| d.shows_over(group.clone()))
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(tw::icon(if saved { "star-fill" } else { "star" }, px(16.)).text_color(if saved { rgb(0xf0b232) } else { t::text_strong() }))
                    .says_tip(if saved { gif_words::SAVED } else { gif_words::SAVE })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.save_gif(r.clone(), ai, k.clone(), cx)
                    })),
            )
            .into_any_element()
    }

    fn save_gif(&mut self, r: MessageRef, ai: usize, key: String, cx: &mut Context<Self>) {
        let c = self.client.clone();
        let h = self.rt.spawn(async move { c.save_gif(&r, ai).await });
        cx.spawn(async move |this, cx| {
            let res = h.await;
            let _ = this.update(cx, |this, cx| {
                match res {
                    Ok(Ok(_)) => {
                        this.gifs_saved.insert(key);
                    }
                    Ok(Err(guild_core::ClientError::Invalid(why))) => this.notify_error(format!("Couldn't save it: {why}."), cx),
                    Ok(Err(e)) => this.notify_error(format!("Couldn't save it: {e}"), cx),
                    Err(e) => this.notify_error(format!("Couldn't save it: {e}"), cx),
                }
                cx.notify()
            });
        })
        .detach();
    }

    pub(super) fn send_gif(&mut self, id: String, cx: &mut Context<Self>) {
        self.send_picked(cx, move |c, place, to| async move {
            match place {
                composer_tools::Into::Chat(g) => c.start_gif_reply(&g, &id, to.as_ref()).await,
                composer_tools::Into::Thread(server, thread) => c.start_gif_in_thread(&server, &thread, &id, to.as_ref()).await,
            }
        });
    }

    fn remove_gif(&mut self, id: String, cx: &mut Context<Self>) {
        if let Err(e) = self.client.remove_gif(&id) {
            self.notify_error(format!("Couldn't remove it: {e}"), cx);
        }
        cx.notify();
    }

    /// One favourite: the GIF itself if it's a picture, else a tile.
    fn gif_face(g: &GifView) -> AnyElement {
        if g.content_type.starts_with("image/") {
            img(std::path::PathBuf::from(&g.path)).size_full().object_fit(ObjectFit::Contain).into_any_element()
        } else {
            div()
                .size_full()
                .bg(t::rail())
                .flex()
                .items_center()
                .justify_center()
                .child(tw::icon("film", px(28.)).text_color(t::faint()))
                .into_any_element()
        }
    }

    /// The composer's GIF picker: Favourites and Search tabs.
    pub(super) fn render_gif_picker(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        // Over the chat, not in it (theme.rs).
        let _off = t::off_paper();
        let on_search = self.gif.on_search;
        let tab = |id: &'static str, icon: &'static str, label: &'static str, active: bool| {
            div()
                .id(id)
                .px_2p5()
                .py_1()
                .rounded(px(4.))
                .flex()
                .items_center()
                .gap_1p5()
                .text_sm()
                .cursor_pointer()
                .when(active, |d| d.bg(t::hover_strong()).text_color(t::text_strong()))
                .when(!active, |d| d.text_color(t::muted()).hover(|s| s.bg(t::chat()).text_color(t::text())))
                .child(tw::icon(icon, px(14.)).text_color(if active { t::text_strong() } else { t::muted() }))
                .child(label)
                .says_tab(label, active)
        };
        let tabs = div()
            .px_2()
            .py_1p5()
            .border_b_1()
            .border_color(t::border())
            .flex()
            .items_center()
            .gap_1()
            .child(tab("gif-tab-favourites", "star", gif_words::FAVOURITES, !on_search).on_click(cx.listener(|this, _, _, cx| {
                this.gif.on_search = false;
                cx.notify()
            })))
            .child(tab("gif-tab-search", "search", "Search", on_search).on_click(cx.listener(|this, _, window, cx| {
                this.gif.on_search = true;
                this.gif.query.update(cx, |s, cx| s.focus(window, cx));
                cx.notify()
            })));
        let body: AnyElement = if on_search { self.render_gif_search(cx).into_any_element() } else { self.render_gif_favourites(cx).into_any_element() };
        div()
            .w(px(9. * 40. + 20.))
            .rounded(px(8.))
            .bg(t::sidebar())
            .border_1()
            .border_color(t::border())
            .shadow_lg()
            .flex()
            .flex_col()
            .child(tabs)
            .child(body)
    }

    fn render_gif_favourites(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let gifs = self.client.gifs();
        let mut grid = div().id("gif-grid").h(self.list_height(372., 130.)).overflow_y_scroll().px_2().pb_2().flex().flex_row().flex_wrap().gap_2().content_start();
        grid = grid.child(div().w_full().px_1().pt_2().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(gif_words::FAVOURITES.to_uppercase()));
        if gifs.is_empty() {
            grid = grid.child(
                div()
                    .w_full()
                    .py_6()
                    .px_4()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .child(tw::icon("star", px(32.)).text_color(t::faint()))
                    // Core's words, the phone's too (its own way to save).
                    .child(div().text_sm().text_color(t::text()).words(gif_words::NONE_YET))
                    .child(div().text_xs().text_color(t::muted()).text_center().child(gif_words::none_yet_note(false))),
            );
        }
        for (i, g) in gifs.into_iter().enumerate() {
            let group: SharedString = format!("fav-gif-{i}").into();
            let (send_id, remove_id) = (g.id.clone(), g.id.clone());
            let video = !g.content_type.starts_with("image/");
            grid = grid.child(
                div()
                    .id(("fav-gif", i))
                    .group(group.clone())
                    .relative()
                    .w(px(CELL_W))
                    .h(px(120.))
                    .rounded(px(6.))
                    .overflow_hidden()
                    .bg(t::rail())
                    .cursor_pointer()
                    .border_2()
                    .border_color(t::sidebar())
                    .hover(|s| s.border_color(t::accent()))
                    .child(Self::gif_face(&g))
                    .when(video, |d| {
                        d.child(div().absolute().bottom(px(6.)).left(px(6.)).px_1().rounded(px(3.)).bg(rgba(0x000000aa)).text_xs().font_weight(FontWeight::BOLD).text_color(t::on_fill()).child("GIF"))
                    })
                    .child(
                        div()
                            .id(("fav-gif-remove", i))
                            .absolute()
                            .top(px(4.))
                            .right(px(4.))
                            .size(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .bg(rgba(0x000000c0))
                            .shows_over(group)
                            .hover(|s| s.bg(t::danger()))
                            .child(tw::icon("star-off", px(14.)).text_color(t::on_fill()))
                            .says_tip(gif_words::REMOVE)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.remove_gif(remove_id.clone(), cx)
                            })),
                    )
                    .says_tip("Send")
                    .on_click(cx.listener(move |this, _, _, cx| this.send_gif(send_id.clone(), cx))),
            );
        }
        grid
    }

    /// The Search tab: a field, trending or results in two columns, more
    /// as you scroll; or, with no key, how to turn search on.
    fn render_gif_search(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.client.gif_search_on() {
            return div()
                .h(self.list_height(372., 130.))
                .px_6()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .child(tw::icon("search", px(36.)).text_color(t::faint()))
                // Core's words, the phone's too.
                .child(div().text_color(t::text_strong()).font_weight(FontWeight::SEMIBOLD).words(gif_words::SEARCH_OFF))
                .child(div().text_sm().text_color(t::muted()).text_center().words(gif_words::SEARCH_OFF_NOTE))
                .child(div().pt_1().child(Button::new("gif-open-settings").primary().small().label(gif_words::OPEN_SETTINGS).on_click(cx.listener(|this, _, window, cx| {
                    this.composer_picker = None;
                    cx.notify();
                    super::safety::open_user_settings(cx.entity(), window, cx);
                }))))
                .child(div().pt_2().text_xs().text_color(t::faint()).text_center().words("Searches go straight to GIPHY, which sees your IP address and what you search for."))
                .into_any_element();
        }
        // Trending until someone searches.
        if self.gif.shown_for.is_none() && !self.gif.loading && self.gif.error.is_none() {
            self.gif_fetch(true, cx);
        }
        let q = self.gif.query.read(cx).value().trim().to_string();
        let field = div()
            .mx_2()
            .mt_2()
            .flex()
            .items_center()
            .gap_1()
            .rounded(px(4.))
            .bg(t::input_bg())
            .px_2()
            .child(tw::icon("search", px(14.)).text_color(t::faint()))
            .child(div().flex_1().child(Input::new(&self.gif.query).appearance(false)));
        let label = match &self.gif.shown_for {
            Some(s) if !s.is_empty() => format!("RESULTS FOR \"{}\"", s.to_uppercase()),
            _ => "TRENDING".to_string(),
        };
        let mut grid = div()
            .id("gif-search-grid")
            .h(self.list_height(372., 130.) - px(72.))
            .overflow_y_scroll()
            .track_scroll(&self.gif.scroll)
            .on_scroll(cx.listener(|this, _: &ScrollEvent, _, cx| {
                // Near the bottom: the next page.
                let (y, max) = (-this.gif.scroll.offset().y, this.gif.scroll.max_offset().y);
                if max > px(0.) && max - y < px(160.) {
                    this.gif_fetch(false, cx);
                }
            }))
            .px_2()
            .pb_2()
            .flex()
            .flex_col();
        grid = grid.child(div().px_1().pt_2().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(label));
        if let Some(e) = self.gif.error.clone() {
            grid = grid.child(
                div()
                    .py_6()
                    .px_4()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .child(tw::icon("circle-alert", px(28.)).text_color(t::faint()))
                    .child(div().text_sm().text_color(t::danger_text()).text_center().words(e))
                    .child(Button::new("gif-retry").small().label("Try Again").on_click(cx.listener(|this, _, _, cx| {
                        this.gif.seq += 1;
                        this.gif_fetch(true, cx)
                    }))),
            );
        } else if self.gif.results.is_empty() && self.gif.loading {
            grid = grid.child(div().py_8().flex().justify_center().gap_2().text_sm().text_color(t::muted()).child(crate::invites::spinner()).words("Searching…"));
        } else if self.gif.results.is_empty() && self.gif.shown_for.is_some() {
            grid = grid.child(div().py_8().flex().flex_col().items_center().gap_2().text_sm().text_color(t::muted()).child(tw::icon("search-x", px(28.)).text_color(t::faint())).words("No GIFs found. Try another word."));
        } else {
            let results = self.gif.results.clone();
            let mut row = div().flex().items_start().gap_2();
            for col in columns(&results) {
                let mut c = div().w(px(CELL_W)).flex().flex_col().gap_2();
                for i in col {
                    let cell = self.found_cell(i, &results[i], cx);
                    c = c.child(cell);
                }
                row = row.child(c);
            }
            grid = grid.child(row);
            if self.gif.loading {
                grid = grid.child(div().py_2().flex().justify_center().child(crate::invites::spinner()));
            }
        }
        let _ = q;
        div()
            .flex()
            .flex_col()
            .child(field)
            .child(grid)
            .child(
                // GIPHY's terms ask for the attribution.
                div().px_3().py_1p5().border_t_1().border_color(t::border()).flex().justify_end().text_xs().text_color(t::faint()).words("Powered by GIPHY"),
            )
            .into_any_element()
    }

    /// One found GIF: its preview (fetched when first shown), a star to
    /// save it; a click sends it.
    fn found_cell(&mut self, i: usize, g: &FoundGif, cx: &mut Context<Self>) -> AnyElement {
        self.gif_preview(&g.preview_url, cx);
        let face: AnyElement = match self.gif.previews.get(&g.preview_url).cloned().flatten() {
            Some(Ok(src)) => img(src).size_full().object_fit(ObjectFit::Cover).into_any_element(),
            Some(Err(())) => div().size_full().flex().items_center().justify_center().child(tw::icon("film", px(24.)).text_color(t::faint())).into_any_element(),
            None => div().size_full().into_any_element(),
        };
        let saved = self.gif.saved.contains(&g.id);
        let group: SharedString = format!("found-gif-{i}").into();
        let (send, save) = (g.clone(), g.clone());
        div()
            .id(("found-gif", i))
            .group(group.clone())
            .relative()
            .w(px(CELL_W))
            .h(px(cell_h(g)))
            .rounded(px(6.))
            .overflow_hidden()
            .bg(t::rail())
            .cursor_pointer()
            .border_2()
            .border_color(t::sidebar())
            .hover(|s| s.border_color(t::accent()))
            .child(face)
            .child(
                div()
                    .id(("found-gif-star", i))
                    .absolute()
                    .top(px(4.))
                    .right(px(4.))
                    .size(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .bg(rgba(0x000000c0))
                    .when(!saved, |d| d.shows_over(group))
                    .hover(|s| s.bg(rgba(0x000000f0)))
                    .child(tw::icon(if saved { "star-fill" } else { "star" }, px(14.)).text_color(if saved { rgb(0xf0b232) } else { t::on_fill() }))
                    .says_tip(if saved { gif_words::SAVED } else { gif_words::SAVE })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.save_found_gif(save.clone(), cx)
                    })),
            )
            .says_tip(if g.title.trim().is_empty() { "Send".to_string() } else { format!("Send \u{201c}{}\u{201d}", g.title.trim()) })
            .on_click(cx.listener(move |this, _, _, cx| this.send_found_gif(send.clone(), cx)))
            .into_any_element()
    }

    /// Fetch a preview once; it shows when it comes.
    fn gif_preview(&mut self, url: &str, cx: &mut Context<Self>) {
        if url.is_empty() || self.gif.previews.contains_key(url) {
            return;
        }
        self.gif.previews.insert(url.to_string(), None);
        let (c, u) = (self.client.clone(), url.to_string());
        let h = self.rt.spawn(async move { c.gif_bytes(&u).await });
        let url = url.to_string();
        cx.spawn(async move |this, cx| {
            let r = h.await;
            let _ = this.update(cx, |this, cx| {
                let face = match r {
                    Ok(Ok(bytes)) if media::image_format(&bytes).is_some() => Ok(Held::of(Arc::new(bytes))),
                    _ => Err(()),
                };
                this.gif.previews.insert(url, Some(face));
                cx.notify()
            });
        })
        .detach();
    }

    /// The field changed: search once typing rests.
    fn gif_typed(&mut self, cx: &mut Context<Self>) {
        self.gif.seq += 1;
        let seq = self.gif.seq;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            let _ = this.update(cx, |this, cx| {
                if this.gif.seq == seq {
                    this.gif_fetch(true, cx)
                }
            });
        })
        .detach();
    }

    /// Ask GIPHY: afresh (trending for an empty field), or the next page.
    fn gif_fetch(&mut self, fresh: bool, cx: &mut Context<Self>) {
        if !self.client.gif_search_on() || (!fresh && (self.gif.loading || self.gif.done || self.gif.error.is_some())) {
            return;
        }
        let q = self.gif.query.read(cx).value().trim().to_string();
        let offset = if fresh { 0 } else { self.gif.results.len() as u32 };
        let seq = self.gif.seq;
        self.gif.loading = true;
        if fresh {
            self.gif.error = None;
        }
        let c = self.client.clone();
        let q2 = q.clone();
        let h = self.rt.spawn(async move { c.search_gifs(&q2, offset).await });
        cx.spawn(async move |this, cx| {
            let r = h.await;
            let _ = this.update(cx, |this, cx| {
                // Typed on since: a newer search has this.
                if this.gif.seq != seq {
                    return;
                }
                this.gif.loading = false;
                match r {
                    Ok(Ok(found)) => {
                        this.gif.done = found.len() < PAGE;
                        if fresh {
                            this.gif.results = found;
                            let gif = &mut this.gif;
                            gif.previews.retain(|url, _| gif.results.iter().any(|g| g.preview_url == *url));
                            this.gif.scroll.set_offset(point(px(0.), px(0.)));
                        } else {
                            // Pages can overlap as trending moves.
                            let have: HashSet<String> = this.gif.results.iter().map(|g| g.id.clone()).collect();
                            this.gif.results.extend(found.into_iter().filter(|g| !have.contains(&g.id)));
                        }
                        this.gif.shown_for = Some(q);
                    }
                    Ok(Err(e)) => this.gif.error = Some(sentence(&e)),
                    Err(e) => this.gif.error = Some(e.to_string()),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn send_found_gif(&mut self, g: FoundGif, cx: &mut Context<Self>) {
        self.send_picked(cx, move |c, place, to| async move {
            match place {
                composer_tools::Into::Chat(group) => c.start_found_gif_reply(&group, &g, to.as_ref()).await,
                composer_tools::Into::Thread(server, thread) => c.start_found_gif_in_thread(&server, &thread, &g, to.as_ref()).await,
            }
        });
    }

    fn save_found_gif(&mut self, g: FoundGif, cx: &mut Context<Self>) {
        if self.gif.saved.contains(&g.id) {
            return;
        }
        let c = self.client.clone();
        let id = g.id.clone();
        let h = self.rt.spawn(async move { c.save_found_gif(&g).await });
        cx.spawn(async move |this, cx| {
            let res = h.await;
            let _ = this.update(cx, |this, cx| {
                match res {
                    Ok(Ok(_)) => {
                        this.gif.saved.insert(id);
                    }
                    Ok(Err(e)) => this.notify_error(format!("Couldn't save it: {}", sentence(&e)), cx),
                    Err(e) => this.notify_error(format!("Couldn't save it: {e}"), cx),
                }
                cx.notify()
            });
        })
        .detach();
    }

    /// The key changed in settings: what we found goes, and a fresh search
    /// runs when the tab shows.
    pub(super) fn gif_key_changed(&mut self, cx: &mut Context<Self>) {
        self.gif.seq += 1;
        self.gif.results.clear();
        self.gif.shown_for = None;
        self.gif.error = None;
        self.gif.loading = false;
        self.gif.done = false;
        cx.notify();
    }

    /// Save the newest saveable GIF from that author (the shots do).
    #[allow(dead_code)]
    pub fn debug_save_gif_from(&mut self, author: &str, cx: &mut Context<Self>) {
        let hit = self
            .messages
            .iter()
            .rev()
            .filter(|m| m.author_name == author)
            .find_map(|m| m.actions.save_gifs.first().map(|&ai| (m.clone(), ai)));
        if let Some((m, ai)) = hit {
            if let Some(r) = self.message_ref(&m) {
                self.save_gif(r, ai, key(&m, ai), cx);
            }
        }
    }
    /// The picker's Search tab, searching for `q` (/giphy).
    pub(super) fn open_gif_search(&mut self, q: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.composer_picker = Some(ComposerPicker::Gifs(paste::Stage::Channel));
        self.gif.on_search = true;
        self.gif.query.update(cx, |s, cx| s.set_value(q.to_string(), window, cx));
        self.gif.seq += 1;
        self.gif_fetch(true, cx);
    }
    #[allow(dead_code)]
    pub fn debug_gif_picker(&mut self, cx: &mut Context<Self>) {
        self.composer_picker = Some(ComposerPicker::Gifs(paste::Stage::Channel));
        self.gif.on_search = false;
        cx.notify();
    }
    /// The Search tab, searching for `q` at once (the shots do).
    #[allow(dead_code)]
    pub fn debug_gif_search(&mut self, q: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.composer_picker = Some(ComposerPicker::Gifs(paste::Stage::Channel));
        self.gif.on_search = true;
        self.gif.query.update(cx, |s, cx| s.set_value(q.to_string(), window, cx));
        self.gif.seq += 1;
        self.gif_fetch(true, cx);
    }
    /// Turn GIF search off (the shots do, to show the Search tab without a
    /// key).
    #[allow(dead_code)]
    pub fn debug_gif_search_off(&mut self, cx: &mut Context<Self>) {
        let _ = self.client.set_gif_search_key(None);
        self.gif_key_changed(cx);
    }
    /// Privacy & Safety, with a key typed into GIF search (the shots do).
    #[allow(dead_code)]
    pub fn debug_gif_settings(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.composer_picker = None;
        let form = super::safety::open_user_settings(cx.entity(), window, cx);
        let key = key.to_string();
        form.update(cx, |f, cx| f.gif.update(cx, |g, cx| g.key.update(cx, |s, cx| s.set_value(key, window, cx))));
    }
}

// ------------------------------------------------------------- settings

/// Privacy & Safety → GIF search: the GIPHY key (kept masked).
pub struct GifKeySettings {
    app: Entity<GuildApp>,
    pub(super) key: Entity<InputState>,
    said: Option<(String, bool)>,
}

impl GifKeySettings {
    /// Made while the app is mid-update (opened from it): don't read it here.
    pub fn new(app: Entity<GuildApp>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let key = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder("Your GIPHY API key"));
        cx.observe(&key, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&key, window, |g, key, ev: &InputEvent, w, cx| {
            if crate::forms::entered(key, ev, cx) {
                g.save(w, cx)
            }
        })
        .detach();
        GifKeySettings { app, key, said: None }
    }

    /// Save, and Enter in the box; nothing while it's empty, as the button.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = crate::forms::value(&self.key, cx);
        if !key.is_empty() {
            self.set(Some(key), window, cx)
        }
    }

    fn set(&mut self, key: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let on = key.is_some();
        let r = self.app.read(cx).client.set_gif_search_key(key.as_deref());
        self.said = Some(match r {
            Ok(()) => {
                self.key.update(cx, |s, cx| s.set_value("", window, cx));
                self.app.update(cx, |a, cx| a.gif_key_changed(cx));
                (if on { "Saved. GIF search is on." } else { "Removed. GIF search is off." }.to_string(), false)
            }
            Err(e) => (sentence(&e), true),
        });
        cx.notify();
    }
}

impl Render for GifKeySettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let on = self.app.read(cx).client.gif_search_on();
        let typed = self.key.read(cx).value().trim().to_string();
        div()
            .flex()
            .flex_col()
            .pb_4()
            .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words("GIF SEARCH"))
            .child(
                div()
                    .pt_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_color(t::text_strong()).words("Search GIFs with GIPHY"))
                    .child(
                        div()
                            .px_1p5()
                            .rounded(px(4.))
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .when(on, |d| d.bg(t::green_tint()).text_color(t::green()).words("ON"))
                            .when(!on, |d| d.bg(t::hover_strong()).text_color(t::muted()).words("OFF")),
                    )
                    .when(on && typed.is_empty(), |d| d.child(div().text_xs().text_color(t::faint()).words("A key is saved; paste a new one to replace it.")))
            )
            .child(
                div()
                    .pt_0p5()
                    .flex()
                    .flex_wrap()
                    .text_sm()
                    .text_color(t::muted())
                    .words("It uses your own free GIPHY API key, from\u{a0}")
                    .child(
                        div()
                            .id("giphy-dev-link")
                            .text_color(t::link())
                            .cursor_pointer()
                            .hover(|s| s.underline())
                            .child("developers.giphy.com")
                            .says("developers.giphy.com")
                            .on_click(|_, _, cx| cx.open_url("https://developers.giphy.com/")),
                    )
                    .child("."),
            )
            .child(
                div()
                    .pt_2()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().min_w(px(0.)).child(Input::new(&self.key).mask_toggle()))
                    .child(Button::new("gif-key-save").primary().label("Save").disabled(typed.is_empty()).on_click(cx.listener(|g, _, w, cx| g.save(w, cx))))
                    .when(on, |d| d.child(Button::new("gif-key-remove").ghost().label("Remove").on_click(cx.listener(|g, _, w, cx| g.set(None, w, cx))))),
            )
            .children(self.said.as_ref().map(|(text, err)| div().pt_1().text_sm().text_color(if *err { t::danger_text() } else { t::green() }).words(text.clone())))
            .child(div().pt_1p5().text_xs().text_color(t::faint()).child(
                "Searches go straight to GIPHY, which sees your IP address and what you search for. Signal's apps send them through Signal's proxy instead.",
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn found_gifs_in_two_columns() {
        let g = |w: u32, h: u32| FoundGif { width: w, height: h, ..Default::default() };
        // A tall one fills the first column; the next two go beside it.
        let cols = columns(&[g(100, 200), g(200, 100), g(200, 100), g(100, 100), g(200, 100)]);
        assert_eq!(cols[0], vec![0, 4]);
        assert_eq!(cols[1], vec![1, 2, 3]);
        assert_eq!(cell_h(&g(0, 0)), 120.);
        assert_eq!(cell_h(&g(10, 1000)), 240.);
    }
}
