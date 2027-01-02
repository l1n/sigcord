//! The story composer, Signal Desktop's: a text story (its words, one of
//! Signal's five styles, a text colour, the text's background None /
//! Background / Inverse, and one of the eight card backgrounds) or a photo
//! or video from a file (a photo takes a caption; a video none, and no
//! longer than 30 seconds), sent to My Story or a group, or several.

use super::*;
use guild_core::stories::{backgrounds, Destination, Draft, TextStory, MY_STORY};
use std::collections::BTreeSet;

// Signal's styles, the text colours and the longest text are core's
// (guild_core::story_compose), the phone's too.
use guild_core::story_compose::{self as compose, COLORS, MAX_TEXT, STYLES};

/// A photo or a video picked to post.
struct Picked {
    path: PathBuf,
    video: bool,
    image: Option<Arc<Image>>,
    /// Seconds, once read.
    length: Option<f64>,
}

pub(in crate::app) struct Compose {
    file: Option<Picked>,
    style: usize,
    bg: usize,
    color: usize,
    text_bg: logic::TextBg,
    to: BTreeSet<String>,
    dests: Vec<Destination>,
    sending: bool,
    error: Option<String>,
}

impl Compose {
    fn text_story(&self, text: &str) -> TextStory {
        let colors = logic::text_colors(self.text_bg, COLORS[self.color % COLORS.len()]);
        TextStory {
            text: text.chars().take(MAX_TEXT).collect(),
            style: STYLES[self.style % STYLES.len()],
            color: Some(colors.text),
            text_background: colors.fill,
            background: backgrounds().get(self.bg).cloned().unwrap_or_default(),
            preview: None,
        }
    }

    fn too_long(&self) -> bool {
        self.file.as_ref().is_some_and(|f| f.video && f.length.is_some_and(|l| compose::too_long((l * 1000.) as u64)))
    }
}

impl GuildApp {
    pub(super) fn open_story_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_viewer_video(cx);
        let dests = self.client.story_destinations();
        let Some(s) = self.stories.open.as_mut() else { return };
        let to: BTreeSet<String> = dests.iter().find(|d| d.id == MY_STORY).or(dests.first()).map(|d| d.id.clone()).into_iter().collect();
        s.page = Page::Compose(Box::new(Compose { file: None, style: 0, bg: 0, color: 0, text_bg: logic::TextBg::None, to, dests, sending: false, error: None }));
        let (text, caption) = (s.text.clone(), s.caption.clone());
        text.update(cx, |t, cx| t.set_value("", window, cx));
        caption.update(cx, |t, cx| t.set_value("", window, cx));
        cx.notify();
    }

    fn compose(&mut self) -> Option<&mut Compose> {
        match self.stories.open.as_mut().map(|s| &mut s.page) {
            Some(Page::Compose(c)) => Some(c),
            _ => None,
        }
    }

    fn pick_story_file(&mut self, cx: &mut Context<Self>) {
        let rx = crate::dialogs::choose(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(W.choose.text().into()) }, cx);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |a, cx| a.story_file_picked(path, cx));
        })
        .detach();
    }

    fn story_file_picked(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let kind = guild_core::outbox::content_type_of(&path.to_string_lossy());
        let video = kind.starts_with("video/");
        let Some(c) = self.compose() else { return };
        if !video && !kind.starts_with("image/") {
            c.error = Some(W.kinds.to_string());
            cx.notify();
            return;
        }
        c.error = None;
        c.file = Some(Picked { path: path.clone(), video, image: None, length: None });
        // Its picture, or its length, read off the UI thread.
        let task = cx.background_executor().spawn(async move {
            if video {
                (None, player::probe(&path, (360, 640)).ok().and_then(|p| p.duration))
            } else {
                let bytes = std::fs::read(&path).ok();
                (bytes.and_then(|b| media::image_format(&b).map(|f| Arc::new(Image::from_bytes(f, b)))), None)
            }
        });
        cx.spawn(async move |this, cx| {
            let (image, length) = task.await;
            let _ = this.update(cx, |a, cx| {
                if let Some(f) = a.compose().and_then(|c| c.file.as_mut()) {
                    f.image = image;
                    f.length = length;
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn post_story_now(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.stories.open.as_ref() else { return };
        let (text, caption) = (s.text.read(cx).value().to_string(), s.caption.read(cx).value().to_string());
        let Some(c) = self.compose() else { return };
        if c.sending || c.to.is_empty() || c.too_long() {
            return;
        }
        let draft = match &c.file {
            Some(f) => Draft::File { path: f.path.to_string_lossy().into_owned(), caption: if f.video { String::new() } else { caption } },
            None if text.trim().is_empty() => return,
            None => Draft::Text(c.text_story(&text)),
        };
        c.sending = true;
        c.error = None;
        let to: Vec<String> = c.to.iter().cloned().collect();
        let client = self.client.clone();
        let h = self.rt.spawn(async move { client.post_story(draft, &to).await });
        cx.spawn(async move |this, cx| {
            let got = went(h.await);
            let _ = this.update(cx, |a, cx| match got {
                Ok(_) => {
                    a.to_story_list(cx);
                    a.story_note(W.sent.text(), cx);
                }
                Err(e) => {
                    if let Some(c) = a.compose() {
                        c.sending = false;
                        c.error = Some(words::not_sent(&e));
                    }
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn render_story_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let vp = title_bar::room(window).size;
        let (ww, wh) = (f32::from(vp.width), f32::from(vp.height));
        let Some(s) = self.stories.open.as_ref() else { return div().into_any_element() };
        let (text_e, caption_e) = (s.text.clone(), s.caption.clone());
        let text = text_e.read(cx).value().to_string();
        let Page::Compose(c) = &s.page else { return div().into_any_element() };
        let story = c.text_story(&text);
        let (has_file, video, style, bg, color, text_bg, sending, too_long) = (c.file.is_some(), c.file.as_ref().is_some_and(|f| f.video), c.style, c.bg, c.color, c.text_bg, c.sending, c.too_long());
        let image = c.file.as_ref().and_then(|f| f.image.clone());
        let length = c.file.as_ref().and_then(|f| f.length);
        let error = c.error.clone();
        let to = c.to.clone();
        let dests = c.dests.clone();
        let ready = !to.is_empty() && !sending && !too_long && (has_file || !text.trim().is_empty());

        // The preview, as it'll look.
        let (cw, ch) = logic::card_size((ww - 380. - 96.).max(120.), (wh - 96.).max(200.));
        let preview: AnyElement = match (has_file, image) {
            (false, _) => card::text_card(&story, None, cw, ch, true, cx).into_any_element(),
            (true, Some(i)) => img(i).size_full().object_fit(ObjectFit::Contain).into_any_element(),
            (true, None) if video => card::note(compose::file_label(true, None), "film"),
            (true, None) => card::note(guild_core::chat_pages::media::WORDS.loading.text(), "loader"),
        };
        let stage = div()
            .flex_1()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0x111214))
            .child(div().w(px(cw)).h(px(ch)).rounded(px(12.)).overflow_hidden().bg(rgb(0x000000)).child(preview));

        let label = |s: guild_core::chat_pages::Heading| div().pt_3().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(s.text());
        let tab = |id: &'static str, icon: &'static str, text: &'static str, on: bool| {
            div()
                .id(id)
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .gap_1p5()
                .py_1p5()
                .rounded(px(6.))
                .cursor_pointer()
                .when(on, |d| d.bg(t::hover_strong()).text_color(t::text_strong()))
                .when(!on, |d| d.text_color(t::muted()).hover(|s| s.bg(t::hover())))
                .child(tw::icon(icon, px(16.)))
                .child(text)
                .says_tab(text, on)
        };
        let tabs = div()
            .flex()
            .gap_1()
            .p_1()
            .rounded(px(8.))
            .bg(t::chat())
            .child(tab("story-kind-text", "type", W.text.text(), !has_file).on_click(cx.listener(|this, _, _, cx| {
                if let Some(c) = this.compose() {
                    c.file = None;
                    c.error = None;
                }
                cx.notify();
            })))
            .child(tab("story-kind-file", "image", W.file.text(), has_file).on_click(cx.listener(|this, _, _, cx| this.pick_story_file(cx))));

        let choices = compose::words();
        let mut form = div().flex().flex_col();
        if has_file {
            form = form
                .child(label(W.file_heading))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(tw::icon(if video { "film" } else { "image" }, px(18.)).text_color(t::muted()))
                        // Its kind and length ("Video · 0:04"), never its name:
                        // Android's photo picker keeps that from the phone, so
                        // core names it the same everywhere.
                        .child(div().flex_1().min_w(px(0.)).truncate().text_color(t::text_strong()).words(compose::file_label(video, length.map(|l| (l * 1000.) as u64)))),
                )
                .when(too_long, |d| d.child(div().pt_1().text_sm().text_color(t::danger_text()).words(choices.too_long.clone())));
            if video {
                form = form.child(div().pt_2().text_sm().text_color(t::muted()).words(choices.video_note.clone()));
            } else {
                form = form.child(label(W.caption)).child(div().rounded(px(4.)).bg(t::input_bg()).px_2().py_1().child(TextBox::new(&caption_e).appearance(false)));
            }
        } else {
            let count = text.chars().count();
            form = form
                .child(label(W.text_heading))
                .child(div().rounded(px(4.)).bg(t::input_bg()).px_2().py_1().child(TextBox::new(&text_e).appearance(false)))
                .children(compose::text_count(count).map(|n| div().text_xs().text_color(if count > MAX_TEXT { t::danger_text() } else { t::muted() }).words(n)))
                .child(label(W.style))
                .child(div().flex().flex_wrap().gap_1().children(choices.styles.iter().enumerate().map(|(i, choice)| {
                    let (st, name) = (choice.style, SharedString::from(choice.label.clone()));
                    let probe = TextStory { style: st, ..Default::default() };
                    let l = guild_core::stories::text_layout(&probe);
                    div()
                        .id(("story-style", i))
                        .px_2()
                        .py_1()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(if i == style { t::accent() } else { t::border() })
                        .cursor_pointer()
                        .font_family(family(&l.family))
                        .when(l.bold, |d| d.font_weight(FontWeight::BOLD))
                        .text_color(t::text_strong())
                        .child(name.clone())
                        .says_tab(name, i == style)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(c) = this.compose() {
                                c.style = i;
                            }
                            cx.notify();
                        }))
                })))
                .child(label(W.background))
                .child(div().flex().flex_wrap().gap_2().children(backgrounds().into_iter().enumerate().map(|(i, b)| {
                    card::swatch(&b, div())
                        .id(("story-bg", i))
                        .size(px(28.))
                        .rounded_full()
                        .border_2()
                        .border_color(if i == bg { t::text_strong() } else { t::sidebar() })
                        .cursor_pointer()
                        .says_tab(guild_core::spoken::does(guild_core::spoken::Does::Background, &(i + 1).to_string()), i == bg)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(c) = this.compose() {
                                c.bg = i;
                            }
                            cx.notify();
                        }))
                })))
                .child(label(W.text_color))
                .child(div().flex().flex_wrap().gap_2().children(COLORS.iter().enumerate().map(|(i, c)| {
                    div()
                        .id(("story-color", i))
                        .size(px(24.))
                        .rounded_full()
                        .bg(rgba(logic::argb_to_rgba(*c)))
                        .border_2()
                        .border_color(if i == color { t::accent() } else { t::border() })
                        .cursor_pointer()
                        .says_tab(guild_core::spoken::color(*c), i == color)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(c) = this.compose() {
                                c.color = i;
                            }
                            cx.notify();
                        }))
                })))
                .child(label(W.text_background))
                .child(Button::new("story-text-bg").small().outline().label(text_bg.label()).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(c) = this.compose() {
                        c.text_bg = c.text_bg.next();
                    }
                    cx.notify();
                })));
        }

        let mut send_to = div().flex().flex_col().gap_1();
        for (i, d) in dests.iter().enumerate() {
            let (id, on) = (d.id.clone(), to.contains(&d.id));
            send_to = send_to.child(
                div()
                    .id(("story-to", i))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1p5()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover()))
                    .child(tw::icon(if on { "square-check" } else { "square" }, px(18.)).text_color(if on { t::accent() } else { t::muted() }))
                    .child(tw::icon(if d.is_group { "users" } else { "circle-dashed" }, px(16.)).text_color(t::muted()))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(div().text_color(t::text_strong()).truncate().child(SharedString::from(d.name.clone())))
                            .child(div().text_xs().text_color(t::muted()).truncate().child(SharedString::from(d.detail.clone()))),
                    )
                    .says_row(Role::CheckBox, guild_core::spoken::line([d.name.clone(), d.detail.clone()])).aria_toggled(on.into())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(c) = this.compose() {
                            if !c.to.remove(&id) {
                                c.to.insert(id.clone());
                            }
                        }
                        cx.notify();
                    })),
            );
        }

        let panel = div()
            .w(px(380.))
            .h_full()
            .flex()
            .flex_col()
            .bg(t::sidebar())
            .border_r_1()
            .border_color(t::border())
            .child(
                div()
                    .h(px(56.))
                    .px_4()
                    .flex()
                    .items_center()
                    .gap_2()
                    .border_b_1()
                    .border_color(t::border())
                    .child(Self::icon_btn("story-compose-back", "arrow-left", buttons::BACK.text(), false).on_click(cx.listener(|this, _, _, cx| this.to_story_list(cx))))
                    .child(div().flex_1().text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words(W.new.text())),
            )
            .child(
                div()
                    .id("story-compose-form")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .p_4()
                    .flex()
                    .flex_col()
                    .child(tabs)
                    .child(form)
                    .child(label(W.to))
                    .child(send_to)
                    .children(error.map(|e| div().pt_2().text_sm().text_color(t::danger_text()).words(e))),
            )
            .child(
                div().p_3().border_t_1().border_color(t::border()).flex().justify_end().child(
                    Button::new("story-send")
                        .primary()
                        .label(if sending { W.sending } else { W.send }.text())
                        .disabled(!ready)
                        .on_click(cx.listener(|this, _, _, cx| this.post_story_now(cx))),
                ),
            );
        div().size_full().flex().child(panel).child(stage).into_any_element()
    }
}
