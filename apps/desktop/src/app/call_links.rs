//! Signal's call links: a call anyone with the link can ask to join, from
//! any Signal app. The dialog makes one, looks one up and joins it, and
//! lists those we made, to rename, change or delete. What a link is, what
//! may be done with it and every word are core's (guild_core::calls::links);
//! the call engine asks Signal's call server. Its call is a group call under
//! the link's own room, with no Signal group behind it, so the call view is
//! titled with the link's name.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _};
use guild_core::calls::links::{delete_confirm, made_note, LinkChange, LinkKey, LinkView, WORDS};
use guild_core::calls::{CallControl, CallLinkInfo};

/// How long the pasted link waits for more typing before it's looked up.
const LOOK_AFTER: Duration = Duration::from_millis(300);
/// How often the open list asks core which links are due another look.
const LOOK_AGAIN: Duration = Duration::from_secs(15);

/// Whether text is a call link (core's reading, the phone's too).
pub(super) fn looks_like_link(text: &str) -> bool {
    LinkKey::parse(text).is_some()
}

/// A link's call before the call server has said anything of it.
fn bare(link: &LinkView) -> CallLinkInfo {
    CallLinkInfo { link: link.link.clone(), name: link.name.clone(), approval: link.approval, revoked: false, expires_at: 0, room: link.room }
}

pub struct CallLinks {
    app: Entity<GuildApp>,
    client: Client,
    engine: Arc<dyn CallControl>,
    rt: Rt,
    name: Entity<InputState>,
    pub(super) link: Entity<InputState>,
    making: bool,
    made_error: Option<String>,
    /// The pasted link: what it was, and what it is (None: looking).
    looked: Option<(String, Option<Result<LinkView, String>>)>,
    seq: u64,
    /// Those we made, as core lists them.
    pub(super) links: Vec<LinkView>,
    scroll: ScrollHandle,
    /// The one showing what can be done with it.
    pub(super) open: Option<GroupId>,
    /// Its new name, being typed.
    pub(super) renaming: Option<Entity<InputState>>,
    /// The link being changed or deleted.
    busy: Option<GroupId>,
    /// What the last change came to, under its link: whether it's bad news.
    pub(super) said: Option<(GroupId, String, bool)>,
    _subs: Vec<Subscription>,
    _again: Task<()>,
}

impl CallLinks {
    /// Made while the app is mid-update (opened from it): don't read it here.
    fn new(app: Entity<GuildApp>, client: Client, engine: Arc<dyn CallControl>, rt: Rt, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(WORDS.name.text()));
        let link = cx.new(|cx| InputState::new(window, cx).placeholder("https://signal.link/call/#key=…"));
        let subs = vec![
            cx.subscribe_in(&name, window, |this: &mut Self, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.create(window, cx);
                }
            }),
            cx.subscribe_in(&link, window, |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => this.look_soon(cx),
                InputEvent::PressEnter { .. } => this.join(window, cx),
                _ => {}
            }),
        ];
        // While it's open: core says which are due.
        let (c, e, r) = (client.clone(), engine.clone(), rt.clone());
        let again = cx.spawn(async move |this, cx| loop {
            let (c, e) = (c.clone(), e.clone());
            let _ = r.spawn(async move { c.read_call_links(e.as_ref()).await }).await;
            cx.background_executor().timer(LOOK_AGAIN).await;
            // An expiry passes with nothing else to say so.
            if this.update(cx, |me, cx| me.reload(cx)).is_err() {
                return;
            }
        });
        let mut me = CallLinks { app, client, engine, rt, name, link, making: false, made_error: None, looked: None, seq: 0, links: vec![], scroll: ScrollHandle::new(), open: None, renaming: None, busy: None, said: None, _subs: subs, _again: again };
        me.reload(cx);
        me
    }

    /// The list as core has it now.
    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        match self.client.call_links() {
            Ok(l) => self.links = l,
            Err(e) => tracing::warn!("the call links couldn't be read: {e}"),
        }
        cx.notify();
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.making {
            return;
        }
        self.making = true;
        self.made_error = None;
        let name = self.name.read(cx).value().to_string();
        let (e, asked) = (self.engine.clone(), name.clone());
        let h = self.rt.spawn(async move { e.create_call_link(&name).await });
        cx.spawn_in(window, async move |this, cx| {
            let r = h.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update_in(cx, |me, window, cx| {
                me.making = false;
                match r {
                    Ok(info) => {
                        me.name.update(cx, |s, cx| s.set_value("", window, cx));
                        me.said = made_note(&asked, &info).map(|n| (info.room, n.to_string(), true));
                        me.open = Some(info.room);
                        me.renaming = None;
                        me.reload(cx);
                        me.bring_open_up();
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
        let (e, c, rt) = (self.engine.clone(), self.client.clone(), self.rt.clone());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LOOK_AFTER).await;
            if this.read_with(cx, |me, _| me.seq != seq).unwrap_or(true) {
                return;
            }
            let t = text.clone();
            let h = rt.spawn(async move { c.link_read(&t, e.read_call_link(&t).await) });
            let r = h.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |me, cx| {
                if me.seq != seq {
                    return;
                }
                me.looked = Some((text, Some(r)));
                cx.notify();
            });
        })
        .detach();
    }

    /// Join the pasted link's call.
    fn join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.link.read(cx).value().trim().to_string();
        if !looks_like_link(&text) {
            return;
        }
        let known = match &self.looked {
            Some((t, Some(Ok(v)))) if *t == text => {
                if !v.can_join {
                    return;
                }
                Some(bare(v))
            }
            _ => None,
        };
        self.join_link(text, known, window, cx);
    }

    fn join_link(&mut self, link: String, known: Option<CallLinkInfo>, window: &mut Window, cx: &mut Context<Self>) {
        if self.app.update(cx, |a, cx| a.join_call_link(link, known, cx)) {
            window.close_all_dialogs(cx);
        }
    }

    /// What opened may be under the list's foot.
    fn bring_open_up(&self) {
        if let Some(i) = self.links.iter().position(|l| Some(l.room) == self.open) {
            self.scroll.scroll_to_item(i);
        }
    }

    /// Open one of ours, or close it.
    pub(super) fn show(&mut self, room: GroupId, cx: &mut Context<Self>) {
        self.open = (self.open != Some(room)).then_some(room);
        self.bring_open_up();
        self.renaming = None;
        if self.busy.is_none() {
            self.said = None;
        }
        cx.notify();
    }

    pub(super) fn rename(&mut self, link: &LinkView, window: &mut Window, cx: &mut Context<Self>) {
        let (name, room) = (link.name.clone(), link.room);
        let field = cx.new(|cx| InputState::new(window, cx).placeholder(WORDS.name.text()).default_value(name));
        self._subs.truncate(2);
        self._subs.push(cx.subscribe(&field, move |this: &mut Self, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                this.save_name(room, cx);
            }
        }));
        field.update(cx, |f, cx| f.focus(window, cx));
        self.renaming = Some(field);
        self.said = None;
        cx.notify();
    }

    pub(super) fn save_name(&mut self, room: GroupId, cx: &mut Context<Self>) {
        let Some(name) = self.renaming.as_ref().map(|f| f.read(cx).value().to_string()) else { return };
        self.change(room, LinkChange::Rename { name }, cx);
    }

    /// Ask the call server. What shows is core's list, which changes only
    /// once it says yes.
    pub(super) fn change(&mut self, room: GroupId, change: LinkChange, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some(room);
        self.said = None;
        let (c, e, what) = (self.client.clone(), self.engine.clone(), change.clone());
        let h = self.rt.spawn(async move { c.change_call_link(e.as_ref(), &room, &what).await });
        cx.spawn(async move |this, cx| {
            let r = h.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |me, cx| {
                me.busy = None;
                match (r, change) {
                    (Err(why), _) => me.said = Some((room, why, true)),
                    (Ok(()), LinkChange::Delete) => {
                        me.open = None;
                        me.app.update(cx, |a, cx| a.show_call_note(WORDS.deleted.text(), cx));
                    }
                    // Theirs may be another link's by now.
                    (Ok(()), LinkChange::Rename { .. }) if me.open == Some(room) => me.renaming = None,
                    _ => {}
                }
                me.reload(cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// For good and for everyone: core's question first.
    pub(super) fn delete(&mut self, link: &LinkView, window: &mut Window, cx: &mut Context<Self>) {
        let (room, me) = (link.room, cx.entity());
        crate::forms::confirm_asked(window, cx, delete_confirm(&link.name), None, move |_, cx| me.update(cx, |m, cx| m.change(room, LinkChange::Delete, cx)));
    }

    fn remove(&mut self, room: GroupId, cx: &mut Context<Self>) {
        self.said = self.client.link_remove(&room).err().map(|why| (room, why, true));
        self.reload(cx);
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
        self.create(window, cx);
    }
    /// The link just made (the shots do).
    #[allow(dead_code)]
    pub fn debug_made(&self) -> Option<String> {
        self.links.iter().find(|l| Some(l.room) == self.open).map(|l| l.link.clone())
    }
    /// Open one of ours by its title: its link (the shots do).
    #[allow(dead_code)]
    pub fn debug_show(&mut self, title: &str, renaming: bool, window: &mut Window, cx: &mut Context<Self>) -> Option<String> {
        let v = self.links.iter().find(|l| l.title == title)?.clone();
        if self.open != Some(v.room) {
            self.show(v.room, cx);
        }
        if renaming {
            self.rename(&v, window, cx);
        }
        Some(v.link)
    }
    #[allow(dead_code)]
    pub fn debug_delete(&mut self, title: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(v) = self.links.iter().find(|l| l.title == title).cloned() {
            self.delete(&v, window, cx);
        }
    }

    /// One of ours: its title and how it is, and, open, what can be done.
    fn render_ours(&self, v: &LinkView, cx: &mut Context<Self>) -> AnyElement {
        let room = v.room;
        let open = self.open == Some(room);
        let busy = self.busy == Some(room);
        let sel = v.title.clone();
        let row = div()
            .id(SharedString::from(format!("call-link-{}", room.to_base64())))
            .debug_selector(move || format!("call-link-{sel}"))
            .px_3()
            .py_2()
            .flex()
            .items_center()
            .gap_3()
            .cursor_pointer()
            .child(tw::icon("link", px(18.)).text_color(if v.can_join { t::green() } else { t::faint() }))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .child(div().text_color(t::text_strong()).font_weight(FontWeight::SEMIBOLD).child(tw::line(&v.title, px(18.))))
                    .child(div().text_xs().text_color(t::muted()).child(SharedString::from(v.note.clone()))),
            )
            .child(tw::icon(if open { "chevron-down" } else { "chevron-right" }, px(16.)).text_color(t::muted()))
            .says(guild_core::spoken::line([v.title.clone(), v.note.clone()])).aria_expanded(open)
            .on_click(cx.listener(move |me, _, _, cx| me.show(room, cx)));
        let card = div().flex_none().rounded(px(8.)).bg(t::rail()).child(row);
        if !open {
            return card.into_any_element();
        }
        let mut body = div().px_3().pb_3().flex().flex_col().gap_2();
        if let Some(why) = &v.warning {
            body = body.child(div().text_xs().text_color(t::warning()).words(why.clone()));
        }
        let (copied, join) = (v.link.clone(), v.clone());
        let mut act = div().flex().flex_wrap().gap_2();
        if v.can_join {
            act = act.child(Button::new("call-link-start").small().primary().label(WORDS.join.text()).on_click(cx.listener(move |me, _, w, cx| me.join_link(join.link.clone(), Some(bare(&join)), w, cx))));
            act = act.child(Button::new("call-link-copy").small().label(WORDS.copy.text()).on_click(cx.listener(move |me, _, _, cx| {
                crate::copied::copy(copied.clone(), crate::copied::What::Link, cx);
                me.said = Some((room, WORDS.copied.text().into(), false));
                cx.notify();
            })));
        }
        if v.can_change {
            let field = self.renaming.as_ref();
            if field.is_none() {
                let of = v.clone();
                act = act.child(Button::new("call-link-rename").small().label(WORDS.rename.text()).disabled(busy).on_click(cx.listener(move |me, _, w, cx| me.rename(&of, w, cx))));
            }
            body = body.children(field.map(|f| {
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(WORDS.rename_label.text()))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(div().flex_1().child(Input::new(f).aria_label(WORDS.rename_label.text())))
                            .child(Button::new("call-link-save").primary().label(WORDS.save.text()).disabled(busy).on_click(cx.listener(move |me, _, _, cx| me.save_name(room, cx)))),
                    )
            }));
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child(div().text_sm().text_color(t::text()).words(WORDS.approval.text()))
                            .child(div().text_xs().text_color(t::muted()).words(WORDS.approval_about.text())),
                    )
                    .child(Switch::new("call-link-approval").accessibility_label(WORDS.approval.text()).flex_none().checked(v.approval).disabled(busy).on_click(cx.listener(move |me, on: &bool, _, cx| me.change(room, LinkChange::Approval { on: *on }, cx)))),
            );
        }
        if v.can_delete {
            let of = v.clone();
            act = act.child(Button::new("call-link-delete").small().danger().label(WORDS.delete.text()).disabled(busy).on_click(cx.listener(move |me, _, w, cx| me.delete(&of, w, cx))));
        }
        if v.can_remove {
            act = act.child(Button::new("call-link-remove").small().label(WORDS.remove.text()).on_click(cx.listener(move |me, _, _, cx| me.remove(room, cx))));
        }
        let said = self.said.as_ref().filter(|(r, ..)| *r == room).map(|(_, text, bad)| {
            div().text_sm().text_color(if *bad { t::danger_text() } else { t::green() }).words(text.clone())
        });
        card.child(body.child(act).children(said)).into_any_element()
    }
}

impl Render for CallLinks {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = |s: &'static str| div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(s);
        let typed = self.link.read(cx).value().trim().to_string();
        let good = looks_like_link(&typed);
        let mut can_join = good;
        let looked = match &self.looked {
            Some((t, r)) if *t == typed => Some(match r {
                None => div().text_sm().text_color(t::muted()).words(WORDS.looking.text()),
                Some(Ok(v)) => {
                    can_join = v.can_join;
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(tw::icon("phone", px(16.)).text_color(if v.can_join { t::green() } else { t::faint() }))
                        .child(div().text_color(t::text_strong()).font_weight(FontWeight::SEMIBOLD).words_line(&v.title, px(18.)))
                        .child(div().text_xs().text_color(if v.can_join { t::muted() } else { t::danger_text() }).words(format!("· {}", v.note)))
                }
                Some(Err(e)) => div().text_sm().text_color(t::danger_text()).words(e.clone()),
            }),
            _ if !typed.is_empty() && !good => Some(div().text_sm().text_color(t::danger_text()).words(WORDS.not_a_link.text())),
            _ => None,
        };
        let ours = self.links.iter().map(|v| self.render_ours(v, cx)).collect::<Vec<_>>();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().text_sm().text_color(t::muted()).words(WORDS.about.text()))
            .child(div().pt_2().child(label(WORDS.create.text())))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.name)))
                    .child(Button::new("call-link-create").primary().label(if self.making { WORDS.making.text() } else { WORDS.make.text() }).disabled(self.making).on_click(cx.listener(|me, _, w, cx| me.create(w, cx)))),
            )
            .children(self.made_error.clone().map(|e| div().text_sm().text_color(t::danger_text()).words(e)))
            .child(div().pt_2().child(label(WORDS.join_with.text())))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.link).aria_label(WORDS.join_with.text())))
                    .child(Button::new("call-link-join").primary().label(WORDS.join.text()).disabled(!can_join).on_click(cx.listener(|me, _, w, cx| me.join(w, cx)))),
            )
            .children(looked.map(|d| div().pt_1().child(d)))
            .child(div().mt_3().pt_3().border_t_1().border_color(t::border()).child(label(WORDS.yours.text())))
            .when(ours.is_empty(), |d| d.child(div().text_sm().text_color(t::muted()).words(WORDS.none.text())))
            .child(div().id("call-links-ours").pt_1().max_h(px(360.)).overflow_y_scroll().track_scroll(&self.scroll).flex().flex_col().gap_1p5().children(ours))
    }
}

impl GuildApp {
    /// Core's list changed (here, or on another of our devices): the dialog,
    /// and the title of a call we're in.
    pub(super) fn call_links_changed(&mut self, cx: &mut Context<Self>) {
        if let Some(room) = self.call.state.live.as_ref().map(|l| l.group).filter(|g| self.call.links.contains_key(g)) {
            if let Some(v) = self.client.call_links().unwrap_or_default().iter().find(|v| v.room == room) {
                self.call.links.insert(room, bare(v));
            }
        }
        // Not now: its own update may be what changed them.
        if let Some(open) = self.call.links_open.clone() {
            cx.defer(move |cx| {
                let _ = open.update(cx, |l, cx| l.reload(cx));
            });
        }
    }

    /// The Call links dialog: make one, paste one to join, or change ours.
    pub(super) fn open_call_links(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<CallLinks>> {
        let engine = self.call.engine.clone()?;
        let (app, client, rt) = (cx.entity(), self.client.clone(), self.rt.clone());
        let view = cx.new(|cx| CallLinks::new(app, client, engine, rt, window, cx));
        self.call.links_open = Some(view.downgrade());
        let v2 = view.clone();
        window.open_dialog(cx, move |d, _, _| d.title(WORDS.title.text()).w(px(480.)).child(v2.clone()));
        Some(view)
    }

    /// The Call links dialog (the shots do).
    #[allow(dead_code)]
    pub fn debug_call_links(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<CallLinks>> {
        self.open_call_links(window, cx)
    }

    /// Join a link's call, its name looked up first (the shots do).
    #[allow(dead_code)]
    pub fn debug_join_link(&mut self, link: String, cx: &mut Context<Self>) {
        let Some(e) = self.call.engine.clone() else { return };
        #[cfg(not(target_arch = "wasm32"))]
        let known = self.rt.handle().block_on(e.read_call_link(&link)).ok();
        // The shots don't run in a browser, where nothing can wait.
        #[cfg(target_arch = "wasm32")]
        let (known, _) = (None, e);
        self.join_call_link(link, known, cx);
    }

    /// Join a call link's call: its events come as a group call's, under
    /// the link's room; the call view opens. One call at a time.
    /// Whether it's under way.
    pub(super) fn join_call_link(&mut self, link: String, known: Option<CallLinkInfo>, cx: &mut Context<Self>) -> bool {
        let Some(engine) = self.call.engine.clone() else { return false };
        // Core says why not, or declines a 1:1 call only ringing us.
        if !self.may_join_link(cx) {
            return false;
        }
        self.call.group_ended = None;
        if let Some(info) = known.clone() {
            self.call.links.insert(info.room.clone(), info);
        }
        let l2 = link.clone();
        self.engine_do(|e| e.begin(false));
        let h = self.rt.spawn(async move { engine.join_call_link(&l2).await });
        cx.spawn(async move |this, cx| {
            let r = h.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |app, cx| match r {
                Ok(room) => {
                    app.call.links.entry(room.clone()).or_insert_with(|| CallLinkInfo { link, name: String::new(), approval: false, revoked: false, expires_at: 0, room: room.clone() });
                    app.open_call_view(room, cx);
                }
                Err(e) => app.show_call_note(guild_core::chat_pages::calls::not_joined(&e), cx),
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
        assert!(looks_like_link(&guild_core::calls::their_demo_link()));
        assert!(!looks_like_link("https://signal.group/#abc"));
        assert!(!looks_like_link("hello"));
    }
}
