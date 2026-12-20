//! Discord's forum channels: a list of posts (each one a thread) in place
//! of the chat, tag filters across the top, New Post, and retagging for
//! whoever manages a post. Opening a post shows it in the thread panel.
//! Media channels are forums whose posts each carry a picture or video:
//! a grid of covers.

use super::*;
use crate::forms::{chip, input, label, value};
use gpui_kit::component::button::*;
use gpui_kit::component::{Sizable as _, WindowExt as _};

/// A post's preview (core leaves the title out).
fn preview_of(p: &ThreadView) -> String {
    p.preview.trim().to_string()
}

fn tag_pill(text: &str) -> Div {
    div().px_1p5().py_0p5().rounded(px(10.)).bg(t::hover_strong()).text_xs().text_color(t::text()).child(tw::line(text, px(14.)))
}

impl GuildApp {
    /// The post list that replaces a forum's messages.
    pub(super) fn render_forum(&mut self, ch: &ChannelView, cx: &mut Context<Self>) -> AnyElement {
        let Ok(g) = group_id(&ch.group) else { return div().into_any_element() };
        let posts = self.client.threads(&g);
        // A filter for a tag the forum no longer has shows everything.
        let filter = self.forum_filter.clone().filter(|f| ch.tags.contains(f));
        let shown: Vec<&ThreadView> = posts.iter().filter(|p| filter.as_ref().is_none_or(|f| p.tags.contains(f))).collect();

        let mut chips = div().flex().flex_wrap().items_center().gap_1();
        if !ch.tags.is_empty() {
            chips = chips.child(chip("forum-all", "All", filter.is_none()).on_click(cx.listener(|this, _, _, cx| {
                this.forum_filter = None;
                cx.notify();
            })));
            for (i, tag) in ch.tags.iter().cloned().enumerate() {
                let on = filter.as_ref() == Some(&tag);
                chips = chips.child(chip(("forum-tag", i), tag.clone(), on).on_click(cx.listener(move |this, _, _, cx| {
                    this.forum_filter = if on { None } else { Some(tag.clone()) };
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
                d.child(Button::new("new-post").primary().label("New Post").on_click(cx.listener(move |this, _, w, cx| {
                    // Rules first, then posting.
                    if this.must_agree() {
                        this.open_rules(w, cx)
                    } else {
                        this.open_new_post(group.clone(), tags.clone(), media, w, cx)
                    }
                })))
            });

        let mut list = div().id("forum-posts").flex_1().overflow_y_scroll().px_4().pb_4().flex().gap_2();
        list = if media { list.flex_row().flex_wrap().content_start() } else { list.flex_col() };
        for (i, p) in shown.iter().enumerate() {
            if media {
                let tile = self.media_tile(i, p, cx);
                list = list.child(tile);
                continue;
            }
            let id = p.id.clone();
            let replies = match p.count {
                0 => "No replies".to_string(),
                1 => "1 reply".to_string(),
                n => format!("{n} replies"),
            };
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
                    .child(div().flex().items_center().gap_1().child(tw::icon("message-square", px(14.)).text_color(t::faint())).child(SharedString::from(replies)))
                    .child(tw::line(&format!("{} · {}", p.created_by_name, crate::local_time::when_label(p.last_at)), px(14.)))
                    .into_any_element(),
            };
            let title = if p.sending.is_some() { t::muted() } else { t::text_strong() };
            list = list.child(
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
                            .when(p.archived, |d| d.child(tag_pill("Archived"))),
                    )
                    .when(!p.tags.is_empty(), |d| d.child(div().flex().flex_wrap().gap_1().children(p.tags.iter().map(|t| tag_pill(t)))))
                    .when(!preview_of(p).is_empty(), |d| d.child(div().text_sm().text_color(t::muted()).line_clamp(2).text_ellipsis().child(SharedString::from(preview_of(p)))))
                    .child(footer)
                    .on_click(cx.listener(move |this, _, w, cx| this.open_thread(id.clone(), w, cx))),
            );
        }
        if shown.is_empty() {
            list = list.child(
                div()
                    .py_12()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .w_full()
                    .child(div().size(px(72.)).rounded_full().bg(t::sidebar()).flex().items_center().justify_center().child(tw::icon(if media { "image" } else { "message-square-text" }, px(36.)).text_color(t::faint())))
                    .child(div().text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(if posts.is_empty() { "No posts yet" } else { "No posts with that tag" }))
                    .child(div().text_sm().text_color(t::muted()).child(match (posts.is_empty(), media) {
                        (true, true) => "Share a picture or video: each post gets its own thread for replies.",
                        (true, false) => "Start one: each post gets its own thread for replies.",
                        _ => "Pick another tag, or All.",
                    })),
            );
        }
        div().flex_1().min_h(px(0.)).flex().flex_col().child(top).child(list).into_any_element()
    }

    /// A media post: its cover (picture, or a tile for a video), title,
    /// tags and replies. Ours on its way: the cover faded, with its upload
    /// (or "Couldn't send", Retry and Delete) over its foot, as a file's.
    fn media_tile(&mut self, i: usize, p: &ThreadView, cx: &mut Context<Self>) -> AnyElement {
        const W: f32 = 220.;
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
        let replies = match p.count {
            0 => "No replies".to_string(),
            1 => "1 reply".to_string(),
            n => format!("{n} replies"),
        };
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
                            .child(SharedString::from(format!("{replies} · {}", p.created_by_name))),
                    ),
            )
            .on_click(cx.listener(move |this, _, w, cx| this.open_thread(id.clone(), w, cx)))
            .into_any_element()
    }

    pub(super) fn open_new_post(&mut self, group: String, tags: Vec<String>, media: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.open_new_post_with(group, tags, media, None, window, cx)
    }

    /// New Post, with its picture or video already chosen (`file`).
    pub(super) fn open_new_post_with(&mut self, group: String, tags: Vec<String>, media: bool, file: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(g) = group_id(&group) else { return };
        let form = cx.new(|cx| PostForm {
            title: input(window, cx, "Title", ""),
            body: input(window, cx, if media { "Say something about it (optional)" } else { "What's it about?" }, ""),
            tags,
            picked: vec![],
            error: None,
            media,
            file,
        });
        form.update(cx, |f, cx| f.title.update(cx, |s, cx| s.focus(window, cx)));
        let app = cx.entity();
        window.open_dialog(cx, move |d, _, _| {
            let (form2, app2) = (form.clone(), app.clone());
            let ok = Button::new("post-ok").primary().label("Post").on_click(move |_, w, cx| {
                let (title, body, tags, file) = {
                    let f = form2.read(cx);
                    (value(&f.title, cx), value(&f.body, cx), f.picked.clone(), f.file.clone())
                };
                let missing = if title.is_empty() {
                    Some("Give the post a title.")
                } else if media && file.is_none() {
                    Some("Choose a picture or video to post.")
                } else {
                    None
                };
                if let Some(m) = missing {
                    form2.update(cx, |f, cx| {
                        f.error = Some(m.into());
                        cx.notify()
                    });
                    return;
                }
                w.close_dialog(cx);
                app2.update(cx, |a, cx| {
                    let c = a.client.clone();
                    let h = a.rt.spawn(async move {
                        // Shows at once; a failure stays in the list to retry.
                        match file {
                            Some(path) => c.start_media_post(&g, &title, &body, &tags, &path.to_string_lossy()).await,
                            None => c.start_post(&g, &title, &body, &tags).await,
                        }
                    });
                    cx.spawn_in(w, async move |this, cx| {
                        let res = h.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| moderation::error_text(&e)));
                        let _ = this.update_in(cx, |a, w, cx| match res {
                            Ok(id) => a.open_thread(id, w, cx),
                            Err(e) => a.notify_error(e, cx),
                        });
                    })
                    .detach();
                });
            });
            d.title("New Post").w(px(520.)).child(form.clone()).footer(
                div().flex().justify_end().gap_2().pt_3().child(Button::new("post-cancel").ghost().label("Cancel").on_click(|_, w, cx| w.close_dialog(cx))).child(ok),
            )
        });
    }

    /// Retag a post (its forum's tags only).
    pub(super) fn open_post_tags(&mut self, id: String, current: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.server_id() else { return };
        let tags = self.current_channel().map(|c| c.tags.clone()).unwrap_or_default();
        let picker = cx.new(|_| TagPicker { tags, picked: current });
        let app = cx.entity();
        window.open_dialog(cx, move |d, _, _| {
            let (p2, app2, sid2, id2) = (picker.clone(), app.clone(), sid.clone(), id.clone());
            let ok = Button::new("tags-ok").primary().label("Save").on_click(move |_, w, cx| {
                let tags = p2.read(cx).picked.clone();
                let (sid, id) = (sid2.clone(), id2.clone());
                app2.update(cx, |a, cx| a.run(cx, move |c| async move { c.set_thread_tags(&sid, &id, &tags).await }));
                w.close_dialog(cx);
            });
            d.title("Post Tags").w(px(420.)).child(picker.clone()).footer(
                div().flex().justify_end().gap_2().pt_3().child(Button::new("tags-cancel").ghost().label("Cancel").on_click(|_, w, cx| w.close_dialog(cx))).child(ok),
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
    title: Entity<InputState>,
    body: Entity<InputState>,
    tags: Vec<String>,
    picked: Vec<String>,
    error: Option<String>,
    /// A media channel's post: its picture or video.
    media: bool,
    file: Option<PathBuf>,
}

impl PostForm {
    fn pick_file(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Choose a picture or video".into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let _ = this.update(cx, |f, cx| {
                f.file = paths.into_iter().next();
                f.error = None;
                cx.notify()
            });
        })
        .detach();
    }
}

impl Render for PostForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chips = tag_chips(&self.tags.clone(), &self.picked.clone(), cx, |f: &mut PostForm| &mut f.picked);
        let is_image = self.file.as_ref().is_some_and(|p| media::image_format(&std::fs::read(p).unwrap_or_default()).is_some());
        let file_row = self.media.then(|| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(match (&self.file, is_image) {
                    (Some(p), true) => div().size(px(64.)).rounded(px(6.)).overflow_hidden().child(img(p.clone()).size(px(64.)).object_fit(ObjectFit::Cover)),
                    (Some(_), false) => div().size(px(64.)).rounded(px(6.)).bg(t::hover_strong()).flex().items_center().justify_center().child(tw::icon("film", px(24.)).text_color(t::muted())),
                    (None, _) => div().size(px(64.)).rounded(px(6.)).border_1().border_dashed().border_color(t::border()).flex().items_center().justify_center().child(tw::icon("image-plus", px(24.)).text_color(t::faint())),
                })
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().text_sm().text_color(t::text()).child(SharedString::from(
                            self.file.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "No file chosen".into()),
                        )))
                        .child(Button::new("post-file").small().label(if self.file.is_some() { "Change…" } else { "Choose Picture or Video…" }).on_click(cx.listener(|f, _, _, cx| f.pick_file(cx)))),
                )
        });
        div()
            .flex()
            .flex_col()
            .when(self.media, |d| d.child(label("PICTURE OR VIDEO")))
            .children(file_row)
            .child(label("POST TITLE"))
            .child(Input::new(&self.title))
            .child(label("MESSAGE"))
            .child(Input::new(&self.body))
            .when(!self.tags.is_empty(), |d| d.child(label("TAGS")).child(chips))
            .child(div().pt_2().text_xs().text_color(t::faint()).child("The post goes to the channel's Signal group, headed by its title; replies gather in its thread."))
            .when_some(self.error.clone(), |d, e| d.child(div().pt_2().text_sm().text_color(t::danger_text()).child(SharedString::from(e))))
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
            .child(div().text_sm().text_color(t::muted()).child(if self.tags.is_empty() { "This forum has no tags. Add some in its channel settings." } else { "Pick the tags that fit this post." }))
            .child(chips)
    }
}
