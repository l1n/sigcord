//! Data and storage (docs/design/storage-and-downloads.md): the settings,
//! and Manage storage, a dialog of its own: what takes the room, the chats
//! and files that take the most, and looking at one and deleting it. What's
//! on both, and every word, is core's (`guild_core::data_settings`,
//! `storage_use`), the phone's too.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::{Sizable as _, WindowExt as _};
use gpui_kit::{list, ListAlignment, ListState};
use guild_core::auto_download::Kind as Media;
use guild_core::client::data_settings::Elsewhere;
use guild_core::data_settings::{Choice, Device};
use guild_core::keep_messages::Limits;
use guild_core::storage_use::{self as words, FileRow, Use, Which};
use std::rc::Rc;

const WIDTH: f32 = 560.;

/// Choices side by side, the one picked filled.
fn choices(id: &'static str, of: Vec<Choice>, pick: impl Fn(serde_json::Value, &mut Window, &mut App) + 'static) -> Div {
    let pick = Rc::new(pick);
    let mut row = div().pt_1().flex().flex_wrap().gap_1p5();
    for (i, c) in of.into_iter().enumerate() {
        let (pick, value) = (pick.clone(), c.id.clone());
        row = row.child(
            div()
                .id((id, i))
                .debug_selector(move || format!("{id}-{i}"))
                .px_3()
                .py_1()
                .rounded(px(6.))
                .cursor_pointer()
                .text_sm()
                .map(|d| if c.on { d.bg(t::accent()).text_color(t::on_accent()) } else { d.bg(t::chip()).text_color(t::text()).hover(|s| s.bg(t::hover_strong())) })
                .when_some(c.note, |d, n| d.tooltip_text(n))
                .child(SharedString::from(c.label.clone()))
                .says_on(c.label, c.on)
                .on_click(move |_, w, cx| pick(value.clone(), w, cx)),
        );
    }
    row
}

/// Settings' Data and storage.
pub fn settings_section(app: Entity<GuildApp>, client: Client) -> Div {
    let page = client.data_page(Device::Computer);
    let title = |s: &'static str| div().pt_2().text_color(t::text_strong()).words(s);
    let note = |s: String| div().text_sm().text_color(t::muted()).words(s);
    let mut kinds = div().pt_1().flex().flex_wrap().gap_4();
    for d in page.downloads {
        for (i, k) in d.kinds.into_iter().enumerate() {
            let (app, kind, on) = (app.clone(), Media::ALL[i], d.connection);
            kinds = kinds.child(
                div().debug_selector(move || format!("auto-download-{}", kind.label())).child(gpui_kit::component::checkbox::Checkbox::new(("auto-download", i)).label(k.label).checked(k.on).on_click(move |yes: &bool, _, cx| {
                    let yes = *yes;
                    app.update(cx, |a, cx| {
                        a.client.set_auto_download(on, kind, yes);
                        cx.notify();
                    })
                })),
            );
        }
    }
    let limits = client.data_settings().limits;
    let set = move |app: &Entity<GuildApp>, next: Limits, w: &mut Window, cx: &mut App| {
        let app = app.clone();
        let go = move |_: &mut Window, cx: &mut App| {
            app.update(cx, |a, cx| {
                a.client.set_chat_limits(next);
                cx.notify();
            })
        };
        match client.chat_limits_ask(&next) {
            Some(q) => forms::confirm_asked(w, cx, q, None, go),
            None => go(w, cx),
        }
    };
    let set2 = set.clone();
    let (a1, a2, a3, a4) = (app.clone(), app.clone(), app.clone(), app.clone());
    let mut switches = div();
    for s in page.switches {
        let (app, id) = (app.clone(), s.id);
        switches = switches.child(
            div()
                .pt_2()
                .flex()
                .items_start()
                .gap_4()
                .child(div().flex_1().min_w(px(0.)).child(title(s.label).pt_0()).child(note(s.note)))
                .child(div().flex_none().debug_selector(move || format!("data-{id:?}")).child(gpui_kit::component::switch::Switch::new(s.label).accessibility_label(s.label).checked(s.on).on_click(move |on: &bool, _, cx| {
                    let on = *on;
                    app.update(cx, |a, cx| {
                        a.client.set_data_switch(id, on);
                        cx.notify();
                    })
                }))),
        );
    }
    div()
        .pb_4()
        .flex()
        .flex_col()
        .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(page.title.to_uppercase()))
        .child(div().pt_2().flex().child(Button::new("manage-storage").debug_selector(|| "manage-storage".into()).label(page.storage).on_click(move |_, w, cx| {
            open_storage(a1.clone(), w, cx);
        })))
        .child(title(page.downloads_title))
        .child(kinds)
        .child(note(page.downloads_note))
        .child(switches)
        .child(title(page.photos.title))
        .child(choices("photo-quality", page.photos.choices, move |v, _, cx| {
            let Ok(q) = serde_json::from_value(v) else { return };
            a2.update(cx, |a, cx| {
                a.client.set_photo_quality(q);
                cx.notify();
            })
        }))
        .child(note(page.photos.note.into()))
        .child(title(page.keep.title))
        .child(choices("keep-messages", page.keep.choices, move |v, w, cx| {
            let Ok(keep) = serde_json::from_value(v) else { return };
            set(&a3, Limits { keep, ..limits }, w, cx);
        }))
        .child(note(page.keep.note.into()))
        .child(title(page.length.title))
        .child(choices("chat-length", page.length.choices, move |v, w, cx| {
            let Ok(length) = serde_json::from_value(v) else { return };
            set2(&a4, Limits { length, ..limits }, w, cx);
        }))
        .child(note(page.length.note.into()))
}

/// Manage storage's dialog.
pub struct ManageStorage {
    app: Entity<GuildApp>,
    /// None while it's added up.
    takes: Option<Result<Arc<Use>, String>>,
    files: Option<Files>,
    /// One of them, looked at.
    one: Option<Arc<FileRow>>,
    scroll: ScrollHandle,
}

/// A kind's files, or a chat's.
struct Files {
    title: SharedString,
    which: Which,
    line: String,
    rows: Vec<Arc<FileRow>>,
    next: Option<usize>,
    list: ListState,
}

/// Deleted while its list is open, the total changes too.
pub fn open_storage(app: Entity<GuildApp>, window: &mut Window, cx: &mut App) -> Entity<ManageStorage> {
    let form = cx.new(|cx| {
        let mut m = ManageStorage { app, takes: None, files: None, one: None, scroll: ScrollHandle::new() };
        m.read(cx);
        m
    });
    let f2 = form.clone();
    window.open_dialog(cx, move |d, _, _| d.title(words::TITLE.text()).w(px(WIDTH)).child(f2.clone()));
    form
}

impl ManageStorage {
    /// Added up off the UI's thread.
    fn read(&mut self, cx: &mut Context<Self>) {
        let app = self.app.read(cx);
        let client = app.client.clone();
        let elsewhere = Elsewhere { maps: app.real_account.then(|| crate::places::cache_root().join("map-tiles")), other: vec![] };
        let h = cx.background_executor().spawn(async move { client.storage_use(&elsewhere).map_err(|e| e.user_text(crate::local_time::now_ms())) });
        cx.spawn(async move |this, cx| {
            let u = h.await;
            let _ = this.update(cx, |this, cx| {
                this.takes = Some(u.map(Arc::new));
                this.reread_files(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether it has been added up (the shots wait for it).
    #[allow(dead_code)]
    pub fn ready(&self) -> bool {
        self.takes.is_some()
    }

    #[cfg(test)]
    pub(super) fn debug_use(&self) -> Option<&Use> {
        self.takes.as_ref()?.as_ref().ok().map(|u| &**u)
    }

    /// One of the open list's files, as a click on it.
    #[allow(dead_code)]
    pub fn debug_look_at(&mut self, id: &str, cx: &mut Context<Self>) {
        self.one = self.files.as_ref().and_then(|f| f.rows.iter().find(|r| r.attachment.as_ref().is_some_and(|a| a.id == id)).cloned());
        cx.notify();
    }

    pub fn open_files(&mut self, title: String, which: Which, cx: &mut Context<Self>) {
        self.files = Some(Files { title: title.into(), which, line: String::new(), rows: vec![], next: Some(0), list: ListState::new(0, ListAlignment::Top, px(200.)) });
        self.more(cx);
        cx.notify();
    }

    /// The next page of the open list. What's found is in memory: no wait.
    fn more(&mut self, cx: &mut Context<Self>) {
        let client = self.app.read(cx).client.clone();
        let Some(f) = self.files.as_mut() else { return };
        let Some(from) = f.next.take() else { return };
        let page = client.storage_files(&f.which, from);
        let had = f.rows.len();
        f.rows.extend(page.items.into_iter().map(Arc::new));
        f.list.splice(had..had, f.rows.len() - had);
        (f.line, f.next) = (page.line, page.next);
    }

    /// The open list again, where it's scrolled to; closed if it's empty.
    fn reread_files(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.files.as_mut() else { return };
        let (n, at) = (f.rows.len(), f.list.logical_scroll_top());
        f.rows.clear();
        f.next = Some(0);
        f.list.reset(0);
        while self.files.as_ref().is_some_and(|f| f.next.is_some() && f.rows.len() < n) {
            self.more(cx);
        }
        match self.files.as_ref() {
            Some(f) if f.rows.is_empty() => self.files = None,
            Some(f) => f.list.scroll_to(at),
            None => {}
        }
    }

    fn delete(&mut self, which: Which, window: &mut Window, cx: &mut Context<Self>) {
        let client = self.app.read(cx).client.clone();
        let Some(q) = client.delete_files_ask(&which) else { return };
        let this = cx.entity().downgrade();
        forms::confirm_asked(window, cx, q, None, move |_, cx| {
            let (client, which) = (client.clone(), which.clone());
            let _ = this.update(cx, |_, cx| {
                let h = cx.background_executor().spawn(async move { client.delete_files(&which).map_err(|e| e.user_text(crate::local_time::now_ms())) });
                cx.spawn(async move |this, cx| {
                    let gone = h.await;
                    let _ = this.update(cx, |this, cx| {
                        this.app.update(cx, |a, cx| match gone {
                            Ok(ids) => a.files_deleted(&ids, cx),
                            Err(e) => a.notify_error(e, cx),
                        });
                        this.one = None;
                        this.reread_files(cx);
                        cx.notify();
                        this.read(cx);
                    });
                })
                .detach();
            });
        });
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        if self.one.take().is_none() {
            self.files = None;
        }
        cx.notify();
    }

    // ------------------------------------------------------------ drawing

    fn head(&self, title: SharedString, under: String, cx: &mut Context<Self>) -> Div {
        div()
            .pb_2()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .id("storage-back")
                    .debug_selector(|| "storage-back".into())
                    .size(px(32.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(tw::icon("arrow-left", px(18.)).text_color(t::text()))
                    .says_tip(guild_core::button_words::BACK.text())
                    .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).words_line(&title, px(16.)))
                    .child(div().text_sm().text_color(t::muted()).words_line(&under, px(14.))),
            )
    }

    /// The whole of it: a bar by kind, the kinds, the chats.
    fn overview(&self, u: &Arc<Use>, cx: &mut Context<Self>) -> Div {
        let label = |s: &'static str| div().pt_4().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(s.to_uppercase());
        if u.bytes == 0 {
            return div().py_8().text_center().text_color(t::muted()).words(words::NOTHING.text());
        }
        let color = |k: &words::KindRow| {
            let hex = if t::is_dark() { k.color_dark } else { k.color };
            rgb(u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0x888888))
        };
        // Parts too thin to see still show, so every kind has its colour.
        let mut bar = div().h(px(12.)).w_full().flex().gap(px(2.)).rounded(px(4.)).overflow_hidden();
        for (i, k) in u.kinds.iter().enumerate() {
            bar = bar.child(div().id(("storage-part", i)).h_full().min_w(px(2.)).flex_basis(relative(k.share as f32)).flex_shrink(1.).bg(color(k)).tooltip_text(guild_core::lang::facts([k.label, k.size.as_str()])));
        }
        let row = |id: (&'static str, usize), opens: bool| {
            div()
                .id(id)
                .debug_selector(move || format!("{}-{}", id.0, id.1))
                .h(px(44.))
                .px_2()
                .flex()
                .items_center()
                .gap_3()
                .rounded(px(6.))
                .when(opens, |d| d.cursor_pointer().hover(|s| s.bg(t::hover_strong())))
        };
        let end = |size: &str, opens: bool| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap_1()
                .child(div().text_color(t::text()).words(size.to_string()))
                .child(div().w(px(16.)).children(opens.then(|| tw::icon("chevron-right", px(16.)).text_color(t::muted()))))
        };
        let mut kinds = div().flex().flex_col();
        for (i, k) in u.kinds.iter().enumerate() {
            let which = k.id.media().map(|m| Which { kind: Some(m), ..Default::default() });
            kinds = kinds.child(
                row(("storage-kind", i), k.opens)
                    .child(div().size(px(12.)).flex_none().rounded(px(3.)).bg(color(k)))
                    .child(div().flex_1().min_w(px(0.)).text_color(t::text_strong()).words(k.label))
                    .child(end(&k.size, k.opens))
                    .when_some(which, |d, which| {
                        let title = k.label.to_string();
                        d.says(guild_core::spoken::line([k.label.to_string(), k.size.clone()])).on_click(cx.listener(move |this, _, _, cx| this.open_files(title.clone(), which.clone(), cx)))
                    }),
            );
        }
        let mut chats = div().flex().flex_col();
        for (i, c) in u.chats.iter().enumerate() {
            let (title, which) = (c.title.clone(), Which { group: Some(c.group.clone()), ..Default::default() });
            chats = chats.child(
                row(("storage-chat", i), true)
                    .child(div().flex_1().min_w(px(0.)).text_color(t::text_strong()).child(tw::line(&c.title, px(16.))))
                    .child(div().flex_none().text_sm().text_color(t::muted()).child(SharedString::from(c.files.clone())))
                    .child(end(&c.size, true))
                    .says(guild_core::spoken::line([c.title.clone(), c.files.clone(), c.size.clone()]))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_files(title.clone(), which.clone(), cx))),
            );
        }
        div()
            .flex()
            .flex_col()
            .child(div().pb_2().text_2xl().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words(u.total.clone()))
            .child(bar)
            .child(div().pt_2().child(kinds))
            .children(u.free.clone().map(|f| div().pt_1().text_sm().text_color(t::muted()).words(f)))
            .when(!u.chats.is_empty(), |d| d.child(label(words::CHATS.text())).child(chats))
    }

    fn file_line(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(f) = self.files.as_ref() else { return div().into_any_element() };
        let Some(r) = f.rows.get(ix).cloned() else { return div().into_any_element() };
        // The last of them is drawn: more, if there are.
        if ix + 1 == f.rows.len() && f.next.is_some() {
            let this = cx.entity().downgrade();
            cx.defer(move |cx| {
                let _ = this.update(cx, |this, cx| {
                    this.more(cx);
                    cx.notify();
                });
            });
        }
        let picture = r.attachment.as_ref().and_then(|a| self.app.update(cx, |app, cx| app.storage_picture(a, cx)));
        let del = Which { ids: r.attachment.as_ref().map(|a| vec![a.id.clone()]), ..Default::default() };
        let icon = r.attachment.as_ref().map_or("file-text", icon_of);
        let open = r.clone();
        div()
            .id(("storage-file", ix))
            .debug_selector(move || format!("storage-file-{ix}"))
            .w_full()
            .px_2()
            .py_1p5()
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|s| s.bg(t::hover()))
            .child(div().size(px(44.)).flex_none().rounded(px(6.)).overflow_hidden().bg(t::chat()).flex().items_center().justify_center().child(match picture {
                Some(p) => img(p).size_full().object_fit(ObjectFit::Cover).into_any_element(),
                None => tw::icon(icon, px(22.)).text_color(t::muted()).into_any_element(),
            }))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(div().text_color(t::text_strong()).child(tw::line(&r.name, px(16.))))
                    .child(div().text_xs().text_color(t::muted()).child(tw::line(&under(&r), px(14.)))),
            )
            .child(
                div()
                    .id(("storage-delete", ix))
                    .debug_selector(move || format!("storage-delete-{ix}"))
                    .size(px(32.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(tw::icon("trash", px(16.)).text_color(t::danger_text()))
                    .says_tip(words::DELETE.text())
                    .on_click(cx.listener(move |this, _, w, cx| {
                        cx.stop_propagation();
                        this.delete(del.clone(), w, cx);
                    })),
            )
            .says(guild_core::spoken::line([r.name.clone(), under(&r)]))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.one = Some(open.clone());
                cx.notify();
            }))
            .into_any_element()
    }

    /// One file, as big as fits: its picture, or a video's first frame.
    fn one(&mut self, r: Arc<FileRow>, cx: &mut Context<Self>) -> Div {
        let Some(a) = r.attachment.clone() else { return div() };
        let picture = self.app.update(cx, |app, cx| app.storage_picture(&a, cx));
        let (del, src) = (Which { ids: Some(vec![a.id.clone()]), ..Default::default() }, AttSrc::Remote(a.clone()));
        let (app, app2, go) = (self.app.clone(), self.app.clone(), r.clone());
        div()
            .flex()
            .flex_col()
            .child(self.head(r.name.clone().into(), under(&r), cx))
            .child(div().h(px(320.)).w_full().rounded(px(8.)).overflow_hidden().bg(t::rail()).flex().items_center().justify_center().child(match picture {
                Some(p) => img(p).size_full().object_fit(ObjectFit::Contain).into_any_element(),
                None => tw::icon(icon_of(&a), px(64.)).text_color(t::faint()).into_any_element(),
            }))
            .child(div().pt_2().text_sm().text_color(t::muted()).words(words::NOTE.text()))
            .child(
                div()
                    .pt_3()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(Button::new("storage-goto").ghost().label(guild_core::chat_media::GO_TO.text()).on_click(move |_, w, cx| {
                        let go = go.clone();
                        w.close_all_dialogs(cx);
                        app.update(cx, |a, cx| a.go_to_stored(&go, w, cx));
                    }))
                    .child(Button::new("storage-save").label(guild_core::tr!("Save", in "a button: puts a file in a folder of this computer")).on_click(move |_, _, cx| app2.update(cx, |a, cx| a.save_attachment(src.clone(), cx))))
                    .child(div().debug_selector(|| "storage-delete-one".into()).child(Button::new("storage-delete-one").danger().label(words::DELETE.text()).on_click(cx.listener(move |this, _, w, cx| this.delete(del.clone(), w, cx))))),
            )
    }
}

/// "2.5 MB · Ada in #general · Night Owls · Today at 2:05 PM"
fn under(r: &FileRow) -> String {
    let (at, now) = (crate::local_time::local(r.sent_at), crate::local_time::local(crate::local_time::now_ms()));
    guild_core::chat_media::line(Some(r.size), &r.from, at, now, crate::local_time::clock24())
}

fn icon_of(a: &Attachment) -> &'static str {
    match Media::of(a) {
        Media::Photos => "image",
        Media::Videos => "film",
        Media::Audio => "mic",
        Media::Files => "file-text",
    }
}

impl GuildApp {
    /// A file on the storage page: its picture, or a video's first frame.
    /// Only what's here: drawn once more after it was deleted, it would be
    /// fetched again.
    fn storage_picture(&mut self, a: &Attachment, cx: &mut Context<Self>) -> Option<pictures::Source> {
        if !self.client.is_here(&a.id) {
            return None;
        }
        match guild_core::media::kind(a) {
            guild_core::media::Kind::Picture => match self.attachment_image(&AttSrc::Remote(a.clone()), cx) {
                Some(Loaded::Image(i, _)) => Some(i.into()),
                _ => None,
            },
            guild_core::media::Kind::Video | guild_core::media::Kind::Gif => self.video_still(a, cx).0,
            _ => None,
        }
    }

    /// Its message, in its chat.
    fn go_to_stored(&mut self, r: &FileRow, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(group) = group_id(&r.group) else { return };
        let target = MessageRef { group, author: Aci(r.author.clone()), sent_at: r.sent_at };
        self.go_to(r.server.clone(), r.group.clone(), r.thread.clone(), window, cx);
        match r.thread {
            Some(_) => self.show_in_thread(target, window, cx),
            None => self.jump_to(&target, cx),
        }
    }
}

impl Render for ManageStorage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let max_h = (window.viewport_size().height - px(200.)).max(px(240.));
        if let Some(r) = self.one.clone() {
            return self.one(r, cx).into_any_element();
        }
        if let Some(f) = self.files.as_ref() {
            let (title, line, which, state) = (f.title.clone(), f.line.clone(), f.which.clone(), f.list.clone());
            return div()
                .flex()
                .flex_col()
                .child(self.head(title, line, cx).child(
                    div().debug_selector(|| "storage-delete-all".into()).child(Button::new("storage-delete-all").small().danger().label(words::DELETE_ALL.text()).on_click(cx.listener(move |this, _, w, cx| this.delete(which.clone(), w, cx)))),
                ))
                .child(list(state, cx.processor(|this, ix: usize, _, cx| this.file_line(ix, cx))).w_full().h((max_h - px(80.)).min(px(520.))))
                .child(div().pt_2().text_sm().text_color(t::muted()).words(words::NOTE.text()))
                .into_any_element();
        }
        div()
            .id("storage-body")
            .max_h(max_h)
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .pr_1()
            .child(match self.takes.clone() {
                None => div().py_8().text_center().text_color(t::muted()).words(words::LOADING.text()),
                Some(Err(why)) => div().py_8().text_center().text_color(t::muted()).words(why),
                Some(Ok(u)) => self.overview(&u, cx),
            })
            .into_any_element()
    }
}
