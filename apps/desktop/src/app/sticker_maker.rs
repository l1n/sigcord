//! Create sticker pack, on the desktop (DESIGN.md, Making sticker packs):
//! the packs being made, and one open: its stickers in order, the chosen
//! one framed, cut out, outlined and given its emoji, with a preview at
//! the size Signal shows it, on light and on dark. Every word and every
//! picture come from core (`guild_core::sticker_maker`), so the phones say
//! and make the same; this draws them, picks files and finds the model.

use super::my_profile::{crop_of, overlay};
use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Sizable as _};
use guild_core::my_profile::SquareCrop;
use guild_core::sticker_maker::{self as maker, Change as Edit, DraftList, DraftSummary, DraftView, Frame, PackServer, StickerEdit, StickerView};
use std::io::Read as _;
use guild_core::chat_pages::stickers::{self as pages, WORDS as W};
use guild_core::lang;

/// The box a square is chosen in.
const CROP_BOX: f32 = 200.;
/// The maker's own size, where the window has room.
const MAKER: (f32, f32) = (900., 660.);
/// A sticker in the pack's grid.
const TILE: f32 = 76.;
/// Signal's size in a chat: the preview shows it so.
const SHOWN: f32 = 160.;
/// Zoomed all the way in, the square is a quarter of the shorter side.
const MAX_ZOOM: f32 = 4.;

/// What a picture is made for.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Pic {
    /// In the grid (and the list's covers).
    Tile,
    /// The big preview, at twice the size shown.
    Preview,
    /// The whole picture, for choosing a square of it.
    Whole,
}

impl Pic {
    fn px(self) -> u32 {
        match self {
            Pic::Tile => 152,
            Pic::Preview => 320,
            Pic::Whole => 400,
        }
    }
}

type PicKey = (String, Pic, String);

pub(super) struct MakerUi {
    list: Option<DraftList>,
    open: Option<DraftView>,
    selected: Option<String>,
    pics: HashMap<PicKey, Arc<Image>>,
    loading: HashSet<PicKey>,
    failed: HashSet<PicKey>,
    title: Entity<InputState>,
    author: Entity<InputState>,
    zoom: Entity<SliderState>,
    pan_x: Entity<SliderState>,
    pan_y: Entity<SliderState>,
    padding: Entity<SliderState>,
    /// The square being chosen (zoom, across, down), as the sliders are.
    square: (f32, f32, f32),
    busy: Option<String>,
    said: Option<(String, bool)>,
    /// The sticker whose emoji are being picked (the picker is open).
    pub(super) emoji_for: Option<String>,
    servers: Vec<PackServer>,
    /// Remove background's model, in the app's resources; none: it says so.
    model: Option<PathBuf>,
}

/// Where the model is: in the app's resources, or the repository's
/// assets when run from a build.
pub(super) fn model_path() -> Option<PathBuf> {
    let mut c = vec![];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(bin) = exe.parent() {
            c.push(bin.join("../Resources/cutout").join(maker::MODEL_FILE));
            // Linux's and Windows' packaged folder (updates/folder.rs).
            c.push(bin.join("cutout").join(maker::MODEL_FILE));
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    c.push(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/cutout")).join(maker::MODEL_FILE));
    c.into_iter().find(|p| p.is_file()).and_then(|p| p.canonicalize().ok())
}

/// The sliders' place for a square: the inverse of [`crop_of`].
fn sliders_of(w: u32, h: u32, crop: Option<SquareCrop>) -> (f32, f32, f32) {
    let c = crop.unwrap_or_else(|| SquareCrop::centred(w, h));
    let short = w.min(h).max(1) as f64;
    let at = |pos: f64, long: u32| {
        let room = 1.0 - c.size * short / long.max(1) as f64;
        if room > 0.001 { (pos / room).clamp(0.0, 1.0) as f32 } else { 0.5 }
    };
    ((1.0 / c.size.max(0.01)) as f32, at(c.x, w), at(c.y, h))
}

/// A picked file, read up to the size core takes.
fn read_file(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let meta = std::fs::metadata(path).map_err(|e| pages::not_read(&e.to_string()))?;
    if !meta.is_file() {
        return Err(W.not_a_picture.to_string());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(maker::art::INPUT_MAX as u64 + 1).read_to_end(&mut bytes))
        .map_err(|e| pages::not_read(&e.to_string()))?;
    Ok(bytes)
}

impl GuildApp {
    /// Manage sticker packs → Create sticker pack.
    pub(super) fn open_sticker_maker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut input = |hint: &'static str| {
            let e = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
            cx.subscribe_in(&e, window, |this: &mut GuildApp, _, ev: &InputEvent, _, cx| {
                if let InputEvent::Change = ev {
                    this.maker_typed(cx);
                }
            })
            .detach();
            e
        };
        let (title, author) = (input(W.title_hint.text()), input(W.author_name.text()));
        let mut slider = |min: f32, max: f32, value: f32, step: f32| {
            let s = cx.new(|_| SliderState::new().min(min).max(max).step(step).default_value(value));
            cx.subscribe(&s, |this: &mut GuildApp, _, ev: &SliderEvent, cx| this.maker_slid(ev, cx)).detach();
            s
        };
        let (zoom, pan_x, pan_y, padding) = (slider(1., MAX_ZOOM, 1., 0.01), slider(0., 1., 0.5, 0.01), slider(0., 1., 0.5, 0.01), slider(0., 0.3, 0., 0.01));
        self.composer_picker = None;
        self.maker = Some(Box::new(MakerUi {
            list: None,
            open: None,
            selected: None,
            pics: HashMap::new(),
            loading: HashSet::new(),
            failed: HashSet::new(),
            title,
            author,
            zoom,
            pan_x,
            pan_y,
            padding,
            square: (1., 0.5, 0.5),
            busy: None,
            said: None,
            emoji_for: None,
            servers: vec![],
            model: model_path(),
        }));
        self.maker_reload_list(cx);
    }

    fn maker_reload_list(&mut self, cx: &mut Context<Self>) {
        let list = DraftList::new(self.client.sticker_drafts().list());
        if let Some(m) = self.maker.as_mut() {
            m.list = Some(list);
            cx.notify();
        }
    }

    /// A draft opened (or made): its fields filled in, its first sticker chosen.
    fn maker_show(&mut self, view: DraftView, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.maker.as_mut() else { return };
        let (title, author) = (m.title.clone(), m.author.clone());
        let first = view.stickers.first().map(|s| s.id.clone());
        let locked = view.locked;
        let id = view.id.clone();
        m.open = Some(view.clone());
        m.said = None;
        m.emoji_for = None;
        m.servers = if locked { self.client.sticker_pack_servers(&id).unwrap_or_default() } else { vec![] };
        title.update(cx, |s, cx| s.set_value(view.title.clone(), window, cx));
        author.update(cx, |s, cx| s.set_value(view.author.clone(), window, cx));
        self.maker_select(first, window, cx);
    }

    fn maker_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.client.new_sticker_draft() {
            Ok(v) => self.maker_show(v, window, cx),
            Err(e) => self.maker_say(e.to_string(), true, cx),
        }
    }

    fn maker_open(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        match self.client.sticker_drafts().load(id) {
            Ok(d) => self.maker_show(d.view(), window, cx),
            Err(e) => self.maker_say(e.to_string(), true, cx),
        }
    }

    fn maker_say(&mut self, text: String, err: bool, cx: &mut Context<Self>) {
        if let Some(m) = self.maker.as_mut() {
            m.said = Some((text, err));
            cx.notify();
        }
    }

    /// A sticker chosen: the sliders follow its square and space.
    fn maker_select(&mut self, sticker: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.maker.as_mut() else { return };
        m.selected = sticker.clone();
        m.emoji_for = None;
        let s = sticker.and_then(|id| m.open.as_ref()?.stickers.iter().find(|s| s.id == id).cloned());
        if let Some(s) = s {
            let crop = match s.edit.frame {
                Frame::Square { crop } => crop,
                _ => None,
            };
            m.square = sliders_of(s.width, s.height, crop);
            let (z, x, y) = m.square;
            for (e, v) in [(m.zoom.clone(), z), (m.pan_x.clone(), x), (m.pan_y.clone(), y), (m.padding.clone(), s.edit.padding)] {
                e.update(cx, |e, cx| e.set_value(v, window, cx));
            }
        }
        cx.notify();
    }

    fn maker_sticker(&self) -> Option<StickerView> {
        let m = self.maker.as_ref()?;
        let id = m.selected.as_ref()?;
        m.open.as_ref()?.stickers.iter().find(|s| &s.id == id).cloned()
    }

    /// A change to the open draft, through core: drawn from what it says.
    fn maker_apply(&mut self, change: Edit, cx: &mut Context<Self>) {
        let Some(id) = self.maker.as_ref().and_then(|m| m.open.as_ref()).map(|v| v.id.clone()) else { return };
        let res = self.client.sticker_drafts().change(&id, change);
        let Some(m) = self.maker.as_mut() else { return };
        match res {
            Ok(d) => {
                let v = d.view();
                if m.selected.as_ref().is_some_and(|s| !v.stickers.iter().any(|x| &x.id == s)) {
                    m.selected = v.stickers.first().map(|s| s.id.clone());
                }
                m.open = Some(v);
                m.said = None;
            }
            Err(e) => m.said = Some((e.to_string(), true)),
        }
        cx.notify();
    }

    /// Title or author typed: kept as typed.
    fn maker_typed(&mut self, cx: &mut Context<Self>) {
        let Some(m) = self.maker.as_ref() else { return };
        let Some((was_title, was_author)) = m.open.as_ref().filter(|v| !v.locked).map(|v| (v.title.clone(), v.author.clone())) else { return };
        let (title, author) = (m.title.read(cx).value().to_string(), m.author.read(cx).value().to_string());
        if title != was_title {
            self.maker_apply(Edit::Title { title }, cx);
        }
        if author != was_author {
            self.maker_apply(Edit::Author { author }, cx);
        }
    }

    /// The square's sliders move its outline; letting go makes it the
    /// sticker's, as does the space slider's.
    fn maker_slid(&mut self, ev: &SliderEvent, cx: &mut Context<Self>) {
        let Some(s) = self.maker_sticker() else { return };
        let Some(m) = self.maker.as_mut() else { return };
        m.square = (m.zoom.read(cx).value().start(), m.pan_x.read(cx).value().start(), m.pan_y.read(cx).value().start());
        cx.notify();
        if let SliderEvent::Release(_) = ev {
            let padding = m.padding.read(cx).value().start();
            if (padding - s.edit.padding).abs() > 0.004 {
                self.maker_apply(Edit::Padding { sticker: s.id.clone(), padding }, cx);
            }
            if matches!(s.edit.frame, Frame::Square { .. }) {
                let (z, x, y) = self.maker.as_ref().map(|m| m.square).unwrap_or((1., 0.5, 0.5));
                let crop = crop_of(s.width, s.height, z, x, y);
                self.maker_apply(Edit::Frame { sticker: s.id, frame: Frame::Square { crop: Some(crop) } }, cx);
            }
        }
    }

    fn maker_frame(&mut self, kind: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.maker_sticker() else { return };
        let frame = match kind {
            "square" => Frame::Square { crop: None },
            "subject" => Frame::Subject,
            _ => Frame::Whole,
        };
        self.maker_apply(Edit::Frame { sticker: s.id.clone(), frame }, cx);
        self.maker_select(Some(s.id), window, cx);
    }

    fn maker_add_pictures(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.maker.as_ref().and_then(|m| m.open.as_ref()).map(|v| v.id.clone()) else { return };
        let rx = crate::dialogs::choose(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some(W.add_pictures.text().into()) }, cx);
        let drafts = self.client.sticker_drafts();
        let rt = self.rt.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let _ = this.update(cx, |a, cx| {
                if let Some(m) = a.maker.as_mut() {
                    m.busy = m.open.as_ref().map(|v| v.labels.adding.clone());
                }
                cx.notify()
            });
            let h = rt.spawn(async move {
                tokio::task::spawn_blocking(move || {
                    let mut failed = vec![];
                    let mut last = None;
                    for p in paths {
                        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        match read_file(&p).and_then(|b| drafts.add_picture(&id, &b).map_err(|e| e.to_string())) {
                            Ok(d) => last = Some(d),
                            Err(e) => failed.push(guild_core::lang::because(&name, &e)),
                        }
                    }
                    (last.map(|d| d.view()), failed)
                })
                .await
                .unwrap_or((None, vec![]))
            });
            let (view, failed) = h.await.unwrap_or((None, vec![]));
            let _ = this.update_in(cx, |a, w, cx| {
                let Some(m) = a.maker.as_mut() else { return };
                m.busy = None;
                if let Some(v) = view {
                    let newest = v.stickers.last().map(|s| s.id.clone());
                    m.open = Some(v);
                    a.maker_select(newest, w, cx);
                }
                if !failed.is_empty() {
                    a.maker_say(failed.join("\n"), true, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Remove background (core's model, loaded the first time), or undo it.
    fn maker_cutout(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.maker_sticker() else { return };
        if s.cutout.on || s.cutout.kept {
            self.maker_apply(Edit::Cutout { sticker: s.id, on: !s.cutout.on }, cx);
            return;
        }
        let Some(m) = self.maker.as_mut() else { return };
        let Some(v) = m.open.as_ref() else { return };
        let (id, l) = (v.id.clone(), &v.labels);
        let Some(model) = m.model.clone() else {
            m.said = Some((l.cutout_missing.clone(), true));
            cx.notify();
            return;
        };
        m.busy = Some(if maker::cutout::is_loaded(&model) { l.cutout_working.clone() } else { l.cutout_loading.clone() });
        cx.notify();
        let drafts = self.client.sticker_drafts();
        let sid = s.id.clone();
        let h = self.rt.spawn(async move { tokio::task::spawn_blocking(move || drafts.cut_out(&id, &sid, &model)).await });
        cx.spawn(async move |this, cx| {
            let res = h.await;
            let _ = this.update(cx, |a, cx| {
                let Some(m) = a.maker.as_mut() else { return };
                m.busy = None;
                match res {
                    Ok(Ok(Ok(d))) => m.open = Some(d.view()),
                    Ok(Ok(Err(e))) => m.said = Some((e.to_string(), true)),
                    _ => m.said = m.open.as_ref().map(|v| (v.labels.cutout_missing.clone(), true)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// An emoji picked for the sticker (app.rs's picker): on, or off again.
    pub(super) fn maker_emoji_picked(&mut self, sticker: String, emoji: ReactionEmoji, cx: &mut Context<Self>) {
        if let Some(m) = self.maker.as_mut() {
            m.emoji_for = None;
        }
        match emoji {
            ReactionEmoji::Unicode(e) => self.maker_apply(Edit::ToggleEmoji { sticker, emoji: e }, cx),
            ReactionEmoji::Custom(_) => self.maker_say(W.not_standard.to_string(), true, cx),
        }
    }

    fn maker_publish(&mut self, cx: &mut Context<Self>) {
        let Some(m) = self.maker.as_mut() else { return };
        let Some(v) = m.open.as_ref() else { return };
        let id = v.id.clone();
        m.busy = Some(v.labels.publishing.clone());
        m.said = None;
        cx.notify();
        let c = self.client.clone();
        let h = self.rt.spawn(async move {
            let v = c.publish_sticker_draft(&id).await;
            let servers = c.sticker_pack_servers(&id).unwrap_or_default();
            (v, servers)
        });
        cx.spawn(async move |this, cx| {
            let res = h.await;
            let _ = this.update(cx, |a, cx| {
                // Now in our stickers: the picker reads its shelf again.
                a.stickers.shelf_at = None;
                let Some(m) = a.maker.as_mut() else { return };
                m.busy = None;
                let mut made = None;
                match res {
                    Ok((Ok(v), servers)) => {
                        m.said = v.published.as_ref().map(|p| (p.note.clone(), false));
                        made = v.published.as_ref().map(|p| p.pack.clone());
                        m.open = Some(v);
                        m.servers = servers;
                        m.emoji_for = None;
                    }
                    Ok((Err(e), _)) => m.said = Some((moderation::error_text(&e), true)),
                    Err(e) => m.said = Some((crate::outcome::broke_off(&e), true)),
                }
                // The new pack, as everyone will see it; closing it comes
                // back here, to add it to servers.
                if let Some(pack) = made {
                    a.open_made_sticker_pack(pack, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn maker_add_to_server(&mut self, server: String, cx: &mut Context<Self>) {
        let Some(id) = self.maker.as_ref().and_then(|m| m.open.as_ref()).map(|v| v.id.clone()) else { return };
        let c = self.client.clone();
        let h = self.rt.spawn(async move {
            let r = c.add_sticker_draft_to_server(&id, &ServerId(server)).await;
            (r, c.sticker_pack_servers(&id).unwrap_or_default())
        });
        cx.spawn(async move |this, cx| {
            let res = h.await;
            let _ = this.update(cx, |a, cx| {
                a.stickers.shelf_at = None;
                let Some(m) = a.maker.as_mut() else { return };
                match res {
                    Ok((Ok(()), servers)) => m.servers = servers,
                    Ok((Err(e), _)) => m.said = Some((moderation::error_text(&e), true)),
                    Err(e) => m.said = Some((crate::outcome::broke_off(&e), true)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn maker_delete(&mut self, d: &DraftSummary, window: &mut Window, cx: &mut Context<Self>) {
        let (app, id) = (cx.entity(), d.id.clone());
        forms::confirm_asked(window, cx, d.delete.clone(), None, move |_, cx| {
            app.update(cx, |a, cx| {
                let _ = a.client.sticker_drafts().delete(&id);
                a.maker_reload_list(cx);
            })
        });
    }

    /// Back to the list from a draft, or shut from the list.
    fn maker_back(&mut self, cx: &mut Context<Self>) {
        let Some(m) = self.maker.as_mut() else { return };
        if m.open.take().is_some() {
            m.selected = None;
            m.emoji_for = None;
            m.said = None;
            m.pics.clear();
            self.maker_reload_list(cx);
        } else {
            self.maker = None;
        }
        cx.notify();
    }

    /// A sticker's picture as core makes it, the first time it's asked for.
    fn maker_pic(&mut self, sticker: &str, pic: Pic, edit: StickerEdit, cx: &mut Context<Self>) -> Option<Arc<Image>> {
        let key = (sticker.to_string(), pic, serde_json::to_string(&edit).unwrap_or_default());
        let m = self.maker.as_mut()?;
        if let Some(i) = m.pics.get(&key) {
            return Some(i.clone());
        }
        let draft = m.open.as_ref()?.id.clone();
        if m.failed.contains(&key) || !m.loading.insert(key.clone()) {
            return None;
        }
        let drafts = self.client.sticker_drafts();
        let sid = sticker.to_string();
        let h = self.rt.spawn(async move { tokio::task::spawn_blocking(move || drafts.preview(&draft, &sid, pic.px(), Some(edit))).await });
        cx.spawn(async move |this, cx| {
            let res = h.await;
            let _ = this.update(cx, |a, cx| {
                let Some(m) = a.maker.as_mut() else { return };
                m.loading.remove(&key);
                match res {
                    Ok(Ok(Ok(png))) => {
                        m.pics.insert(key, Arc::new(Image::from_bytes(ImageFormat::Png, png)));
                    }
                    _ => {
                        m.failed.insert(key);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        None
    }

    // ------------------------------------------------------------- drawing

    pub(super) fn render_sticker_maker(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let m = self.maker.as_ref()?;
        let open = m.open.clone();
        let heading = match &open {
            Some(v) => v.heading.clone(),
            None => m.list.as_ref().map(|l| l.heading.clone()).unwrap_or_default(),
        };
        let status = m.busy.clone().map(|b| (b, false)).or(m.said.clone());
        let body = match open {
            Some(v) => self.render_maker_draft(v, cx),
            None => self.render_maker_list(cx),
        };
        let picker = self.maker.as_ref().and_then(|m| m.emoji_for.clone()).map(|sid| {
            div()
                .id("maker-emoji")
                .absolute()
                .top(px(64.))
                .right(px(24.))
                .closes(cx.listener(|a, _, _, cx| {
                    if let Some(m) = a.maker.as_mut() {
                        m.emoji_for = None;
                    }
                    cx.notify();
                }))
                .child(self.render_picker(99_998, PickTarget::Sticker(sid), false, cx))
        });
        let mut dim = t::rail();
        dim.a = 0.72;
        Some(
            div()
                .id("maker-scrim")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .bg(dim)
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .id("sticker-maker")
                        .debug_selector(|| "sticker-maker".into())
                        .relative()
                        .w(px(MAKER.0))
                        .h(px(MAKER.1))
                        .max_w(relative(1.))
                        .max_h(relative(1.))
                        .flex()
                        .flex_col()
                        .rounded(px(8.))
                        .bg(t::modal())
                        .border_1()
                        .border_color(t::border())
                        .shadow_lg()
                        .occlude()
                        .child(
                            div()
                                .flex_none()
                                .h(px(52.))
                                .px_4()
                                .flex()
                                .items_center()
                                .gap_2()
                                .border_b_1()
                                .border_color(t::border())
                                .when(self.maker.as_ref().is_some_and(|m| m.open.is_some()), |d| {
                                    d.child(Button::new("maker-back").small().ghost().label(W.packs.text()).on_click(cx.listener(|a, _, _, cx| a.maker_back(cx))))
                                })
                                .child(div().flex_1().min_w(px(0.)).truncate().text_base().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words(heading))
                                .child(Button::new("maker-close").small().ghost().child(tw::icon("x", px(14.)).text_color(t::muted())).accessibility_label(guild_core::button_words::CLOSE.text()).tooltip(guild_core::button_words::CLOSE.text()).on_click(cx.listener(|a, _, _, cx| {
                                    a.maker = None;
                                    cx.notify();
                                }))),
                        )
                        .child(div().flex_1().min_h(px(0.)).flex().child(body))
                        .children(status.map(|(text, err)| {
                            div()
                                .flex_none()
                                .px_4()
                                .py_2()
                                .border_t_1()
                                .border_color(t::border())
                                .text_sm()
                                .text_color(if err { t::danger_text() } else { t::muted() })
                                .words(text)
                        }))
                        .children(picker),
                )
                .into_any_element(),
        )
    }

    fn render_maker_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(list) = self.maker.as_ref().and_then(|m| m.list.clone()) else { return div().into_any_element() };
        let mut rows = div().id("maker-drafts").flex_1().overflow_y_scroll().px_4().py_3().flex().flex_col().gap_1();
        rows = rows.child(div().pb_2().text_sm().text_color(t::muted()).words(list.note.clone())).child(
            div().pb_2().debug_selector(|| "maker-new".into()).child(Button::new("maker-new").primary().label(SharedString::from(list.new_label.clone())).on_click(cx.listener(|a, _, w, cx| a.maker_new(w, cx)))),
        );
        if list.drafts.is_empty() {
            rows = rows.child(div().pt_4().text_sm().text_color(t::faint()).words(list.empty.clone()));
        }
        for (i, d) in list.drafts.iter().enumerate() {
            let cover = self.maker_cover(&d.id, d.cover.as_deref(), cx);
            let (open_id, del) = (d.id.clone(), d.clone());
            rows = rows.child(
                div()
                    .id(("maker-draft", i))
                    .flex()
                    .items_center()
                    .gap_3()
                    .p_2()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .says(guild_core::spoken::line([d.heading.clone(), d.line.clone()]))
                    .on_click(cx.listener(move |a, _, w, cx| a.maker_open(&open_id, w, cx)))
                    .child(div().size(px(48.)).flex_none().rounded(px(6.)).bg(t::rail()).children(cover.map(|c| img(c).size(px(48.)).object_fit(ObjectFit::Contain))))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(div().truncate().text_color(t::text_strong()).font_weight(FontWeight::SEMIBOLD).child(SharedString::from(d.heading.clone())))
                            .child(div().text_xs().text_color(t::muted()).child(SharedString::from(d.line.clone()))),
                    )
                    .child(Button::new(("maker-del", i)).xsmall().ghost().label(SharedString::from(d.delete.action.clone())).on_click(cx.listener(move |a, _, w, cx| {
                        cx.stop_propagation();
                        a.maker_delete(&del, w, cx)
                    }))),
            );
        }
        rows.into_any_element()
    }

    /// A listed draft's cover, as that draft keeps it.
    fn maker_cover(&mut self, draft: &str, cover: Option<&str>, cx: &mut Context<Self>) -> Option<Arc<Image>> {
        let cover = cover?;
        let d = self.client.sticker_drafts().load(draft).ok()?;
        let edit = d.stickers.iter().find(|s| s.id == cover)?.edit;
        let key = (cover.to_string(), Pic::Tile, serde_json::to_string(&edit).unwrap_or_default());
        let m = self.maker.as_mut()?;
        if let Some(i) = m.pics.get(&key) {
            return Some(i.clone());
        }
        if m.failed.contains(&key) || !m.loading.insert(key.clone()) {
            return None;
        }
        let drafts = self.client.sticker_drafts();
        let (draft, sid) = (draft.to_string(), cover.to_string());
        let h = self.rt.spawn(async move { tokio::task::spawn_blocking(move || drafts.preview(&draft, &sid, Pic::Tile.px(), None)).await });
        cx.spawn(async move |this, cx| {
            let res = h.await;
            let _ = this.update(cx, |a, cx| {
                let Some(m) = a.maker.as_mut() else { return };
                m.loading.remove(&key);
                match res {
                    Ok(Ok(Ok(png))) => {
                        m.pics.insert(key, Arc::new(Image::from_bytes(ImageFormat::Png, png)));
                    }
                    _ => {
                        m.failed.insert(key);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        None
    }

    fn render_maker_draft(&mut self, v: DraftView, cx: &mut Context<Self>) -> AnyElement {
        let l = v.labels.clone();
        let (title, author) = {
            let m = self.maker.as_ref().expect("open");
            (m.title.clone(), m.author.clone())
        };
        let label = |text: &str, n: usize, max: usize| {
            div()
                .pt_2()
                .pb_1()
                .flex()
                .justify_between()
                .text_xs()
                .child(div().font_weight(FontWeight::BOLD).text_color(t::muted()).words(lang::capitals(text).to_string()))
                .when(n > 0, |d| d.child(div().text_color(if n > max { t::danger_text() } else { t::faint() }).words(format!("{n}/{max}"))))
        };
        let selected = self.maker.as_ref().and_then(|m| m.selected.clone());

        // The pack: its name, its stickers, what's missing, publishing.
        let mut grid = div().flex().flex_wrap().gap_2();
        for s in v.stickers.clone() {
            let face = self.maker_pic(&s.id, Pic::Tile, s.edit, cx);
            let on = selected.as_deref() == Some(s.id.as_str());
            let sid = s.id.clone();
            grid = grid.child(
                div()
                    .id(SharedString::from(format!("maker-tile-{}", s.id)))
                    .relative()
                    .size(px(TILE))
                    .rounded(px(6.))
                    .bg(t::rail())
                    .border_2()
                    .border_color(if on { t::accent() } else { gpui::transparent_black().into() })
                    .cursor_pointer()
                    .says_tab(s.spoken.clone(), on)
                    .on_click(cx.listener(move |a, _, w, cx| a.maker_select(Some(sid.clone()), w, cx)))
                    .children(face.map(|f| img(f).absolute().top(px(2.)).left(px(2.)).size(px(TILE - 8.)).object_fit(ObjectFit::Contain)))
                    .child(div().absolute().bottom(px(2.)).left(px(4.)).text_xs().text_color(t::faint()).child(SharedString::from(s.number.to_string())))
                    .children(s.emoji.first().map(|e| div().absolute().top(px(2.)).right(px(4.)).child(tw::emoji(e, px(14.)))))
                    .when(s.cover, |d| d.child(div().absolute().bottom(px(2.)).right(px(4.)).text_xs().text_color(t::accent()).child("★")))
                    .when(s.problem.is_some(), |d| d.child(div().absolute().top(px(4.)).left(px(4.)).size(px(8.)).rounded_full().bg(t::danger()))),
            );
        }
        if v.can_add {
            grid = grid.child(
                div()
                    .id("maker-add")
                    .size(px(TILE))
                    .rounded(px(6.))
                    .border_1()
                    .border_dashed()
                    .border_color(t::border())
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .text_color(t::muted())
                    .says(l.add.clone())
                    .on_click(cx.listener(|a, _, w, cx| a.maker_add_pictures(w, cx)))
                    .child(div().text_xl().child("+"))
                    .child(div().text_xs().child(SharedString::from(l.add.clone()))),
            );
        }
        // No room for two columns: one above the other, scrolled as one.
        let stacked = self.narrower_than(MAKER.0);
        let mut left = div()
            .id("maker-pack")
            .flex_none()
            .map(|d| if stacked { d.w_full() } else { d.w(px(392.)).h_full().overflow_y_scroll() })
            .px_4()
            .py_2()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(t::border())
            .child(label(&l.title, guild_core::my_profile::length(&v.title), v.title_max))
            .child(Input::new(&title).aria_label(l.title.clone()).disabled(v.locked))
            .child(label(&l.author, guild_core::my_profile::length(&v.author), v.author_max))
            .child(Input::new(&author).aria_label(l.author.clone()).disabled(v.locked))
            .child(div().pt_3().pb_1().flex().justify_between().text_xs().child(div().font_weight(FontWeight::BOLD).text_color(t::muted()).words(W.stickers.text())).child(div().text_color(t::faint()).words(v.count.clone())))
            .child(grid)
            .when(v.stickers.is_empty(), |d| d.child(div().pt_2().text_sm().text_color(t::faint()).words(l.empty.clone())));
        if let Some(p) = v.published.clone() {
            let (link, pack) = (p.link.clone(), p.pack.clone());
            left = left
                .child(div().pt_4().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(W.link_heading.text()))
                .child(div().p_2().rounded(px(4.)).bg(t::input_bg()).text_xs().text_color(t::text()).words(p.link.clone()))
                .child(div().pt_2().debug_selector(|| "maker-copy".into()).child(Button::new("maker-copy").small().label(SharedString::from(l.copy_link.clone())).on_click(cx.listener(move |a, _, _, cx| {
                    crate::copied::copy(link.clone(), crate::copied::What::Link, cx);
                    let copied = a.maker.as_ref().and_then(|m| m.open.as_ref()).map(|v| v.labels.copied.clone()).unwrap_or_default();
                    a.maker_say(copied, false, cx);
                }))))
                .child(div().pt_2().debug_selector(|| "maker-view-pack".into()).child(
                    Button::new("maker-view-pack").small().label(SharedString::from(l.view_pack.clone())).on_click(cx.listener(move |a, _, _, cx| a.open_made_sticker_pack(pack.clone(), cx))),
                ));
            let servers = self.maker.as_ref().map(|m| m.servers.clone()).unwrap_or_default();
            if !servers.is_empty() {
                left = left.child(div().pt_4().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(lang::capitals(&l.servers).to_string()));
                for (i, s) in servers.into_iter().enumerate() {
                    let sid = s.id.clone();
                    left = left.child(div().pt_1().child(Button::new(("maker-server", i)).small().when(!s.has_it, |b| b.primary()).label(SharedString::from(s.label.clone())).disabled(s.has_it).on_click(
                        cx.listener(move |a, _, _, cx| a.maker_add_to_server(sid.clone(), cx)),
                    )));
                }
            }
        } else {
            let busy = self.maker.as_ref().is_some_and(|m| m.busy.is_some());
            left = left
                .children(v.problems.iter().map(|p| div().pt_1().text_xs().text_color(t::danger_text()).words(p.clone())))
                .child(div().pt_3().child(Button::new("maker-publish").primary().label(SharedString::from(v.publish_label.clone())).disabled(!v.can_publish || busy).on_click(cx.listener(|a, _, _, cx| a.maker_publish(cx)))))
                .child(div().pt_2().text_xs().text_color(t::faint()).words(v.rules.clone()));
        }

        // The chosen sticker.
        let right = match self.maker_sticker() {
            Some(s) => self.render_maker_sticker(&v, s, cx),
            None => div().flex_1().p_4().text_sm().text_color(t::faint()).words(if v.stickers.is_empty() { l.empty.clone() } else { l.pick_one.clone() }).into_any_element(),
        };
        if stacked {
            return div().id("maker-both").flex_1().overflow_y_scroll().child(left).child(right).into_any_element();
        }
        div().flex_1().flex().child(left).child(right).into_any_element()
    }

    fn render_maker_sticker(&mut self, v: &DraftView, s: StickerView, cx: &mut Context<Self>) -> AnyElement {
        let l = v.labels.clone();
        let heading = |t_: &str| div().pt_3().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(lang::capitals(t_).to_string());
        let preview = self.maker_pic(&s.id, Pic::Preview, s.edit, cx);
        let on = |bg: u32, fg: u32, name: &str, p: Option<Arc<Image>>| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().size(px(SHOWN + 16.)).rounded(px(8.)).bg(rgb(bg)).flex().items_center().justify_center().children(p.map(|p| img(p).size(px(SHOWN)).object_fit(ObjectFit::Contain))))
                .child(div().text_xs().text_color(rgb(fg)).words(name.to_string()))
        };
        let mut col = div()
            .id("maker-sticker")
            .map(|d| if self.narrower_than(MAKER.0) { d.w_full() } else { d.flex_1().min_w(px(0.)).h_full().overflow_y_scroll() })
            .px_4()
            .py_3()
            .flex()
            .flex_col()
            .child(div().flex().gap_3().child(on(0xffffff, 0x80848e, &l.light, preview.clone())).child(on(0x313338, 0x80848e, &l.dark, preview)));
        if v.locked {
            return col.into_any_element();
        }
        // Emoji.
        let sid = s.id.clone();
        let mut chips = div().flex().flex_wrap().items_center().gap_1();
        for (i, e) in s.emoji.iter().enumerate() {
            let (sid, e2) = (s.id.clone(), e.clone());
            chips = chips.child(
                div()
                    .id(("maker-emoji", i))
                    .h(px(32.))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .rounded(px(6.))
                    .bg(t::input_bg())
                    .cursor_pointer()
                    .hover(|d| d.bg(t::hover_strong()))
                    .says_tip(W.remove_emoji.text())
                    .on_click(cx.listener(move |a, _, _, cx| a.maker_apply(Edit::ToggleEmoji { sticker: sid.clone(), emoji: e2.clone() }, cx)))
                    .child(tw::emoji(e, px(18.)))
                    .child(tw::icon("x", px(12.)).text_color(t::faint())),
            );
        }
        chips = chips.child(Button::new("maker-add-emoji").small().label(SharedString::from(l.add_emoji.clone())).disabled(s.emoji.len() >= v.emoji_max).on_click(cx.listener(move |a, _, _, cx| {
            if let Some(m) = a.maker.as_mut() {
                m.emoji_for = Some(sid.clone());
            }
            cx.notify();
        })));
        col = col.child(heading(&l.emoji)).child(chips);
        if let Some(p) = &s.problem {
            col = col.child(div().pt_1().text_xs().text_color(t::danger_text()).words(p.clone()));
        }

        // Frame.
        let mut frames = div().debug_selector(|| "maker-frames".into()).flex().gap_1();
        for f in &s.frames {
            let kind = f.kind.clone();
            let b = Button::new(SharedString::from(format!("maker-frame-{}", f.kind))).small().label(SharedString::from(f.label.clone())).disabled(!f.enabled);
            frames = frames.child(if f.selected { b.primary() } else { b.ghost() }.on_click(cx.listener(move |a, _, w, cx| a.maker_frame(&kind, w, cx))));
        }
        col = col.child(heading(&l.frame)).child(frames);
        if matches!(s.edit.frame, Frame::Square { .. }) {
            col = col.child(self.render_maker_square(&s, &l, cx));
        }

        // Remove background, outline, space around.
        let busy = self.maker.as_ref().is_some_and(|m| m.busy.is_some());
        let padding_state = self.maker.as_ref().expect("open").padding.clone();
        let outline_id = s.id.clone();
        col = col
            .child(
                div()
                    .pt_3()
                    .flex()
                    .items_center()
                    .gap_3()
                    .when(s.cutout.can || s.cutout.on, |d| {
                        let b = Button::new("maker-cutout").small().label(SharedString::from(s.cutout.label.clone())).disabled(busy);
                        d.child(div().debug_selector(|| "maker-cutout".into()).child(if s.cutout.on { b.ghost() } else { b.primary() }.on_click(cx.listener(|a, _, _, cx| a.maker_cutout(cx)))))
                    })
                    .children(s.cutout.note.clone().map(|n| div().text_xs().text_color(t::faint()).words(n)))
                    .child(div().flex_1())
                    .child(Switch::new("maker-outline").accessibility_label(s.outline_label.clone()).checked(s.edit.outline).on_click(cx.listener(move |a, on: &bool, _, cx| a.maker_apply(Edit::Outline { sticker: outline_id.clone(), on: *on }, cx))))
                    .child(div().text_sm().text_color(t::text()).words(s.outline_label.clone())),
            )
            .child(heading(&s.padding_label))
            // In its own box: the slider grows to fill a column.
            .child(div().child(Slider::new(&padding_state).accessibility_label(s.padding_label.clone())));

        // Order, cover, remove.
        let (up, down, cover, gone) = (s.id.clone(), s.id.clone(), s.id.clone(), s.id.clone());
        let at = s.number - 1;
        col = col.child(
            div()
                .pt_4()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(Button::new("maker-earlier").small().ghost().label(SharedString::from(format!("← {}", l.earlier))).disabled(!s.can_move_up).on_click(cx.listener(move |a, _, _, cx| {
                    a.maker_apply(Edit::Move { sticker: up.clone(), to: at.saturating_sub(1) }, cx)
                })))
                .child(Button::new("maker-later").small().ghost().label(SharedString::from(format!("{} →", l.later))).disabled(!s.can_move_down).on_click(cx.listener(move |a, _, _, cx| {
                    a.maker_apply(Edit::Move { sticker: down.clone(), to: at + 1 }, cx)
                })))
                .child(Button::new("maker-cover").small().ghost().label(SharedString::from(if s.cover { format!("★ {}", l.cover) } else { l.set_cover.clone() })).disabled(s.cover).on_click(cx.listener(
                    move |a, _, _, cx| a.maker_apply(Edit::Cover { sticker: cover.clone() }, cx),
                )))
                .child(Button::new("maker-remove").small().ghost().label(SharedString::from(l.remove.clone())).on_click(cx.listener(move |a, _, _, cx| a.maker_apply(Edit::Remove { sticker: gone.clone() }, cx)))),
        );
        col.into_any_element()
    }

    /// The whole picture with the square over it, and its sliders.
    fn render_maker_square(&mut self, s: &StickerView, l: &maker::Labels, cx: &mut Context<Self>) -> AnyElement {
        let whole = StickerEdit { frame: Frame::Whole, padding: 0., outline: false, cutout: s.edit.cutout };
        let picture = self.maker_pic(&s.id, Pic::Whole, whole, cx);
        let m = self.maker.as_ref().expect("open");
        let (z, x, y) = m.square;
        let crop = crop_of(s.width, s.height, z, x, y);
        let (left, top, side) = overlay(s.width, s.height, crop, CROP_BOX);
        let short = s.width.min(s.height).max(1) as f64;
        let room = |long: u32| 1.0 - crop.size * short / long.max(1) as f64 > 0.001;
        let slider = |name: &str, st: &Entity<SliderState>, on: bool| {
            div().flex().flex_col().gap_1().child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(SharedString::from(lang::capitals(name).to_string()))).child(Slider::new(st).accessibility_label(name.to_string()).disabled(!on))
        };
        div()
            .pt_2()
            .flex()
            .gap_4()
            .child(
                div()
                    .relative()
                    .flex_none()
                    .size(px(CROP_BOX))
                    .rounded(px(6.))
                    .overflow_hidden()
                    .bg(rgb(0x111214))
                    .children(picture.map(|p| img(p).absolute().top_0().left_0().size(px(CROP_BOX))))
                    .child(div().absolute().left(px(left)).top(px(top)).size(px(side)).border_2().border_color(rgb(0xffffff))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(slider(&l.zoom, &m.zoom, true))
                    .child(slider(&l.across, &m.pan_x, room(s.width)))
                    .child(slider(&l.down, &m.pan_y, room(s.height))),
            )
            .into_any_element()
    }

    // ------------------------------------------------------- screenshots

    /// The screenshots' steps (shots.rs): "open", "new:TITLE", "add" (the
    /// test pictures), "select:N", "square", "cutout", "emoji", "publish",
    /// "list", "close".
    #[allow(dead_code)]
    pub fn debug_sticker_maker(&mut self, what: &str, pictures: &[Vec<u8>], window: &mut Window, cx: &mut Context<Self>) {
        let (step, arg) = what.split_once(':').unwrap_or((what, ""));
        match step {
            "open" => self.open_sticker_maker(window, cx),
            "new" => {
                self.maker_new(window, cx);
                if let Some(t) = self.maker.as_ref().map(|m| m.title.clone()) {
                    t.update(cx, |s, cx| s.set_value(arg.to_string(), window, cx));
                }
                self.maker_typed(cx);
            }
            "add" => {
                let Some(id) = self.maker.as_ref().and_then(|m| m.open.as_ref()).map(|v| v.id.clone()) else { return };
                let drafts = self.client.sticker_drafts();
                let mut view = None;
                for p in pictures {
                    if let Ok(d) = drafts.add_picture(&id, p) {
                        view = Some(d.view());
                    }
                }
                if let (Some(v), Some(m)) = (view, self.maker.as_mut()) {
                    m.open = Some(v);
                }
                cx.notify();
            }
            "emoji-all" => {
                let ids: Vec<String> = self.maker.as_ref().and_then(|m| m.open.as_ref()).map(|v| v.stickers.iter().map(|s| s.id.clone()).collect()).unwrap_or_default();
                for (sid, e) in ids.into_iter().zip(arg.split(',')) {
                    self.maker_apply(Edit::ToggleEmoji { sticker: sid, emoji: e.to_string() }, cx);
                }
            }
            "select" => {
                let n: usize = arg.parse().unwrap_or(1);
                let id = self.maker.as_ref().and_then(|m| m.open.as_ref()).and_then(|v| v.stickers.get(n.saturating_sub(1))).map(|s| s.id.clone());
                self.maker_select(id, window, cx);
            }
            "square" => {
                self.maker_frame("square", window, cx);
                if let Some(s) = self.maker_sticker() {
                    let crop = crop_of(s.width, s.height, 1.6, 0.3, 0.4);
                    self.maker_apply(Edit::Frame { sticker: s.id.clone(), frame: Frame::Square { crop: Some(crop) } }, cx);
                    self.maker_select(Some(s.id), window, cx);
                }
            }
            "outline" => {
                if let Some(s) = self.maker_sticker() {
                    self.maker_apply(Edit::Outline { sticker: s.id, on: true }, cx);
                }
            }
            "cutout" => self.maker_cutout(cx),
            "emoji" => {
                if let (Some(s), Some(m)) = (self.maker_sticker(), self.maker.as_mut()) {
                    m.emoji_for = Some(s.id);
                }
                cx.notify();
            }
            "publish" => self.maker_publish(cx),
            "list" => self.maker_back(cx),
            "close" => {
                self.maker = None;
                cx.notify();
            }
            _ => {}
        }
    }

    /// The maker's emoji picker shut.
    #[allow(dead_code)]
    pub fn debug_sticker_maker_close_picker(&mut self, cx: &mut Context<Self>) {
        if let Some(m) = self.maker.as_mut() {
            m.emoji_for = None;
        }
        cx.notify();
    }

    /// Whether the maker is still working (adding, cutting out, publishing).
    #[allow(dead_code)]
    pub fn debug_sticker_maker_busy(&self) -> bool {
        self.maker.as_ref().is_some_and(|m| m.busy.is_some() || !m.loading.is_empty())
    }
}

#[cfg(test)]
mod ui_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn the_sliders_find_the_square_again() {
        for (w, h) in [(400, 200), (200, 400), (300, 300)] {
            for (z, x, y) in [(1.0, 0.5, 0.5), (2.0, 0.2, 0.9), (3.5, 1.0, 0.0)] {
                let crop = crop_of(w, h, z, x, y);
                let (z2, x2, y2) = sliders_of(w, h, Some(crop));
                let again = crop_of(w, h, z2, x2, y2);
                assert!((again.x - crop.x).abs() < 1e-4 && (again.y - crop.y).abs() < 1e-4 && (again.size - crop.size).abs() < 1e-4, "{w}×{h} {z} {x} {y}");
            }
        }
        assert_eq!(sliders_of(400, 200, None), (1.0, 0.5, 0.5), "none chosen: the centred square");
    }

    #[test]
    fn the_model_is_found_beside_the_build() {
        // The repository's copy, as `cargo run` and the screenshots find it.
        assert!(model_path().is_some_and(|p| p.ends_with(maker::MODEL_FILE)), "assets/cutout/{} is missing", maker::MODEL_FILE);
    }

    /// How long Remove background takes here, optimised as the app's
    /// libraries are: `cargo test --bin guild-desktop -- --ignored
    /// cutout_timings --nocapture` (SG_CUTOUT_PICTURES: a folder of PNGs,
    /// else the test owl).
    #[test]
    #[ignore]
    fn cutout_timings() {
        let t = std::time::Instant::now();
        let cutter = maker::cutout::Cutter::load(&model_path().unwrap()).unwrap();
        println!("loaded in {} ms", t.elapsed().as_millis());
        let mut pictures = vec![("owl".to_string(), include_bytes!("../../../../crates/guild-core/tests/fixtures/sticker_subject.png").to_vec())];
        if let Ok(dir) = std::env::var("SG_CUTOUT_PICTURES") {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                pictures.push((e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap()));
            }
        }
        for (name, bytes) in pictures {
            let img = maker::art::first_frame(&bytes).unwrap();
            let runs: Vec<u128> = (0..3)
                .map(|_| {
                    let t = std::time::Instant::now();
                    cutter.mask(&img).unwrap();
                    t.elapsed().as_millis()
                })
                .collect();
            println!("{name} ({}×{}): {runs:?} ms", img.width(), img.height());
        }
    }
}
