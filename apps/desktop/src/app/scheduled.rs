//! Scheduled messages (docs/design/scheduled-messages.md): a right-click on
//! the send button has times to send at instead, as Signal's long press
//! does; a line over the composer opens what's waiting there, to send now,
//! put off, edit or delete. Core keeps them, sends them at their time and
//! has the words; this draws them (the phone's: lib/scheduled.dart).

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::{Sizable as _, WindowExt as _};
use guild_core::scheduled::{self as sched, Act, Draft, List, Offer, Runs, View};
use moderation::menu_item;
use paste::Stage;
use std::cell::Cell;
use std::rc::Rc;
use guild_core::chat_pages::composer;

#[cfg(test)]
mod ui_tests;

#[derive(Default)]
pub(super) struct Schedules {
    /// What's waiting in the open chat, and in the open thread.
    chat: List,
    thread: List,
    menu: Option<Menu>,
    /// What the open list says of the last thing done from it.
    said: Option<String>,
    /// Whether each composer (the chat's, the thread's) has something to
    /// send, as last drawn.
    drawn: [bool; 2],
}

/// The times to send at, by the send button.
struct Menu {
    stage: Stage,
    at: Point<Pixels>,
    offers: Vec<Offer>,
}

/// Which are listed: a chat's, a thread's in it, or (Home's line) all.
#[derive(Clone)]
struct Where(Option<(GroupId, Option<String>)>);

/// The times on offer from `now` (Tonight, Tomorrow morning…).
fn offers() -> Vec<Offer> {
    let now = crate::local_time::local(crate::local_time::now_ms());
    let probes: Vec<_> = sched::probes(now).into_iter().map(crate::local_time::local).collect();
    sched::offers(now, &probes, crate::local_time::clock24())
}

/// "Tonight at 9:00 PM".
fn label(at: u64) -> String {
    use crate::local_time::{clock24, local, now_ms};
    sched::label(local(at), local(now_ms()), clock24())
}

/// One that's open to be changed: it won't go meanwhile. However its
/// dialog is closed, core hears that it's done with, and we say so if its
/// time came in between.
struct Held {
    app: Entity<GuildApp>,
    id: u64,
    changed: Rc<Cell<bool>>,
}

impl Held {
    fn new(app: Entity<GuildApp>, id: u64, cx: &mut App) -> (Entity<Self>, Rc<Cell<bool>>) {
        let changed = Rc::new(Cell::new(false));
        let me = Held { app, id, changed: changed.clone() };
        let held = cx.new(|cx| {
            cx.on_release(|me: &mut Self, cx| {
                if me.changed.get() {
                    return;
                }
                let id = me.id;
                me.app.update(cx, |a, cx| {
                    if let Some(told) = a.client.close_scheduled(id) {
                        a.say_scheduled(told, cx);
                    }
                });
            })
            .detach();
            me
        });
        (held, changed)
    }
}

impl GuildApp {
    pub(super) fn reload_scheduled(&mut self) {
        let chat = self.selected_gid();
        self.schedules.chat = chat.map(|g| self.client.scheduled(Some(&g), None)).unwrap_or_default();
        self.schedules.thread = match self.thread.as_ref().and_then(|t| Some((group_id(&t.group).ok()?, t.id.clone()))) {
            Some((g, id)) => self.client.scheduled(Some(&g), Some(&id)),
            None => List::default(),
        };
    }

    fn sendable(&self, at: Stage, cx: &App) -> bool {
        let text = match at {
            Stage::Channel => Some(&self.composer),
            Stage::Thread => self.thread.as_ref().map(|t| &t.composer),
        };
        !self.staged(at).is_empty() || text.is_some_and(|t| !t.read(cx).value().trim().is_empty())
    }

    /// The box changed: the send button comes with the first letter and
    /// goes with the last.
    pub(super) fn sendable_changed(&mut self, at: Stage, cx: &mut Context<Self>) {
        if self.sendable(at, cx) != self.schedules.drawn[at as usize] {
            cx.notify();
        }
    }

    /// The send button, in the microphone's place while there's something
    /// to send (as on the phone). Enter sends too, as ever.
    pub(super) fn render_send_tool(&mut self, at: Stage, cx: &mut Context<Self>) -> Option<AnyElement> {
        let on = self.sendable(at, cx);
        self.schedules.drawn[at as usize] = on;
        if !on {
            return None;
        }
        let mine = self.chat_mine(at == Stage::Thread);
        let id = match at {
            Stage::Channel => "send",
            Stage::Thread => "thread-send",
        };
        let button = div().id(id).debug_selector(move || id.into()).size(px(32.)).flex_none().flex().items_center().justify_center().rounded(px(4.)).cursor_pointer();
        Some(
            chat_style::send_icon(mine, button, px(20.))
                // Not over its menu: a press leaves one about to show.
                .when(self.schedules.menu.is_none(), |d| d.tooltip_text(composer::WORDS.send_message.text()))
                .says(composer::WORDS.send_message.text())
                .on_click(cx.listener(move |this, _, w, cx| match at {
                    Stage::Channel => this.send(w, cx),
                    Stage::Thread => this.send_in_thread(w, cx),
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    this.schedules.menu = Some(Menu { stage: at, at: ev.position, offers: offers() });
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    pub(super) fn close_schedule_menu(&mut self) {
        self.schedules.menu = None;
    }

    pub(super) fn render_schedule_menu(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.schedules.menu.as_ref()?;
        let stage = menu.stage;
        let row = |i: usize, icon: &'static str, label: &str| {
            let name = label.to_string();
            menu_item(("schedule-offer", i), "", false)
                .debug_selector(move || format!("menu-item-{name}"))
                .gap_2()
                .child(tw::icon(icon, px(16.)))
                .child(SharedString::from(label.to_string()))
                .says(label.to_string())
        };
        let mut panel = div()
            .id("schedule-menu")
            .occlude()
            // Wider for a language whose times are.
            .min_w(px(260.))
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
            .closes(cx.listener(|this, _, _, cx| {
                this.close_schedule_menu();
                cx.notify();
            }))
            .child(div().px_2().pt_1().pb_1().text_xs().text_color(t::faint()).child(sched::SCHEDULE.text()));
        for (i, o) in menu.offers.iter().enumerate() {
            let due = o.at;
            panel = panel.child(row(i, if o.night { "moon" } else { "sun" }, &o.label).on_click(cx.listener(move |this, _, w, cx| {
                this.close_schedule_menu();
                this.schedule_staged(stage, due, w, cx);
            })));
        }
        panel = panel.child(row(99, "calendar-clock", sched::PICK.text()).on_click(cx.listener(move |this, _, w, cx| {
            this.close_schedule_menu();
            let app = cx.entity();
            let ok = move |due: u64, w: &mut Window, cx: &mut App| {
                app.update(cx, |a, cx| a.schedule_staged(stage, due, w, cx));
                Ok(())
            };
            pick_time(sched::SCHEDULE.text(), sched::first_pick(notify::now_ms()), None, ok, w, cx);
            cx.notify();
        })));
        let at = menu.at;
        Some(deferred(anchored().position(at).snap_to_window_with_margin(px(8.)).child(panel)).with_priority(2).into_any_element())
    }

    /// What's written and waiting in that composer goes at `due`. Refused,
    /// it comes back into the box, as a send does.
    fn schedule_staged(&mut self, at: Stage, due: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.close_lists();
        let me = &mut *self;
        let (input, group, thread) = match at {
            Stage::Channel => (me.composer.clone(), me.selected_group.clone(), None),
            Stage::Thread => match me.thread.as_ref() {
                Some(t) => (t.composer.clone(), Some(t.group.clone()), Some(t.id.clone())),
                None => return,
            },
        };
        let Some(group) = group else { return };
        let Ok(gid) = group_id(&group) else { return };
        let text = rich::content_to_source(&input.read(cx).content());
        let files = self.staged_mut(at).map(std::mem::take).unwrap_or_default();
        // View-once: the one photo or video alone, what's typed stays in
        // the box, as a send has it.
        let once = at == Stage::Channel && std::mem::take(&mut self.view_once) && guild_core::staging::view_once_ok(&staged_files(&files), guild_core::paste::Composer::Chat);
        let (mut reply, mut thread_reply) = (None, None);
        if !once {
            match at {
                Stage::Channel => reply = self.reply.take(),
                Stage::Thread => thread_reply = self.thread.as_mut().and_then(|t| t.reply.take()),
            }
            input.update(cx, |s, cx| s.set_value("", window, cx));
        }
        let draft = Draft {
            text: if once { String::new() } else { text.clone() },
            files: files.iter().map(|f| f.path.to_string_lossy().into_owned()).collect(),
            reply_to: reply.as_ref().map(|r| r.target.clone()).or_else(|| thread_reply.as_ref().map(|r| r.target.clone())),
            thread: thread.clone(),
            view_once: once,
            photos: downloads::picked_quality(&files),
        };
        self.last_typing_sent = None;
        self.composer_picker = None;
        let restore = screening::Restore { input, text, files, reply, thread_reply };
        self.run_send(window, cx, group, thread, restore, move |c| async move { c.schedule(&gid, draft, due).await });
        cx.notify();
    }

    /// Over a composer: how many wait there, or that one wasn't sent.
    pub(super) fn render_scheduled_bar(&mut self, at: Stage, cx: &mut Context<Self>) -> Option<AnyElement> {
        let list = match at {
            Stage::Channel => &self.schedules.chat,
            Stage::Thread => &self.schedules.thread,
        };
        if list.bar.is_empty() {
            return None;
        }
        let place = match at {
            Stage::Channel => Where(self.selected_gid().map(|g| (g, None))),
            Stage::Thread => Where(self.thread.as_ref().and_then(|t| Some((group_id(&t.group).ok()?, Some(t.id.clone()))))),
        };
        Some(self.scheduled_line(match at { Stage::Channel => "scheduled-bar", Stage::Thread => "thread-scheduled-bar" }, list.bar.clone(), list.alert, place, cx))
    }

    /// Home's: only what couldn't go, wherever it was for.
    pub(super) fn render_scheduled_home(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let line = self.home.view.scheduled.clone()?;
        Some(self.scheduled_line("scheduled-home", line, true, Where(None), cx))
    }

    fn scheduled_line(&self, id: &'static str, text: String, alert: bool, place: Where, cx: &mut Context<Self>) -> AnyElement {
        let said = guild_core::spoken::line([text.clone(), sched::SEE_ALL.to_string()]);
        div()
            .id(id)
            .debug_selector(move || id.into())
            .mb_1()
            .px_3()
            .py_1p5()
            .rounded(px(8.))
            .bg(if alert { t::danger_tint() } else { t::sidebar() })
            .flex()
            .items_center()
            .gap_2()
            .text_sm()
            .text_color(if alert { t::text_strong() } else { t::muted() })
            .cursor_pointer()
            .child(tw::icon(if alert { "clock-alert" } else { "calendar-clock" }, px(16.)).text_color(if alert { t::danger_text() } else { t::muted() }))
            .child(div().flex_1().min_w(px(0.)).truncate().child(SharedString::from(text)))
            .child(div().flex_none().text_color(t::link()).child(sched::SEE_ALL.text()))
            .says(said)
            .on_click(cx.listener(move |this, _, w, cx| this.open_scheduled_list(place.clone(), w, cx)))
            .into_any_element()
    }

    fn open_scheduled_list(&mut self, place: Where, window: &mut Window, cx: &mut Context<Self>) {
        self.schedules.said = None;
        let app = cx.entity();
        let list = cx.new(|cx| {
            if place.0.is_none() {
                // Closed: what couldn't be read back has been seen.
                cx.on_release(|l: &mut ScheduledList, cx| l.app.read(cx).client.unreadable_seen()).detach();
            }
            ScheduledList { _observe: cx.observe(&app, |_, _, cx| cx.notify()), app, place }
        });
        window.open_dialog(cx, move |d, _, _| d.title(sched::TITLE.text()).w(px(560.)).child(list.clone()));
    }

    fn scheduled_row(&mut self, v: &View, everywhere: bool, cx: &mut Context<Self>) -> AnyElement {
        let m = &v.message;
        let text = self.render_text(m, cx);
        let files = (!m.attachments.is_empty()).then(|| guild_core::inbox_words::preview(m)).flatten();
        let quote = m.quote.as_ref().map(|q| composer::replying(&q.author_name, &q.text).plain());
        let faint = |icon: &'static str, s: String| {
            div().flex().items_center().gap_1().text_sm().text_color(t::muted()).child(tw::icon(icon, px(14.)).text_color(t::faint())).child(tw::line(&s, px(14.)))
        };
        let id = v.id;
        let mut acts = div().flex().flex_wrap().gap_1().pt_1();
        for a in &v.actions {
            let (act, one) = (a.act, v.clone());
            let name = format!("scheduled-{act:?}-{id}");
            let button = Button::new(SharedString::from(name.clone())).small().label(a.label.clone());
            let button = if a.danger { button.danger() } else { button.ghost() };
            acts = acts.child(div().debug_selector(move || name.clone()).child(button.on_click(cx.listener(move |this, _, w, cx| this.do_scheduled(act, &one, w, cx)))));
        }
        div()
            .debug_selector(move || format!("scheduled-{id}"))
            .p_3()
            .rounded(px(8.))
            .bg(t::chat())
            .border_1()
            .border_color(if v.missed.is_some() { t::danger() } else { t::border() })
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(tw::icon("clock", px(14.)).text_color(t::muted()))
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(SharedString::from(label(v.due))))
                    .when(everywhere && !v.title.is_empty(), |d| d.child(div().flex_1().min_w(px(0.)).truncate().text_sm().text_color(t::muted()).child(tw::line(&v.title, px(14.))))),
            )
            .children(v.missed.clone().map(|why| div().debug_selector(|| "scheduled-missed".into()).text_sm().text_color(t::danger_text()).child(SharedString::from(why))))
            .children(v.thread_line.clone().map(|l| faint("message-square", l)))
            .children(quote.map(|q| faint("reply", q)))
            .when(!text.is_empty(), |d| d.child(div().flex().flex_row().flex_wrap().items_center().text_color(t::text()).children(text)))
            .children(files.map(|f| faint(if v.view_once { "eye" } else { "paperclip" }, f)))
            .child(acts)
            .into_any_element()
    }

    fn do_scheduled(&mut self, act: Act, v: &View, window: &mut Window, cx: &mut Context<Self>) {
        let id = v.id;
        self.schedules.said = None;
        match act {
            Act::SendNow => {
                if let Err(e) = self.client.send_scheduled_now(id) {
                    self.say_scheduled(moderation::error_text(&e), cx);
                }
            }
            Act::Copy => crate::copied::copy(v.message.body.clone(), crate::copied::What::Text, cx),
            Act::Delete => {
                let app = cx.entity();
                forms::confirm_asked(window, cx, sched::delete_confirm(), None, move |_, cx| {
                    app.update(cx, |a, cx| {
                        if let Err(e) = a.client.delete_scheduled(id) {
                            a.say_scheduled(moderation::error_text(&e), cx);
                        }
                    })
                });
            }
            Act::Reschedule => {
                let Some((held, changed)) = self.hold_scheduled(id, cx) else { return };
                let app = cx.entity();
                let ok = move |due: u64, _: &mut Window, cx: &mut App| {
                    app.read(cx).client.reschedule(id, due).map_err(|e| moderation::error_text(&e))?;
                    changed.set(true);
                    Ok(())
                };
                pick_time(sched::RESCHEDULE.text(), v.due.max(sched::first_pick(notify::now_ms())), Some(held), ok, window, cx);
            }
            Act::Edit => self.edit_scheduled(v, window, cx),
        }
        cx.notify();
    }

    /// Open it to be changed (None: it has just gone, and that's said).
    fn hold_scheduled(&mut self, id: u64, cx: &mut Context<Self>) -> Option<(Entity<Held>, Rc<Cell<bool>>)> {
        if let Err(e) = self.client.open_scheduled(id) {
            self.say_scheduled(moderation::error_text(&e), cx);
            return None;
        }
        Some(Held::new(cx.entity(), id, cx))
    }

    /// What became of one, said in the list it's done from.
    fn say_scheduled(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.schedules.said = Some(text.into());
        cx.notify();
    }

    fn edit_scheduled(&mut self, v: &View, window: &mut Window, cx: &mut Context<Self>) {
        let id = v.id;
        let Some((held, changed)) = self.hold_scheduled(id, cx) else { return };
        let Ok(g) = group_id(&v.group) else { return };
        let input = message_box::new("", window, cx);
        message_box::put(&input, self.source_to_content(&v.source), window, cx);
        self.close_lists();
        let edited = EditBox::new(cx.entity(), input.clone(), g, cx);
        let (app, typed, said) = (cx.entity(), input.clone(), edited.clone());
        let submit = forms::Submit::new(move |w, cx| {
            let text = rich::content_to_source(&typed.read(cx).content());
            let r = app.read(cx).client.edit_scheduled(id, &text);
            match r {
                Ok(told) => {
                    changed.set(true);
                    if let Some(told) = told {
                        app.update(cx, |a, cx| a.say_scheduled(told, cx));
                    }
                    w.close_dialog(cx);
                }
                // Still open: what's wrong with it, by the box.
                Err(e) => said.update(cx, |b, cx| {
                    b.error = Some(moderation::error_text(&e));
                    cx.notify();
                }),
            }
        });
        let enter = {
            let submit = submit.clone();
            window.subscribe(&input, cx, move |field, ev: &InputEvent, w, cx| {
                if message_box::sends(&field, ev, cx) {
                    submit.press(w, cx)
                }
            })
        };
        window.open_dialog(cx, move |d, _, cx| {
            let _ = (&enter, &held);
            d.title(sched::EDITING.text()).w(px(520.)).child(edited.clone()).footer(submit.footer(sched::SAVE.text(), cx))
        });
        input.update(cx, |s, cx| s.focus(window, cx));
    }

    /// The shots and tests: one waiting in the open chat, due then.
    #[allow(dead_code)]
    pub fn debug_schedule(&mut self, text: &str, due: u64, window: &mut Window, cx: &mut Context<Self>) {
        let content = self.source_to_content(text);
        message_box::put(&self.composer.clone(), content, window, cx);
        self.schedule_staged(Stage::Channel, due, window, cx);
    }

    /// The shots: the send button's menu.
    #[allow(dead_code)]
    pub fn debug_schedule_menu(&mut self, text: &str, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let content = self.source_to_content(text);
        message_box::put(&self.composer.clone(), content, window, cx);
        self.schedules.menu = Some(Menu { stage: Stage::Channel, at, offers: offers() });
        cx.notify();
    }

    /// The shots: the open chat's list.
    #[allow(dead_code)]
    pub fn debug_scheduled_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let place = Where(self.selected_gid().map(|g| (g, None)));
        self.open_scheduled_list(place, window, cx);
    }

    /// The shots: the date and time to pick.
    #[allow(dead_code)]
    pub fn debug_pick_time(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        pick_time(sched::SCHEDULE.text(), sched::first_pick(notify::now_ms()), None, |_, _, _| Ok(()), window, cx);
    }
}

/// The box one is edited in, with the composer's "@" and ":" lists
/// (composer_lists.rs), and what's wrong with it.
struct EditBox {
    app: Entity<GuildApp>,
    input: Entity<MessageBox>,
    group: GroupId,
    error: Option<String>,
    _subs: [Subscription; 2],
}

impl EditBox {
    fn new(app: Entity<GuildApp>, input: Entity<MessageBox>, group: GroupId, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| EditBox {
            _subs: [
                cx.subscribe(&input, |b: &mut Self, _, ev: &InputEvent, cx| {
                    if matches!(ev, InputEvent::Change) {
                        let whose = b.lists();
                        b.app.update(cx, |a, cx| a.update_lists(whose, cx));
                    }
                }),
                cx.observe(&app, |_, _, cx| cx.notify()),
            ],
            app,
            input,
            group,
            error: None,
        })
    }

    fn lists(&self) -> ListsIn {
        ListsIn::Scheduled(self.input.downgrade(), self.group)
    }
}

impl Render for EditBox {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (input, whose) = (self.input.clone(), self.lists());
        let (field, lists) = self.app.update(cx, |a, cx| {
            let lists = a.render_lists(&whose, cx);
            (a.with_list_keys(div(), whose, cx).child(message_box::frame(message_box::draw(&input))), lists)
        });
        div()
            .flex()
            .flex_col()
            .child(div().debug_selector(|| "scheduled-editing".into()).rounded(px(8.)).bg(t::input_bg()).px_3().py_2().child(field))
            // Under the box, as New Post's: what's typed stays where it was.
            .children(lists.map(|l| div().pt_1().child(l)))
            .children(self.error.clone().map(|e| div().pt_2().text_sm().text_color(t::danger_text()).child(SharedString::from(e))))
    }
}

/// What's waiting, read again whenever the app is.
struct ScheduledList {
    app: Entity<GuildApp>,
    place: Where,
    _observe: Subscription,
}

impl Render for ScheduledList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let place = self.place.0.clone();
        let (lost, rows, said) = self.app.update(cx, |a, cx| {
            let list = match &place {
                Some((g, thread)) => a.client.scheduled(Some(g), thread.as_deref()),
                None => a.client.scheduled(None, None),
            };
            let rows: Vec<AnyElement> = list.items.iter().map(|v| a.scheduled_row(v, place.is_none(), cx)).collect();
            (list.unreadable, rows, a.schedules.said.clone())
        });
        let none = lost.is_empty() && rows.is_empty();
        // First, as nothing can be done about them but to read it.
        let lost = lost.into_iter().map(|line| {
            div()
                .debug_selector(|| "scheduled-unreadable".into())
                .p_3()
                .rounded(px(8.))
                .bg(t::chat())
                .border_1()
                .border_color(t::danger())
                .text_sm()
                .text_color(t::danger_text())
                .child(SharedString::from(line))
        });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .children(said.map(|s| div().debug_selector(|| "scheduled-said".into()).px_3().py_2().rounded(px(6.)).bg(t::danger_tint()).text_sm().text_color(t::text_strong()).child(SharedString::from(s))))
            .child(div().id("scheduled-list").debug_selector(|| "scheduled-list".into()).max_h(px(460.)).overflow_y_scroll().flex().flex_col().gap_2().children(lost).children(rows))
            .when(none, |d| d.child(div().py_8().text_center().text_color(t::muted()).child(sched::NONE.text())))
            .child(div().text_xs().text_color(t::faint()).child(SharedString::from(sched::device_note(Runs::Computer))))
    }
}

/// A date and a time, typed: what they come to is said under them, and
/// `ok` gets it.
struct Picker {
    date: Entity<InputState>,
    time: Entity<InputState>,
    /// Core's, for a time it wouldn't take after all.
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl Picker {
    fn due(&self, cx: &App) -> Result<u64, Option<&'static str>> {
        let due = events::to_ms(&forms::value(&self.date, cx), &forms::value(&self.time, cx)).ok_or(None)?;
        match sched::time_refusal(notify::now_ms(), due) {
            Some(why) => Err(Some(why)),
            None => Ok(due),
        }
    }
}

impl Render for Picker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (line, good) = match (&self.error, self.due(cx)) {
            (Some(e), _) => (e.clone(), false),
            (None, Ok(due)) => (label(due), true),
            (None, Err(why)) => (why.unwrap_or_default().to_string(), false),
        };
        let half = |name: std::borrow::Cow<'static, str>, field: &Entity<InputState>| div().flex_1().child(forms::label(name)).child(Input::new(field));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().flex().gap_3().child(half(composer::WORDS.date.text(), &self.date)).child(half(composer::WORDS.time.text(), &self.time)))
            .child(div().debug_selector(|| "schedule-when".into()).min_h(px(20.)).text_sm().text_color(if good { t::text_strong() } else { t::danger_text() }).child(SharedString::from(line)))
            .child(div().text_xs().text_color(t::faint()).child(SharedString::from(sched::device_note(Runs::Computer))))
    }
}

/// Ask when: `start` to begin with. `held` is let go with the dialog.
fn pick_time(title: &'static str, start: u64, held: Option<Entity<Held>>, ok: impl Fn(u64, &mut Window, &mut App) -> Result<(), String> + 'static, window: &mut Window, cx: &mut App) {
    let off = crate::local_time::offset_at(start);
    let date = forms::input(window, cx, guild_core::chat_pages::posts::WORDS.date.text(), &events::date_str(start, off));
    let time = forms::input(window, cx, events::like(21), &events::time_str(start, off));
    let picker = cx.new(|cx| {
        let hear = |f: &Entity<InputState>, cx: &mut Context<Picker>| {
            cx.subscribe(f, |me: &mut Picker, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    me.error = None;
                    cx.notify();
                }
            })
        };
        let _subs = vec![hear(&date, cx), hear(&time, cx)];
        Picker { date: date.clone(), time: time.clone(), error: None, _subs }
    });
    let (go, ready) = (picker.clone(), picker.clone());
    let submit = forms::Submit::new(move |w, cx| {
        let Ok(due) = go.read(cx).due(cx) else { return };
        match ok(due, w, cx) {
            Ok(()) => w.close_dialog(cx),
            Err(e) => go.update(cx, |p, cx| {
                p.error = Some(e);
                cx.notify();
            }),
        }
    })
    .when(move |cx| ready.read(cx).due(cx).is_ok());
    let enter = submit.on_enter(&time, window, cx);
    window.open_dialog(cx, move |d, _, cx| {
        let _ = (&enter, &held);
        d.title(title).w(px(440.)).child(picker.clone()).footer(submit.footer(sched::SCHEDULE_SEND.text(), cx))
    });
    time.update(cx, |s, cx| s.focus(window, cx));
}
