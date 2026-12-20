//! Discord's threads: a chip under a message that has one, "Create Thread"
//! in a message's hover bar, the channel header's Threads list, and the
//! thread itself in a panel on the right with its own composer. Thread
//! messages are Signal replies to the root (or to each other); core keeps
//! them out of the channel.

use super::*;
use crate::forms::input;
use gpui_kit::component::button::*;
use gpui_kit::component::{Sizable as _, WindowExt as _};

pub(super) struct OpenThread {
    pub id: String,
    pub server: ServerId,
    pub group: String,
    pub view: Option<ThreadView>,
    /// The root first, then the thread oldest first.
    pub messages: Vec<MessageView>,
    pub composer: Entity<InputState>,
    /// Replying to a message in the thread (else the root).
    pub reply: Option<(MessageRef, String)>,
    pub scroll: ScrollHandle,
    /// Files waiting above its composer (pasted, see app/paste.rs).
    pub files: Vec<PendingFile>,
}

impl GuildApp {
    pub(super) fn open_thread(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(server) = self.server_id() else { return };
        let Some(group) = self.selected_group.clone() else { return };
        if self.thread.as_ref().is_some_and(|t| t.id == id) {
            return;
        }
        self.client.note_visit(&id);
        let composer = cx.new(|cx| InputState::new(window, cx).placeholder("Message the thread"));
        cx.subscribe_in(&composer, window, |this: &mut Self, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { shift: false, .. } = ev {
                this.send_in_thread(window, cx);
            }
        })
        .detach();
        composer.update(cx, |s, cx| s.focus(window, cx));
        self.thread = Some(OpenThread { id, server, group, view: None, messages: vec![], composer, reply: None, scroll: ScrollHandle::new(), files: vec![] });
        self.threads_open = false;
        self.search = None;
        self.reload_thread();
        if let Some(t) = &self.thread {
            t.scroll.scroll_to_bottom();
            let name = t.view.as_ref().map(|v| v.name.clone()).unwrap_or_default();
            t.composer.update(cx, |s, cx| s.set_placeholder(format!("Message {name}"), window, cx));
        }
        self.note_visit();
        cx.notify();
    }

    pub(super) fn close_thread(&mut self, cx: &mut Context<Self>) {
        self.thread = None;
        // Back in the channel, without having gone anywhere (history.rs).
        if let Some(p) = self.place() {
            self.nav.history.replace(p);
        }
        cx.notify();
    }

    /// Read the open thread again; close it if it's gone.
    pub(super) fn reload_thread(&mut self) {
        let Some(t) = self.thread.as_mut() else { return };
        let Ok(g) = group_id(&t.group) else { return };
        t.view = self.client.threads(&g).into_iter().find(|v| v.id == t.id);
        if t.view.is_none() {
            self.thread = None;
            return;
        }
        let before = t.messages.len();
        t.messages = self.client.thread_messages(&t.server, &t.id);
        if t.messages.len() != before {
            t.scroll.scroll_to_bottom();
        }
    }

    fn send_in_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.thread.as_mut() else { return };
        let text = rich::content_to_source(&t.composer.read(cx).content());
        if text.trim().is_empty() && t.files.is_empty() {
            return;
        }
        let files = std::mem::take(&mut t.files);
        t.composer.update(cx, |s, cx| s.set_value("", window, cx));
        let (server, id, reply) = (t.server.clone(), t.id.clone(), t.reply.take().map(|r| r.0));
        let restore = screening::Restore { input: t.composer.clone(), text: text.clone(), files: files.clone() };
        let (group, thread) = (t.group.clone(), Some(t.id.clone()));
        if files.is_empty() {
            // Shows at once; a failure stays in the thread to retry (app/sending.rs).
            self.run_send(window, cx, group, thread, restore, move |c| async move { c.start_in_thread(&server, &id, &text, reply.as_ref()).await });
        } else {
            // As the channel's: the text is the first file's caption, and
            // that one carries the reply; each goes in the thread.
            self.run_send(window, cx, group, thread, restore, move |c| async move {
                for (i, f) in files.into_iter().enumerate() {
                    let path = f.path.to_string_lossy().into_owned();
                    let (caption, reply) = if i == 0 { (text.as_str(), reply.as_ref()) } else { ("", None) };
                    c.start_attachment_in_thread(&server, &id, &path, caption, reply).await?;
                }
                Ok::<_, guild_core::ClientError>(())
            });
        }
        cx.notify();
    }

    /// The screenshots' typing in the open thread's composer.
    #[allow(dead_code)]
    pub fn debug_send_in_thread(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.thread.as_ref() else { return };
        let content = self.source_to_content(text);
        t.composer.clone().update(cx, |s, cx| s.set_value(content, window, cx));
        self.send_in_thread(window, cx);
    }

    /// Ask for a name, start the thread, open it.
    pub(super) fn prompt_create_thread(&mut self, root: MessageRef, suggestion: String, window: &mut Window, cx: &mut Context<Self>) {
        let app = cx.entity();
        prompt_name(window, cx, "Create Thread", "Give the thread a name. Replies in it stay out of the channel, like Discord.", suggestion, "Create Thread", move |name, w, cx| {
            let root = root.clone();
            app.update(cx, |a, cx| {
                let c = a.client.clone();
                let h = a.rt.spawn(async move { c.create_thread(&root, &name).await });
                cx.spawn_in(w, async move |this, cx| {
                    let res = h.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| moderation::error_text(&e)));
                    let _ = this.update_in(cx, |a, w, cx| match res {
                        Ok(id) => {
                            a.reload_messages();
                            a.open_thread(id, w, cx)
                        }
                        Err(e) => a.notify_error(e, cx),
                    });
                })
                .detach();
            });
        });
    }

    /// Under a root message: "Picnic · 3 messages".
    pub(super) fn render_thread_chip(&mut self, ix: usize, tv: &ThreadView, cx: &mut Context<Self>) -> AnyElement {
        let id = tv.id.clone();
        let count = match tv.count {
            0 => "No messages yet".to_string(),
            1 => "1 message".to_string(),
            n => format!("{n} messages"),
        };
        div()
            .id(("thread-chip", ix))
            .mt_1()
            .max_w(px(432.))
            .px_3()
            .py_2()
            .rounded(px(6.))
            .bg(t::sidebar())
            .border_1()
            .border_color(t::border())
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .hover(|s| s.border_color(t::faint()))
            .child(tw::icon("messages-square", px(16.)).text_color(t::muted()))
            .child(div().min_w(px(0.)).font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(tw::line(&tv.name, px(16.))))
            .child(div().text_sm().text_color(t::link()).child(SharedString::from(count)))
            .when(tv.count > 0, |d| d.child(div().text_xs().text_color(t::faint()).child(SharedString::from(crate::local_time::when_label(tv.last_at)))))
            .when(tv.archived, |d| d.child(div().px_1().rounded(px(3.)).bg(t::hover_strong()).text_xs().text_color(t::muted()).child("Archived")))
            .child(tw::icon("chevron-right", px(14.)).text_color(t::faint()))
            .on_click(cx.listener(move |this, _, w, cx| this.open_thread(id.clone(), w, cx)))
            .into_any_element()
    }

    /// The channel header's Threads button.
    pub(super) fn render_threads_button(&mut self, ch: &ChannelView, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.selected_server == HOME || ch.kind == "group" || ch.kind == "dm" {
            return None;
        }
        let open = self.threads_open;
        Some(
            Self::icon_btn("threads-btn", "messages-square", "Threads", false)
                .when(open, |d| d.bg(t::hover_strong()))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.threads_open = !this.threads_open;
                    this.pins_open = false;
                    this.nav.inbox = None;
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    pub(super) fn render_threads_list(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.threads_open {
            return None;
        }
        let g = self.selected_gid()?;
        let threads = self.client.threads(&g);
        let mut list = div().id("threads-list").max_h(px(480.)).overflow_y_scroll().p_2().flex().flex_col().gap_1();
        if threads.is_empty() {
            list = list.child(
                div()
                    .py_8()
                    .px_6()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .child(div().size(px(64.)).rounded_full().bg(t::chat()).flex().items_center().justify_center().child(tw::icon("messages-square", px(32.)).text_color(t::faint())))
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child("There are no threads."))
                    .child(div().text_center().text_sm().text_color(t::muted()).child("Hover a message and pick Create Thread to keep a side conversation out of the channel.")),
            );
        }
        for (i, tv) in threads.iter().enumerate() {
            let id = tv.id.clone();
            let count = match tv.count {
                1 => "1 message".to_string(),
                n => format!("{n} messages"),
            };
            list = list.child(
                div()
                    .id(("thread-row", i))
                    .px_3()
                    .py_2()
                    .rounded(px(6.))
                    .bg(t::chat())
                    .flex()
                    .items_center()
                    .gap_3()
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .when(tv.archived, |d| d.opacity(0.7))
                    .child(tw::icon(if tv.archived { "archive" } else { "messages-square" }, px(20.)).text_color(t::muted()))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(tw::line(&tv.name, px(16.))))
                            .child(div().text_xs().text_color(t::muted()).child(tw::line(
                                &format!("{count} · {} · started by {}", crate::local_time::when_label(tv.last_at), tv.created_by_name),
                                px(14.),
                            ))),
                    )
                    .when(tv.archived, |d| d.child(div().px_1().rounded(px(3.)).bg(t::hover_strong()).text_xs().text_color(t::muted()).child("Archived")))
                    .on_click(cx.listener(move |this, _, w, cx| this.open_thread(id.clone(), w, cx))),
            );
        }
        Some(
            div()
                .id("threads")
                .absolute()
                .top(px(52.))
                .right(px(16.))
                .w(px(440.))
                .rounded(px(8.))
                .bg(t::sidebar())
                .border_1()
                .border_color(t::border())
                .shadow_lg()
                .flex()
                .flex_col()
                .occlude()
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.threads_open = false;
                    cx.notify();
                }))
                .child(
                    div()
                        .h(px(48.))
                        .px_4()
                        .flex()
                        .items_center()
                        .gap_2()
                        .bg(t::rail())
                        .rounded_t(px(8.))
                        .child(tw::icon("messages-square", px(20.)).text_color(t::muted()))
                        .child(div().flex_1().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child("Threads"))
                        .child(div().text_xs().text_color(t::muted()).child(SharedString::from(match threads.len() {
                            0 => String::new(),
                            1 => "1 thread".into(),
                            n => format!("{n} threads"),
                        }))),
                )
                .child(list)
                .into_any_element(),
        )
    }

    /// The thread on the right: its root, its messages, its composer.
    pub(super) fn render_thread_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (view, messages, composer, reply, scroll, server) = {
            let t = self.thread.as_ref()?;
            (t.view.clone()?, t.messages.clone(), t.composer.clone(), t.reply.clone(), t.scroll.clone(), t.server.clone())
        };
        let view_group = self.thread.as_ref().map(|t| t.group.clone()).unwrap_or_default();
        let root = messages.first().and_then(|m| self.message_ref(m));
        let chan_name = self.current_channel().map(|c| c.name.clone()).unwrap_or_default();
        let can_send = self.current_channel().map(|c| c.can_send).unwrap_or(false);
        let manage = view.can_manage;

        // Messages, with the root's quote hidden (every one quotes it).
        self.in_thread = root.clone();
        let mut list = div().id("thread-msgs").flex_1().overflow_y_scroll().track_scroll(&scroll).flex().flex_col().pb_4();
        for (i, m) in messages.iter().enumerate() {
            // Core groups, as in a channel (DESIGN.md, The message view).
            list = list.child(self.render_message(200_000 + i, m, m.grouped, cx));
            if i == 0 {
                list = list.child(
                    div()
                        .mx_4()
                        .mt_3()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t::muted())
                        .child(SharedString::from(match view.count {
                            0 => "No replies yet".to_string(),
                            1 => "1 message".to_string(),
                            n => format!("{n} messages"),
                        }))
                        .child(div().flex_1().h(px(1.)).bg(t::hover_strong())),
                );
            }
        }
        self.in_thread = None;

        let (s1, i1, n1) = (server.clone(), view.id.clone(), view.name.clone());
        let (s2, i2, archived) = (server.clone(), view.id.clone(), view.archived);
        let (s3, i3, n3) = (server.clone(), view.id.clone(), view.name.clone());
        let tools = manage.then(|| {
            div()
                .flex()
                .gap_1()
                .child(Self::icon_btn("thread-rename", "pencil", "Rename Thread", false).on_click(cx.listener(move |_, _, w, cx| {
                    let (app, sid, id) = (cx.entity(), s1.clone(), i1.clone());
                    prompt_name(w, cx, "Rename Thread", "", n1.clone(), "Save", move |name, _, cx| {
                        let (sid, id) = (sid.clone(), id.clone());
                        app.update(cx, |a, cx| a.run(cx, move |c| async move { c.edit_thread(&sid, &id, Some(name), None).await }));
                    });
                })))
                .child(
                    Self::icon_btn("thread-archive", if archived { "archive-restore" } else { "archive" }, if archived { "Unarchive Thread" } else { "Archive Thread" }, false).on_click(cx.listener(move |this, _, _, cx| {
                        let (sid, id) = (s2.clone(), i2.clone());
                        this.run(cx, move |c| async move { c.edit_thread(&sid, &id, None, Some(!archived)).await });
                    })),
                )
                .child(Self::icon_btn("thread-delete", "trash", "Delete Thread", true).on_click(cx.listener(move |_, _, w, cx| {
                    let (app, sid, id) = (cx.entity(), s3.clone(), i3.clone());
                    forms::confirm(w, cx, "Delete Thread", format!("Delete {}? Its messages stay in the channel as plain replies.", n3), None, "Delete Thread", move |_, cx| {
                        let (sid, id) = (sid.clone(), id.clone());
                        app.update(cx, |a, cx| a.run(cx, move |c| async move { c.delete_thread(&sid, &id).await }));
                    });
                })))
        });
        let header = div()
            .h(px(48.))
            .flex_none()
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(t::border())
            .child(tw::icon("messages-square", px(20.)).text_color(t::muted()))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(div().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(tw::line(&view.name, px(16.))))
                    .child(div().text_xs().text_color(t::faint()).child(tw::line(&format!("#{chan_name}{}", if view.archived { " · archived" } else { "" }), px(14.)))),
            )
            .children(tools)
            .child(Self::icon_btn("thread-close", "x", "Close", false).on_click(cx.listener(|this, _, _, cx| this.close_thread(cx))));

        // A forum post's tags, and retagging for whoever manages it.
        let in_forum = self.current_channel().is_some_and(|c| matches!(c.kind.as_str(), "forum" | "media"));
        let tags_row = (in_forum && (!view.tags.is_empty() || manage)).then(|| {
            let (id, current) = (view.id.clone(), view.tags.clone());
            div()
                .px_4()
                .py_2()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_1()
                .border_b_1()
                .border_color(t::border())
                .children(view.tags.iter().map(|tag| div().px_1p5().py_0p5().rounded(px(10.)).bg(t::hover_strong()).text_xs().text_color(t::text()).child(tw::line(tag, px(14.)))))
                .when(manage, |d| {
                    d.child(
                        div()
                            .id("post-tags")
                            .flex()
                            .items_center()
                            .gap_1()
                            .px_1p5()
                            .text_xs()
                            .text_color(t::link())
                            .cursor_pointer()
                            .hover(|s| s.underline())
                            .child(tw::icon("tag", px(12.)).text_color(t::link()))
                            .child(if view.tags.is_empty() { "Add Tags" } else { "Edit Tags" })
                            .on_click(cx.listener(move |this, _, w, cx| this.open_post_tags(id.clone(), current.clone(), w, cx))),
                    )
                })
        });
        let timed_out = self.my_timeout();
        let automod_note = self.render_automod_note(&view_group, Some(&view.id), cx);
        let files = self.render_pending_files(paste::Stage::Thread, cx);
        let composer_el: AnyElement = if view.archived {
            let (sid, id) = (server.clone(), view.id.clone());
            div()
                .rounded(px(8.))
                .bg(t::sidebar())
                .border_1()
                .border_color(t::border())
                .px_4()
                .py_3()
                .flex()
                .items_center()
                .gap_3()
                .child(tw::icon("archive", px(18.)).text_color(t::muted()))
                .child(div().flex_1().min_w(px(0.)).text_sm().text_color(t::muted()).child("This thread is archived. It's read-only until someone who manages it unarchives it."))
                .when(manage, |d| {
                    d.child(Button::new("unarchive").small().primary().label("Unarchive").on_click(cx.listener(move |this, _, _, cx| {
                        let (sid, id) = (sid.clone(), id.clone());
                        this.run(cx, move |c| async move { c.edit_thread(&sid, &id, None, Some(false)).await });
                    })))
                })
                .into_any_element()
        } else if view.sending.is_some() {
            // A new post of ours not yet sent: nobody else has it to reply to.
            let wait = if view.sending.as_ref().is_some_and(|s| s.posted) { "Replies open once the post's thread is made." } else { "Replies open once the post has been sent." };
            div().rounded(px(8.)).bg(t::input_bg()).px_4().py_3().text_sm().text_color(t::faint()).child(wait).into_any_element()
        } else if let Some(until) = timed_out {
            div().rounded(px(8.)).bg(t::input_bg()).px_4().py_3().text_color(t::faint()).child(SharedString::from(format!("You're timed out until {}.", crate::local_time::when_label(until)))).into_any_element()
        } else if self.must_agree() {
            div()
                .rounded(px(8.))
                .bg(t::input_bg())
                .px_4()
                .py_3()
                .flex()
                .items_center()
                .gap_3()
                .child(div().flex_1().text_sm().text_color(t::muted()).child("Agree to the server's rules to reply."))
                .child(Button::new("thread-rules").small().primary().label("Read Rules").on_click(cx.listener(|this, _, w, cx| this.open_rules(w, cx))))
                .into_any_element()
        } else if !can_send {
            div().rounded(px(8.)).bg(t::input_bg()).px_4().py_3().text_color(t::faint()).child("You don't have permission to send messages here.").into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .when_some(reply, |d, (_, who)| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px_3()
                            .py_1p5()
                            .rounded_t(px(8.))
                            .bg(t::sidebar())
                            .text_xs()
                            .text_color(t::muted())
                            .child(SharedString::from(format!("Replying to {who}")))
                            .child(div().id("thread-cancel-reply").px_1().cursor_pointer().child("✕").on_click(cx.listener(|this, _, _, cx| {
                                if let Some(t) = this.thread.as_mut() {
                                    t.reply = None;
                                }
                                cx.notify();
                            }))),
                    )
                })
                // Pasted files and pictures wait above it, as in the channel.
                .child(div().rounded(px(8.)).bg(t::input_bg()).children(files).child(div().debug_selector(|| "thread-composer".into()).px_3().py_2().child(mention_input(&composer).on_paste({
                    let me = cx.entity().downgrade();
                    move |item, _, cx| me.update(cx, |a, cx| a.paste_from_clipboard(paste::Stage::Thread, item, cx)).unwrap_or(false)
                }))))
                .into_any_element()
        };
        Some(
            div()
                .id("thread-panel")
                .w(px(440.))
                .flex_none()
                .h_full()
                .flex()
                .flex_col()
                .bg(t::chat())
                .border_l_1()
                .border_color(t::border())
                .child(header)
                .children(tags_row)
                .child(list)
                .child(div().px_3().pb_4().pt_1().children(automod_note).child(composer_el))
                .into_any_element(),
        )
    }
}

/// A one-field dialog for a name.
fn prompt_name(window: &mut Window, cx: &mut App, title: &'static str, note: &'static str, initial: String, ok: &'static str, on_ok: impl Fn(String, &mut Window, &mut App) + 'static) {
    let field = input(window, cx, "Thread name", &initial);
    field.update(cx, |s, cx| s.focus(window, cx));
    let on_ok = std::rc::Rc::new(on_ok);
    window.open_dialog(cx, move |d, _, _| {
        let (f2, ok2) = (field.clone(), on_ok.clone());
        d.title(title)
            .w(px(440.))
            .when(!note.is_empty(), |d| d.child(div().pb_2().text_sm().text_color(t::muted()).child(note)))
            .child(Input::new(&field))
            .footer(
                div().flex().justify_end().gap_2().pt_3().child(Button::new("prompt-cancel").ghost().label("Cancel").on_click(|_, w, cx| w.close_dialog(cx))).child(
                    Button::new("prompt-ok").primary().label(ok).on_click(move |_, w, cx| {
                        let name = crate::forms::value(&f2, cx);
                        if name.is_empty() {
                            return;
                        }
                        w.close_dialog(cx);
                        ok2(name, w, cx);
                    }),
                ),
            )
    });
}
