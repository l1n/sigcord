//! Discord's forum channels: a list of posts (each one a thread) in place
//! of the chat, tag filters across the top, New Post, and retagging for
//! whoever manages a post. Opening a post shows it in the thread panel.
//! Media channels are forums whose posts each carry a picture or video:
//! a grid of covers.

use super::*;
use guild_core::forum_words;
use crate::forms::{chip, label, value};
use gpui_kit::component::button::*;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{Sizable as _, WindowExt as _};

/// A post's preview (core leaves the title out).
fn preview_of(p: &ThreadView) -> String {
    p.preview.trim().to_string()
}

fn tag_pill(text: &str) -> Div {
    div().px_1p5().py_0p5().rounded(px(10.)).bg(t::hover_strong()).text_xs().text_color(t::text()).child(tw::line(text, px(14.)))
}

/// How wide a media post's tile is.
const TILE: f32 = 220.;

impl GuildApp {
    /// The post list that replaces a forum's messages.
    pub(super) fn render_forum(&mut self, ch: &ChannelView, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Ok(g) = group_id(&ch.group) else { return div().into_any_element() };
        let posts = self.client.threads(&g);
        // Core's filter (the phone's too): posts with any tag picked; a tag
        // the forum no longer has doesn't count.
        let all_tags: Vec<Vec<String>> = posts.iter().map(|p| p.tags.clone()).collect();
        let shown: Vec<&ThreadView> = forum_words::shown(&all_tags, &ch.tags, &self.forum_filter).into_iter().map(|i| &posts[i]).collect();
        let none_picked = !self.forum_filter.iter().any(|t| ch.tags.contains(t));

        let mut chips = div().flex().flex_wrap().items_center().gap_1();
        if !ch.tags.is_empty() {
            chips = chips.child(chip("forum-all", guild_core::chat_pages::posts::WORDS.all.text(), none_picked).on_click(cx.listener(|this, _, _, cx| {
                this.forum_filter.clear();
                cx.notify();
            })));
            for (i, tag) in ch.tags.iter().cloned().enumerate() {
                let on = self.forum_filter.contains(&tag);
                chips = chips.child(chip(("forum-tag", i), tag.clone(), on).on_click(cx.listener(move |this, _, _, cx| {
                    if on {
                        this.forum_filter.retain(|t| *t != tag);
                    } else {
                        this.forum_filter.push(tag.clone());
                    }
                    cx.notify();
                })));
            }
        }
        let (group, tags) = (ch.group.clone(), ch.tags.clone());
        let media = ch.kind == "media";
        let top = div()
            .px_4()
            .pt_4()
            .pb_2()
            .flex()
            .items_center()
            .gap_3()
            .child(div().flex_1().min_w(px(0.)).child(chips))
            .when(ch.can_send || (ch.joined && self.must_agree()), |d| {
                d.child(Button::new("new-post").primary().label(forum_words::NEW_POST.text()).on_click(cx.listener(move |this, _, w, cx| {
                    // Rules first, then posting.
                    if this.must_agree() {
                        this.open_rules(w, cx)
                    } else {
                        this.open_new_post(group.clone(), tags.clone(), media, w, cx)
                    }
                })))
            });

        let list = div().id("forum-posts").flex_1().px_4();
        let list = if shown.is_empty() {
            let empty = forum_words::empty(!posts.is_empty(), media);
            list.pb_4().flex().flex_col().child(
                div()
                    .py_12()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .w_full()
                    .child(div().size(px(72.)).rounded_full().bg(t::sidebar()).flex().items_center().justify_center().child(tw::icon(if media { "image" } else { "message-square-text" }, px(36.)).text_color(t::faint())))
                    .child(div().text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words(empty.title))
                    .child(div().text_sm().text_color(t::muted()).words(empty.body)),
            )
            .into_any_element()
        } else {
            let mut long = self.nav.posts.take().unwrap_or_default();
            // (The last has the room under a row as well.)
            let list = list.pb_2();
            let list = if media {
                // Also of posts out of sight, as a chat's files are
                // (downloads.rs, see_held).
                for a in shown.iter().filter_map(|p| p.cover.as_ref()) {
                    if !a.content_type.starts_with("video/") && self.comes(a) {
                        self.attachment_image(&AttSrc::Remote(a.clone()), cx);
                    }
                }
                // As many tiles to a row as there's room for.
                let per = (((self.width_there() - 32. + long::GAP) / (TILE + long::GAP)) as usize).max(1);
                let keys: Vec<_> = shown.chunks(per).map(|r| long::key(&r[0].id)).collect();
                long.draw(&ch.group, list, &keys, window, cx, |r, cx| {
                    let tiles = shown.iter().enumerate().skip(r * per).take(per).map(|(i, p)| self.media_tile(i, p, cx));
                    div().flex().flex_wrap().gap(px(long::GAP)).children(tiles).into_any_element()
                })
            } else {
                let keys: Vec<_> = shown.iter().map(|p| long::key(&p.id)).collect();
                long.draw(&ch.group, list, &keys, window, cx, |i, cx| self.post_row(i, shown[i], cx))
            };
            self.nav.posts = Some(long);
            list
        };
        div().flex_1().min_h(px(0.)).flex().flex_col().child(top).child(list).into_any_element()
    }

    /// A post of a forum: its title, tags, first words, and who and how many.
    fn post_row(&mut self, i: usize, p: &ThreadView, cx: &mut Context<Self>) -> AnyElement {
        let id = p.id.clone();
        // Core's words, the phone's too.
        let lt = crate::local_time::local;
        let foot = forum_words::post_words(p.count, &p.created_by_name, Some(lt(p.last_at)), lt(crate::local_time::now_ms()), crate::local_time::clock24());
        // Ours on its way (or failed): its state in place of the replies.
        let footer = match p.sending.clone() {
            Some(s) => self.render_post_sending(i, p, &s, cx),
            None => div()
                .pt_1()
                .flex()
                .items_center()
                .gap_3()
                .text_xs()
                .text_color(t::faint())
                .child(div().flex().items_center().gap_1().child(tw::icon("message-square", px(14.)).text_color(t::faint())).words(foot.replies))
                .child(tw::line(&foot.line, px(14.)))
                .into_any_element(),
        };
        let title = if p.sending.is_some() { t::muted() } else { t::text_strong() };
        div()
            .id(("post", i))
            .p_4()
            .rounded(px(8.))
            .bg(t::sidebar())
            .border_1()
            .border_color(t::border())
            .flex()
            .flex_col()
            .gap_1p5()
            .cursor_pointer()
            .hover(|s| s.border_color(t::faint()).bg(t::hover()))
            .when(p.archived, |d| d.opacity(0.7))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(0.)).text_base().font_weight(FontWeight::BOLD).text_color(title).child(tw::line(&p.name, px(18.))))
                    .when(p.archived, |d| d.child(tag_pill(forum_words::ARCHIVED.text()))),
            )
            .when(!p.tags.is_empty(), |d| d.child(div().flex().flex_wrap().gap_1().children(p.tags.iter().map(|t| tag_pill(t)))))
            .when(!preview_of(p).is_empty(), |d| d.child(div().text_sm().text_color(t::muted()).line_clamp(2).text_ellipsis().child(SharedString::from(preview_of(p)))))
            .child(footer)
            .says(guild_core::spoken::line([p.name.clone(), preview_of(p), guild_core::forum_words::replies(p.count), p.created_by_name.clone()]))
            .on_click(cx.listener(move |this, _, w, cx| this.open_thread(id.clone(), w, cx)))
            // Developer Mode's ids (copy_ids.rs).
            .on_mouse_down(MouseButton::Right, {
                let p = ThreadView::clone(p);
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| this.open_thread_menu(&p, ev.position, cx))
            })
            .into_any_element()
    }

    /// A media post: its cover (picture, or a tile for a video), title,
    /// tags and replies. Ours on its way: the cover faded, with its upload
    /// (or "Couldn't send", Retry and Delete) over its foot, as a file's.
    fn media_tile(&mut self, i: usize, p: &ThreadView, cx: &mut Context<Self>) -> AnyElement {
        const W: f32 = TILE;
        const H: f32 = 180.;
        let id = p.id.clone();
        let cover: AnyElement = match p.cover.clone() {
            Some(a) if a.content_type.starts_with("video/") => div()
                .size_full()
                .bg(rgb(0x111214))
                .flex()
                .items_center()
                .justify_center()
                .child(div().size(px(48.)).rounded_full().bg(rgba(0x000000aa)).flex().items_center().justify_center().child(tw::icon("play", px(22.)).text_color(t::on_fill())))
                .into_any_element(),
            // Waits to be asked for (downloads.rs): the post shows it.
            Some(a) if !self.comes(&a) => div().size_full().flex().items_center().justify_center().child(tw::icon("arrow-down", px(32.)).text_color(t::faint())).into_any_element(),
            Some(a) => match self.attachment_image(&AttSrc::Remote(a), cx) {
                Some(Loaded::Image(image, _)) => img(image).w(px(W)).h(px(H)).object_fit(ObjectFit::Cover).into_any_element(),
                Some(_) => div().size_full().flex().items_center().justify_center().child(tw::icon("file", px(32.)).text_color(t::faint())).into_any_element(),
                None => div().size_full().bg(t::hover_strong()).into_any_element(),
            },
            None => div().size_full().flex().items_center().justify_center().child(tw::icon("image-off", px(32.)).text_color(t::faint())).into_any_element(),
        };
        let cover = match p.sending.clone() {
            Some(s) => self.with_post_sending(i, p, &s, cover, cx),
            None => cover,
        };
        let replies = forum_words::replies(p.count);
        div()
            .id(("media-post", i))
            .w(px(W))
            .rounded(px(8.))
            .overflow_hidden()
            .bg(t::sidebar())
            .border_1()
            .border_color(t::border())
            .flex()
            .flex_col()
            .cursor_pointer()
            .hover(|s| s.border_color(t::faint()))
            .when(p.archived, |d| d.opacity(0.7))
            .child(div().w(px(W)).h(px(H)).overflow_hidden().bg(rgb(0x111214)).child(cover))
            .child(
                div()
                    .p_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_sm().font_weight(FontWeight::BOLD).text_color(if p.sending.is_some() { t::muted() } else { t::text_strong() }).child(tw::line(&p.name, px(16.))))
                    .when(!p.tags.is_empty(), |d| d.child(div().flex().flex_wrap().gap_1().children(p.tags.iter().map(|t| tag_pill(t)))))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_xs()
                            .text_color(t::faint())
                            .child(tw::icon("message-square", px(12.)).text_color(t::faint()))
                            .child(SharedString::from(guild_core::lang::facts([replies.as_str(), &p.created_by_name]))),
                    ),
            )
            .says(guild_core::spoken::line([p.name.clone(), forum_words::replies(p.count), p.created_by_name.clone()]))
            .on_click(cx.listener(move |this, _, w, cx| this.open_thread(id.clone(), w, cx)))
            .on_mouse_down(MouseButton::Right, {
                let p = ThreadView::clone(p);
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| this.open_thread_menu(&p, ev.position, cx))
            })
            .into_any_element()
    }

    pub(super) fn open_new_post(&mut self, group: String, tags: Vec<String>, media: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.open_new_post_with(group, tags, media, None, window, cx)
    }

    /// New Post, with its picture or video already chosen (`file`).
    pub(super) fn open_new_post_with(&mut self, group: String, tags: Vec<String>, media: bool, file: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(g) = group_id(&group) else { return };
        // Core's form and words, the phone's too.
        let channel = self.tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.group == group).map(|c| c.name.clone()).unwrap_or_default();
        let words = forum_words::post_form(&channel, media);
        // A picked file names the post while it has no title (the phone's too).
        let named = file.as_ref().and_then(|p| p.file_name()).map(|n| forum_words::title_from_file(&n.to_string_lossy())).unwrap_or_default();
        let app = cx.entity();
        self.close_lists();
        let body = cx.new(|cx| TextareaState::new(window, cx).placeholder(words.body_hint.clone()).auto_grow(3, 10));
        let form = cx.new(|cx| PostForm {
            title: super::events::capped(window, cx, "", &named, words.max),
            _subs: vec![
                // The composer's "@" and ":" lists (composer_lists.rs).
                cx.subscribe(&body, |f: &mut PostForm, body, ev: &InputEvent, cx| {
                    if matches!(ev, InputEvent::Change) {
                        f.app.update(cx, |a, cx| a.update_lists(ListsIn::Post(body.downgrade()), cx));
                    }
                }),
                cx.observe(&app, |_, _, cx| cx.notify()),
            ],
            app: app.clone(),
            body,
            tags,
            picked: vec![],
            error: None,
            media,
            file,
            words: words.clone(),
        });
        let title = form.read(cx).title.clone();
        window.open_dialog(cx, move |d, _, _| {
            let (form2, app2) = (form.clone(), app.clone());
            let ok = Button::new("post-ok").debug_selector(|| "post-ok".into()).primary().label(words.action.clone()).on_click(move |_, w, cx| {
                let (title, body, tags, file) = {
                    let f = form2.read(cx);
                    (value(&f.title, cx), rich::content_to_source(&f.body.read(cx).content()), f.picked.clone(), f.file.clone())
                };
                if let Some(m) = forum_words::post_problem(&title, media, file.is_some()) {
                    form2.update(cx, |f, cx| {
                        f.error = Some(m);
                        cx.notify()
                    });
                    return;
                }
                w.close_dialog(cx);
                app2.update(cx, |a, cx| {
                    a.close_lists();
                    let c = a.client.clone();
                    let h = a.rt.spawn(async move {
                        // Shows at once; a failure stays in the list to retry.
                        match file {
                            Some(path) => c.start_media_post(&g, &title, &body, &tags, &path.to_string_lossy()).await,
                            None => c.start_post(&g, &title, &body, &tags).await,
                        }
                    });
                    cx.spawn_in(w, async move |this, cx| {
                        let res = crate::outcome::of(h.await);
                        let _ = this.update_in(cx, |a, w, cx| match res {
                            Ok(id) => a.open_thread(id, w, cx),
                            Err(e) => a.notify_error(e, cx),
                        });
                    })
                    .detach();
                });
            });
            d.title(SharedString::from(words.title.clone())).w(px(520.)).child(form.clone()).footer(
                div().flex().justify_end().gap_2().pt_3().child(Button::new("post-cancel").ghost().label(guild_core::button_words::CANCEL.text()).on_click(|_, w, cx| w.close_dialog(cx))).child(ok),
            )
        });
        // After it opened: it remembers what had the focus before.
        title.update(cx, |s, cx| s.focus(window, cx));
    }

    /// Retag a post (its forum's tags only).
    pub(super) fn open_post_tags(&mut self, id: String, current: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.server_id() else { return };
        let tags = self.current_channel().map(|c| c.tags.clone()).unwrap_or_default();
        let picker = cx.new(|_| TagPicker { tags, picked: current });
        let app = cx.entity();
        window.open_dialog(cx, move |d, _, _| {
            let (p2, app2, sid2, id2) = (picker.clone(), app.clone(), sid.clone(), id.clone());
            let ok = Button::new("tags-ok").primary().label(guild_core::button_words::SAVE.text()).on_click(move |_, w, cx| {
                let tags = p2.read(cx).picked.clone();
                let (sid, id) = (sid2.clone(), id2.clone());
                app2.update(cx, |a, cx| a.run(cx, move |c| async move { c.set_thread_tags(&sid, &id, &tags).await }));
                w.close_dialog(cx);
            });
            d.title(guild_core::thread_words::POST_TAGS.text()).w(px(420.)).child(picker.clone()).footer(
                div().flex().justify_end().gap_2().pt_3().child(Button::new("tags-cancel").ghost().label(guild_core::button_words::CANCEL.text()).on_click(|_, w, cx| w.close_dialog(cx))).child(ok),
            )
        });
    }
}

fn tag_chips<V: 'static>(tags: &[String], picked: &[String], cx: &mut Context<V>, toggle: fn(&mut V) -> &mut Vec<String>) -> Div {
    let mut row = div().flex().flex_wrap().gap_1();
    for (i, tag) in tags.iter().cloned().enumerate() {
        let on = picked.contains(&tag);
        row = row.child(chip(("pick-tag", i), tag.clone(), on).on_click(cx.listener(move |v, _, _, cx| {
            let list = toggle(v);
            if on {
                list.retain(|t| *t != tag);
            } else {
                list.push(tag.clone());
            }
            cx.notify()
        })));
    }
    row
}

pub struct PostForm {
    app: Entity<GuildApp>,
    _subs: Vec<Subscription>,
    title: Entity<InputState>,
    body: Entity<TextareaState>,
    tags: Vec<String>,
    picked: Vec<String>,
    error: Option<String>,
    /// A media channel's post: its picture or video.
    media: bool,
    file: Option<PathBuf>,
    /// Core's words for it.
    words: forum_words::PostForm,
}

impl PostForm {
    /// The viewer's Remove: no picture or video, as before one was chosen.
    pub(super) fn drop_file(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        if self.file.as_deref() == Some(path) {
            self.file = None;
            cx.notify();
        }
    }

    fn pick_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = crate::dialogs::choose(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(self.words.choose.clone().into()) }, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let _ = this.update_in(cx, |f, w, cx| {
                f.file = paths.into_iter().next();
                f.error = None;
                // Its name titles the post while it has none (the phone's too).
                let name = f.file.as_ref().and_then(|p| p.file_name()).map(|n| forum_words::title_from_file(&n.to_string_lossy()));
                if let Some(name) = name.filter(|_| value(&f.title, cx).is_empty()) {
                    f.title.update(cx, |s, cx| s.set_value(name, w, cx));
                }
                cx.notify()
            });
        })
        .detach();
    }
}

impl Render for PostForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chips = tag_chips(&self.tags.clone(), &self.picked.clone(), cx, |f: &mut PostForm| &mut f.picked);
        let is_image = self.file.as_ref().is_some_and(|p| media::image_head(p).is_some());
        // A click on it opens it full size (viewer/waiting.rs).
        let (me, app) = (cx.entity(), self.app.clone());
        let file_row = self.media.then(|| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(viewer::opens_post_file(&me, &app, self.file.as_ref(), match (&self.file, is_image) {
                    (Some(p), true) => div().size(px(64.)).rounded(px(6.)).overflow_hidden().child(img(p.clone()).size(px(64.)).object_fit(ObjectFit::Cover)),
                    (Some(_), false) => div().size(px(64.)).rounded(px(6.)).bg(t::hover_strong()).flex().items_center().justify_center().child(tw::icon("film", px(24.)).text_color(t::muted())),
                    (None, _) => div().size(px(64.)).rounded(px(6.)).border_1().border_dashed().border_color(t::border()).flex().items_center().justify_center().child(tw::icon("image-plus", px(24.)).text_color(t::faint())),
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().text_sm().text_color(t::text()).words(
                            self.file.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| self.words.no_file.clone()),
                        ))
                        .child(
                            Button::new("post-file")
                                .small()
                                .label(if self.file.is_some() { self.words.change.clone() } else { self.words.choose.clone() })
                                .on_click(cx.listener(|f, _, w, cx| f.pick_file(w, cx))),
                        ),
                )
        });
        // Under the box: the dialog grows downwards, so what's typed stays
        // where it was as a list opens.
        let (body, whose) = (self.body.clone(), ListsIn::Post(self.body.downgrade()));
        let (body, lists) = self.app.update(cx, |a, cx| {
            let field = Textarea::new(&body).aria_label(self.words.body.clone()).token(|ctx, _, _| rich::token_pill(ctx.token().label().clone(), ctx.is_selected(), ctx.line_height()));
            let lists = a.render_lists(&whose, cx);
            (a.with_list_keys(div(), whose, cx).debug_selector(|| "post-body".into()).child(field), lists)
        });
        // Core's words, drawn as this app's labels are: capitals.
        let w = &self.words;
        div()
            .flex()
            .flex_col()
            .when(self.media, |d| d.child(label(guild_core::lang::capitals(&w.file).to_string())))
            .children(file_row)
            .child(label(guild_core::lang::capitals(&w.name).to_string()))
            .child(Input::new(&self.title).aria_label(w.name.clone()))
            .child(label(guild_core::lang::capitals(&w.body).to_string()))
            .child(body)
            .children(lists.map(|l| div().pt_1().child(l)))
            .when(!self.tags.is_empty(), |d| d.child(label(guild_core::lang::capitals(&w.tags).to_string())).child(chips))
            .child(div().pt_2().text_xs().text_color(t::faint()).words(w.note.clone()))
            .when_some(self.error.clone(), |d, e| d.child(div().pt_2().text_sm().text_color(t::danger_text()).words(e)))
    }
}

pub struct TagPicker {
    tags: Vec<String>,
    picked: Vec<String>,
}

impl Render for TagPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chips = tag_chips(&self.tags.clone(), &self.picked.clone(), cx, |p: &mut TagPicker| &mut p.picked);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_sm().text_color(t::muted()).child(if self.tags.is_empty() { guild_core::thread_words::TAGS_NONE.text() } else { guild_core::thread_words::TAGS_PICK.text() }))
            .child(chips)
    }
}
