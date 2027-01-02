//! Profiles and presence: photos in place of initials, the profile card
//! (photo, @profile name, About, roles), Discord's status dots and status
//! picker, members sorted by who's on, and going idle after ten quiet
//! minutes. Presence is opt-in: Signal has none, so it's only what people
//! choose to tell their servers.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::WindowExt as _;
use guild_core::lang::capitals;
use guild_core::presence::{MyPresenceView, PresenceState};
use guild_core::profile_words::WORDS as W;
use guild_core::tr;
use std::collections::VecDeque;

/// A photo is fetched again after this long (core caches it as long).
const PHOTO_TTL: Duration = Duration::from_secs(10 * 60);
/// And let go once no row has wanted it for this long.
const PHOTO_KEPT: Duration = Duration::from_secs(20 * 60);
/// At most this many photo fetches at once; the rest wait their turn, in
/// the order rows asked.
const PHOTO_FETCHES: usize = 4;
/// Quiet this long and an Online status turns Idle.
pub(super) const IDLE_AFTER: Duration = Duration::from_secs(10 * 60);

const IDLE: u32 = 0xf0b232;
const DND: u32 = 0xf23f43;
const OFFLINE: u32 = 0x80848e;

/// Someone's photo as last fetched, and when a row last wanted it.
struct Photo {
    fetched: Instant,
    picture: Option<Held>,
    wanted: Instant,
}

pub(super) struct Faces {
    photos: HashMap<String, Photo>,
    queue: VecDeque<String>,
    queued: HashSet<String>,
    in_flight: usize,
    /// Signal profiles, fetched when a card opens.
    pub(super) profiles: HashMap<String, ProfileView>,
    last_input: Instant,
    /// We turned an Online status Idle; input turns it back.
    auto_idle: bool,
    /// The status picker over the user panel is open.
    pub(super) menu: bool,
    /// Cards whose groups in common were folded away (in_common.rs).
    pub(super) in_common_closed: HashSet<String>,
}

impl Faces {
    /// Drop someone's photo and card; they're fetched again when shown
    /// (a photo being fetched now too: that one's answer is already old).
    pub(super) fn forget(&mut self, aci: &str) {
        self.queued.remove(aci);
        self.photos.remove(aci);
        self.profiles.remove(aci);
    }
}

impl Default for Faces {
    fn default() -> Self {
        Faces {
            photos: HashMap::new(),
            queue: VecDeque::new(),
            queued: HashSet::new(),
            in_flight: 0,
            profiles: HashMap::new(),
            last_input: Instant::now(),
            auto_idle: false,
            menu: false,
            in_common_closed: HashSet::new(),
        }
    }
}

/// The line under our name in the user panel, as core words it
/// (presence::my_view): red when not connected, green when connected and
/// sharing nothing, else our custom status or state, or that it's a demo.
pub(super) fn self_line(view: &MyPresenceView) -> AnyElement {
    let line = div().debug_selector(|| "self-line".into()).flex().items_center().gap_1().min_w(px(0.)).text_xs();
    // Cut where the row ends, before the notification profile's sign.
    let whole = || div().min_w(px(0.)).truncate().child(view.line.clone());
    match view.line_kind.as_str() {
        "disconnected" => line.text_color(t::danger()).child(whole()).into_any_element(),
        "connected" => line.text_color(t::green()).child(whole()).into_any_element(),
        // The status emoji drawn as one, then its words.
        "status" => line
            .text_color(t::muted())
            .children(view.emoji.as_deref().map(|e| tw::emoji(e, px(12.))))
            .children(view.text.as_deref().map(|s| div().min_w(px(0.)).words_line(s, px(12.))))
            .into_any_element(),
        _ => line.text_color(t::muted()).child(whole()).into_any_element(),
    }
}

fn status_menu_frame(cx: &mut Context<GuildApp>) -> Stateful<Div> {
    div()
        .id("status-menu")
        .occlude()
        .w(px(280.))
        .rounded(px(8.))
        .bg(t::menu())
        .border_1()
        .border_color(t::border())
        .shadow_lg()
        .py_1()
        .flex()
        .flex_col()
        .closes(cx.listener(|this, ev: &MouseDownEvent, _, cx| {
            this.faces.menu = false;
            this.closing_press = Some(ev.position);
            cx.notify();
        }))
}

fn over_the_user_panel(menu: Stateful<Div>, window: &Window) -> AnyElement {
    let h = window.viewport_size().height;
    deferred(anchored().anchor(Anchor::BottomLeft).position(point(px(80.), h - px(58.))).snap_to_window_with_margin(px(8.)).child(narrow::within(menu, h))).with_priority(3).into_any_element()
}

/// Discord's status dot, for the corner of an avatar: green, a yellow
/// moon, a red bar, a grey ring. `ring` is what's behind the avatar.
/// Nothing when presence isn't shared.
pub(super) fn status_dot(presence: &str, ring: Rgba, size: f32) -> Option<Div> {
    let inner = dot_shape(presence, ring, size)?;
    let b = (size * 0.22).max(2.);
    Some(div().absolute().bottom(px(-b)).right(px(-b)).p(px(b)).rounded_full().bg(ring).child(inner))
}

/// The dot on its own; `ring` is what's behind it.
pub(super) fn dot_shape(presence: &str, ring: Rgba, size: f32) -> Option<Div> {
    let s = px(size);
    Some(match presence {
        "online" => div().size(s).rounded_full().bg(t::green()),
        "idle" => div().relative().size(s).rounded_full().bg(rgb(IDLE)).child(div().absolute().top(px(-size * 0.2)).left(px(-size * 0.2)).size(px(size * 0.7)).rounded_full().bg(ring)),
        "dnd" => div().size(s).rounded_full().bg(rgb(DND)).flex().items_center().justify_center().child(div().w(px(size * 0.6)).h(px((size * 0.2).max(2.))).rounded(px(1.)).bg(ring)),
        "offline" => div().size(s).rounded_full().bg(rgb(OFFLINE)).flex().items_center().justify_center().child(div().size(px(size * 0.42)).rounded_full().bg(ring)),
        _ => return None,
    })
}


impl GuildApp {
    /// Someone's photo, or their initials until (or unless) one loads.
    pub(super) fn face(&mut self, aci: &str, name: &str, size: f32, cx: &mut Context<Self>) -> Div {
        match self.photo(aci, cx) {
            Some(image) => div().size(px(size)).flex_none().rounded_full().child(img(image).size(px(size)).rounded_full().object_fit(ObjectFit::Cover)),
            None => dm::avatar(aci, name, size),
        }
    }

    /// A 1:1 chat's avatar: the other person's photo, or the note for
    /// Note to Self (`note`: core's `note_to_self` on the chat).
    pub(super) fn chat_face(&mut self, group_b64: &str, name: &str, note: bool, size: f32, cx: &mut Context<Self>) -> Div {
        if note {
            return dm::self_avatar(size);
        }
        match dm::dm_peer(group_b64) {
            Some(p) => self.face(&p.0, name, size, cx),
            None => dm::avatar(group_b64, name, size),
        }
    }

    /// Someone's photo is on its way (the image viewer says Loading till then).
    pub(super) fn photo_pending(&self, aci: &str) -> bool {
        self.faces.queued.contains(aci)
    }

    pub(crate) fn photo(&mut self, aci: &str, cx: &mut Context<Self>) -> Option<Held> {
        let cached = self.faces.photos.get_mut(aci).map(|p| {
            p.wanted = Instant::now();
            (p.fetched.elapsed() < PHOTO_TTL, p.picture.clone())
        });
        if let Some((true, p)) = cached {
            return p;
        }
        if self.faces.queued.insert(aci.to_string()) {
            self.faces.queue.push_back(aci.to_string());
            self.pump_photos(cx);
        }
        cached.and_then(|(_, p)| p)
    }

    fn pump_photos(&mut self, cx: &mut Context<Self>) {
        while self.faces.in_flight < PHOTO_FETCHES {
            let Some(aci) = self.faces.queue.pop_front() else { break };
            self.faces.in_flight += 1;
            let (c, who) = (self.client.clone(), Aci(aci.clone()));
            let h = self.rt.spawn(async move { c.avatar(&who).await });
            cx.spawn(async move |this, cx| {
                let bytes = h.await.ok().flatten();
                let _ = this.update(cx, |app, cx| {
                    app.faces.in_flight -= 1;
                    app.faces.queued.remove(&aci);
                    let picture = bytes.filter(|b| media::image_format(b).is_some()).map(Held::of);
                    let changed = picture.is_some() || app.faces.photos.get(&aci).is_some_and(|p| p.picture.is_some());
                    app.faces.photos.retain(|_, p| p.wanted.elapsed() < PHOTO_KEPT);
                    app.faces.photos.insert(aci, Photo { fetched: Instant::now(), picture, wanted: Instant::now() });
                    app.pump_photos(cx);
                    if changed {
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    /// Fetch someone's Signal profile (About, profile name) for their card.
    pub(super) fn load_profile(&mut self, aci: &str, cx: &mut Context<Self>) {
        let (c, who, key) = (self.client.clone(), Aci(aci.to_string()), aci.to_string());
        let h = self.rt.spawn(async move { c.profile(&who).await });
        cx.spawn(async move |this, cx| {
            if let Ok(p) = h.await {
                let _ = this.update(cx, |app, cx| {
                    app.faces.profiles.insert(key, p);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Do Not Disturb (core's rule; core already holds back messages'
    /// notifications, and this keeps rings and the map's quiet too).
    pub(super) fn do_not_disturb(&self) -> bool {
        self.client.my_presence().do_not_disturb()
    }

    /// Run a presence change, then show it (our own dot comes from the
    /// member list).
    fn presence_task<F, Fut>(&mut self, cx: &mut Context<Self>, f: F)
    where
        F: FnOnce(Client) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        let c = self.client.clone();
        let h = self.rt.spawn(async move { f(c).await });
        cx.spawn(async move |this, cx| {
            let _ = h.await;
            let _ = this.update(cx, |app, cx| {
                app.reload_tree();
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn choose_presence(&mut self, state: PresenceState, cx: &mut Context<Self>) {
        self.faces.auto_idle = false;
        self.faces.menu = false;
        self.presence_task(cx, move |c| async move { c.set_presence(state).await });
    }

    pub(super) fn share_presence(&mut self, share: bool, cx: &mut Context<Self>) {
        self.faces.auto_idle = false;
        self.presence_task(cx, move |c| async move { c.set_share_presence(share).await });
    }

    pub(super) fn set_custom_status(&mut self, text: Option<String>, emoji: Option<String>, until: Option<u64>, cx: &mut Context<Self>) {
        self.presence_task(cx, move |c| async move { c.set_custom_status(text, emoji, until).await });
    }

    /// Any input: back from an Idle we chose for them.
    pub(super) fn note_input(&mut self, cx: &mut Context<Self>) {
        self.faces.last_input = Instant::now();
        if std::mem::take(&mut self.faces.auto_idle) {
            let p = self.client.my_presence();
            if p.share && p.state == PresenceState::Idle {
                self.presence_task(cx, |c| async move { c.set_presence(PresenceState::Online).await });
            }
        }
    }

    /// Each tick: ten quiet minutes turn Online into Idle (only Online:
    /// a chosen Idle, Do Not Disturb or Invisible stays as it is).
    pub(super) fn idle_tick(&mut self, cx: &mut Context<Self>) {
        if self.faces.auto_idle || self.faces.last_input.elapsed() < IDLE_AFTER {
            return;
        }
        let p = self.client.my_presence();
        if p.share && p.state == PresenceState::Online {
            self.faces.auto_idle = true;
            self.presence_task(cx, |c| async move { c.set_presence(PresenceState::Idle).await });
        }
    }

    /// Someone's photo was asked for, whatever came of it.
    #[cfg(test)]
    pub(super) fn photo_asked(&self, aci: &str) -> bool {
        self.faces.queued.contains(aci) || self.faces.photos.contains_key(aci)
    }

    /// As if ten idle minutes had set us Idle.
    #[cfg(test)]
    pub(super) fn debug_went_idle(&mut self) {
        self.faces.auto_idle = true;
    }

    /// Quitting: tell servers we're offline (waiting a moment for it), and
    /// put back an Online that only idling had changed.
    pub(super) fn quit_presence(&mut self) {
        let (c, auto) = (self.client.clone(), self.faces.auto_idle);
        let (tx, rx) = std::sync::mpsc::channel();
        self.rt.spawn(async move {
            if auto {
                c.set_presence(PresenceState::Online).await;
            }
            c.go_offline().await;
            let _ = tx.send(());
        });
        let _ = rx.recv_timeout(Duration::from_secs(3));
    }

    /// The status picker, over the user panel.
    pub(super) fn render_status_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.faces.menu {
            self.profiles = Default::default();
            return None;
        }
        // Its page of notification profiles, in its place.
        if self.profiles.open {
            let page = self.profiles_menu(cx);
            return Some(over_the_user_panel(status_menu_frame(cx).child(page), window));
        }
        let view = self.client.my_presence_view();
        let (text, emoji, share) = (view.text.clone(), view.emoji.clone(), view.share);
        let mut items = div().flex().flex_col().py_1();
        for (i, c) in view.choices.iter().enumerate() {
            let Some(st) = PresenceState::parse(&c.state) else { continue };
            let (label, hint) = (c.label.clone(), c.hint.clone());
            let chosen = share && view.state == c.state;
            items = items.child(
                div()
                    .id(("status", i))
                    .mx_1()
                    .px_2()
                    .py_1p5()
                    .rounded(px(4.))
                    .flex()
                    .items_start()
                    .gap_2()
                    .when(share, |d| d.cursor_pointer().hover(|s| s.bg(t::hover_strong())))
                    .when(!share, |d| d.opacity(0.45))
                    .child(div().pt(px(4.)).flex_none().children(dot_shape(st.as_str(), t::menu(), 10.)))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(div().text_sm().text_color(t::text_strong()).child(label.clone()))
                            .when(!hint.is_empty(), |d| d.child(div().text_xs().text_color(t::muted()).child(hint.clone()))),
                    )
                    .when(chosen, |d| d.child(tw::icon("check", px(14.)).text_color(t::text_strong())))
                    .when(share, |d| d.says_row(Role::RadioButton, guild_core::spoken::line([label.to_string(), hint.to_string()])).aria_toggled(chosen.into()).on_click(cx.listener(move |this, _, _, cx| this.choose_presence(st, cx)))),
            );
        }
        let status_line = (text.is_some() || emoji.is_some()).then(|| {
            div()
                .mx_1()
                .px_2()
                .py_1p5()
                .flex()
                .items_center()
                .gap_2()
                .children(emoji.as_deref().map(|e| tw::emoji(e, px(16.))))
                .child(div().flex_1().min_w(px(0.)).text_sm().text_color(t::text_strong()).words_line(text.as_deref().unwrap_or(""), px(16.)))
                .child(
                    div()
                        .id("clear-status")
                        .cursor_pointer()
                        .child(tw::icon("circle-x", px(16.)).text_color(t::muted()))
                        .says_tip(W.clear_status.text())
                        .on_click(cx.listener(|this, _, _, cx| this.set_custom_status(None, None, None, cx))),
                )
        });
        let custom = if text.is_some() || emoji.is_some() { tr!("Edit Custom Status", in "a button: the words beside your name") } else { W.set_status.text() };
        let edit = tr!("Edit Profile", in "a button: yours");
        let menu = status_menu_frame(cx)
            .child(
                div()
                    .px_3()
                    .py_2()
                    .flex()
                    .items_start()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).words(W.share.text()))
                            .child(div().text_xs().text_color(t::muted()).words(W.about_sharing.text())),
                    )
                    .child(Switch::new("share-status").accessibility_label(W.share.text()).flex_none().checked(share).on_click(cx.listener(|this, on: &bool, _, cx| this.share_presence(*on, cx)))),
            )
            .child(div().mx_2().h(px(1.)).bg(t::border()))
            .child(items)
            .child(div().mx_2().h(px(1.)).bg(t::border()))
            .child(self.profiles_row(cx))
            .children(status_line)
            .child(
                div()
                    .id("custom-status")
                    .mx_1()
                    .px_2()
                    .py_1p5()
                    .rounded(px(4.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(tw::icon("face-slightly-smiling-plus", px(14.)).text_color(t::muted()))
                    .child(div().text_sm().text_color(t::text_strong()).child(custom))
                    .says(custom)
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.faces.menu = false;
                        this.open_custom_status(w, cx);
                    })),
            )
            .child(
                div()
                    .id("edit-profile")
                    .mx_1()
                    .px_2()
                    .py_1p5()
                    .rounded(px(4.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(tw::icon("pencil", px(14.)).text_color(t::muted()))
                    .child(div().text_sm().text_color(t::text_strong()).child(edit))
                    .says(edit)
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.faces.menu = false;
                        super::safety::open_user_settings(cx.entity(), w, cx);
                    })),
            )
            .children(self.copy_username_row(cx));
        Some(over_the_user_panel(menu, window))
    }

    /// Discord's custom status dialog: an emoji, a line, and when it clears.
    pub(super) fn open_custom_status(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.client.my_presence_view();
        let (text, emoji) = (view.text, view.emoji);
        let mk = |placeholder: &str, value: Option<String>, window: &mut Window, cx: &mut Context<Self>| {
            let placeholder = placeholder.to_string();
            cx.new(|cx| {
                // Core's most (limits.rs), the phone's too.
                let mut s = InputState::new(window, cx).placeholder(placeholder).validate(|s, _| s.chars().count() <= guild_core::limits::MAX_CUSTOM_STATUS);
                if let Some(v) = value {
                    s.set_value(v, window, cx);
                }
                s
            })
        };
        let emoji_in = mk("🙂", emoji, window, cx);
        let text_in = mk(W.happening.text(), text, window, cx);
        let form = cx.new(|_| StatusForm { emoji: emoji_in, text: text_in, clear: 0, choices: view.clear_after });
        let app = cx.entity();
        window.open_dialog(cx, move |d, _, _| {
            let (form2, app2) = (form.clone(), app.clone());
            d.title(W.status_title.text()).w(px(440.)).child(form.clone()).footer(
                div().flex().justify_end().gap_2().pt_3().child(Button::new("status-cancel").ghost().label(guild_core::button_words::CANCEL.text()).on_click(|_, w, cx| w.close_dialog(cx))).child(
                    Button::new("status-save").primary().label(guild_core::button_words::SAVE.text()).on_click(move |_, w, cx| {
                        let f = form2.read(cx);
                        let val = |e: &Entity<InputState>, cx: &App| Some(e.read(cx).value().trim().to_string()).filter(|s| !s.is_empty());
                        let (text, emoji) = (val(&f.text, cx), val(&f.emoji, cx));
                        let now = crate::local_time::local(notify::now_ms());
                        // Today's midnight with the offsets there (a night the clocks change).
                        let probes = guild_core::when::midnight_probes(now).map(crate::local_time::local);
                        let until = if text.is_some() || emoji.is_some() { guild_core::presence::clear_at(f.clear, now, &probes) } else { None };
                        app2.update(cx, |a, cx| a.set_custom_status(text, emoji, until, cx));
                        w.close_dialog(cx);
                    }),
                ),
            )
        });
    }

    /// Profile card: photo and status, names, custom status, About,
    /// roles (in a server), Message, and the safety number.
    pub(super) fn render_user_card(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (aci, at) = self.user_card.clone()?;
        let who = Aci(aci.clone());
        let is_me = who == self.client.me();
        let in_server = self.selected_server != HOME;
        let member = if in_server { self.members.sections.iter().flat_map(|s| s.members.iter()).find(|m| m.aci == aci).cloned() } else { None };
        let name = member.as_ref().map(|m| m.name.clone()).unwrap_or_else(|| self.client.display_name(&who));
        let (presence, status_text, status_emoji) = match &member {
            Some(m) => (m.presence.clone(), m.status_text.clone(), m.status_emoji.clone()),
            None if is_me => {
                let v = self.client.my_presence_view();
                (v.dot, v.text, v.emoji)
            }
            None => (String::new(), None, None),
        };
        let profile = self.faces.profiles.get(&aci).cloned();
        let blocked = self.is_blocked(&who);
        let ring = t::menu();
        let face = self.face(&aci, &name, 80., cx);
        // A click on the photo: full size in the viewer, as Signal's (viewer.rs).
        let (face_aci, face_name) = (aci.clone(), name.clone());
        let face = div().id("user-card-photo").rounded_full().cursor_pointer().child(face).says(guild_core::spoken::words().show_picture.text()).on_click(cx.listener(move |this, _, window, cx| this.view_face(face_aci.clone(), face_name.clone(), window, cx)));
        let photo = div().mt(px(-44.)).relative().size(px(88.)).p(px(4.)).rounded_full().bg(ring).child(face).children(status_dot(&presence, ring, 16.).map(|d| d.bottom(px(2.)).right(px(2.))));
        let small = |s: &'static str| div().pt_2().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(capitals(s));
        let mut body = div().px_4().pb_4().flex().flex_col().gap_1().child(photo).child(div().pt_1().text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words_line(&name, px(20.)));
        if let Some(p) = profile.as_ref().filter(|p| !p.profile_name.is_empty()) {
            body = body.child(div().text_sm().text_color(t::muted()).words(format!("@{}", p.profile_name)));
        }
        if status_text.is_some() || status_emoji.is_some() {
            body = body.child(
                div()
                    .pt_1()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .text_sm()
                    .text_color(t::text())
                    .children(status_emoji.as_deref().map(|e| tw::emoji(e, px(16.))))
                    .children(status_text.as_deref().map(|s| tw::line(s, px(16.)))),
            );
        }
        body = body.child(div().mt_2().h(px(1.)).bg(t::border()));
        if let Some(p) = profile.as_ref().filter(|p| !p.about.is_empty() || !p.about_emoji.is_empty()) {
            body = body.child(small(W.about_me.text())).child(
                div()
                    .flex()
                    .items_start()
                    .gap_1p5()
                    .text_sm()
                    .text_color(t::text())
                    .when(!p.about_emoji.is_empty(), |d| d.child(div().flex_none().child(tw::emoji(&p.about_emoji, px(16.)))))
                    .child(div().flex_1().min_w(px(0.)).words(p.about.clone())),
            );
        }
        if let Some(m) = member.as_ref().filter(|m| !m.roles.is_empty()) {
            let mut chips = div().flex().flex_wrap().gap_1();
            for r in &m.roles {
                let color = self.members.roles.iter().find(|x| &x.name == r).map(|x| x.color).filter(|c| *c != 0);
                chips = chips.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(4.))
                        .bg(t::hover_strong())
                        .text_xs()
                        .text_color(t::text_strong())
                        .child(div().size(px(10.)).rounded_full().bg(color.map(|c| rgb(c)).unwrap_or(t::faint())))
                        .words(r.clone()),
                );
            }
            body = body.child(small(tr!("Roles", in "over those somebody has in a server, on their card"))).child(chips);
        }
        // Discord's Mutual Servers, Signal's groups in common (in_common.rs).
        body = body.children(self.render_in_common(&aci, cx));
        body = body.children(self.render_map_buttons(&who, cx));
        // Which app they use is core's line (menu_words::client_line), as
        // the phone's member sheet says it.
        let how: SharedString = if is_me {
            guild_core::notice_words::WORDS.you.text().into()
        } else if blocked {
            tr!("Blocked", in "on somebody's card: you don't see their messages").into()
        } else if let Some(m) = &member {
            m.client_line.clone().into()
        } else {
            tr!("On Signal", in "on somebody's card: all we know of them").into()
        };
        body = body.child(div().pt_2().text_xs().text_color(if blocked { t::danger() } else { t::faint() }).child(how));
        let who2 = who.clone();
        let block = (!is_me).then(|| {
            let who = who.clone();
            Self::icon_btn("user-card-block", if blocked { "user-check" } else { "ban" }, super::safety::block_tip(&name, blocked), false)
                .size(px(36.))
                .bg(t::hover_strong())
                .on_click(cx.listener(move |this, _, w, cx| {
                    this.user_card = None;
                    this.set_blocked_ui(who.clone(), !blocked, w, cx);
                }))
        });
        // The rest of what a right-click on them offers.
        let more = (!is_me).then(|| {
            let aci = aci.clone();
            Self::icon_btn("user-card-more", "ellipsis", tr!("More", in "a button on somebody's card: what else you can do"), false)
                .size(px(36.))
                .bg(t::hover_strong())
                .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| this.open_member_menu(aci.clone(), false, ev.position(), cx)))
        });
        let message = if is_me { guild_core::new_message::NOTE_TO_SELF } else { W.message }.text();
        let report = self.report_member_button(&who, cx);
        let manage = in_server.then(|| {
            let aci = aci.clone();
            Self::icon_btn("user-card-manage", "user-cog", tr!("Member Settings", in "a button on somebody's card: their roles and more in this server"), false).size(px(36.)).bg(t::hover_strong()).on_click(cx.listener(move |this, _, _, cx| {
                this.user_card = None;
                this.selected_member = Some(aci.clone());
                cx.notify();
            }))
        });
        body = body.child(
            div()
                .mt_1()
                .flex()
                // The others go under Message where its word is long.
                .flex_wrap()
                .gap_2()
                .child(
                    div()
                        .id("user-card-message")
                        .flex_1()
                        .h(px(36.))
                        .rounded(px(4.))
                        .bg(t::accent())
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .text_color(t::on_accent())
                        .font_weight(FontWeight::MEDIUM)
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.9))
                        .child(tw::icon("message-circle", px(16.)).text_color(t::text_strong()))
                        .child(div().whitespace_nowrap().child(message))
                        .says(message)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.user_card = None;
                            this.open_dm(who.clone(), cx);
                        })),
                )
                .children(manage)
                .children(report)
                .children(block)
                .children(more),
        );
        if !is_me {
            body = body.child(
                div()
                    .id("user-card-safety")
                    .pt_1()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_xs()
                    .text_color(t::link())
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .child(tw::icon("shield-check", px(12.)).text_color(t::link()))
                    .child(guild_core::dm_words::VIEW_SAFETY_NUMBER.text())
                    .says(guild_core::dm_words::VIEW_SAFETY_NUMBER.text())
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.user_card = None;
                        this.open_safety_number(who2.clone(), w, cx);
                    })),
            );
        }
        // Developer Mode's ids (copy_ids.rs).
        body = body.children(self.copy_rows("user-card-copy", &guild_core::engine::copy_ids::CopyTarget::User { aci: aci.clone() }, cx));
        let card = div()
            .id("user-card")
            .occlude()
            .w(px(300.))
            .rounded(px(8.))
            .bg(t::menu())
            .border_1()
            .border_color(t::border())
            .shadow_lg()
            .overflow_hidden()
            .flex()
            .flex_col()
            .closes(cx.listener(|this, _, _, cx| {
                this.user_card = None;
                cx.notify();
            }))
            .aria_label(guild_core::spoken::does(guild_core::spoken::Does::ProfileOf, &name))
            .child(div().h(px(64.)).bg(avatar_color(&aci)).opacity(0.85))
            .child(body);
        let card = narrow::within(card, px(self.window_height()));
        Some(deferred(anchored().position(at).snap_to_window_with_margin(px(8.)).child(card)).with_priority(2).into_any_element())
    }
}

/// On our face, at the bottom: opens the menu above.
pub(super) const SET_STATUS: guild_core::lang::Word = guild_core::word!("Set Status", in "what a click on your own name does: whether you're online, and a few words");

pub(super) struct StatusForm {
    emoji: Entity<InputState>,
    text: Entity<InputState>,
    /// Index into `choices` (core's `presence::CLEAR_AFTER`; the first is
    /// the default).
    clear: usize,
    choices: Vec<String>,
}

impl Render for StatusForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = |s: &'static str| div().pt_3().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(capitals(s));
        let mut chips = div().flex().flex_wrap().gap_1();
        for (i, c) in self.choices.clone().into_iter().enumerate() {
            let on = self.clear == i;
            chips = chips.child(
                div()
                    .id(("clear-after", i))
                    .px_2()
                    .py_1()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(if on { t::accent() } else { t::border() })
                    .when(on, |d| d.bg(t::selected()))
                    .cursor_pointer()
                    .text_sm()
                    .text_color(if on { t::text_strong() } else { t::muted() })
                    .child(c.clone())
                    .says_row(Role::RadioButton, c).aria_toggled(on.into())
                    .on_click(cx.listener(move |f, _, _, cx| {
                        f.clear = i;
                        cx.notify()
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .child(div().text_sm().text_color(t::muted()).words(tr!("Shown next to your name in your servers' member lists and on your profile card. It's sent to your servers even if you don't share whether you're online.", in "your custom status")))
            .child(label(W.happening.text()))
            .child(div().flex().gap_2().child(div().w(px(64.)).child(Input::new(&self.emoji).aria_label(W.emoji.text()))).child(div().flex_1().child(Input::new(&self.text).aria_label(W.happening.text()))))
            .child(label(W.clear_after.text()))
            .child(chips)
    }
}
