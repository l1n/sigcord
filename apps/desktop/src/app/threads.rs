//! Discord's threads: a chip under a message that has one, "Create Thread"
//! in a message's hover bar, the channel header's Threads list, and the
//! thread itself in a panel on the right with its own composer. Thread
//! messages are Signal replies to the root (or to each other); core keeps
//! them out of the channel.

use super::*;
use guild_core::thread_words;
use gpui_kit::component::button::*;
use gpui_kit::component::{Sizable as _, WindowExt as _};
use guild_core::chat_pages::posts;

pub(super) struct OpenThread {
    pub id: String,
    pub server: ServerId,
    pub group: String,
    pub view: Option<ThreadView>,
    /// The root first, then the thread oldest first.
    pub messages: rows::Shared,
    pub composer: Entity<MessageBox>,
    /// Replying to a message in the thread (else the root).
    pub reply: Option<(MessageRef, String)>,
    pub scroll: rows::Scroll,
    /// The message a jump went to, kept at the top (hold.rs).
    pub hold: hold::Hold,
    /// The reader's place, scrolled up (place.rs).
    pub place: place::Place,
    /// Files waiting above its composer (pasted, see app/paste.rs).
    pub files: Vec<PendingFile>,
}

impl GuildApp {
    pub(super) fn open_thread(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(server) = self.server_id() else { return };
        let Some(group) = self.selected_group.clone() else { return };
        self.show_channels(false, cx);
        if self.thread.as_ref().is_some_and(|t| t.id == id) {
            return;
        }
        self.client.note_visit(&id);
        self.leave_thread();
        let (composer, files) = match self.thread_box(&id) {
            Some(kept) => kept,
            None => (self.new_thread_box(window, cx), vec![]),
        };
        composer.update(cx, |s, cx| s.focus(window, cx));
        self.close_lists();
        self.composer_picker = None;
        self.thread = Some(OpenThread { id, server, group, view: None, messages: Default::default(), composer, reply: None, scroll: Default::default(), hold: Default::default(), place: Default::default(), files });
        self.threads_open = false;
        self.search = None;
        self.reload_thread();
        if let Some(t) = &self.thread {
            t.scroll.scroll_to_bottom();
        }
        self.note_visit();
        cx.notify();
    }

    fn new_thread_box(&self, window: &mut Window, cx: &mut Context<Self>) -> Entity<MessageBox> {
        // Its placeholder is core's, once its view is in (placeholders.rs).
        let composer = message_box::new("", window, cx);
        cx.subscribe_in(&composer, window, |this: &mut Self, input, ev: &InputEvent, window, cx| {
            match ev {
                ev if message_box::sends(input, ev, cx) => {
                    if !this.pick_in_list(&ListsIn::Thread, window, cx) {
                        this.send_in_thread(window, cx)
                    }
                }
                InputEvent::Change => {
                    this.update_lists(ListsIn::Thread, cx);
                    this.sendable_changed(paste::Stage::Thread, cx);
                }
                _ => {}
            }
        })
        .detach();
        composer
    }

    pub(super) fn close_thread(&mut self, cx: &mut Context<Self>) {
        self.leave_thread();
        self.close_lists();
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
            self.close_lists();
            return;
        }
        let last = |t: &OpenThread| t.messages.last().map(|m| (m.author.clone(), m.sent_at));
        let (at_bottom, before) = (at_newest(&t.scroll), last(t));
        t.messages = self.client.thread_messages(&t.server, &t.id).into();
        // As a chat's: scrolled up to read, another's doesn't take us down.
        let newest_changed = last(t) != before;
        if newest_changed && unread::follow(at_bottom, before.is_none(), newest_changed, t.messages.last().is_some_and(|m| m.is_me)) {
            t.scroll.scroll_to_bottom();
        }
        self.reload_scheduled();
    }

    pub(super) fn send_in_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.thread.as_ref() else { return };
        let text = rich::content_to_source(&t.composer.read(cx).content());
        if text.trim().is_empty() && t.files.is_empty() {
            return;
        }
        // The channel's slowmode holds a thread's send too, as in the
        // channel's composer: the text and the files stay (core refused
        // it after the box was cleared, and both were lost).
        let group = t.group.clone();
        if self.command_unfinished(&text, true, cx) || self.slowmode_holds(&group, cx) {
            return;
        }
        self.close_lists();
        let Some(t) = self.thread.as_mut() else { return };
        let Ok(gid) = group_id(&t.group) else { return };
        let seen = t.messages.last().map(Into::into);
        let files = std::mem::take(&mut t.files);
        t.composer.update(cx, |s, cx| s.set_value("", window, cx));
        let back = t.reply.take();
        let (server, id, reply) = (t.server.clone(), t.id.clone(), back.as_ref().map(|r| r.0.clone()));
        let restore = screening::Restore { input: t.composer.clone(), text: text.clone(), files: files.clone(), reply: None, thread_reply: back };
        let (group, thread) = (t.group.clone(), Some(t.id.clone()));
        if files.is_empty() && guild_core::typed_shortcut::runs(&text, reply.is_some()) {
            // A command, +:emoji: or s/old/new, for this thread (app/builtin_cmds.rs).
            let at = guild_core::client::TypedIn { group: gid, thread: Some((server, id)), seen };
            self.run_typed_command(window, cx, at, text, reply, false, Some(restore));
        } else if files.is_empty() {
            // Shows at once; a failure stays in the thread to retry (app/sending.rs).
            self.run_send(window, cx, group, thread, restore, move |c| async move { c.start_in_thread(&server, &id, &text, reply.as_ref()).await });
        } else {
            // As the channel's: the text is the first file's caption, and
            // that one carries the reply; each goes in the thread (core's
            // start_attachments_in_thread, the phone's too).
            let paths: Vec<String> = files.iter().map(|f| f.path.to_string_lossy().into_owned()).collect();
            let photos = downloads::picked_quality(&files);
            self.run_send(window, cx, group, thread, restore, move |c| async move { c.start_attachments_in_thread_at(&server, &id, &paths, &text, reply.as_ref(), photos).await });
        }
        cx.notify();
    }

    /// The screenshots' typing in the open thread's composer.
    #[allow(dead_code)]
    pub fn debug_send_in_thread(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.thread.as_ref() else { return };
        let content = self.source_to_content(text);
        message_box::put(&t.composer.clone(), content, window, cx);
        self.send_in_thread(window, cx);
    }

    /// Ask for a name, start the thread, open it.
    /// Create Thread on the message `root`, saying `body`: core's dialog,
    /// with the name it suggests.
    pub(super) fn prompt_create_thread(&mut self, root: MessageRef, body: &str, window: &mut Window, cx: &mut Context<Self>) {
        let app = cx.entity();
        prompt_name(window, cx, guild_core::thread_words::create_form(body), move |name, w, cx| {
            let root = root.clone();
            app.update(cx, |a, cx| {
                let c = a.client.clone();
                let h = a.rt.spawn(async move { c.create_thread(&root, &name).await });
                cx.spawn_in(w, async move |this, cx| {
                    let res = crate::outcome::of(h.await);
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
        let count = guild_core::thread_words::count_label(tv.count);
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
            // On one line where there's room; else what's after the name goes
            // under it, so longer words never leave the name as "…".
            .child(
                div()
                    .min_w(px(0.))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x_2()
                    .child(div().max_w_full().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(tw::line(&tv.name, px(16.))))
                    .child(div().text_sm().text_color(t::link()).child(SharedString::from(count.clone())))
                    .when(tv.count > 0, |d| d.child(div().text_xs().text_color(t::faint()).child(SharedString::from(crate::local_time::when_label(tv.last_at)))))
                    .when(tv.archived, |d| d.child(div().px_1().rounded(px(3.)).bg(t::hover_strong()).text_xs().text_color(t::muted()).child(posts::WORDS.archived.text()))),
            )
            .child(tw::icon("chevron-right", px(14.)).text_color(t::faint()))
            .says(guild_core::spoken::line([tv.name.clone(), count, if tv.archived { guild_core::forum_words::ARCHIVED.to_string() } else { String::new() }]))
            .on_click(cx.listener(move |this, _, w, cx| this.open_thread(id.clone(), w, cx)))
            // Developer Mode's ids, not the message's (copy_ids.rs).
            .on_mouse_down(MouseButton::Right, {
                let tv = tv.clone();
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    this.open_thread_menu(&tv, ev.position, cx);
                    cx.stop_propagation();
                })
            })
            .into_any_element()
    }

    /// The channel header's Threads button.
    pub(super) fn render_threads_button(&mut self, ch: &ChannelView, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.selected_server == HOME || ch.kind == "group" || ch.kind == "dm" {
            return None;
        }
        let open = self.threads_open;
        Some(
            Self::icon_btn("threads-btn", "messages-square", posts::WORDS.threads.text(), false)
                .debug_selector(|| "threads-btn".into())
                .when(open, |d| d.bg(t::hover_strong()))
                .on_click(cx.listener(|this, ev: &ClickEvent, _, cx| {
                    let closed = this.closed_by_press(ev);
                    this.threads_open = !this.threads_open && !closed;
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
        let mut list = div().id("threads-list").max_h(self.list_height(480., 116.)).overflow_y_scroll().p_2().flex().flex_col().gap_1();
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
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).words(thread_words::EMPTY_TITLE.text()))
                    .child(div().text_center().text_sm().text_color(t::muted()).words(thread_words::EMPTY_BODY.text())),
            );
        }
        // Core's parts, active then archived (the phone's too).
        let parts = thread_words::sections(&threads.iter().map(|t| t.archived).collect::<Vec<_>>());
        let heading = |title: String| div().px_1().pt_2().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(title);
        let mut order: Vec<(Option<String>, usize)> = Vec::new();
        for part in parts {
            for (k, i) in part.rows.into_iter().enumerate() {
                order.push(((k == 0).then(|| part.title.clone()), i));
            }
        }
        for (title, i) in order {
            let tv = &threads[i];
            if let Some(title) = title {
                list = list.child(heading(title));
            }
            let id = tv.id.clone();
            // Core's line, the phone's too.
            let line = guild_core::thread_words::list_line(tv.count, Some(crate::local_time::local(tv.last_at)), crate::local_time::local(crate::local_time::now_ms()), crate::local_time::clock24(), &tv.created_by_name);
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
                            .child(div().text_xs().text_color(t::muted()).child(tw::line(&line, px(14.)))),
                    )
                    .when(tv.archived, |d| d.child(div().px_1().rounded(px(3.)).bg(t::hover_strong()).text_xs().text_color(t::muted()).child(guild_core::forum_words::ARCHIVED.text())))
                    .says(guild_core::spoken::line([tv.name.clone(), line.clone()]))
                    .on_click(cx.listener(move |this, _, w, cx| this.open_thread(id.clone(), w, cx)))
                    .on_mouse_down(MouseButton::Right, {
                        let tv = tv.clone();
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| this.open_thread_menu(&tv, ev.position, cx))
                    }),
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
                .closes(cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                    this.threads_open = false;
                    this.closing_press = Some(ev.position);
                    cx.notify();
                }))
                .aria_label(thread_words::THREADS.text())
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
                        .child(div().flex_1().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words(thread_words::THREADS.text())),
                )
                .child(list)
                .into_any_element(),
        )
    }

    /// The thread on the right: its root, its messages, its composer.
    pub(super) fn render_thread_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (view, messages, composer, reply, scroll, server) = {
            let t = self.thread.as_ref()?;
            (t.view.clone()?, t.messages.clone(), t.composer.clone(), t.reply.clone(), t.scroll.clone(), t.server.clone())
        };
        let view_group = self.thread.as_ref().map(|t| t.group.clone()).unwrap_or_default();
        let root = messages.first().and_then(|m| self.message_ref(m));
        let chan_name = self.current_channel().map(|c| c.name.clone()).unwrap_or_default();
        let can_send = self.current_channel().map(|c| c.can_send).unwrap_or(false);
        let refusal = self.current_channel().and_then(|c| c.send_refusal.clone()).unwrap_or_else(|| guild_core::ClientError::NoSend.user_text(0));
        let manage = view.can_manage;

        // Messages, with the root's quote hidden (every one quotes it).
        self.in_thread = root.clone();
        let hold = self.thread.as_ref().map(|t| t.hold.clone()).unwrap_or_default();
        hold.keep(&scroll, |author, at| messages.iter().position(|m| m.sent_at == at && m.author == author).map(unread::thread_item));
        let place = self.thread.as_ref().map(|t| t.place.clone()).unwrap_or_default();
        place.note(&scroll, at_newest(&scroll), hold.held());
        let others = if messages.is_empty() { vec![] } else { vec![(1, rows::COUNT)] };
        scroll.hold(&messages, others);
        let keep = self.kept_rows(&messages, true, unread::thread_item);
        let read = window.is_a11y_active();
        let mut list = div().id("thread-msgs").flex_1().overflow_y_scroll().track_scroll(scroll.handle()).flex().flex_col().pb_4();
        for run in place.runs(&scroll, keep, None, window) {
            match run {
                rows::Run::Made(rows) => {
                    for row in rows {
                        let el = match scroll.message(row) {
                            // Core groups, as in a channel (DESIGN.md, The message view).
                            Some(i) => self.render_row(200_000 + i, &messages[i], messages[i].grouped, cx),
                            None => div()
                                .mx_4()
                                .mt_3()
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t::muted())
                                // Core's line, the phone's too.
                                .child(div().min_w(px(0.)).words(thread_words::panel_line(view.count)))
                                .child(div().flex_1().h(px(1.)).bg(t::hover_strong()))
                                .into_any_element(),
                        };
                        list = list.child(scroll.made(row, el));
                    }
                }
                rows::Run::Not(rows) if read => {
                    for row in rows {
                        let i = unread::thread_message(row);
                        list = list.child(scroll.stands_in(row, |lead, high| self.message_stand_in(200_000 + i, &messages[i], lead, high, cx)));
                    }
                }
                rows::Run::Not(rows) => list = list.child(scroll.empty(rows)),
            }
        }
        self.see_held(&messages, &scroll, cx);
        self.in_thread = None;

        let (s1, i1, n1) = (server.clone(), view.id.clone(), view.name.clone());
        let (s2, i2, archived) = (server.clone(), view.id.clone(), view.archived);
        let (s3, i3, n3) = (server.clone(), view.id.clone(), view.name.clone());
        let tools = manage.then(|| {
            div()
                .flex()
                .gap_1()
                .child(Self::icon_btn("thread-rename", "pencil", thread_words::RENAME.text(), false).on_click(cx.listener(move |_, _, w, cx| {
                    let (app, sid, id) = (cx.entity(), s1.clone(), i1.clone());
                    prompt_name(w, cx, guild_core::thread_words::rename_form(&n1), move |name, _, cx| {
                        let (sid, id) = (sid.clone(), id.clone());
                        app.update(cx, |a, cx| a.run(cx, move |c| async move { c.edit_thread(&sid, &id, Some(name), None).await }));
                    });
                })))
                .child(
                    Self::icon_btn("thread-archive", if archived { "archive-restore" } else { "archive" }, if archived { thread_words::UNARCHIVE.text() } else { thread_words::ARCHIVE.text() }, false).on_click(cx.listener(move |this, _, _, cx| {
                        let (sid, id) = (s2.clone(), i2.clone());
                        this.run(cx, move |c| async move { c.edit_thread(&sid, &id, None, Some(!archived)).await });
                    })),
                )
                .child(Self::icon_btn("thread-delete", "trash", thread_words::DELETE.text(), true).on_click(cx.listener(move |_, _, w, cx| {
                    let (app, sid, id) = (cx.entity(), s3.clone(), i3.clone());
                    // Core's question, the phone's too.
                    forms::confirm_asked(w, cx, guild_core::asks::delete_thread_confirm(&n3), None, move |_, cx| {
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
                    .child(div().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words_line(&view.name, px(16.)))
                    .child(div().text_xs().text_color(t::faint()).words_line(&posts::under_thread(&chan_name, view.archived), px(14.))),
            )
            .child(self.chat_media_button("thread-media-btn", Some(view.id.clone()), cx))
            .children(tools)
            .child(Self::icon_btn("thread-close", "x", guild_core::button_words::CLOSE.text(), false).on_click(cx.listener(|this, _, _, cx| this.close_thread(cx))));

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
                .children(view.tags.iter().map(|tag| div().px_1p5().py_0p5().rounded(px(10.)).bg(t::hover_strong()).text_xs().text_color(t::text()).words_line(tag, px(14.))))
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
                            .child(if view.tags.is_empty() { thread_words::ADD_TAGS.text() } else { thread_words::EDIT_TAGS.text() })
                            .says(if view.tags.is_empty() { thread_words::ADD_TAGS.text() } else { thread_words::EDIT_TAGS.text() })
                            .on_click(cx.listener(move |this, _, w, cx| this.open_post_tags(id.clone(), current.clone(), w, cx))),
                    )
                })
        });
        let timed_out = self.my_timeout();
        let automod_note = self.render_automod_note(&view_group, Some(&view.id), cx);
        // The channel's slowmode holds the thread's send too: its note
        // under this box as under the channel's (the phone's thread too).
        let slow_note = if view.archived || timed_out.is_some() {
            None
        } else {
            let ch = self.tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.group == view_group).cloned();
            ch.and_then(|ch| self.render_slowmode_note(&ch)).map(|n| div().pt_1().flex().justify_end().text_xs().text_color(t::muted()).child(n))
        };
        let files = self.render_pending_files(paste::Stage::Thread, cx);
        // A voice message recorded or reviewed here takes the box's place (voice_rec.rs).
        let voice_bar = self.render_voice_bar(paste::Stage::Thread, cx);
        let recording = voice_bar.is_some();
        let mic = match self.render_send_tool(paste::Stage::Thread, cx) {
            Some(send) => send,
            None => self.render_mic_tool(paste::Stage::Thread, cx),
        };
        let attach = self.render_attach_tool(paste::Stage::Thread, cx);
        let scheduled_bar = self.render_scheduled_bar(paste::Stage::Thread, cx);
        // Core's gate (archived, a post of ours not yet sent, the rules not
        // agreed to), the phone's too; then a timeout, then the channel's
        // own refusal.
        let gate = thread_words::gate(view.archived, view.sending.as_ref().map(|s| s.posted), self.must_agree(), manage);
        let open = gate.is_none() && timed_out.is_none() && can_send;
        // One over the box at a time, a list before a panel, as in the channel.
        let lists = if open { self.render_lists(&ListsIn::Thread, cx) } else { None };
        let picker = if open && lists.is_none() { self.render_composer_picker(paste::Stage::Thread, cx) } else { None };
        let tools = self.render_pick_tools(paste::Stage::Thread, cx);
        let composer_el: AnyElement = if let Some(gate) = gate {
            let (sid, id) = (server.clone(), view.id.clone());
            let button = gate.action.map(|a| {
                let rules = a.id == "rules";
                Button::new(if rules { "thread-rules" } else { "unarchive" }).small().primary().label(a.label).on_click(cx.listener(move |this, _, w, cx| {
                    if rules {
                        return this.open_rules(w, cx);
                    }
                    let (sid, id) = (sid.clone(), id.clone());
                    this.run(cx, move |c| async move { c.edit_thread(&sid, &id, None, Some(false)).await });
                }))
            });
            let said = gate.text.clone();
            div()
                .id("thread-gate")
                .debug_selector(move || format!("thread-gate-{said}"))
                .rounded(px(8.))
                .bg(if view.archived { t::sidebar() } else { t::input_bg() })
                .when(view.archived, |d| d.border_1().border_color(t::border()))
                .px_4()
                .py_3()
                .flex()
                .items_center()
                .gap_3()
                .when(view.archived, |d| d.child(tw::icon("archive", px(18.)).text_color(t::muted())))
                .child(div().flex_1().min_w(px(0.)).text_sm().text_color(t::muted()).words(gate.text))
                .children(button)
                .into_any_element()
        } else if let Some(until) = timed_out {
            // Core's gate, as in place of the channel's composer (the phone's thread too).
            self.timeout_gate_el(until)
        } else if !can_send {
            div().rounded(px(8.)).bg(t::input_bg()).px_4().py_3().text_color(t::faint()).words(refusal).into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .when_some(reply, |d, (to, who)| {
                    let tag = self.thread.as_ref().and_then(|t| name_tag::of_target(&t.messages, &to));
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
                            .child(div().min_w(px(0.)).flex().items_center().gap_1().children(name_tag::of_replied(tag)).child(div().min_w(px(0.)).words(guild_core::chat_pages::composer::replying(&who).plain())))
                            .child(div().id("thread-cancel-reply").px_1().rounded(px(4.)).cursor_pointer().hover(|s| s.bg(t::hover_strong())).child(tw::icon("x", px(14.)).text_color(t::muted())).says(guild_core::spoken::words().cancel_reply.text()).on_click(cx.listener(|this, _, _, cx| {
                                if let Some(t) = this.thread.as_mut() {
                                    t.reply = None;
                                }
                                cx.notify();
                            }))),
                    )
                })
                // Pasted files and pictures wait above it, as in the channel.
                .child(div().rounded(px(8.)).bg(t::input_bg()).children(files).children(voice_bar).child(div().debug_selector(|| "thread-composer".into()).flex().when(recording, |d| d.hidden()).items_start().gap_1().px_2().py_1().child(attach).child(self.with_list_keys(div().flex_1().min_w(px(0.)), ListsIn::Thread, cx).child(message_box::frame(message_box::draw(&composer).on_paste({
                    let me = cx.entity().downgrade();
                    move |item, _, cx| me.update(cx, |a, cx| a.paste_from_clipboard(paste::Stage::Thread, item, cx)).unwrap_or(false)
                })))).children(tools).child(mic)))
                .into_any_element()
        };
        Some(
            div()
                .id("thread-panel")
                .w(self.side_width(narrow::Side::Thread))
                .flex_none()
                .h_full()
                .flex()
                .flex_col()
                .bg(t::chat())
                .border_l_1()
                .border_color(t::border())
                .child(header)
                .children(tags_row)
                .child(place.list(&scroll, list))
                .child(hold.after(&scroll))
                .child(div().relative().px_3().pb_4().pt_1().children(lists.map(|l| div().occlude().absolute().bottom(relative(1.)).left(px(12.)).right(px(12.)).child(l))).children(picker).children(automod_note).children(scheduled_bar).child(composer_el).children(slow_note))
                .into_any_element(),
        )
    }
}

/// A one-field dialog for a name.
fn prompt_name(window: &mut Window, cx: &mut App, form: guild_core::thread_words::NameForm, on_ok: impl Fn(String, &mut Window, &mut App) + 'static) {
    // Core's dialog: its words, and Discord's longest name.
    let max = form.max;
    let field = cx.new(|cx| {
        let mut s = InputState::new(window, cx).placeholder(form.hint.clone()).validate(move |s, _| s.chars().count() <= max);
        if !form.name.is_empty() {
            s.set_value(form.name.clone(), window, cx);
        }
        s
    });
    let name = field.clone();
    let (typed, now) = (field.clone(), field.clone());
    let submit = crate::forms::Submit::new(move |w, cx| {
        let name = typed.read(cx).value().to_string();
        w.close_dialog(cx);
        on_ok(name, w, cx);
    })
    .when(move |cx| guild_core::thread_words::name_of(&now.read(cx).value()).is_ok());
    let enter = submit.on_enter(&field, window, cx);
    window.open_dialog(cx, move |d, _, cx| {
        let _ = &enter;
        d.title(SharedString::from(form.title.clone()))
            .w(px(440.))
            .when(!form.note.is_empty(), |d| d.child(div().pb_2().text_sm().text_color(t::muted()).words(form.note.clone())))
            .child(Input::new(&field))
            .footer(submit.footer(form.action.clone(), cx))
    });
    // After it opened: it remembers what had the focus before.
    name.update(cx, |s, cx| s.focus(window, cx));
}
