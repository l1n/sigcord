//! 1:1 chats: they live under Signal (home) as channels of kind "dm".
//! Starting one (the New Message dialog, the member panel, the user card),
//! the person's avatar in place of '#', and the chat's disappearing timer.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::{Disableable as _, WindowExt as _};
use guild_core::new_message::{matching, NewMessagePerson};

/// Signal's disappearing-message choices for a 1:1 chat.
pub(super) const DM_TIMERS: [(&str, Option<u32>); 8] = [
    ("Off", None),
    ("30 seconds", Some(30)),
    ("5 minutes", Some(300)),
    ("1 hour", Some(3_600)),
    ("8 hours", Some(8 * 3_600)),
    ("1 day", Some(86_400)),
    ("1 week", Some(7 * 86_400)),
    ("4 weeks", Some(28 * 86_400)),
];

/// The other person in a 1:1 chat (us, for Note to Self).
pub(super) fn dm_peer(group_b64: &str) -> Option<Aci> {
    group_id(group_b64).ok().and_then(|g| guild_core::ids::dm_peer(&g))
}

/// A round avatar with initials, coloured by account.
pub(super) fn avatar(seed: &str, name: &str, size: f32) -> Div {
    div()
        .size(px(size))
        .flex_none()
        .rounded_full()
        .bg(avatar_color(seed))
        .flex()
        .items_center()
        .justify_center()
        .text_color(t::on_fill())
        .font_weight(FontWeight::BOLD)
        .text_size(px((size * 0.42).max(10.)))
        .child(SharedString::from(initials(name)))
}

/// Note to Self's avatar: a note, as Signal shows it.
pub(super) fn self_avatar(size: f32) -> Div {
    div()
        .size(px(size))
        .flex_none()
        .rounded_full()
        .bg(t::signal_blue())
        .flex()
        .items_center()
        .justify_center()
        .child(tw::icon("notebook-pen", px(size * 0.5)).text_color(t::on_fill()))
}

/// A 1:1 chat's avatar: the other person, or the note for Note to Self
/// (`note`: core's `note_to_self` on the chat).
pub(super) fn chat_avatar(group_b64: &str, name: &str, note: bool, size: f32) -> Div {
    if note {
        return self_avatar(size);
    }
    match dm_peer(group_b64) {
        Some(p) => avatar(&p.0, name, size),
        None => avatar(group_b64, name, size),
    }
}

impl GuildApp {
    /// Go to a channel or chat, switching servers if need be.
    pub(super) fn navigate(&mut self, server: Option<String>, group: String, cx: &mut Context<Self>) {
        let server = server.unwrap_or_else(|| HOME.to_string());
        // One visit (history.rs): not the server's first channel on the way.
        self.nav.going += 1;
        if server != self.selected_server {
            self.select_server(server, cx);
        }
        self.nav.going -= 1;
        if self.selected_group.as_deref() != Some(group.as_str()) {
            self.select_channel(group, cx);
        } else {
            self.note_visit();
        }
        self.user_card = None;
    }

    /// Start (or go to) a 1:1 chat with `peer`.
    pub(super) fn open_dm(&mut self, peer: Aci, cx: &mut Context<Self>) {
        match self.client.open_dm(&peer) {
            Ok(g) => {
                self.selected_member = None;
                // The chat was just listed; read the home tree again.
                if self.selected_server == HOME {
                    self.reload_tree();
                }
                self.navigate(None, g.to_base64(), cx);
            }
            Err(e) => self.notify_error(e.to_string(), cx),
        }
    }

    /// Someone's name or avatar was clicked: their profile card.
    pub(super) fn show_user(&mut self, aci: String, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.user_card.as_ref().is_some_and(|(a, _)| a == &aci) {
            self.user_card = None;
        } else {
            self.load_profile(&aci, cx);
            self.user_card = Some((aci, at));
        }
        cx.notify();
    }

    /// Discord's New Message dialog: pick someone from core's list (Note
    /// to Self, then contacts A to Z), as the phone's sheet does.
    pub(super) fn open_new_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let c = self.client.clone();
        let h = self.rt.spawn(async move { c.new_message_people().await });
        cx.spawn_in(window, async move |this, cx| {
            let people = h.await.unwrap_or_default();
            let _ = this.update_in(cx, |this, window, cx| {
                this.show_new_message(people, window, cx);
            });
        })
        .detach();
    }

    /// The New Message dialog with these people (the shots open it).
    #[allow(dead_code)]
    pub fn debug_new_message_with(&mut self, people: Vec<NewMessagePerson>, window: &mut Window, cx: &mut Context<Self>) -> Entity<NewMessage> {
        self.show_new_message(people, window, cx)
    }

    fn show_new_message(&mut self, people: Vec<NewMessagePerson>, window: &mut Window, cx: &mut Context<Self>) -> Entity<NewMessage> {
        let app = cx.entity().downgrade();
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Type the name of a friend"));
        let username = cx.new(|cx| InputState::new(window, cx).placeholder("name.42 or a signal.me link"));
        let form = cx.new(|cx| {
            cx.subscribe(&filter, |_, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
            cx.subscribe_in(&username, window, |f: &mut NewMessage, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => f.find(window, cx),
                InputEvent::Change => {
                    f.lookup = None;
                    cx.notify()
                }
                _ => {}
            })
            .detach();
            NewMessage { filter: filter.clone(), username: username.clone(), lookup: None, people, app }
        });
        let f = form.clone();
        window.open_dialog(cx, move |d, _, _| d.title("Select a Friend").w(px(440.)).child(f.clone()));
        filter.update(cx, |s, cx| s.focus(window, cx));
        form
    }

    /// The 1:1 chat header's timer button and its menu.
    pub(super) fn render_dm_timer_button(&mut self, ch: &ChannelView, cx: &mut Context<Self>) -> AnyElement {
        let on = ch.disappearing.filter(|s| *s > 0);
        let open = self.timer_menu;
        div()
            .id("dm-timer")
            .h(px(32.))
            .px_2()
            .flex_none()
            .flex()
            .items_center()
            .gap_1()
            .rounded(px(4.))
            .cursor_pointer()
            .when(open || on.is_some(), |d| d.bg(t::hover_strong()))
            .hover(|s| s.bg(t::hover_strong()))
            .tooltip_text(match on {
                Some(s) => format!("Disappearing messages: {}", guild_core::fmt::long_duration(s as u64)),
                None => "Disappearing messages".into(),
            })
            .child(tw::icon("timer", px(18.)).text_color(if on.is_some() || open { t::text_strong() } else { t::muted() }))
            .children(on.map(|s| div().text_sm().text_color(t::text()).child(SharedString::from(guild_core::fmt::short_duration(s as u64)))))
            .on_click(cx.listener(|this, _, _, cx| {
                this.timer_menu = !this.timer_menu;
                cx.notify();
            }))
            .into_any_element()
    }

    pub(super) fn render_dm_timer_menu(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.timer_menu {
            return None;
        }
        let ch = self.current_channel()?.clone();
        if !ch.can_set_timer {
            return None;
        }
        let current = ch.disappearing.filter(|s| *s > 0);
        let g = group_id(&ch.group).ok()?;
        let mut menu = div()
            .id("dm-timer-menu")
            .occlude()
            .absolute()
            .top(px(52.))
            .right(px(56.))
            .w(px(240.))
            .p_1p5()
            .rounded(px(6.))
            .bg(t::menu())
            .border_1()
            .border_color(t::border())
            .shadow_lg()
            .flex()
            .flex_col()
            .gap_0p5()
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.timer_menu = false;
                cx.notify();
            }))
            .child(div().px_2().pt_1().pb_1p5().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child("DISAPPEARING MESSAGES"));
        for (i, (label, secs)) in DM_TIMERS.iter().enumerate() {
            let checked = current == *secs;
            let secs = *secs;
            menu = menu.child(
                div()
                    .id(("dm-timer-opt", i))
                    .group("dm-timer-opt")
                    .h(px(32.))
                    .px_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded(px(4.))
                    .text_color(t::text())
                    .cursor_pointer()
                    .hover(|s| s.bg(t::accent()).text_color(t::on_accent()))
                    .child(*label)
                    .when(checked, |d| d.child(tw::icon("check", px(16.)).text_color(t::text_strong())))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.timer_menu = false;
                        this.run(cx, move |c| async move { c.set_dm_timer(&g, secs).await });
                        cx.notify();
                    })),
            );
        }
        menu = menu.child(div().px_2().pt_1p5().pb_1().text_xs().text_color(t::faint()).child("Applies to new messages in this chat, for both of you."));
        Some(menu.into_any_element())
    }
}

/// The New Message dialog's body.
pub struct NewMessage {
    filter: Entity<InputState>,
    /// Someone's Signal username, to find people not in our contacts.
    username: Entity<InputState>,
    /// The username search: looking (None inside), or what went wrong.
    lookup: Option<Option<String>>,
    /// Core's list ([`guild_core::new_message`]).
    people: Vec<NewMessagePerson>,
    app: WeakEntity<GuildApp>,
}

impl NewMessage {
    /// Look the username up; found, open a chat with them.
    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.username.read(cx).value().trim().to_string();
        let Some(app) = self.app.upgrade() else { return };
        if name.is_empty() || matches!(self.lookup, Some(None)) {
            return;
        }
        let (c, rt) = {
            let a = app.read(cx);
            (a.client.clone(), a.rt.clone())
        };
        // Usernames and signal.me username links both go to core as typed.
        let is_link = guild_core::client::username_link(&name).is_some();
        let q = name.clone();
        let h = rt.spawn(async move { c.find_by_username(&q).await });
        self.lookup = Some(None);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let r = h.await;
            let _ = this.update_in(cx, |f, window, cx| {
                match r {
                    Ok(Ok(Some(aci))) => {
                        f.lookup = None;
                        window.close_dialog(cx);
                        let _ = f.app.update(cx, |a, cx| a.open_dm(aci, cx));
                    }
                    Ok(Ok(None)) if is_link => f.lookup = Some(Some("No one on Signal has that username link. They may have reset it.".into())),
                    Ok(Ok(None)) => f.lookup = Some(Some(format!("No one on Signal has the username {}.", name.trim_start_matches('@')))),
                    Ok(Err(guild_core::ClientError::Invalid(_))) if name.contains("signal.me") => {
                        f.lookup = Some(Some("That isn't a whole username link (signal.me/#eu/…). Copy it again from Signal.".into()))
                    }
                    Ok(Err(guild_core::ClientError::Invalid(_))) => {
                        f.lookup = Some(Some("That isn't a Signal username: a name, a dot and at least two digits, like name.42.".into()))
                    }
                    Ok(Err(e)) => f.lookup = Some(Some(format!("Couldn't look that up: {e}"))),
                    Err(e) => f.lookup = Some(Some(format!("Couldn't look that up: {e}"))),
                }
                cx.notify()
            });
        })
        .detach();
    }

    /// Fill in a username (the shots do).
    #[allow(dead_code)]
    pub fn debug_username(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.username.update(cx, |s, cx| s.set_value(name.to_string(), window, cx));
        self.lookup = None;
    }
}

impl Render for NewMessage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Whom the search finds: core's rule, as the phone's.
        let shown = matching(&self.people, &self.filter.read(cx).value());
        let mut list = div().id("nm-list").max_h(px(320.)).overflow_y_scroll().flex().flex_col().gap_0p5();
        if shown.is_empty() {
            list = list.child(div().py_6().flex().justify_center().text_color(t::muted()).child("No one by that name in your Signal contacts."));
        }
        for (i, p) in shown.into_iter().enumerate() {
            let app = self.app.clone();
            let (who, name, number) = (Aci(p.aci.clone()), p.name, p.number);
            list = list.child(
                div()
                    .id(("nm-row", i))
                    .h(px(44.))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_3()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(if p.me { self_avatar(32.) } else { avatar(&p.aci, &name, 32.) })
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(div().text_color(t::text_strong()).font_weight(FontWeight::MEDIUM).child(tw::line(&name, px(16.))))
                            .children(number.map(|n| div().text_xs().text_color(t::muted()).child(SharedString::from(n)))),
                    )
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        let who = who.clone();
                        let _ = app.update(cx, |a, cx| a.open_dm(who, cx));
                    }),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_xs().text_color(t::muted()).child("Start a 1:1 Signal chat. It shows up under Signal, and on their phone as a normal Signal conversation."))
            .child(div().rounded(px(4.)).bg(t::input_bg()).px_2().py_1().child(Input::new(&self.filter).appearance(false)))
            .child(list)
            .child(div().h(px(1.)).bg(t::hover_strong()))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child("NOT IN YOUR CONTACTS?"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().min_w(px(0.)).flex().items_center().gap_1().rounded(px(4.)).bg(t::input_bg()).px_2().py_1().child(tw::icon(if self.username.read(cx).value().contains("signal.me") { "link" } else { "at-sign" }, px(16.)).text_color(t::faint())).child(Input::new(&self.username).appearance(false)))
                            .child(
                                Button::new("nm-find")
                                    .primary()
                                    .label(if matches!(self.lookup, Some(None)) { "Finding…" } else { "Find" })
                                    .disabled(self.username.read(cx).value().trim().is_empty() || matches!(self.lookup, Some(None)))
                                    .on_click(cx.listener(|f, _, w, cx| f.find(w, cx))),
                            ),
                    )
                    .child(match &self.lookup {
                        Some(Some(err)) => div().text_xs().text_color(t::danger()).child(SharedString::from(err.clone())),
                        _ => div().text_xs().text_color(t::faint()).child("A username (a name, a dot and digits) or the signal.me link from their QR code. Finding someone doesn't tell them; messaging does."),
                    }),
            )
    }
}
