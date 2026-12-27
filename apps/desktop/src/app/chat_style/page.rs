//! "Chat color & wallpaper" (docs/design/chat-colours.md): a dialog, for
//! all chats, a server or one chat. What's on it, and every word, is
//! core's (`guild_core::chat_style::page`), the phone's too.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _};
use guild_core::chat_style::custom::{self, Draft, Tone};
use guild_core::chat_style::page::{self as words, Page, PaperSwatch};
use guild_core::chat_style::Color;

const WIDTH: f32 = 560.;
const PREVIEW: f32 = 184.;

pub struct ChatStylePage {
    app: Entity<GuildApp>,
    client: Client,
    place: Place,
    picture: Picture,
    /// A colour being made or changed.
    editor: Option<Editor>,
    /// The custom colour that was right-clicked, for its three buttons;
    /// else they're the chosen one's.
    about: Option<String>,
    /// A photo is being read.
    busy: bool,
    /// Why it couldn't be used.
    said: Option<String>,
}

struct Editor {
    draft: Draft,
    /// Which of a gradient's two the sliders are for.
    second: bool,
    hue: Entity<SliderState>,
    saturation: Entity<SliderState>,
    direction: Entity<SliderState>,
}

/// Settings → Appearance's way in.
pub fn settings_row(app: Entity<GuildApp>) -> Div {
    let w = words::words();
    div()
        .pb_4()
        .flex()
        .items_center()
        .gap_4()
        .child(div().flex_1().min_w(px(0.)).child(div().text_color(t::text_strong()).words(w.title)).child(div().text_sm().text_color(t::muted()).words(w.note)))
        .child(div().flex_none().debug_selector(|| "chat-style-open".into()).child(Button::new("chat-style-open").small().label("Change").accessibility_label(says::of("Change", w.title)).on_click(move |_, w, cx| {
            app.update(cx, |a, cx| {
                open(cx.entity(), a, Place::All, w, cx);
            })
        })))
}

pub fn open(app: Entity<GuildApp>, this: &GuildApp, place: Place, window: &mut Window, cx: &mut App) -> Entity<ChatStylePage> {
    let client = this.client.clone();
    let form = cx.new(|cx| {
        // The app is told of every change (`Change::ChatStyle`).
        cx.observe(&app, |_, _, cx| cx.notify()).detach();
        cx.on_release(|p: &mut ChatStylePage, cx| p.picture.drop_image(cx)).detach();
        ChatStylePage { app, client, place, picture: Picture::default(), editor: None, about: None, busy: false, said: None }
    });
    let f2 = form.clone();
    window.open_dialog(cx, move |d, _, _| d.title(words::TITLE).w(px(WIDTH)).child(f2.clone()));
    form
}

/// Chosen: a ring, and a tick (not by colour alone). The tick is beside
/// what has the ring, not in it: a border is painted over its children.
fn ring(on: bool, d: Div) -> Div {
    let tick = || div().absolute().bottom(px(-3.)).right(px(-3.)).size(px(16.)).rounded_full().bg(t::accent()).flex().items_center().justify_center().child(tw::icon("check", px(10.)).text_color(t::on_accent()));
    div().relative().child(d.border_2().border_color(if on { t::accent() } else { rgba(0) })).when(on, |d| d.child(tick()))
}

/// One of two or three words, one of them on.
fn tab(id: &'static str, label: &'static str, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .px_3()
        .py_1()
        .rounded(px(6.))
        .cursor_pointer()
        .text_sm()
        .map(|d| if on { d.bg(t::accent()).text_color(t::on_accent()) } else { d.bg(t::chip()).text_color(t::text()).hover(|s| s.bg(t::hover_strong())) })
        .child(label)
        .says_tab(label, on)
}

/// A slider under the colours it goes through.
fn slider(label: &'static str, of: &Entity<SliderState>, track: &[u32]) -> Div {
    let strip = div().h(px(10.)).w_full().rounded_full().overflow_hidden().flex().children(track.windows(2).map(|w| div().flex_1().h_full().bg(fill(Ramp { degrees: 90, from: w[0], to: w[1] }))));
    div()
        .pt_3()
        .flex()
        .flex_col()
        .gap_1()
        // Spoken: the slider has its name.
        .child(div().text_sm().text_color(t::text_strong()).child(label))
        .when(!track.is_empty(), |d| d.child(strip))
        .child(div().child(Slider::new(of).accessibility_label(label)))
}

impl ChatStylePage {
    fn section(title: &'static str, value: String) -> Div {
        div()
            .pt_4()
            .pb_2()
            .flex()
            .items_baseline()
            .gap_2()
            .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(title.to_uppercase()))
            .child(div().text_sm().text_color(t::text()).words(value))
    }

    // ------------------------------------------------------------ choosing

    fn pick_photo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = crate::dialogs::choose(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Choose a wallpaper".into()) }, cx);
        let (rt, client, place) = (self.app.read(cx).rt.clone(), self.client.clone(), self.place.clone());
        // The biggest this window can be.
        let scale = window.scale_factor();
        let screen = window.display(cx).map_or(window.viewport_size(), |d| d.bounds().size);
        let screen = ((f32::from(screen.width) * scale) as u32, (f32::from(screen.height) * scale) as u32);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |f, cx| {
                (f.busy, f.said) = (true, None);
                cx.notify();
            });
            let set = rt.spawn(async move { client.set_wallpaper_file(&place, &path, screen).await });
            let res = set.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.user_text(crate::local_time::now_ms())));
            let _ = this.update(cx, |f, cx| {
                (f.busy, f.said) = (false, res.err());
                cx.notify();
            });
        })
        .detach();
    }

    // ------------------------------------------------- a colour of one's own

    fn edit(&mut self, id: Option<&str>, cx: &mut Context<Self>) {
        let draft = self.client.color_draft(id);
        self.show_editor(draft, false, cx);
    }

    /// Fresh sliders for the end that's being changed.
    fn show_editor(&mut self, draft: Draft, second: bool, cx: &mut Context<Self>) {
        let tone = if second { draft.second } else { draft.first };
        let mut slider = |max: f32, step: f32, value: f32| {
            let s = cx.new(|_| SliderState::new().min(0.).max(max).step(step).default_value(value));
            cx.subscribe(&s, |this: &mut Self, _, _: &SliderEvent, cx| this.slid(cx)).detach();
            s
        };
        let (hue, saturation) = (slider(359., 1., tone.hue as f32), slider(100., 1., tone.saturation as f32));
        let direction = slider(360. - custom::TURN as f32, custom::TURN as f32, draft.degrees as f32);
        self.editor = Some(Editor { draft, second, hue, saturation, direction });
        cx.notify();
    }

    fn slid(&mut self, cx: &mut Context<Self>) {
        let Some(e) = self.editor.as_mut() else { return };
        let of = |s: &Entity<SliderState>| s.read(cx).value().start().round() as u16;
        let tone = Tone { hue: of(&e.hue), saturation: of(&e.saturation) as u8 };
        e.draft.degrees = of(&e.direction);
        if e.second {
            e.draft.second = tone;
        } else {
            e.draft.first = tone;
        }
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.editor.as_ref().map(|e| e.draft.clone()) else { return };
        let this = cx.entity().downgrade();
        let ask = self.client.save_color_ask(&draft);
        let go = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |f, cx| {
                f.client.save_color(&f.place, &draft);
                f.editor = None;
                cx.notify();
            });
        };
        match ask {
            Some(q) => forms::confirm_asked(window, cx, q, None, go),
            // Not while this view is being updated.
            None => window.defer(cx, go),
        }
    }

    fn delete(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        let ask = self.client.delete_color_ask(&id);
        let go = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |f, cx| {
                f.client.delete_color(&id);
                f.about = None;
                cx.notify();
            });
        };
        match ask {
            Some(q) => forms::confirm_asked(window, cx, q, None, go),
            None => window.defer(cx, go),
        }
    }

    /// The editor's draft, as its test sets it.
    #[cfg(test)]
    pub(crate) fn debug_draft(&mut self, f: impl FnOnce(&mut Draft), cx: &mut Context<Self>) {
        let e = self.editor.as_mut().expect("the editor is open");
        f(&mut e.draft);
        cx.notify();
    }

    /// The shots': the editor, on a gradient.
    #[cfg(any(test, feature = "screenshot"))]
    pub fn debug_edit(&mut self, cx: &mut Context<Self>) {
        let draft = Draft { gradient: true, ..self.client.color_draft(None) };
        self.show_editor(draft, false, cx);
    }

    // ------------------------------------------------------------ drawing

    fn preview(&mut self, page: &Page, cx: &mut Context<Self>) -> Div {
        let client = self.client.clone();
        let image = self.picture.want(page.look.paper.as_ref(), &client, |p: &mut Self| &mut p.picture, cx);
        let behind = page.look.paper.as_ref().map(|p| wallpaper(p, image, px(PREVIEW)));
        let mine = page.look.mine;
        let _on = t::on_paper(&page.look);
        let lines = page.preview.iter().map(|l| {
            let name: Hsla = match mine.filter(|_| l.mine) {
                Some(m) => rgb(m.name).into(),
                None => t::text_strong().into(),
            };
            // Each as the one stop a message is.
            div()
                .id(("preview", l.mine as usize))
                .role(Role::Label)
                .aria_value(guild_core::spoken::line([l.name.clone(), l.when.into(), l.text.into()]))
                .flex()
                .gap_2()
                .child(div().size(px(32.)).flex_none().rounded_full().bg(t::hover_strong()).flex().items_center().justify_center().child(tw::icon("user", px(18.)).text_color(t::muted())))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap_2()
                                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(name).child(tw::line(&l.name, px(16.))))
                                .child(div().text_xs().text_color(t::faint()).child(l.when)),
                        )
                        .child(div().text_color(t::text()).child(l.text)),
                )
        });
        let send = send_icon(mine, div().id("preview-send").size(px(28.)).rounded(px(4.)).flex().items_center().justify_center(), px(17.));
        let box_ = div().h(px(36.)).px_2().rounded(px(8.)).bg(t::input_bg()).flex().items_center().justify_end().child(send);
        div()
            .debug_selector(|| "chat-style-preview".into())
            .relative()
            .h(px(PREVIEW))
            .rounded(px(8.))
            .overflow_hidden()
            .border_1()
            .border_color(t::border())
            .bg(t::chat())
            .children(behind)
            .child(div().relative().size_full().p_3().flex().flex_col().justify_between().child(div().flex().flex_col().gap_2().children(lines)).child(box_))
    }

    fn colors(&self, page: &Page, cx: &mut Context<Self>) -> Div {
        let swatches = page.colors.iter().enumerate().map(|(i, s)| {
            let (pick, name) = (s.pick.clone(), s.name.clone());
            let own = match &s.pick {
                Color::Custom { id } => Some(id.clone()),
                _ => None,
            };
            let auto = s.pick == Color::Auto;
            div()
                .id(("chat-color", i))
                .debug_selector(move || format!("chat-color-{i}"))
                .tooltip_text(name)
                .cursor_pointer()
                .rounded_full()
                .child(ring(
                    s.on,
                    div().rounded_full().p(px(2.)).child(
                        div()
                            .size(px(32.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(s.ramp.map_or(t::accent().into(), fill))
                            .when(auto, |d| d.child(div().text_size(px(11.)).font_weight(FontWeight::BOLD).text_color(rgb(0xffffff)).child("A"))),
                    ),
                ))
                .says_tab(s.spoken.clone(), s.on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.about = None;
                    this.client.set_chat_color(&this.place, pick.clone());
                    cx.notify();
                }))
                .when_some(own, |d, id| {
                    d.on_mouse_down(MouseButton::Right, cx.listener(move |this, _, _, cx| {
                        this.about = Some(id.clone());
                        cx.notify();
                    }))
                })
        });
        let add = page.add.map(|label| {
            div()
                .id("chat-color-new")
                .debug_selector(|| "chat-color-new".into())
                .size(px(40.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(t::chip())
                .cursor_pointer()
                .hover(|s| s.bg(t::hover_strong()))
                .child(tw::icon("plus", px(18.)).text_color(t::text_strong()))
                .says_tip(label)
                .on_click(cx.listener(|this, _, _, cx| this.edit(None, cx)))
        });
        // Its three buttons, for the custom one that's chosen or was
        // right-clicked.
        let about = page.colors.iter().find(|s| match &s.pick {
            Color::Custom { id } => self.about.as_ref().map_or(s.on, |a| a == id),
            _ => false,
        });
        let row = about.and_then(|s| match &s.pick {
            Color::Custom { id } => Some((s.name.clone(), id.clone())),
            _ => None,
        });
        let [edit, duplicate, delete] = page.custom_menu;
        div()
            .child(div().flex().flex_wrap().gap_1p5().children(swatches).children(add))
            .when_some(row, |d, (name, id)| {
                let (a, b, c) = (id.clone(), id.clone(), id);
                let room = page.add.is_some();
                d.child(
                    div()
                        .pt_2()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().text_sm().text_color(t::text()).words(name.clone()))
                        .child(div().debug_selector(|| "color-edit".into()).child(Button::new("color-edit").small().label(edit).accessibility_label(says::of(edit, &name)).on_click(cx.listener(move |this, _, _, cx| this.edit(Some(&a), cx)))))
                        .child(div().debug_selector(|| "color-duplicate".into()).child(Button::new("color-duplicate").small().label(duplicate).accessibility_label(says::of(duplicate, &name)).disabled(!room).on_click(cx.listener(move |this, _, _, cx| {
                            this.client.duplicate_color(&b);
                            cx.notify();
                        }))))
                        .child(div().debug_selector(|| "color-delete".into()).child(Button::new("color-delete").small().danger().label(delete).accessibility_label(says::of(delete, &name)).on_click(cx.listener(move |this, _, w, cx| this.delete(c.clone(), w, cx))))),
                )
            })
    }

    fn papers(&self, page: &Page, cx: &mut Context<Self>) -> Div {
        let swatch = |i: usize, s: &PaperSwatch| {
            let pick = s.pick.clone();
            div()
                .id(("wallpaper", i))
                .debug_selector(move || format!("wallpaper-{i}"))
                .tooltip_text(s.name)
                .cursor_pointer()
                .rounded(px(9.))
                .child(ring(
                    s.on,
                    div().rounded(px(9.)).p(px(2.)).child(
                        div()
                            .w(px(46.))
                            .h(px(64.))
                            .rounded(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .map(|d| match s.ramp {
                                Some(r) => d.bg(fill(r)),
                                None => d.bg(t::chat()).border_1().border_color(t::border()).child(div().text_xs().text_color(t::muted()).child(s.name)),
                            }),
                    ),
                ))
                .says_tab(s.spoken.clone(), s.on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.said = None;
                    this.client.set_wallpaper(&this.place, pick.clone());
                    cx.notify();
                }))
        };
        let photo = div().pt_3().flex().items_center().gap_2().child(
            div().debug_selector(|| "wallpaper-photo".into()).child(
                Button::new("wallpaper-photo").small().label(page.photo.label).loading(self.busy).disabled(self.busy).on_click(cx.listener(|this, _, w, cx| this.pick_photo(w, cx))),
            ),
        );
        let switches = page.switches.iter().map(|s| {
            let (id, on, label) = (s.id, s.on, s.label);
            div()
                .pt_3()
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_color(t::text_strong()).words(label))
                .child(div().debug_selector(move || format!("wallpaper-{id:?}")).child(Switch::new(label).accessibility_label(label).checked(on).on_click(cx.listener(move |this, on: &bool, _, cx| {
                    this.client.set_wallpaper_switch(&this.place, id, *on);
                    cx.notify();
                }))))
        });
        div()
            .child(div().flex().flex_wrap().gap_1p5().children(page.papers.iter().enumerate().map(|(i, s)| swatch(i, s))))
            .child(photo)
            .children(self.said.clone().map(|s| div().pt_2().text_sm().text_color(t::danger_text()).words(s)))
            .children(switches)
    }

    fn resets(&self, page: &Page, cx: &mut Context<Self>) -> Div {
        div().pt_4().flex().flex_wrap().gap_2().children(page.resets.iter().map(|r| {
            let (what, ask) = (r.what, r.confirm.clone());
            div().debug_selector(move || format!("chat-style-reset-{what:?}")).child(Button::new(r.label).small().label(r.label).on_click(cx.listener(move |_, _, w, cx| {
                let this = cx.entity().downgrade();
                forms::confirm_asked(w, cx, ask.clone(), None, move |_, cx| {
                    let _ = this.update(cx, |f, cx| {
                        f.client.reset_chat_style(&f.place, what);
                        cx.notify();
                    });
                });
            })))
        }))
    }

    fn editor(&self, e: &Editor, cx: &mut Context<Self>) -> Div {
        let (page, d) = (custom::editor(&e.draft), e.draft.clone());
        let tracks = &page.tracks[e.second as usize];
        let [solid, gradient] = page.kinds;
        let [first, second] = page.ends;
        let kind = |id, label, on: bool| {
            let d = Draft { gradient: on, ..d.clone() };
            tab(id, label, e.draft.gradient == on).on_click(cx.listener(move |this, _, _, cx| this.show_editor(d.clone(), false, cx)))
        };
        let end = |id, label, at: bool| {
            let d = d.clone();
            tab(id, label, e.second == at).on_click(cx.listener(move |this, _, _, cx| this.show_editor(d.clone(), at, cx)))
        };
        div()
            .child(
                div()
                    .pb_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("color-back")
                            .debug_selector(|| "color-back".into())
                            .size(px(32.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|s| s.bg(t::hover_strong()))
                            .child(tw::icon("arrow-left", px(18.)).text_color(t::text()))
                            .says_tip("Back")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.editor = None;
                                cx.notify();
                            })),
                    )
                    .child(div().text_color(t::text_strong()).font_weight(FontWeight::SEMIBOLD).words(page.title)),
            )
            .child(div().debug_selector(|| "color-swatch".into()).h(px(72.)).rounded(px(8.)).bg(fill(page.ramp)))
            // What the sliders come to: they say only their numbers.
            .child(LiveRegion::new("color-words", page.spoken.color.clone()).absolute().size_0().overflow_hidden())
            .child(div().pt_3().flex().gap_1p5().child(kind("color-solid", solid, false)).child(kind("color-gradient", gradient, true)))
            .when(d.gradient, |x| x.child(div().pt_3().flex().gap_1p5().child(end("color-first", first, false)).child(end("color-second", second, true))))
            .child(slider(page.hue, &e.hue, &tracks.hues))
            .child(slider(page.saturation, &e.saturation, &tracks.saturations))
            .when(d.gradient, |x| x.child(slider(page.direction, &e.direction, &[])))
            .child(div().pt_4().flex().justify_end().child(div().debug_selector(|| "color-save".into()).child(Button::new("color-save").primary().label(page.save).on_click(cx.listener(|this, _, w, cx| this.save(w, cx))))))
    }
}

impl Render for ChatStylePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let max_h = (window.viewport_size().height - px(200.)).max(px(240.));
        let body = div().id("chat-style-body").debug_selector(|| "chat-style-body".into()).max_h(max_h).overflow_y_scroll().pr_1().text_color(t::text());
        if let Some(e) = self.editor.as_ref() {
            return body.child(self.editor(e, cx));
        }
        let page = self.client.chat_style_page(&self.place, &theme());
        body.child(div().pb_2().text_sm().text_color(t::muted()).words(page.whom.clone()))
            .child(self.preview(&page, cx))
            .child(Self::section(page.color.title, page.color.value.clone()))
            .child(self.colors(&page, cx))
            .child(Self::section(page.wallpaper.title, page.wallpaper.value.clone()))
            .child(self.papers(&page, cx))
            .child(self.resets(&page, cx))
            .child(div().pt_3().text_sm().text_color(t::muted()).words(page.note))
    }
}
