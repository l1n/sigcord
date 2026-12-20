//! Signal's call links: a call anyone with the link can ask to join, from
//! any Signal app. Make one (with a name) and copy it, or paste one to see
//! its name and join. Its call is a group call under the link's own room,
//! with no Signal group behind it, so the call view is titled with the
//! link's name ("Call link" when it has none).

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _};
use guild_core::calls::{CallControl, CallLinkInfo};

/// How long the pasted link waits for more typing before it's looked up.
const LOOK_AFTER: Duration = Duration::from_millis(300);

/// Whether text is a call link (core's reading, as the phone's; the
/// engine says for sure).
pub(super) fn looks_like_link(text: &str) -> bool {
    guild_core::calls::words::parse_call_link(text).is_some()
}

/// A link's name as shown (core's: "Call link" when it has none).
pub(super) fn link_title(info: &CallLinkInfo) -> String {
    guild_core::calls::words::link_title(&info.name)
}

pub struct CallLinks {
    app: Entity<GuildApp>,
    engine: Arc<dyn CallControl>,
    rt: Rt,
    name: Entity<InputState>,
    pub(super) link: Entity<InputState>,
    made: Option<CallLinkInfo>,
    making: bool,
    made_error: Option<String>,
    /// The pasted link: what it was, and what it is (None: looking).
    looked: Option<(String, Option<Result<CallLinkInfo, String>>)>,
    seq: u64,
    copied: bool,
    _subs: Vec<Subscription>,
}

impl CallLinks {
    /// Made while the app is mid-update (opened from it): don't read it here.
    fn new(app: Entity<GuildApp>, engine: Arc<dyn CallControl>, rt: Rt, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Name it (optional), e.g. Book club"));
        let link = cx.new(|cx| InputState::new(window, cx).placeholder("https://signal.link/call/#key=…"));
        let subs = vec![
            cx.subscribe_in(&name, window, |this: &mut Self, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.create(cx);
                }
            }),
            cx.subscribe_in(&link, window, |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => this.look_soon(cx),
                InputEvent::PressEnter { .. } => this.join(window, cx),
                _ => {}
            }),
        ];
        CallLinks { app, engine, rt, name, link, made: None, making: false, made_error: None, looked: None, seq: 0, copied: false, _subs: subs }
    }

    fn create(&mut self, cx: &mut Context<Self>) {
        if self.making {
            return;
        }
        self.making = true;
        self.made_error = None;
        self.copied = false;
        let name = self.name.read(cx).value().trim().to_string();
        let e = self.engine.clone();
        let h = self.rt.spawn(async move { e.create_call_link(&name).await });
        cx.spawn(async move |this, cx| {
            let r = h.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |me, cx| {
                me.making = false;
                match r {
                    Ok(info) => {
                        me.app.update(cx, |a, _| a.call.links.insert(info.room.clone(), info.clone()));
                        me.made = Some(info);
                    }
                    Err(e) => me.made_error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Look the pasted link up once typing stops.
    fn look_soon(&mut self, cx: &mut Context<Self>) {
        self.seq += 1;
        let seq = self.seq;
        let text = self.link.read(cx).value().trim().to_string();
        if !looks_like_link(&text) {
            self.looked = None;
            cx.notify();
            return;
        }
        self.looked = Some((text.clone(), None));
        cx.notify();
        let e = self.engine.clone();
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LOOK_AFTER).await;
            if this.read_with(cx, |me, _| me.seq != seq).unwrap_or(true) {
                return;
            }
            let t = text.clone();
            let h = rt.spawn(async move { e.read_call_link(&t).await });
            let r = h.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |me, cx| {
                if me.seq != seq {
                    return;
                }
                if let Ok(info) = &r {
                    me.app.update(cx, |a, _| a.call.links.insert(info.room.clone(), info.clone()));
                }
                me.looked = Some((text, Some(r)));
                cx.notify();
            });
        })
        .detach();
    }

    /// Join the pasted link's call (or the one just made).
    fn join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.link.read(cx).value().trim().to_string();
        if !looks_like_link(&text) {
            return;
        }
        let known = match &self.looked {
            Some((t, Some(Ok(info)))) if *t == text => Some(info.clone()),
            _ => None,
        };
        self.join_link(text, known, window, cx);
    }

    fn join_link(&mut self, link: String, known: Option<CallLinkInfo>, window: &mut Window, cx: &mut Context<Self>) {
        if self.app.update(cx, |a, cx| a.join_call_link(link, known, cx)) {
            window.close_all_dialogs(cx);
        }
    }

    /// Join the pasted link (the shots do).
    #[allow(dead_code)]
    pub fn debug_join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.join(window, cx);
    }

    /// Paste a link (the shots do).
    #[allow(dead_code)]
    pub fn debug_paste(&mut self, link: &str, window: &mut Window, cx: &mut Context<Self>) {
        let link = link.to_string();
        self.link.update(cx, |s, cx| s.set_value(link, window, cx));
        self.look_soon(cx);
    }
    /// Make a link with this name (the shots do).
    #[allow(dead_code)]
    pub fn debug_create(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let name = name.to_string();
        self.name.update(cx, |s, cx| s.set_value(name, window, cx));
        self.create(cx);
    }
    #[allow(dead_code)]
    pub fn debug_made(&self) -> Option<String> {
        self.made.as_ref().map(|i| i.link.clone())
    }
}

impl Render for CallLinks {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = |s: &'static str| div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(s);
        let made = self.made.clone().map(|info| {
            let link = info.link.clone();
            let copied = self.copied;
            let join = info.clone();
            div()
                .mt_2()
                .p_3()
                .rounded(px(8.))
                .bg(t::rail())
                .flex()
                .flex_col()
                .gap_2()
                .child(div().flex().items_center().gap_2().child(tw::icon("link", px(16.)).text_color(t::green())).child(div().text_color(t::text_strong()).font_weight(FontWeight::SEMIBOLD).child(tw::line(&link_title(&info), px(18.)))))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().min_w(px(0.)).px_2().py_1p5().rounded(px(4.)).bg(t::chat()).text_xs().font_family("Menlo").text_color(t::text()).truncate().child(SharedString::from(link.clone())))
                        .child(Button::new("call-link-copy").small().label(if copied { "Copied" } else { "Copy" }).on_click(cx.listener(move |me, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                            me.copied = true;
                            cx.notify();
                        }))),
                )
                .child(div().text_xs().text_color(t::muted()).child(if info.approval { "Anyone with the link can ask to join; you let them in." } else { "Anyone with the link can join." }))
                .child(div().flex().child(Button::new("call-link-start").small().primary().label("Join now").on_click(cx.listener(move |me, _, w, cx| me.join_link(join.link.clone(), Some(join.clone()), w, cx)))))
        });
        let typed = self.link.read(cx).value().trim().to_string();
        let can_join = looks_like_link(&typed);
        let looked = match &self.looked {
            Some((t, r)) if *t == typed => Some(match r {
                None => div().text_sm().text_color(t::muted()).child("Looking it up…"),
                Some(Ok(info)) if info.revoked => div().text_sm().text_color(t::danger_text()).child("This call link was turned off by its admin."),
                Some(Ok(info)) => div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(tw::icon("phone", px(16.)).text_color(t::green()))
                    .child(div().text_color(t::text_strong()).font_weight(FontWeight::SEMIBOLD).child(tw::line(&link_title(info), px(18.))))
                    .when(info.approval, |d| d.child(div().text_xs().text_color(t::muted()).child("· an admin approves who joins"))),
                Some(Err(e)) => div().text_sm().text_color(t::danger_text()).child(SharedString::from(e.clone())),
            }),
            _ => None,
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(label("CREATE A CALL LINK"))
            .child(div().text_sm().text_color(t::muted()).child("A call that anyone with the link can join from any Signal app, without a group. Share it however you like."))
            .child(
                div()
                    .pt_1()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.name)))
                    .child(Button::new("call-link-create").primary().label(if self.making { "Creating…" } else { "Create" }).disabled(self.making).on_click(cx.listener(|me, _, _, cx| me.create(cx)))),
            )
            .children(self.made_error.clone().map(|e| div().text_sm().text_color(t::danger_text()).child(SharedString::from(e))))
            .children(made)
            .child(div().my_3().h(px(1.)).bg(t::border()))
            .child(label("JOIN A CALL LINK"))
            .child(
                div()
                    .pt_1()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.link)))
                    .child(Button::new("call-link-join").primary().label("Join").disabled(!can_join).on_click(cx.listener(|me, _, w, cx| me.join(w, cx)))),
            )
            .children(looked.map(|d| div().pt_1().child(d)))
    }
}

impl GuildApp {
    /// The Call links dialog: make one, or paste one to join.
    pub(super) fn open_call_links(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<CallLinks>> {
        let engine = self.call.engine.clone()?;
        let (app, rt) = (cx.entity(), self.rt.clone());
        let view = cx.new(|cx| CallLinks::new(app, engine, rt, window, cx));
        let v2 = view.clone();
        window.open_dialog(cx, move |d, _, _| d.title("Call links").w(px(480.)).child(v2.clone()));
        Some(view)
    }

    /// The Call links dialog (the shots do).
    #[allow(dead_code)]
    pub fn debug_call_links(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<CallLinks>> {
        self.open_call_links(window, cx)
    }

    /// Join a call link's call: its events come as a group call's, under
    /// the link's room; the call view opens. One call at a time.
    /// Whether it's under way.
    pub(super) fn join_call_link(&mut self, link: String, known: Option<CallLinkInfo>, cx: &mut Context<Self>) -> bool {
        let Some(engine) = self.call.engine.clone() else { return false };
        if let Some(l) = &self.call.state.direct.live {
            let name = self.client.display_name(&l.peer);
            self.show_call_note(format!("You're in a call with {name}. Hang up first."), cx);
            return false;
        }
        if self.call.state.live.is_some() {
            self.show_call_note("Leave the call you're in first.", cx);
            return false;
        }
        self.call.group_ended = None;
        if let Some(info) = known.clone() {
            self.call.links.insert(info.room.clone(), info);
        }
        let l2 = link.clone();
        let h = self.rt.spawn(async move { engine.join_call_link(&l2).await });
        cx.spawn(async move |this, cx| {
            let r = h.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |app, cx| match r {
                Ok(room) => {
                    app.call.links.entry(room.clone()).or_insert_with(|| CallLinkInfo { link, name: String::new(), approval: false, revoked: false, expires_at: 0, room: room.clone() });
                    app.open_call_view(room, cx);
                }
                Err(e) => app.show_call_note(format!("Couldn't join the call: {e}"), cx),
            });
        })
        .detach();
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn links() {
        assert!(looks_like_link(" https://signal.link/call/#key=bcdf-ghkm "));
        assert!(!looks_like_link("https://signal.group/#abc"));
        assert!(!looks_like_link("hello"));
        let info = |name: &str| CallLinkInfo { link: String::new(), name: name.into(), approval: false, revoked: false, expires_at: 0, room: GroupId([0; 32]) };
        assert_eq!(link_title(&info("  Book club ")), "Book club");
        assert_eq!(link_title(&info("")), "Call link");
    }
}
