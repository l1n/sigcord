//! Forward on the computer (see docs/design/forwarding.md): from a
//! message's bar and its right-click menu, where its `can_forward` says,
//! the picker of chats with a message of your own. Which chats, whom a
//! search finds, the words, what's sent and why it can't be are core's
//! (`guild_core::forward`, `Client::forward`), the phone's too.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::{Disableable as _, WindowExt as _};
use guild_core::forward::{picked_line, MAX_CHATS, NOBODY, WORDS};
use guild_core::share::{matching, ShareTarget};

#[cfg(test)]
pub(super) mod ui_tests;

impl GuildApp {
    /// The picker for `r`.
    pub(super) fn open_forward(&mut self, r: MessageRef, window: &mut Window, cx: &mut Context<Self>) -> Entity<ForwardForm> {
        self.copy_menu = None;
        let (app, client, rt) = (cx.entity().downgrade(), self.client.clone(), self.rt.clone());
        let search = forms::input(window, cx, WORDS.search.text(), "");
        let note = forms::input(window, cx, WORDS.note.text(), "");
        let form = cx.new(|cx| ForwardForm {
            app,
            targets: client.share_targets(),
            client,
            rt,
            key: guild_core::new_group::new_key(),
            what: r,
            _subs: vec![
                cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify()),
                cx.subscribe_in(&note, window, |f: &mut ForwardForm, note, ev: &InputEvent, w, cx| {
                    if forms::entered(note, ev, cx) {
                        f.send(w, cx);
                    }
                }),
            ],
            search: search.clone(),
            note,
            picked: vec![],
            busy: false,
            said: None,
        });
        self.forwarding = Some(form.downgrade());
        let f = form.clone();
        window.open_dialog(cx, move |d, _, _| d.title(WORDS.title.text()).w(px(460.)).child(f.clone()));
        search.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
        form
    }

    /// How far fetching its files has got (core's words), in the picker.
    pub(super) fn forward_progress(&mut self, text: String, cx: &mut Context<Self>) {
        if let Some(f) = self.forwarding.as_ref().and_then(|f| f.upgrade()) {
            f.update(cx, |f, cx| {
                if f.busy {
                    f.said = Some((text, false));
                    cx.notify();
                }
            });
        }
    }

    /// In a message's right-click menu.
    pub(super) fn forward_row(&mut self, r: MessageRef, cx: &mut Context<Self>) -> AnyElement {
        moderation::menu_item("message-forward", WORDS.action.text(), false)
            .debug_selector(|| "message-forward".into())
            .on_click(cx.listener(move |this, _, w, cx| {
                this.open_forward(r.clone(), w, cx);
            }))
            .into_any_element()
    }

    /// On the bar over a message, beside Reply.
    pub(super) fn forward_button(&self, ix: usize, r: MessageRef, cx: &mut Context<Self>) -> Stateful<Div> {
        let at = r.sent_at;
        div()
            .id(("act-forward", ix))
            .debug_selector(move || format!("act-forward-{at}"))
            .px_1p5()
            .py_0p5()
            .rounded(px(4.))
            .cursor_pointer()
            .hover(|s| s.bg(t::hover_strong()))
            .child(tw::icon("forward", px(18.)).text_color(t::muted()))
            .says_tip(WORDS.action.text())
            .on_click(cx.listener(move |this, _, w, cx| {
                this.open_forward(r.clone(), w, cx);
            }))
    }

    /// The shots: the picker for the newest message whose text has `body`.
    #[allow(dead_code)]
    pub fn debug_forward(&mut self, body: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<ForwardForm>> {
        let m = self.messages.iter().rev().find(|m| m.actions.can_forward && m.body.contains(body))?;
        let r = MessageRef { group: group_id(&m.group).ok()?, author: Aci(m.author.clone()), sent_at: m.sent_at };
        Some(self.open_forward(r, window, cx))
    }
}

pub struct ForwardForm {
    app: WeakEntity<GuildApp>,
    client: Client,
    rt: crate::bridge::Rt,
    /// This picker's, by which closing it stops what it's fetching.
    key: String,
    what: MessageRef,
    search: Entity<InputState>,
    note: Entity<InputState>,
    /// Where it can go: core's list, Share's too.
    targets: Vec<ShareTarget>,
    /// Those picked, in the order they were.
    picked: Vec<ShareTarget>,
    busy: bool,
    /// How far it has got, or why it didn't go (then true).
    said: Option<(String, bool)>,
    _subs: Vec<Subscription>,
}

impl Drop for ForwardForm {
    /// Closed while its files were being fetched: it doesn't go.
    fn drop(&mut self) {
        if self.busy {
            self.client.cancel_forward(&self.key);
        }
    }
}

impl ForwardForm {
    /// A chat clicked: in or out, up to core's most.
    pub fn toggle(&mut self, t: &ShareTarget, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let had = self.picked.len();
        self.picked.retain(|p| p.group != t.group);
        if self.picked.len() == had && had < MAX_CHATS {
            self.picked.push(t.clone());
        }
        self.said = None;
        cx.notify();
    }

    pub fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.picked.is_empty() {
            return;
        }
        let to: Vec<GroupId> = self.picked.iter().filter_map(|t| group_id(&t.group).ok()).collect();
        let (c, what, note, key) = (self.client.clone(), self.what.clone(), self.note.read(cx).value().to_string(), self.key.clone());
        let h = self.rt.spawn(async move { c.forward(&what, &to, &note, &key).await });
        (self.busy, self.said) = (true, None);
        cx.notify();
        let app = self.app.clone();
        cx.spawn_in(window, async move |this, cx| {
            let r = match h.await {
                Ok(r) => r.map_err(|e| moderation::error_text(&e)),
                Err(e) => Err(e.to_string()),
            };
            let _ = this.update_in(cx, |f, window, cx| {
                f.busy = false;
                match &r {
                    Ok(_) => window.close_dialog(cx),
                    Err(e) => f.said = Some((e.clone(), true)),
                }
                cx.notify();
            });
            // Sent as the picker was closing: said all the same.
            if let Ok(done) = r {
                let _ = app.update(cx, |a, cx| a.notify_done(done, cx));
            }
        })
        .detach();
    }

    fn row(&self, i: usize, chat: &ShareTarget, cx: &mut Context<Self>) -> AnyElement {
        let on = self.picked.iter().any(|p| p.group == chat.group);
        let face = match &chat.server {
            Some(_) => div().size(px(28.)).flex_none().flex().items_center().justify_center().child(tw::icon(channel_icons::of(&chat.kind, false), px(18.)).text_color(t::muted())),
            None => self.app.update(cx, |a, cx| a.chat_face(&chat.group, &chat.name, chat.note_to_self, 28., cx)).unwrap_or_else(|_| dm::avatar(&chat.group, &chat.name, 28.)),
        };
        let (picked, name) = (chat.clone(), chat.name.clone());
        // A server's channel says whose; Signal's own chats don't.
        people_picker::person_row(("forward-row", i), face, &chat.name, chat.server.as_ref().map(|_| chat.server_name.as_str()))
            .debug_selector(move || format!("forward-row-{name}"))
            .when(!on && self.picked.len() >= MAX_CHATS, |d| d.opacity(0.5))
            .child(people_picker::tick(on))
            .on_click(cx.listener(move |f, _, _, cx| f.toggle(&picked, cx)))
            .into_any_element()
    }

    #[allow(dead_code)]
    pub fn debug_said(&self) -> Option<&str> {
        self.said.as_ref().map(|s| s.0.as_str())
    }

    #[allow(dead_code)]
    pub fn debug_shown(&self, cx: &App) -> Vec<ShareTarget> {
        matching(&self.targets, &self.search.read(cx).value())
    }
}

impl Render for ForwardForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = matching(&self.targets, &self.search.read(cx).value());
        let rows = shown.iter().enumerate().map(|(i, chat)| self.row(i, chat, cx)).collect();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(people_picker::picker("forward-list", &self.search, rows, shown.is_empty().then(|| NOBODY.text())))
            .child(div().debug_selector(|| "forward-note".into()).child(Input::new(&self.note)))
            .children(self.said.clone().map(|(text, bad)| div().text_sm().text_color(if bad { t::danger() } else { t::muted() }).words(text)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pt_1()
                    .child(div().flex_1().min_w(px(0.)).text_sm().text_color(t::muted()).words(picked_line(self.picked.len())))
                    .child(
                        div().debug_selector(|| "forward-send".into()).child(
                            Button::new("forward-send")
                                .primary()
                                .label(WORDS.send.text())
                                .disabled(self.busy || self.picked.is_empty())
                                .on_click(cx.listener(|f, _, w, cx| f.send(w, cx))),
                        ),
                    ),
            )
    }
}
