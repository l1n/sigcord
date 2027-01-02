//! The story viewer (see DESIGN.md, Stories): one story at a time on a
//! 9:16 card, Signal Desktop's. Progress bars for the row's stories; a
//! click on the card's left fifth goes back, elsewhere on; holding the
//! mouse down, Space, typing a reply or reading a long caption pauses.
//! A row opens at its oldest story not yet viewed, and runs on into the
//! next row. Showing someone's story views it (the core tells our phone,
//! and them if story view receipts are on). Videos play in our player
//! (playback.rs), at most 30 seconds.

use super::*;
use guild_core::stories::{StoriesView, StoryBody, StoryView};

/// Where the viewer was opened from, and so which rows it runs through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum From {
    Mine,
    Rows,
    Hidden,
}

#[derive(Clone, Debug, PartialEq)]
enum Key {
    Mine,
    Chat(GroupId),
}

/// How long the story on screen has run, stopped while it waits.
#[derive(Default)]
struct Clock {
    since: Option<Instant>,
    before: Duration,
}

impl Clock {
    fn elapsed(&self) -> Duration {
        self.before + self.since.map(|s| s.elapsed()).unwrap_or_default()
    }

    fn run(&mut self, on: bool) {
        match (on, self.since) {
            (true, None) => self.since = Some(Instant::now()),
            (false, Some(s)) => {
                self.before += s.elapsed();
                self.since = None;
            }
            _ => {}
        }
    }

    fn reset(&mut self) {
        *self = Clock::default();
    }
}

pub(in crate::app) struct Viewing {
    keys: Vec<Key>,
    nav: logic::Nav,
    /// The story on screen (its author and time), to notice a new one.
    shown: Option<(String, u64)>,
    clock: Clock,
    /// Space, or the screenshots.
    paused: bool,
    /// The mouse went down on the card: when, and where.
    held: Option<(Instant, f32)>,
    expanded: bool,
    views_open: bool,
    /// Its fraction through, at the last tick.
    frac: f32,
}

fn stories_of<'a>(view: &'a StoriesView, k: &Key) -> &'a [StoryView] {
    match k {
        Key::Mine => &view.mine,
        Key::Chat(g) => view.rows.iter().chain(&view.hidden).find(|r| &r.chat == g).map(|r| r.stories.as_slice()).unwrap_or(&[]),
    }
}

fn lens(view: &StoriesView, keys: &[Key]) -> Vec<(usize, usize)> {
    keys.iter()
        .map(|k| {
            let start = match k {
                Key::Mine => 0,
                Key::Chat(g) => view.rows.iter().chain(&view.hidden).find(|r| &r.chat == g).map(|r| r.start).unwrap_or(0),
            };
            (stories_of(view, k).len(), start)
        })
        .collect()
}

impl Viewing {
    pub(super) fn new(view: &StoriesView, from: From, row: usize) -> Option<Viewing> {
        let keys: Vec<Key> = match from {
            From::Mine => vec![Key::Mine],
            From::Rows => view.rows.iter().map(|r| Key::Chat(r.chat.clone())).collect(),
            From::Hidden => view.hidden.iter().map(|r| Key::Chat(r.chat.clone())).collect(),
        };
        let l = lens(view, &keys);
        let start = l.get(row)?.1;
        let nav = logic::Nav::new(l, row, start)?;
        Some(Viewing { keys, nav, shown: None, clock: Clock::default(), paused: false, held: None, expanded: false, views_open: false, frac: 0. })
    }

    /// At one story: ours, or in whichever row has it.
    fn at(view: &StoriesView, r: &StoryRef) -> Option<Viewing> {
        let hit = |s: &StoryView| s.author == r.author && s.sent_at == r.sent_at;
        let (from, row, story) = if let Some(i) = view.mine.iter().position(hit) {
            (From::Mine, 0, i)
        } else if let Some((ri, si)) = view.rows.iter().enumerate().find_map(|(ri, row)| row.stories.iter().position(hit).map(|si| (ri, si))) {
            (From::Rows, ri, si)
        } else {
            let (ri, si) = view.hidden.iter().enumerate().find_map(|(ri, row)| row.stories.iter().position(hit).map(|si| (ri, si)))?;
            (From::Hidden, ri, si)
        };
        let mut v = Viewing::new(view, from, row)?;
        v.nav = logic::Nav::new(lens(view, &v.keys), row, story)?;
        Some(v)
    }

    pub(super) fn refresh(&mut self, view: &StoriesView) -> logic::Step {
        self.nav.refresh(lens(view, &self.keys))
    }

    fn current<'a>(&self, view: &'a StoriesView) -> Option<&'a StoryView> {
        stories_of(view, self.keys.get(self.nav.row)?).get(self.nav.story)
    }

    /// Held still (the screenshots).
    pub(super) fn hold(&mut self, on: bool) {
        self.paused = on;
    }
}

impl GuildApp {
    pub(super) fn open_story_row(&mut self, from: From, row: usize, cx: &mut Context<Self>) {
        let Some(s) = self.stories.open.as_mut() else { return };
        let Some(v) = Viewing::new(&s.view, from, row) else { return };
        s.page = Page::Viewer(v);
        s.menu = None;
        self.ensure_story_ticker(cx);
        cx.notify();
    }

    pub(super) fn view_story_at(&mut self, r: &StoryRef, cx: &mut Context<Self>) {
        let Some(s) = self.stories.open.as_mut() else { return };
        match Viewing::at(&s.view, r) {
            Some(v) => {
                s.page = Page::Viewer(v);
                self.ensure_story_ticker(cx);
            }
            None => self.story_note(W.gone.text(), cx),
        }
    }

    fn viewing(&mut self) -> Option<&mut Viewing> {
        match self.stories.open.as_mut().map(|s| &mut s.page) {
            Some(Page::Viewer(v)) => Some(v),
            _ => None,
        }
    }

    pub(super) fn story_step(&mut self, next: bool, cx: &mut Context<Self>) {
        let Some(v) = self.viewing() else { return };
        let step = if next { v.nav.next() } else { v.nav.prev() };
        match step {
            logic::Step::Close => self.to_story_list(cx),
            // Back at the very first: it starts again.
            logic::Step::Stay => {
                v.clock.reset();
                v.shown = None;
                self.stop_viewer_video(cx);
            }
            logic::Step::Moved => {}
        }
        cx.notify();
    }

    pub(super) fn story_pause_toggle(&mut self, cx: &mut Context<Self>) {
        if let Some(v) = self.viewing() {
            v.paused = !v.paused;
        }
        cx.notify();
    }

    pub(super) fn toggle_story_views(&mut self, cx: &mut Context<Self>) {
        if let Some(v) = self.viewing() {
            v.views_open = !v.views_open;
        }
        cx.notify();
    }

    fn current_story(&self) -> Option<StoryView> {
        let s = self.stories.open.as_ref()?;
        match &s.page {
            Page::Viewer(v) => v.current(&s.view).cloned(),
            _ => None,
        }
    }

    pub(super) fn send_story_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(story) = self.current_story().filter(|s| s.can_reply && !s.is_me) else { return };
        let Some(reply) = self.stories.open.as_ref().map(|s| s.reply.clone()) else { return };
        let text = reply.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        reply.update(cx, |r, cx| r.set_value("", window, cx));
        if let Some(s) = self.stories.open.as_mut() {
            window.focus(&s.focus, cx);
            s.typing = false;
        }
        let (c, r) = (self.client.clone(), story_ref(&story));
        let h = self.rt.spawn(async move { c.reply_to_story(&r, &text).await });
        cx.spawn(async move |this, cx| {
            let note = went(h.await).map_or_else(|why| words::not_replied(&why), |_| W.reply_sent.to_string());
            let _ = this.update(cx, |a, cx| a.story_note(note, cx));
        })
        .detach();
    }

    fn send_story_reaction(&mut self, emoji: String, cx: &mut Context<Self>) {
        let Some(story) = self.current_story().filter(|s| s.can_reply && !s.is_me) else { return };
        let (c, r) = (self.client.clone(), story_ref(&story));
        let h = self.rt.spawn(async move { c.react_to_story(&r, &emoji).await });
        cx.spawn(async move |this, cx| {
            let note = went(h.await).map_or_else(|why| words::not_reacted(&why), |_| W.reaction_sent.to_string());
            let _ = this.update(cx, |a, cx| a.story_note(note, cx));
        })
        .detach();
    }

    pub(super) fn ensure_story_ticker(&mut self, cx: &mut Context<Self>) {
        if self.stories.ticking {
            return;
        }
        self.stories.ticking = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(50)).await;
            let go = this.update(cx, |a, cx| a.story_tick(cx)).unwrap_or(false);
            if !go {
                let _ = this.update(cx, |a, _| a.stories.ticking = false);
                break;
            }
        })
        .detach();
    }

    /// Move the bars on, and on to the next story at the end.
    fn story_tick(&mut self, cx: &mut Context<Self>) -> bool {
        let video = self.viewer_video_status();
        let Some(s) = self.stories.open.as_mut() else { return false };
        let Page::Viewer(v) = &mut s.page else { return false };
        let Some(cur) = v.current(&s.view) else { return true };
        if v.shown.as_ref() != Some(&(cur.author.0.clone(), cur.sent_at)) {
            // Not drawn yet.
            return true;
        }
        let waiting = v.paused || v.held.is_some() || v.views_open || v.expanded || s.typing || s.confirm.is_some() || !s.reply.read(cx).value().is_empty();
        let mut play = None;
        let done = if cur.video {
            let Some(st) = video else { return true };
            if waiting == st.playing {
                play = Some(!waiting);
            }
            let limit = guild_core::stories::MAX_VIDEO_MS as f64 / 1000.;
            let len = st.duration.unwrap_or(limit).min(limit).max(0.1);
            v.frac = (st.position / len) as f32;
            st.ended || st.position >= limit
        } else {
            v.clock.run(!waiting);
            let t = v.clock.elapsed().as_millis() as f32;
            v.frac = t / cur.duration_ms.max(1) as f32;
            v.frac >= 1.
        };
        if let Some(on) = play {
            self.viewer_video_play(on);
        }
        if done {
            self.story_step(true, cx);
        }
        cx.notify();
        true
    }

    pub(super) fn render_story_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let under = title_bar::room(window);
        let vp = under.size;
        let (ww, wh) = (f32::from(vp.width), f32::from(vp.height));
        let Some(s) = self.stories.open.as_mut() else { return div().into_any_element() };
        let Page::Viewer(v) = &mut s.page else { return div().into_any_element() };
        let Some(cur) = v.current(&s.view).cloned() else { return div().into_any_element() };
        let key = (cur.author.0.clone(), cur.sent_at);
        let fresh = v.shown.as_ref() != Some(&key);
        if fresh {
            // Moving on closes what the last one had open (not what was
            // opened with the first).
            if v.shown.replace(key).is_some() {
                v.expanded = false;
                v.views_open = false;
            }
            v.clock.reset();
            v.frac = 0.;
        }
        let (row_len, index, frac, views_open, expanded, paused) = (v.nav.row_len(), v.nav.story, v.frac, v.views_open, v.expanded, v.paused);
        let (can_prev, can_next) = (v.nav.row > 0 || v.nav.story > 0, true);
        let reply = s.reply.clone();
        if fresh {
            self.stop_viewer_video(cx);
            if !cur.is_me && !cur.viewed {
                self.client.view_story(&story_ref(&cur));
            }
            let hint = cur.reply_hint.clone();
            reply.update(cx, |r, cx| {
                r.set_value("", window, cx);
                r.set_placeholder(hint, window, cx);
            });
        }
        let replying = cur.can_reply && !cur.is_me;
        let bar_h = if replying { 72. } else if cur.is_me { 64. } else { 0. };
        let (cw, ch) = logic::card_size((ww - 160.).max(120.), (wh - 48. - bar_h).max(200.));
        let left = (ww - cw) / 2.;
        let top = 24.;

        let content: AnyElement = match &cur.body {
            StoryBody::Text(t) => card::text_card(t, cur.text.as_ref(), cw, ch, true, cx).into_any_element(),
            StoryBody::File { attachment, .. } if cur.video => {
                let pic = super::super::viewer::Pic::Video(AttSrc::Remote(attachment.clone()));
                match self.viewer_video(&pic, (0., 0., cw, ch), window, cx) {
                    Some((el, _)) => el,
                    None => div().into_any_element(),
                }
            }
            StoryBody::File { attachment, .. } => match self.attachment_image(&AttSrc::Remote(attachment.clone()), cx) {
                Some(Loaded::Image(i, _)) => img(i).size_full().object_fit(ObjectFit::Contain).into_any_element(),
                Some(_) => card::note(W.photo_not_loaded.text(), "image-off"),
                None => card::note(guild_core::chat_pages::media::WORDS.loading.text(), "loader"),
            },
        };

        // The bars, and who and when, over a shade.
        let bars = div().absolute().top(px(8.)).left(px(8.)).right(px(8.)).flex().gap_1().children((0..row_len).map(|i| {
            let f = logic::bar_fill(i, index, frac);
            div().flex_1().h(px(3.)).rounded_full().bg(rgba(0xffffff59)).child(div().h_full().w(relative(f)).rounded_full().bg(rgb(0xffffff)))
        }));
        let face = if cur.is_me {
            self.face(&cur.author.0, &cur.author_name, 32., cx)
        } else if let Some(g) = &cur.group {
            dm::avatar(&g.to_base64(), cur.group_name.as_deref().unwrap_or(&cur.title), 32.)
        } else {
            self.face(&cur.author.0, &cur.author_name, 32., cx)
        };
        let sub = match (&cur.audience, cur.is_me) {
            (Some(a), true) => guild_core::lang::facts([&cur.time, a]),
            _ => cur.time.clone(),
        };
        let r_del = cur.sent_at;
        let header = div()
            .absolute()
            .top(px(20.))
            .left(px(12.))
            .right(px(12.))
            .flex()
            .items_center()
            .gap_2()
            .text_color(rgb(0xffffff))
            .child(face)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(div().font_weight(FontWeight::SEMIBOLD).truncate().words(cur.title.clone()))
                    .child(div().text_xs().text_color(rgba(0xffffffcc)).words(sub)),
            )
            .when(paused, |d| d.child(tw::icon("pause", px(18.)).text_color(rgb(0xffffff))))
            .when(cur.is_me, |d| {
                d.child(
                    div()
                        .id("story-delete")
                        .p_1()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(0xffffff33)))
                        .child(tw::icon("trash", px(18.)).text_color(rgb(0xffffff)))
                        .says_tip(W.delete.text())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(s) = this.stories.open.as_mut() {
                                s.confirm = Some(Confirm::Delete(r_del));
                            }
                            cx.notify();
                        })),
                )
            });
        let shade = div().absolute().top_0().left_0().right_0().h(px(96.)).bg(linear_gradient(180., linear_color_stop(rgba(0x00000080), 0.), linear_color_stop(rgba(0x00000000), 1.)));

        // A photo's caption, cut with "...Read more".
        let caption = match &cur.body {
            StoryBody::File { caption, .. } if !caption.trim().is_empty() => {
                let (text, more) = logic::cut_caption(caption, expanded);
                Some(
                    div()
                        .id("story-caption")
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .px_4()
                        .pt_8()
                        .pb_4()
                        .when(expanded, |d| d.top_0().flex().flex_col().justify_end().bg(rgba(0x000000b3)))
                        .when(!expanded, |d| d.bg(linear_gradient(0., linear_color_stop(rgba(0x000000a0), 0.), linear_color_stop(rgba(0x00000000), 1.))))
                        .text_color(rgb(0xffffff))
                        // Cut short, it's one button: what shows, and what a click does.
                        .child(if more || expanded { div().child(SharedString::from(text.clone())) } else { div().words(text.clone()) })
                        .when(more, |d| d.child(div().font_weight(FontWeight::SEMIBOLD).child(W.more_after.text())))
                        .when(more || expanded, |d| {
                            d.cursor_pointer().says(guild_core::spoken::line([text.to_string(), if expanded { W.less } else { W.more }.to_string()])).aria_expanded(expanded).on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                if let Some(v) = this.viewing() {
                                    v.expanded = !v.expanded;
                                }
                                cx.notify();
                            }))
                        }),
                )
            }
            _ => None,
        };

        // Clicks: back on the left fifth, on elsewhere; a hold only pauses.
        let tap_h = if cur.video { ch - 72. } else { ch };
        let taps = div()
            .id("story-taps")
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .h(px(tap_h.max(0.)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                    if let Some(v) = this.viewing() {
                        v.held = Some((Instant::now(), f32::from(ev.position.x)));
                    }
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseUpEvent, _, cx| {
                    let Some(v) = this.viewing() else { return };
                    let Some((at, x)) = v.held.take() else { return };
                    let x = x - f32::from(under.left());
                    if at.elapsed().as_millis() < logic::TAP_MS {
                        let back = logic::tap_back(x, left, cw);
                        this.story_step(!back, cx);
                    }
                    cx.notify();
                }),
            );

        let card = div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(cw))
            .h(px(ch))
            .rounded(px(12.))
            .overflow_hidden()
            .bg(rgb(0x000000))
            .child(div().absolute().top_0().left_0().size_full().child(content))
            .child(taps)
            .child(shade)
            .child(bars)
            .child(header)
            .children(caption);

        // Under the card: a reply and the quick reactions, or our views.
        let under = if replying {
            let quick = self.client.quick_reactions();
            Some(
                div()
                    .absolute()
                    // (Wider than the card in a low window: kept in it.)
                    .left(px(left.min(ww - cw.max(360.) - 8.)))
                    .top(px(top + ch + 12.))
                    .w(px(cw.max(360.)))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(0.)).rounded(px(18.)).bg(rgb(0x2b2d31)).px_3().py_1().text_color(rgb(0xffffff)).child(message_box::frame(message_box::draw(&reply))))
                    // (Side by side, so the reply's hint has room.)
                    .child(div().flex().flex_none().children(quick.into_iter().take(6).enumerate().map(|(i, e)| {
                        let e2 = e.clone();
                        div()
                            .id(("story-react", i))
                            .size(px(32.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0xffffff26)))
                            .child(tw::line(&e, px(22.)))
                            .says(guild_core::spoken::does(guild_core::spoken::Does::ReactWith, &e))
                            .on_click(cx.listener(move |this, _, _, cx| this.send_story_reaction(e2.clone(), cx)))
                    })))
                    .into_any_element(),
            )
        } else if cur.is_me {
            let views = cur.views.clone();
            let label = views.as_ref().map(|v| v.label.clone()).unwrap_or_else(|| W.views.to_string());
            Some(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top + ch + 12.))
                    .w(px(cw))
                    .flex()
                    .justify_center()
                    .gap_4()
                    .text_color(rgb(0xffffff))
                    .child(
                        div()
                            .id("story-views")
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .px_3()
                            .py_1p5()
                            .rounded(px(16.))
                            .bg(rgba(0xffffff1f))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0xffffff33)))
                            .child(tw::icon("eye", px(16.)).text_color(rgb(0xffffff)))
                            .child(SharedString::from(label.clone()))
                            .says(label)
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_story_views(cx))),
                    )
                    .children(words::replies(cur.replies as usize).map(|r| div().flex().items_center().gap_1p5().px_3().py_1p5().child(tw::icon("message-circle", px(16.)).text_color(rgb(0xffffff))).words(r)))
                    .into_any_element(),
            )
        } else {
            None
        };

        let views = (views_open && cur.is_me).then(|| self.render_story_views(&cur, (left, top, cw, ch), cx));
        let arrow = |id: &'static str, icon: &'static str, x: f32, next: bool, cx: &mut Context<Self>| {
            div()
                .id(id)
                .absolute()
                .left(px(x))
                .top(px(top + ch / 2. - 20.))
                .size(px(40.))
                .rounded_full()
                .bg(rgba(0xffffff1a))
                .hover(|s| s.bg(rgba(0xffffff33)))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .child(tw::icon(icon, px(22.)).text_color(rgb(0xffffff)))
                .says(if next { W.next } else { W.previous }.text())
                .on_click(cx.listener(move |this, _, _, cx| this.story_step(next, cx)))
        };
        let prev = can_prev.then(|| arrow("story-prev", "chevron-left", left - 60., false, cx));
        let next = can_next.then(|| arrow("story-next", "chevron-right", left + cw + 20., true, cx));
        div()
            .id("story-viewer")
            .relative()
            .size_full()
            .bg(rgb(0x000000))
            .text_color(rgb(0xffffff))
            .child(card)
            .children(under)
            .children(prev)
            .children(next)
            .child(
                div()
                    .id("story-close")
                    .absolute()
                    .top(px(16.))
                    .right(px(16.))
                    .size(px(36.))
                    .rounded_full()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(0xffffff26)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(tw::icon("x", px(22.)).text_color(rgb(0xffffff)))
                    .says_tip(with_key(buttons::CLOSE.text(), &keys::chord(cfg!(target_os = "macos"), &["esc"])))
                    .on_click(cx.listener(|this, _, _, cx| this.to_story_list(cx))),
            )
            .children(views)
            .into_any_element()
    }

    /// Who's viewed our story (Signal's Views tab), or why there's none.
    fn render_story_views(&mut self, cur: &StoryView, (left, top, cw, ch): (f32, f32, f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let views = cur.views.clone().unwrap_or_default();
        let mut list = div().flex().flex_col().gap_1();
        if !views.receipts_on {
            list = list
                .child(div().font_weight(FontWeight::SEMIBOLD).words(views.label.clone()))
                .child(div().text_sm().text_color(rgba(0xffffffb3)).words(W.views_off.text()));
        } else if views.by.is_empty() {
            list = list.child(div().text_sm().text_color(rgba(0xffffffb3)).words(views.label.clone()));
        } else {
            for p in &views.by {
                let face = self.face(&p.aci.0, &p.name, 32., cx);
                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .py_1()
                        .child(face)
                        .child(div().flex_1().min_w(px(0.)).truncate().words(p.name.clone()))
                        .child(div().text_xs().text_color(rgba(0xffffffb3)).words(p.time.clone())),
                );
            }
        }
        div()
            .id("story-views-panel")
            .absolute()
            .left(px(left + 12.))
            .w(px(cw - 24.))
            .top(px(top + ch * 0.45))
            .max_h(px(ch * 0.5))
            .overflow_y_scroll()
            .p_3()
            .rounded(px(12.))
            .bg(rgba(0x202225f2))
            .text_color(rgb(0xffffff))
            .occlude()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(div().flex_1().font_weight(FontWeight::BOLD).words(views.label.clone()))
                    .child(
                        div()
                            .id("story-views-close")
                            .cursor_pointer()
                            .child(tw::icon("x", px(18.)).text_color(rgb(0xffffff)))
                            .says(buttons::CLOSE.text())
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_story_views(cx))),
                    ),
            )
            .child(list)
            .into_any_element()
    }
}
