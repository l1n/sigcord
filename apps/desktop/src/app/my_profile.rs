//! User Settings → My Profile, as Discord has it: our own Signal profile.
//! The photo is picked with the system's file picker, then its square is
//! chosen (zoom and position) with a round preview of what Signal will get.
//! Signal's rules (name and About lengths, a first name, the photo made a
//! 640 px JPEG without metadata) are core's: see `guild_core::my_profile`.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{Disableable as _, Sizable as _};
use guild_core::my_profile::{self as mp, MyProfileView, PhotoEdit, PhotoSource, ProfileEdit, SquareCrop};
use guild_core::lang::{capitals, Word};
use guild_core::profile_words::WORDS as W;
use guild_core::{tr, word, ClientError};
use std::io::Read as _;

const FIRST_NAME: Word = word!("First name", in "over the box for yours");
const LAST_NAME: Word = word!("Last name", in "over the box for yours");

/// The box the square is chosen in.
const PICK_BOX: f32 = 200.;
/// Zoomed all the way in, the square is a quarter of the shorter side.
const MAX_ZOOM: f32 = 4.;

/// The square for a zoom (1: the largest) and where it sits along each
/// axis: 0 to 1 of the room it has there (½: centred).
pub(super) fn crop_of(w: u32, h: u32, zoom: f32, pan_x: f32, pan_y: f32) -> SquareCrop {
    let size = 1.0 / zoom.clamp(1.0, MAX_ZOOM) as f64;
    let short = w.min(h).max(1) as f64;
    let room_x = 1.0 - size * short / w.max(1) as f64;
    let room_y = 1.0 - size * short / h.max(1) as f64;
    SquareCrop { x: pan_x.clamp(0., 1.) as f64 * room_x, y: pan_y.clamp(0., 1.) as f64 * room_y, size }
}

/// The picture fitted in a `bx` box: (left, top, width, height).
fn fitted(w: u32, h: u32, bx: f32) -> (f32, f32, f32, f32) {
    let scale = bx / w.max(h).max(1) as f32;
    let (dw, dh) = (w as f32 * scale, h as f32 * scale);
    ((bx - dw) / 2., (bx - dh) / 2., dw, dh)
}

/// Where the square shows over the fitted picture: (left, top, side), the
/// pixels it will really take.
pub(super) fn overlay(w: u32, h: u32, crop: SquareCrop, bx: f32) -> (f32, f32, f32) {
    let (x0, y0, dw, _) = fitted(w, h, bx);
    let scale = dw / w.max(1) as f32;
    let (l, t, side) = crop.pixels(w, h);
    (x0 + l as f32 * scale, y0 + t as f32 * scale, side as f32 * scale)
}

/// A picked file, read up to the size core takes (a device file would
/// never end).
fn read_picture(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let meta = std::fs::metadata(path).map_err(|e| tr!("Couldn't read that file: {why}.", in "a picture", why = e))?;
    if !meta.is_file() {
        return Err(tr!("That isn't a picture file.").into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(mp::PHOTO_MAX_INPUT as u64 + 1).read_to_end(&mut bytes))
        .map_err(|e| tr!("Couldn't read that file: {why}.", in "a picture", why = e))?;
    Ok(bytes)
}

fn image_of(bytes: Vec<u8>) -> Option<Arc<Image>> {
    media::image_format(&bytes).map(|f| Arc::new(Image::from_bytes(f, bytes)))
}

/// A new photo, its square being chosen.
struct Picked {
    file: Arc<Vec<u8>>,
    width: u32,
    height: u32,
    /// The whole picture, the right way up (at most 1024 px).
    preview_jpeg: Arc<Vec<u8>>,
    preview: Arc<Image>,
    zoom: f32,
    pan_x: f32,
    pan_y: f32,
    /// The round preview: what Signal would get.
    result: Option<Arc<Image>>,
}

impl Picked {
    fn crop(&self) -> SquareCrop {
        crop_of(self.width, self.height, self.zoom, self.pan_x, self.pan_y)
    }
}

enum Photo {
    Keep,
    Remove,
    Set(Box<Picked>),
}

pub struct MyProfileSettings {
    app: Entity<GuildApp>,
    given: Entity<InputState>,
    family: Entity<InputState>,
    about: Entity<InputState>,
    emoji: Entity<InputState>,
    zoom: Entity<SliderState>,
    pan_x: Entity<SliderState>,
    pan_y: Entity<SliderState>,
    /// Our username, under the form (own_username.rs).
    username: Entity<super::own_username::OwnUsernameSection>,
    /// Our profile as last loaded; None until it is.
    loaded: Option<MyProfileView>,
    current_photo: Option<Arc<Image>>,
    photo: Photo,
    busy: bool,
    said: Option<(String, bool)>,
    /// Bumped by each new square; stale previews drop.
    generation: u64,
}

impl MyProfileSettings {
    /// Made while the app is mid-update (opened from it): our profile is
    /// read just after.
    pub fn new(app: Entity<GuildApp>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut input = |placeholder: &'static str| {
            let e = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            cx.observe(&e, |_, _, cx| cx.notify()).detach();
            e
        };
        let (given, family, about, emoji) = (input(W.first_name.text()), input(W.last_name.text()), input(tr!("Write a few words about yourself", in "in the empty box: About, in your profile")), input("🙂"));
        let mut slider = |min: f32, max: f32, value: f32, set: fn(&mut Picked, f32)| {
            let s = cx.new(|_| SliderState::new().min(min).max(max).step(0.01).default_value(value));
            cx.subscribe(&s, move |this: &mut Self, _, ev: &SliderEvent, cx| {
                let (SliderEvent::Change(v) | SliderEvent::Release(v)) = ev;
                if let Photo::Set(p) = &mut this.photo {
                    set(p, v.start());
                }
                // The round preview is made again once the slider is let go.
                if matches!(ev, SliderEvent::Release(_)) {
                    this.square_moved(cx);
                }
                cx.notify();
            })
            .detach();
            s
        };
        let zoom = slider(1., MAX_ZOOM, 1., |p, v| p.zoom = v);
        let pan_x = slider(0., 1., 0.5, |p, v| p.pan_x = v);
        let pan_y = slider(0., 1., 0.5, |p, v| p.pan_y = v);
        cx.spawn_in(window, async move |this, cx| {
            let _ = this.update_in(cx, |f, w, cx| f.load(w, cx));
        })
        .detach();
        MyProfileSettings {
            username: cx.new(|_| super::own_username::OwnUsernameSection::new(app.clone())),
            app,
            given,
            family,
            about,
            emoji,
            zoom,
            pan_x,
            pan_y,
            loaded: None,
            current_photo: None,
            photo: Photo::Keep,
            busy: false,
            said: None,
            generation: 0,
        }
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (client, rt) = {
            let a = self.app.read(cx);
            (a.client.clone(), a.rt.clone())
        };
        let h = rt.spawn(async move {
            let me = client.me();
            (client.my_profile().await, client.avatar(&me).await)
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok((view, photo)) = h.await else { return };
            let _ = this.update_in(cx, |f, w, cx| {
                // Unread, the form stays shut: saving blanks would clear it.
                let view = match view {
                    Ok(v) => v,
                    Err(e) => {
                        f.said = Some((guild_core::profile_words::not_loaded(&moderation::error_text(&e)), true));
                        cx.notify();
                        return;
                    }
                };
                for (input, value) in [(&f.given, &view.given_name), (&f.family, &view.family_name), (&f.about, &view.about), (&f.emoji, &view.about_emoji)] {
                    input.update(cx, |s, cx| s.set_value(value.clone(), w, cx));
                }
                f.current_photo = photo.and_then(|b| image_of(b.to_vec()));
                f.loaded = Some(view);
                cx.notify();
            });
        })
        .detach();
    }

    fn texts(&self, cx: &App) -> [String; 4] {
        [&self.given, &self.family, &self.about, &self.emoji].map(|e| forms::value(e, cx))
    }

    fn changed(&self, cx: &App) -> bool {
        let Some(l) = &self.loaded else { return false };
        !matches!(self.photo, Photo::Keep) || self.texts(cx) != [&l.given_name, &l.family_name, &l.about, &l.about_emoji].map(|s| s.trim().to_string())
    }

    fn pick_photo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = crate::dialogs::choose(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(tr!("Choose a profile photo", in "the system's file picker").into()) }, cx);
        let rt = self.app.read(cx).rt.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |f, cx| {
                f.busy = true;
                f.said = None;
                cx.notify()
            });
            let h = rt.spawn(async move {
                tokio::task::spawn_blocking(move || {
                    let file = read_picture(&path)?;
                    let src = mp::open_photo(&file).map_err(|e| e.to_string())?;
                    Ok::<_, String>((file, src))
                })
                .await
                .unwrap_or_else(|_| Err(guild_core::client_error::BROKE_OFF.to_string()))
                .map_err(|why| ClientError::Invalid(why.into()))
            });
            let res = crate::outcome::of(h.await);
            let _ = this.update_in(cx, |f, w, cx| {
                f.busy = false;
                match res {
                    Ok((file, src)) => f.picked(file, src, w, cx),
                    Err(e) => f.said = Some((e, true)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn picked(&mut self, file: Vec<u8>, src: PhotoSource, window: &mut Window, cx: &mut Context<Self>) {
        let Some(preview) = image_of(src.preview.clone()) else { return };
        for (s, v) in [(&self.zoom, 1.), (&self.pan_x, 0.5), (&self.pan_y, 0.5)] {
            s.update(cx, |s, cx| s.set_value(v, window, cx));
        }
        self.photo = Photo::Set(Box::new(Picked {
            file: Arc::new(file),
            width: src.width,
            height: src.height,
            preview_jpeg: Arc::new(src.preview),
            preview,
            zoom: 1.,
            pan_x: 0.5,
            pan_y: 0.5,
            result: None,
        }));
        self.square_moved(cx);
    }

    /// Make the round preview for the square now chosen. The preview
    /// picture is the whole one scaled, so the same square of it will do.
    fn square_moved(&mut self, cx: &mut Context<Self>) {
        let Photo::Set(p) = &self.photo else { return };
        self.generation += 1;
        let generation = self.generation;
        let (jpeg, crop) = (p.preview_jpeg.clone(), p.crop());
        let rt = self.app.read(cx).rt.clone();
        let h = rt.spawn(async move { tokio::task::spawn_blocking(move || mp::prepare_photo(&jpeg, Some(crop)).ok()).await.ok().flatten() });
        cx.spawn(async move |this, cx| {
            let out = h.await.ok().flatten();
            let _ = this.update(cx, |f, cx| {
                if let (true, Photo::Set(p)) = (f.generation == generation, &mut f.photo) {
                    p.result = out.and_then(image_of);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let [given_name, family_name, about, about_emoji] = self.texts(cx);
        let photo = match &self.photo {
            Photo::Keep => PhotoEdit::Keep,
            Photo::Remove => PhotoEdit::Remove,
            Photo::Set(p) => PhotoEdit::Set { image: p.file.to_vec(), crop: Some(p.crop()) },
        };
        let edit = ProfileEdit { given_name, family_name, about, about_emoji, photo };
        let (client, rt) = {
            let a = self.app.read(cx);
            (a.client.clone(), a.rt.clone())
        };
        self.busy = true;
        self.said = None;
        let h = rt.spawn(async move { client.set_my_profile(edit).await });
        cx.spawn_in(window, async move |this, cx| {
            let res = h.await;
            let _ = this.update_in(cx, |f, w, cx| {
                f.busy = false;
                f.said = Some(match crate::outcome::of(res) {
                    Ok(()) => {
                        // Read back, so Save waits for the next change.
                        f.photo = Photo::Keep;
                        f.loaded = None;
                        f.load(w, cx);
                        (W.saved.text().into(), false)
                    }
                    Err(why) => (why, true),
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Back to the profile as loaded.
    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(l) = self.loaded.clone() else { return };
        for (input, value) in [(&self.given, l.given_name), (&self.family, l.family_name), (&self.about, l.about), (&self.emoji, l.about_emoji)] {
            input.update(cx, |s, cx| s.set_value(value, window, cx));
        }
        self.photo = Photo::Keep;
        self.said = None;
        cx.notify();
    }

    fn render_cropper(&self, p: &Picked) -> AnyElement {
        let (x0, y0, dw, dh) = fitted(p.width, p.height, PICK_BOX);
        let crop = p.crop();
        let (l, t, side) = overlay(p.width, p.height, crop, PICK_BOX);
        // The square fills one direction (or both) all the way at first.
        let short = p.width.min(p.height).max(1) as f64;
        let room = |long: u32| 1.0 - crop.size * short / long.max(1) as f64 > 0.001;
        let slider = |label: &'static str, s: &Entity<SliderState>, on: bool| {
            let label = capitals(label);
            div().flex().flex_col().gap_1().child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(label.clone())).child(Slider::new(s).accessibility_label(label).disabled(!on))
        };
        div()
            .pt_3()
            .flex()
            .gap_4()
            .child(
                div()
                    .relative()
                    .flex_none()
                    .size(px(PICK_BOX))
                    .rounded(px(6.))
                    .overflow_hidden()
                    .bg(rgb(0x111214))
                    .child(img(p.preview.clone()).absolute().left(px(x0)).top(px(y0)).w(px(dw)).h(px(dh)))
                    .child(div().absolute().left(px(l)).top(px(t)).size(px(side)).border_1().border_color(rgba(0xffffffcc)))
                    .child(div().absolute().left(px(l)).top(px(t)).size(px(side)).rounded_full().border_2().border_color(rgb(0xffffff))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(slider(tr!("Zoom", in "a slider: how much of a picture is used"), &self.zoom, true))
                    .child(slider(tr!("Left ↔ right", in "a slider: where the square sits on a picture"), &self.pan_x, room(p.width)))
                    .child(slider(tr!("Up ↕ down", in "a slider: where the square sits on a picture"), &self.pan_y, room(p.height)))
                    .child(div().text_xs().text_color(t::faint()).words(tr!("The circle is how Signal shows it.", in "your new photo"))),
            )
            .into_any_element()
    }
}

/// A field's label with its count, red past Signal's limit.
fn counted(label: Word, text: &str, max: usize) -> Div {
    let n = mp::length(text);
    div()
        .pt_2()
        .pb_1()
        .flex()
        .justify_between()
        .text_xs()
        .child(div().font_weight(FontWeight::BOLD).text_color(t::muted()).words(capitals(label.text())))
        .when(n > 0, |d| d.child(div().text_color(if n > max { t::danger_text() } else { t::faint() }).words(format!("{n}/{max}"))))
}

impl Render for MyProfileSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = self.app.read(cx).client.me().0;
        let [given, family, about, _] = self.texts(cx);
        let shown_name = if given.is_empty() { "?".to_string() } else { given.clone() };
        let face = |image: Option<Arc<Image>>| match image {
            Some(i) => div().size(px(80.)).flex_none().rounded_full().overflow_hidden().child(img(i).size(px(80.)).object_fit(ObjectFit::Cover)),
            None => dm::avatar(&me, &shown_name, 80.),
        };
        let (avatar, has_photo) = match &self.photo {
            Photo::Keep => (face(self.current_photo.clone()), self.current_photo.is_some()),
            Photo::Remove => (face(None), false),
            Photo::Set(p) => (face(p.result.clone()), true),
        };
        let changed = self.changed(cx);
        let ready = self.loaded.is_some() && !self.busy;
        let photo_note = match &self.photo {
            Photo::Set(_) => tr!("New photo: choose its square below, then save."),
            Photo::Remove => W.photo_goes.text(),
            Photo::Keep => W.about_photo.text(),
        };
        div()
            .flex()
            .flex_col()
            .pb_4()
            .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(capitals(guild_core::settings_words::MY_PROFILE.text())))
            .child(div().pt_0p5().text_sm().text_color(t::muted()).words(W.about_profile.text()))
            .child(
                div()
                    .pt_3()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(avatar)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(Button::new("profile-photo-pick").small().label(if has_photo { W.change_photo } else { W.add_photo }.text()).disabled(!ready).on_click(cx.listener(|f, _, w, cx| f.pick_photo(w, cx))))
                                    .when(has_photo, |d| {
                                        d.child(Button::new("profile-photo-remove").small().ghost().label(W.remove_photo.text()).disabled(!ready).on_click(cx.listener(|f, _, _, cx| {
                                            f.photo = if f.current_photo.is_some() { Photo::Remove } else { Photo::Keep };
                                            cx.notify();
                                        })))
                                    }),
                            )
                            .child(div().text_xs().text_color(t::faint()).child(photo_note)),
                    ),
            )
            .children(match &self.photo {
                Photo::Set(p) => Some(self.render_cropper(p)),
                _ => None,
            })
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(div().flex_1().min_w(px(0.)).flex().flex_col().child(counted(FIRST_NAME, &given, mp::NAME_MAX_CHARS)).child(Input::new(&self.given).aria_label(FIRST_NAME.text())))
                    .child(div().flex_1().min_w(px(0.)).flex().flex_col().child(counted(LAST_NAME, &family, mp::NAME_MAX_CHARS)).child(Input::new(&self.family).aria_label(LAST_NAME.text()))),
            )
            .child(counted(W.about, &about, mp::ABOUT_MAX_CHARS))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().w(px(64.)).flex_none().child(Input::new(&self.emoji).aria_label(W.emoji.text())))
                    .child(div().flex_1().min_w(px(0.)).child(Input::new(&self.about).aria_label(W.about.text()))),
            )
            .child(
                div()
                    .pt_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(Button::new("profile-save").primary().label(if self.busy { tr!("Saving…", in "on a button, while your profile goes to Signal") } else { guild_core::button_words::SAVE_CHANGES.text() }).disabled(!ready || !changed).on_click(cx.listener(|f, _, w, cx| f.save(w, cx))))
                    .when(changed && ready, |d| d.child(Button::new("profile-reset").ghost().label(tr!("Reset", in "a button: your profile as it was, without what you changed")).on_click(cx.listener(|f, _, w, cx| f.reset(w, cx)))))
                    .when(self.loaded.is_none() && self.said.is_none(), |d| d.child(div().text_sm().text_color(t::faint()).words(tr!("Loading your profile…")))),
            )
            .children(self.said.as_ref().map(|(text, err)| div().pt_1().text_sm().text_color(if *err { t::danger_text() } else { t::green() }).words(text.clone())))
            .child(div().pt_5().child(self.username.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn zoom_and_position_make_the_square() {
        // Zoomed out, the square is the short side, centred by default.
        assert_eq!(crop_of(1600, 900, 1., 0.5, 0.5).pixels(1600, 900), (350, 0, 900));
        assert_eq!(crop_of(1600, 900, 1., 0., 0.5).pixels(1600, 900), (0, 0, 900));
        assert_eq!(crop_of(1600, 900, 1., 1., 0.5).pixels(1600, 900), (700, 0, 900));
        // Zoomed in twice: half the short side, free in both directions.
        assert_eq!(crop_of(1600, 900, 2., 0., 1.).pixels(1600, 900), (0, 450, 450));
        assert_eq!(crop_of(1600, 900, 2., 1., 0.).pixels(1600, 900), (1150, 0, 450));
        // Out of range: held in.
        assert_eq!(crop_of(800, 800, 99., 7., -3.).pixels(800, 800), (600, 0, 200));
        assert_eq!(crop_of(800, 800, 0., 0.5, 0.5).pixels(800, 800), (0, 0, 800));
    }

    #[test]
    fn the_outline_sits_over_what_is_cropped() {
        // 1600 × 900 in a 200 box: 200 × 112.5, 43.75 from the top.
        let (l, t, side) = overlay(1600, 900, crop_of(1600, 900, 1., 1., 0.5), 200.);
        assert_eq!((l, t, side), (87.5, 43.75, 112.5));
        let (l, t, side) = overlay(600, 1200, crop_of(600, 1200, 2., 0.5, 0.), 200.);
        assert_eq!((l, t, side), (75., 0., 50.));
    }

    #[test]
    fn picked_files_are_checked() {
        let dir = std::env::temp_dir();
        assert!(read_picture(&dir).unwrap_err().contains("isn't a picture file"));
        assert!(read_picture(&dir.join("no-such-picture-here.png")).unwrap_err().starts_with("Couldn't read"));
    }
}
