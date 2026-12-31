//! The image viewer: a picture on its own over the whole window, as Discord
//! and Signal show one (see DESIGN.md, Image viewer). A click opens it on a
//! picture in a message, a link preview's picture, or the photo on a
//! profile or webhook card. Zoom with the trackpad's pinch, the mouse
//! wheel, ⌘+ ⌘− ⌘0, or a double click (fitted ↔ 2× at the pointer); drag,
//! or scroll with two fingers, to pan when zoomed; ← → (or the side
//! arrows) through the chat's pictures; Esc, ✕ or a click beside the
//! picture closes it. ⌘C copies the picture and ⌘S saves it. The phones'
//! twin is mobile/app/lib/image_viewer.dart. A view-once photo opens here
//! locked: no copy, save or open elsewhere (view_once.rs). Videos and GIFs
//! play here too, among the chat's pictures, with their controls
//! (playback.rs: Space plays or pauses, M mutes). A file still waiting to be
//! sent opens here too, with Remove and no copy, save or open elsewhere
//! (viewer/waiting.rs).
//!
//! Also the small card a custom emoji opens on a click, as Discord's does:
//! it isn't a photo, so not the viewer. A sticker opens its pack instead
//! (stickers.rs).

use super::*;

mod waiting;
pub(super) use waiting::{opens_post_file, Unsent};

/// How far a picture zooms past fitted.
pub(super) const MAX_ZOOM: f32 = 8.;
/// The bar along the top, and the room kept round the picture.
const BAR_H: f32 = 56.;
const MARGIN: f32 = 24.;
/// Room each side for the arrows, when there are pictures to step through.
const SIDE: f32 = 72.;

/// What a picture is.
#[derive(Clone)]
pub(super) enum Pic {
    /// An attachment: a message's, a link preview's, a webhook's photo.
    File(AttSrc),
    /// Someone's profile photo (their ACI).
    Face(String),
    /// A view-once photo, held only here, and its size if known.
    Once(Held),
    /// A video or a GIF sent as one (playback.rs).
    Video(AttSrc),
    /// A view-once video: its private file, deleted when the view ends.
    OnceVideo(PathBuf),
}

#[derive(Clone)]
pub(super) struct Item {
    pic: Pic,
    name: String,
    size: u64,
    /// The message it came in: Go to message.
    at: Option<MessageRef>,
    /// A link preview's page: Open link.
    link: Option<String>,
    /// The message to forward, where it may be.
    forward: Option<MessageRef>,
}

pub(super) struct Viewer {
    items: Vec<Item>,
    index: usize,
    /// 1: fitted. The pan is from the middle of the picture's area.
    zoom: f32,
    pan: (f32, f32),
    /// Where a drag began, and the pan then; whether it moved (then the
    /// mouse coming up isn't a click to close).
    drag: Option<((f32, f32), (f32, f32))>,
    dragged: bool,
    copied: Option<Instant>,
    /// The shown picture's pixels, once it's in (for zooming between frames).
    dims: Option<(u32, u32)>,
    focus: FocusHandle,
    /// The files are waiting to be sent: where, and what had the keyboard
    /// (waiting.rs).
    unsent: Option<Unsent>,
}

#[cfg(test)]
impl Viewer {
    /// How far it's zoomed, and whether the picture is in.
    pub(super) fn debug_zoom(&self) -> (f32, bool) {
        (self.zoom, self.dims.is_some())
    }
}

/// The viewer, and the emoji card (one field on GuildApp).
#[derive(Default)]
pub(super) struct Viewing {
    pub(super) open: Option<Viewer>,
    pub(super) emoji: Option<EmojiCard>,
    /// What's open is a chat's own list of pictures (chat_media.rs), which
    /// grows as it's gone through.
    pub(super) listed: bool,
    /// The view-once message being downloaded to open (view_once.rs).
    pub(super) once_opening: Option<MessageRef>,
}

impl Item {
    /// One of a chat's photos and videos (chat_media.rs), in the message
    /// `at`.
    pub(super) fn listed(i: &guild_core::chat_media::Item, at: Option<MessageRef>) -> Option<Self> {
        let a = i.attachment.clone()?;
        let video = guild_core::media::kind(&a) != guild_core::media::Kind::Picture;
        let src = AttSrc::Remote(a);
        let (name, size) = (src.name(), src.size());
        Some(Item { pic: if video { Pic::Video(src) } else { Pic::File(src) }, name, size, forward: at.clone().filter(|_| i.can_forward), at, link: None })
    }

    /// Which file of which message.
    fn is(&self, o: &Item) -> bool {
        let key = |i: &Item| match &i.pic {
            Pic::File(s) | Pic::Video(s) => Some(s.key()),
            _ => None,
        };
        self.at == o.at && key(self) == key(o)
    }

    /// A view-once photo: nothing to go to, no size to show.
    pub(super) fn once(image: Held) -> Self {
        Item { pic: Pic::Once(image), name: "View-once photo".into(), size: 0, at: None, link: None, forward: None }
    }

    /// A view-once video, from its private file.
    pub(super) fn once_video(path: PathBuf) -> Self {
        Item { pic: Pic::OnceVideo(path), name: "View-once video".into(), size: 0, at: None, link: None, forward: None }
    }
}

impl Pic {
    pub(super) fn video(&self) -> bool {
        matches!(self, Pic::Video(_) | Pic::OnceVideo(_))
    }
}

impl Viewer {
    /// Showing a view-once photo: nothing may leave it.
    pub(super) fn once(&self) -> bool {
        self.items.iter().any(|i| matches!(i.pic, Pic::Once(..) | Pic::OnceVideo(_)))
    }

    /// Nothing may be copied, saved or opened elsewhere: view-once media,
    /// and what hasn't been sent (it's the person's own file).
    fn locked(&self) -> bool {
        self.once() || self.unsent.is_some()
    }

    /// Which it shows, of how many, and when its message was sent.
    #[cfg(test)]
    pub(super) fn at_and_of(&self) -> (usize, usize, Option<u64>) {
        (self.index, self.items.len(), self.items[self.index].at.as_ref().map(|r| r.sent_at))
    }

    /// The view-once video it shows, if that's what it shows.
    pub(super) fn once_video(&self) -> Option<&PathBuf> {
        self.items.iter().find_map(|i| if let Pic::OnceVideo(p) = &i.pic { Some(p) } else { None })
    }
}

/// A custom emoji's card, where it was clicked.
pub(super) struct EmojiCard {
    name: String,
    pack: PackRef,
    sticker_id: u32,
    at: Point<Pixels>,
}

/// The pan after zooming from `z` to `z2` about `at` (from the area's
/// middle), keeping the point under it still.
pub(super) fn zoom_about(pan: (f32, f32), z: f32, z2: f32, at: (f32, f32)) -> (f32, f32) {
    let k = z2 / z;
    (at.0 - (at.0 - pan.0) * k, at.1 - (at.1 - pan.1) * k)
}

/// `pan` held so a picture `base` big, at `z`, never pulls away from an
/// edge of `area` it covers (and stays in the middle along one it doesn't).
pub(super) fn clamp_pan(pan: (f32, f32), base: (f32, f32), z: f32, area: (f32, f32)) -> (f32, f32) {
    let mx = ((base.0 * z - area.0) / 2.).max(0.);
    let my = ((base.1 * z - area.1) / 2.).max(0.);
    (pan.0.clamp(-mx, mx), pan.1.clamp(-my, my))
}

/// The viewer's keys, caught before anything else while it's open
/// (keys.rs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum VKey {
    Close,
    Prev,
    Next,
    ZoomIn,
    ZoomOut,
    Fit,
    Copy,
    Save,
    /// A video: play or pause, mute.
    PlayPause,
    Mute,
}

pub(super) fn key(k: &Keystroke, mac: bool) -> Option<VKey> {
    let m = &k.modifiers;
    let cmd = (if mac { m.platform && !m.control } else { m.control && !m.platform }) && !m.alt && !m.function;
    let plain = !m.control && !m.alt && !m.platform && !m.shift && !m.function;
    // The keys that zoom the app (zoom.rs) zoom the picture here.
    if let Some(turn) = crate::zoom::key(k, mac) {
        use guild_core::zoom::Turn;
        return Some(match turn {
            Turn::In => VKey::ZoomIn,
            Turn::Out => VKey::ZoomOut,
            Turn::Actual => VKey::Fit,
        });
    }
    match k.key.as_str() {
        "escape" if plain => Some(VKey::Close),
        "left" if plain => Some(VKey::Prev),
        "right" if plain => Some(VKey::Next),
        "c" if cmd && !m.shift => Some(VKey::Copy),
        "s" if cmd && !m.shift => Some(VKey::Save),
        "space" if plain => Some(VKey::PlayPause),
        "m" if plain => Some(VKey::Mute),
        _ => None,
    }
}

/// "Fit", or how far past it: "2.5×".
pub(super) fn zoom_label(z: f32) -> String {
    if z <= 1.001 {
        "Fit".into()
    } else {
        format!("{}×", ((z * 10.).round() / 10.))
    }
}

/// "1280×720 · 1.2 MB · 2 of 5".
pub(super) fn details(dims: Option<(u32, u32)>, size: u64, index: usize, n: usize) -> String {
    let mut parts = vec![];
    if let Some((w, h)) = dims {
        parts.push(format!("{w}×{h}"));
    }
    if size > 0 {
        parts.push(guild_core::fmt::size_text(size));
    }
    if n > 1 {
        parts.push(format!("{} of {n}", index + 1));
    }
    parts.join(" · ")
}

impl GuildApp {
    // ------------------------------------------------------------ opening

    pub(super) fn open_viewer(&mut self, items: Vec<Item>, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if items.is_empty() {
            return;
        }
        self.close_viewer(cx);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.user_card = None;
        self.webhook_card = None;
        self.viewing.emoji = None;
        self.viewing.open = Some(Viewer { index: index.min(items.len() - 1), items, zoom: 1., pan: (0., 0.), drag: None, dragged: false, copied: None, dims: None, focus, unsent: None });
        cx.notify();
    }

    /// A click on a picture in a message: the chat's pictures, oldest
    /// first, from this one (a thread's, in the thread panel; else just it).
    pub(super) fn view_attachment(&mut self, src: AttSrc, window: &mut Window, cx: &mut Context<Self>) {
        let key = src.key();
        let thread = self.thread.as_ref().map(|t| t.messages.clone()).unwrap_or_default();
        let found = self.gallery(&self.messages.clone(), &key, true).or_else(|| self.gallery(&thread, &key, false));
        let video = matches!(&src, AttSrc::Remote(a) if guild_core::media::play_kind(a).is_some());
        let pic = if video { Pic::Video(src.clone()) } else { Pic::File(src.clone()) };
        let (items, index) = found.unwrap_or_else(|| (vec![Item { name: src.name(), size: src.size(), pic, at: None, link: None, forward: None }], 0));
        self.open_viewer(items, index, window, cx);
    }

    /// `msgs`' pictures and where the one keyed `key` is among them, if it
    /// is; Go to message only for the channel's own (`jump`).
    fn gallery(&self, msgs: &[MessageView], key: &str, jump: bool) -> Option<(Vec<Item>, usize)> {
        let mut items = vec![];
        let mut at = None;
        for m in msgs.iter().filter(|m| !m.view_once && !m.deleted) {
            for a in &m.attachments {
                let src = AttSrc::Remote(a.clone());
                // Videos and GIFs among the pictures, as Signal's viewer has them.
                use guild_core::media::Kind;
                let kind = guild_core::media::kind(a);
                if !matches!(kind, Kind::Picture | Kind::Video | Kind::Gif) {
                    continue;
                }
                let video = kind != Kind::Picture;
                if at.is_none() && src.key() == key {
                    at = Some(items.len());
                }
                let r = if jump { self.message_ref(m) } else { None };
                let pic = if video { Pic::Video(src.clone()) } else { Pic::File(src.clone()) };
                let forward = self.message_ref(m).filter(|_| m.actions.can_forward);
                items.push(Item { name: src.name(), size: src.size(), pic, at: r, link: None, forward });
            }
        }
        Some((items, at?))
    }

    /// A link preview's picture, with Open link.
    pub(super) fn view_preview(&mut self, a: Attachment, url: String, window: &mut Window, cx: &mut Context<Self>) {
        let src = AttSrc::Remote(a);
        let item = Item { name: guild_core::views::message::host_of(&url), size: src.size(), pic: Pic::File(src), at: None, link: Some(url), forward: None };
        self.open_viewer(vec![item], 0, window, cx);
    }

    /// Someone's profile photo, full size (Signal's), if they have one.
    pub(super) fn view_face(&mut self, aci: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.photo(&aci, cx).is_none() {
            return;
        }
        self.open_viewer(vec![Item { name, size: 0, pic: Pic::Face(aci), at: None, link: None, forward: None }], 0, window, cx);
    }

    /// A webhook's or bridged author's picture.
    pub(super) fn view_webhook_face(&mut self, a: Attachment, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let src = AttSrc::Remote(a);
        self.open_viewer(vec![Item { name, size: src.size(), pic: Pic::File(src), at: None, link: None, forward: None }], 0, window, cx);
    }

    /// The list it goes through is other than it was (chat_media.rs): the
    /// one shown stays, or, gone from it, the one in its place shows.
    pub(super) fn viewer_items(&mut self, items: Vec<Item>, cx: &mut Context<Self>) {
        let Some(v) = self.viewing.open.as_mut() else { return };
        if items.is_empty() {
            return self.close_viewer(cx);
        }
        match items.iter().position(|i| i.is(&v.items[v.index])) {
            Some(ix) => (v.items, v.index) = (items, ix),
            None => {
                v.index = v.index.min(items.len() - 1);
                v.items = items;
                (v.zoom, v.pan, v.dims) = (1., (0., 0.), None);
                self.stop_viewer_video(cx);
            }
        }
        cx.notify();
    }

    pub(super) fn close_viewer(&mut self, cx: &mut Context<Self>) {
        // Its player (and sound) goes with it.
        self.stop_viewer_video(cx);
        self.viewing.listed = false;
        if let Some(v) = self.viewing.open.take() {
            if v.once() {
                self.view_once_closed();
            }
            for i in &v.items {
                if let Pic::Once(p) = &i.pic {
                    pictures::forget(p, cx);
                }
            }
            if let Some(u) = v.unsent {
                u.give_back_focus(v.focus, cx);
            }
            cx.notify();
        }
    }

    // ------------------------------------------------------------ state

    /// Looked at, so asked for (downloads.rs).
    fn asked_image(&mut self, src: &AttSrc, cx: &mut Context<Self>) -> Option<Loaded> {
        self.ask_for(src);
        self.attachment_image(src, cx)
    }

    /// The shown picture: Ok(None) while it loads, Err if it can't be had.
    fn viewer_image(&mut self, pic: &Pic, cx: &mut Context<Self>) -> Result<Option<(Held, (u32, u32))>, ()> {
        match pic {
            Pic::File(src) => match self.asked_image(src, cx) {
                Some(Loaded::Image(i, d)) => Ok(Some((i, d))),
                None => Ok(None),
                Some(_) => Err(()),
            },
            Pic::Face(aci) => match self.photo(aci, cx) {
                Some(i) => i.dims().map(|d| Some((i, d))).ok_or(()),
                None if self.photo_pending(aci) => Ok(None),
                None => Err(()),
            },
            Pic::Once(i) => i.dims().map(|d| Some((i.clone(), d))).ok_or(()),
            // Drawn by its player (playback.rs).
            Pic::Video(_) | Pic::OnceVideo(_) => Err(()),
        }
    }

    /// The shown picture's pixels, if it's in (as last drawn).
    pub(super) fn viewer_dims(&self) -> Option<(u32, u32)> {
        self.viewing.open.as_ref()?.dims
    }

    /// Where the picture may sit under the title bar: (left, top, width,
    /// height).
    fn viewer_area(&self, window: &Window) -> (f32, f32, f32, f32) {
        let vp = title_bar::room(window).size;
        let many = self.viewing.open.as_ref().is_some_and(|v| v.items.len() > 1);
        let side = if many { SIDE } else { MARGIN };
        let (w, h) = (f32::from(vp.width), f32::from(vp.height));
        (side, BAR_H, (w - 2. * side).max(100.), (h - BAR_H - MARGIN).max(100.))
    }

    /// The shown picture fitted in `area` (never enlarged).
    fn viewer_base(&self, area: (f32, f32)) -> (f32, f32) {
        self.viewer_dims().map(|d| media::fit(d, area)).unwrap_or(area)
    }

    /// Zoom by `k` about the window point `at` (the area's middle if none).
    fn viewer_zoom(&mut self, k: f32, at: Option<Point<Pixels>>, window: &Window, cx: &mut Context<Self>) {
        // Videos don't zoom.
        if self.viewer_item().is_some_and(|i| i.pic.video()) {
            return;
        }
        let (ax, ay, aw, ah) = self.viewer_area(window);
        let base = self.viewer_base((aw, ah));
        let Some(v) = self.viewing.open.as_mut() else { return };
        let z2 = (v.zoom * k).clamp(1., MAX_ZOOM);
        let f = at.map(|p| p - title_bar::room(window).origin).map(|p| (f32::from(p.x) - ax - aw / 2., f32::from(p.y) - ay - ah / 2.)).unwrap_or((0., 0.));
        v.pan = if z2 <= 1.001 { (0., 0.) } else { clamp_pan(zoom_about(v.pan, v.zoom, z2, f), base, z2, (aw, ah)) };
        v.zoom = z2;
        cx.notify();
    }

    /// A double click: 2× at the pointer, or back to fitted.
    fn viewer_toggle(&mut self, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let zoomed = self.viewing.open.as_ref().is_some_and(|v| v.zoom > 1.01);
        if zoomed {
            self.viewer_fit(cx);
        } else {
            let z = self.viewing.open.as_ref().map(|v| v.zoom).unwrap_or(1.);
            self.viewer_zoom(2. / z, Some(at), window, cx);
        }
    }

    fn viewer_fit(&mut self, cx: &mut Context<Self>) {
        if let Some(v) = self.viewing.open.as_mut() {
            v.zoom = 1.;
            v.pan = (0., 0.);
            cx.notify();
        }
    }

    fn viewer_pan_by(&mut self, d: (f32, f32), window: &Window, cx: &mut Context<Self>) {
        let (_, _, aw, ah) = self.viewer_area(window);
        let base = self.viewer_base((aw, ah));
        if let Some(v) = self.viewing.open.as_mut().filter(|v| v.zoom > 1.001) {
            v.pan = clamp_pan((v.pan.0 + d.0, v.pan.1 + d.1), base, v.zoom, (aw, ah));
            cx.notify();
        }
    }

    fn viewer_step(&mut self, by: isize, cx: &mut Context<Self>) {
        if let Some(v) = self.viewing.open.as_mut() {
            let to = v.index as isize + by;
            if to >= 0 && (to as usize) < v.items.len() {
                v.index = to as usize;
                // Moving on stops the video (and its sound).
                self.playback.showing = None;
                v.dims = None;
                v.zoom = 1.;
                v.pan = (0., 0.);
                if v.index + 5 > v.items.len() {
                    self.viewer_wants_more(cx);
                }
                cx.notify();
            }
        }
    }

    /// The wheel zooms about the pointer; a trackpad's two fingers pan a
    /// zoomed picture, or zoom with ⌘ (Ctrl) held.
    fn viewer_scroll(&mut self, ev: &ScrollEvent, window: &Window, cx: &mut Context<Self>) {
        match ev.delta {
            ScrollDelta::Lines(p) => self.viewer_zoom(1.2f32.powf(p.y), Some(ev.position), window, cx),
            ScrollDelta::Pixels(p) if ev.modifiers.platform || ev.modifiers.control => {
                self.viewer_zoom((f32::from(p.y) / 200.).exp(), Some(ev.position), window, cx)
            }
            ScrollDelta::Pixels(p) => self.viewer_pan_by((f32::from(p.x), f32::from(p.y)), window, cx),
        }
    }

    pub(super) fn viewer_key(&mut self, k: VKey, window: &mut Window, cx: &mut Context<Self>) {
        let locked = self.viewing.open.as_ref().is_some_and(|v| v.locked());
        match k {
            // Nothing leaves a view-once photo, nor one not sent yet.
            VKey::Copy | VKey::Save if locked => {}
            VKey::PlayPause => self.viewer_video_toggle(cx),
            VKey::Mute => self.viewer_video_mute(cx),
            VKey::Close => self.close_viewer(cx),
            VKey::Prev => self.viewer_step(-1, cx),
            VKey::Next => self.viewer_step(1, cx),
            VKey::ZoomIn => self.viewer_zoom(1.5, None, window, cx),
            VKey::ZoomOut => self.viewer_zoom(1. / 1.5, None, window, cx),
            VKey::Fit => self.viewer_fit(cx),
            VKey::Copy => self.viewer_copy(cx),
            VKey::Save => self.viewer_save(cx),
        }
    }

    // ------------------------------------------------------------ actions

    fn viewer_item(&self) -> Option<Item> {
        self.viewing.open.as_ref().map(|v| v.items[v.index].clone())
    }

    /// The picture to the clipboard, as an image.
    fn viewer_copy(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.viewer_item().filter(|i| matches!(i.pic, Pic::File(_) | Pic::Face(_))) else { return };
        let Ok(Some((image, _))) = self.viewer_image(&item.pic, cx) else { return };
        let bytes = image.bytes(cx);
        cx.spawn(async move |this, cx| {
            // As it came, not as it's drawn.
            let Ok(bytes) = bytes.await else { return };
            let Some(format) = media::image_format(&bytes) else { return };
            let _ = this.update(cx, |this, cx| {
                cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(format, bytes)));
                if let Some(v) = this.viewing.open.as_mut() {
                    v.copied = Some(Instant::now());
                }
                cx.notify();
            });
            // Take "Copied" away again.
            cx.background_executor().timer(Duration::from_millis(1600)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    /// Save…: an attachment as itself; a photo as "Name.jpg".
    fn viewer_save(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.viewer_item() else { return };
        match item.pic {
            Pic::File(src) | Pic::Video(src) => self.save_attachment(src, cx),
            Pic::Face(ref aci) => {
                let Some(image) = self.photo(aci, cx) else { return };
                let bytes = image.bytes(cx);
                cx.spawn(async move |this, cx| {
                    let Ok(bytes) = bytes.await else { return };
                    let ext = media::image_format(&bytes).map(media::extension).unwrap_or("jpg");
                    let name = media::safe_name(Some(&format!("{}.{ext}", item.name)), "image/jpeg");
                    let rx = cx.update(|cx| crate::dialogs::save(&media::downloads_dir(), Some(&name), cx));
                    let Ok(Ok(Some(path))) = rx.await else { return };
                    match std::fs::write(&path, &bytes) {
                        Ok(()) => crate::dialogs::saved(&path),
                        Err(e) => {
                            let _ = this.update(cx, |app, cx| app.notify_error(format!("Couldn't save {}: {e}", path.display()), cx));
                        }
                    }
                })
                .detach();
            }
            // Nothing leaves view-once media.
            Pic::Once(..) | Pic::OnceVideo(_) => {}
        }
    }

    // ------------------------------------------------------------ drawing

    pub(super) fn render_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let v = self.viewing.open.as_ref()?;
        let (item, index, n, zoom, pan, focus) = (v.items[v.index].clone(), v.index, v.items.len(), v.zoom, v.pan, v.focus.clone());
        let copied = v.copied.is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
        let (locked, unsent) = (v.locked(), v.unsent.is_some());
        let (ax, ay, aw, ah) = self.viewer_area(window);
        let video = item.pic.video();
        let played = if video { self.viewer_video(&item.pic, (ax, ay, aw, ah), window, cx) } else { None };
        let shown = if video { Err(()) } else { self.viewer_image(&item.pic, cx) };
        let dims = match &played {
            Some((_, d)) => *d,
            None => shown.as_ref().ok().and_then(|s| s.as_ref().map(|s| s.1)),
        };
        if let Some(v) = self.viewing.open.as_mut() {
            v.dims = dims;
        }
        let stage: AnyElement = match shown {
            _ if played.is_some() => played.map(|p| p.0).unwrap_or_else(|| div().into_any_element()),
            Ok(Some((image, dims))) => {
                let (bw, bh) = media::fit(dims, (aw, ah));
                let (dw, dh) = (bw * zoom, bh * zoom);
                div()
                    .id("viewer-img")
                    .absolute()
                    .left(px(ax + (aw - dw) / 2. + pan.0))
                    .top(px(ay + (ah - dh) / 2. + pan.1))
                    .w(px(dw))
                    .h(px(dh))
                    .when(zoom > 1.001, |d| d.cursor_grab())
                    .child(img(image).size_full())
                    // A double click zooms; the first click mustn't close.
                    // Spoken: the toolbar's zoom, and its keys (viewer.rs).
                    .on_click(cx.listener(|this, ev: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        if ev.click_count() == 2 {
                            this.viewer_toggle(ev.position(), window, cx);
                        }
                    }))
                    .into_any_element()
            }
            Ok(None) => centred(ax, ay, aw, ah, div().flex().flex_col().items_center().gap_2().child(tw::icon("loader", px(32.)).text_color(rgba(0xffffffaa))).words("Loading…")),
            Err(()) => centred(
                ax,
                ay,
                aw,
                ah,
                div().flex().flex_col().items_center().gap_2().child(tw::icon("image-off", px(40.)).text_color(rgba(0xffffffaa))).words("Couldn't load this picture"),
            ),
        };

        let btn = |id: &'static str, icon: &'static str, tip: &'static str| {
            div()
                .id(id)
                .size(px(36.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .text_color(rgb(0xffffff))
                .hover(|s| s.bg(rgba(0xffffff22)))
                .child(tw::icon(icon, px(20.)).text_color(rgb(0xffffff)))
                .says_tip(tip)
        };
        let file = matches!(item.pic, Pic::File(_)) && !locked;
        // The keys' names on this platform (keys.rs reads Ctrl off a Mac).
        let mac = cfg!(target_os = "macos");
        let mut actions = div().flex().items_center().gap_1();
        if let Some(r) = item.at.clone() {
            actions = actions.child(btn("viewer-goto", "message-square-text", guild_core::chat_media::GO_TO).on_click(cx.listener(move |this, _, w, cx| this.viewer_goto(r.clone(), w, cx))));
        }
        if let Some(r) = item.forward.clone() {
            actions = actions.child(btn("viewer-forward", "forward", guild_core::forward::WORDS.action).debug_selector(|| "viewer-forward".into()).on_click(cx.listener(move |this, _, w, cx| {
                this.close_viewer(cx);
                this.open_forward(r.clone(), w, cx);
            })));
        }
        if let Some(url) = item.link.clone() {
            actions = actions.child(btn("viewer-link", "external-link", "Open link").on_click(cx.listener(move |_, _, _, cx| cx.open_url(&url))));
        }
        if !video {
            actions = actions
            .child(btn("viewer-zoom-out", "zoom-out", if mac { "Zoom out (⌘−)" } else { "Zoom out (Ctrl+−)" }).on_click(cx.listener(|this, _, w, cx| this.viewer_zoom(1. / 1.5, None, w, cx))))
            .child(
                div()
                    .id("viewer-fit")
                    .w(px(48.))
                    .text_center()
                    .text_sm()
                    .cursor_pointer()
                    .child(SharedString::from(zoom_label(zoom)))
                    .says_tip(if mac { "Fit (⌘0)" } else { "Fit (Ctrl+0)" })
                    .on_click(cx.listener(|this, _, _, cx| this.viewer_fit(cx))),
            )
            .child(btn("viewer-zoom-in", "zoom-in", if mac { "Zoom in (⌘+)" } else { "Zoom in (Ctrl++)" }).on_click(cx.listener(|this, _, w, cx| this.viewer_zoom(1.5, None, w, cx))));
        }
        if !locked {
            if !video {
                actions = actions.child(div().w(px(1.)).h(px(20.)).mx_1().bg(rgba(0xffffff33))).child(if copied {
                    div().px_2().text_sm().words("Copied").into_any_element()
                } else {
                    btn("viewer-copy", "copy", if mac { "Copy picture (⌘C)" } else { "Copy picture (Ctrl+C)" }).on_click(cx.listener(|this, _, _, cx| this.viewer_copy(cx))).into_any_element()
                });
            }
            actions = actions.child(btn("viewer-save", "download", if mac { "Save… (⌘S)" } else { "Save… (Ctrl+S)" }).on_click(cx.listener(|this, _, _, cx| this.viewer_save(cx))));
        }
        if let (true, Pic::File(src)) = (file, item.pic.clone()) {
            actions = actions.child(btn("viewer-system", "square-arrow-out-up-right", "Open in your picture viewer").on_click(cx.listener(move |this, _, _, cx| this.open_image(src.clone(), cx))));
        }
        // Only when asked, and only an ordinary video (not a GIF, never
        // view-once): the system's player, from our private copy.
        if let Pic::Video(AttSrc::Remote(a)) = item.pic.clone() {
            if guild_core::media::play_kind(&a) == Some(guild_core::media::Play::Video) {
                actions = actions.child(btn("viewer-system", "square-arrow-out-up-right", "Open in your video player").on_click(cx.listener(move |this, _, _, cx| this.open_video_elsewhere(a.clone(), cx))));
            }
        }
        if unsent {
            actions = actions.child(
                btn("viewer-remove", "trash", guild_core::chat_words::REMOVE_ATTACHMENT)
                    .debug_selector(|| "viewer-remove".into())
                    .on_click(cx.listener(|this, _, _, cx| this.viewer_remove(cx))),
            );
        }
        actions = actions.child(btn("viewer-close", "x", "Close (Esc)").on_click(cx.listener(|this, _, _, cx| this.close_viewer(cx))));
        let bar = div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(BAR_H))
            .px_4()
            .flex()
            .items_center()
            .gap_3()
            .bg(rgba(0x000000cc))
            .occlude()
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(div().truncate().font_weight(FontWeight::SEMIBOLD).text_color(rgb(0xffffff)).words(item.name.clone()))
                    .child(div().text_xs().text_color(rgba(0xffffffaa)).words(details(dims, item.size, index, n))),
            )
            .child(actions);
        let arrow = |id: &'static str, icon: &'static str, left: bool, by: isize| {
            div()
                .id(id)
                .absolute()
                .when(left, |d| d.left(px(16.)))
                .when(!left, |d| d.right(px(16.)))
                .top(px(ay + ah / 2. - 22.))
                .size(px(44.))
                .rounded_full()
                .bg(rgba(0x00000088))
                .hover(|s| s.bg(rgba(0x000000cc)))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .child(tw::icon(icon, px(24.)).text_color(rgb(0xffffff)))
                .says(if left { "Previous" } else { "Next" })
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.viewer_step(by, cx)
                }))
        };
        let overlay = div()
            .id("viewer")
            .track_focus(&focus)
            .over()
            .aria_label(guild_core::spoken::words().picture)
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .overflow_hidden()
            .bg(rgba(0x000000f0))
            .text_color(rgb(0xffffff))
            .occlude()
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, w, cx| this.viewer_scroll(ev, w, cx)))
            .on_pinch(cx.listener(|this, ev: &PinchEvent, w, cx| this.viewer_zoom(1. + ev.delta, Some(ev.position), w, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _, _| {
                    if let Some(v) = this.viewing.open.as_mut() {
                        v.dragged = false;
                        v.drag = (v.zoom > 1.001).then_some(((f32::from(ev.position.x), f32::from(ev.position.y)), v.pan));
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, w, cx| {
                let Some(((x0, y0), (px0, py0))) = this.viewing.open.as_ref().and_then(|v| v.drag).filter(|_| ev.dragging()) else { return };
                let (_, _, aw, ah) = this.viewer_area(w);
                let base = this.viewer_base((aw, ah));
                if let Some(v) = this.viewing.open.as_mut() {
                    let d = (f32::from(ev.position.x) - x0, f32::from(ev.position.y) - y0);
                    v.dragged |= d.0.abs() + d.1.abs() > 4.;
                    v.pan = clamp_pan((px0 + d.0, py0 + d.1), base, v.zoom, (aw, ah));
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| {
                    if let Some(v) = this.viewing.open.as_mut() {
                        v.drag = None;
                    }
                }),
            )
            // A click beside the picture closes it, as Discord's does.
            // Spoken: its Close, and Esc.
            .on_click(cx.listener(|this, ev: &ClickEvent, _, cx| {
                if ev.click_count() == 1 && !this.viewing.open.as_ref().is_some_and(|v| v.dragged) {
                    this.close_viewer(cx);
                }
            }))
            .child(stage)
            .when(n > 1 && index > 0, |d| d.child(arrow("viewer-prev", "chevron-left", true, -1)))
            .when(n > 1 && index + 1 < n, |d| d.child(arrow("viewer-next", "chevron-right", false, 1)))
            .child(bar);
        // Over New Post's dialog when it's that one's file (dialogs are at 10
        // and up, after us).
        Some(deferred(overlay).with_priority(if unsent { 90 } else { 10 }).into_any_element())
    }

    // ------------------------------------------------------------ emoji card

    /// A click on a custom emoji in a message.
    pub(super) fn show_emoji_card(&mut self, name: String, pack: PackRef, sticker_id: u32, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.user_card = None;
        self.webhook_card = None;
        self.viewing.emoji = Some(EmojiCard { name, pack, sticker_id, at });
        cx.notify();
    }

    /// Discord's: the picture bigger, its name, and where it's from.
    pub(super) fn render_emoji_card(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = self.viewing.emoji.as_ref()?;
        let (at, name, pack, id) = (c.at, c.name.clone(), c.pack.clone(), c.sticker_id);
        let ours = self.server_emoji.iter().any(|e| matches!(e, Segment::Custom { pack_id, sticker_id: s, .. } if *pack_id == pack.pack_id && *s == id));
        let animated = ours && self.manifest.as_ref().is_some_and(|m| self.client.animated_emoji(&m.server_id).contains(&name));
        let from = if ours { format!("A custom emoji from {}", self.server_name()) } else { "A custom emoji from another server".to_string() };
        let (title, lines) = (format!(":{name}:"), [Some(from), animated.then(|| "Animated".to_string())]);
        let picture: AnyElement = match self.emoji_image(&pack.pack_id, &pack.pack_key, id, cx) {
            Some(src) => img(src).size(px(96.)).flex_none().into_any_element(),
            None => div().size(px(96.)).flex_none().rounded(px(8.)).bg(t::hover_strong()).into_any_element(),
        };
        // Developer Mode's ids under it (copy_ids.rs).
        let ids = self.copy_rows("emoji-card-copy", &guild_core::engine::copy_ids::CopyTarget::Emoji { name: name.clone(), pack_id: pack.pack_id.clone(), sticker_id: id }, cx);
        let card = div()
            .id("emoji-card")
            .occlude()
            .w(px(320.))
            .p_4()
            .rounded(px(8.))
            .bg(t::menu())
            .border_1()
            .border_color(t::border())
            .shadow_lg()
            .flex()
            .flex_col()
            .closes(cx.listener(|this, _, _, cx| {
                this.viewing.emoji = None;
                cx.notify();
            }))
            .child(
                div().flex().items_center().gap_4().child(picture).child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().text_base().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words_line(&title, px(18.)))
                        .children(lines.into_iter().flatten().map(|l| div().text_sm().text_color(t::muted()).words(l))),
                ),
            )
            .children(ids);
        Some(deferred(anchored().position(at).snap_to_window_with_margin(px(8.)).child(card)).with_priority(2).into_any_element())
    }

    // ------------------------------------------------------------ shots

    /// The viewer on the newest picture in the channel shown.
    #[allow(dead_code)]
    pub fn debug_view_last_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.messages.iter().rev().flat_map(|m| m.attachments.iter().rev()).find(|a| a.content_type.starts_with("image/")).cloned();
        if let Some(a) = last {
            self.view_attachment(AttSrc::Remote(a), window, cx);
        }
    }

    /// The channel's newest message is a picture, and it's here to draw.
    #[allow(dead_code)]
    pub fn debug_last_image_in(&self) -> bool {
        self.messages.last().and_then(|m| m.attachments.last()).is_some_and(|a| matches!(self.attachments.get(&AttSrc::Remote(a.clone()).key()), Some(Loaded::Image(..))))
    }

    /// Zoomed `k` about the area's middle, then panned by `d`.
    #[allow(dead_code)]
    pub fn debug_viewer_zoom(&mut self, k: f32, d: (f32, f32), window: &mut Window, cx: &mut Context<Self>) {
        self.viewer_zoom(k, None, window, cx);
        self.viewer_pan_by(d, window, cx);
    }

    #[allow(dead_code)]
    pub fn debug_view_face(&mut self, aci: &str, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        // Fetched afresh (the shots set it after it was first asked for),
        // and open before it's in: it shows once fetched.
        self.faces.forget(aci);
        self.photo(aci, cx);
        self.open_viewer(vec![Item { name: name.to_string(), size: 0, pic: Pic::Face(aci.to_string()), at: None, link: None, forward: None }], 0, window, cx);
    }

    /// A webhook or bridged author's picture, as their card's opens it.
    #[allow(dead_code)]
    pub fn debug_view_webhook_face(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(a) = self.messages.iter().find(|m| m.webhook.as_deref() == Some(name)).and_then(|m| m.webhook_avatar.clone()) {
            self.view_webhook_face(a, name.to_string(), window, cx);
        }
    }

    #[allow(dead_code)]
    pub fn debug_close_viewer(&mut self, cx: &mut Context<Self>) {
        self.close_viewer(cx);
    }
}

fn centred(ax: f32, ay: f32, aw: f32, ah: f32, child: Div) -> AnyElement {
    div().absolute().left(px(ax)).top(px(ay)).w(px(aw)).h(px(ah)).flex().items_center().justify_center().text_color(rgba(0xffffffaa)).child(child).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn zoom_keeps_the_point_under_the_pointer() {
        // 2× about a point 200 right of the middle: the picture moves 200 left.
        assert_eq!(zoom_about((0., 0.), 1., 2., (200., 0.)), (-200., 0.));
        assert_eq!(zoom_about((-200., 0.), 2., 1., (200., 0.)), (0., 0.));
        // The point under the pointer stays: picture-space x = (at - pan) / z.
        let (pan, z, z2, at) = ((-50., 30.), 2., 3.5, (120., -80.));
        let p2 = zoom_about(pan, z, z2, at);
        assert!(((at.0 - pan.0) / z - (at.0 - p2.0) / z2).abs() < 1e-4);
        assert!(((at.1 - pan.1) / z - (at.1 - p2.1) / z2).abs() < 1e-4);
    }

    #[test]
    fn panning_stays_on_the_picture() {
        // 800×400 at 2× in 800×600: 400 each way across, 100 up and down.
        assert_eq!(clamp_pan((-900., 300.), (800., 400.), 2., (800., 600.)), (-400., 100.));
        assert_eq!(clamp_pan((50., -50.), (800., 400.), 1., (800., 600.)), (0., 0.));
    }

    #[test]
    fn keys() {
        let k = |s: &'static str| key(&Keystroke::parse(s).unwrap(), true);
        assert_eq!(k("escape"), Some(VKey::Close));
        assert_eq!(k("left"), Some(VKey::Prev));
        assert_eq!(k("right"), Some(VKey::Next));
        assert_eq!(k("cmd-="), Some(VKey::ZoomIn));
        assert_eq!(k("cmd-shift-="), Some(VKey::ZoomIn));
        assert_eq!(k("cmd--"), Some(VKey::ZoomOut));
        assert_eq!(k("cmd-0"), Some(VKey::Fit));
        assert_eq!(k("cmd-c"), Some(VKey::Copy));
        assert_eq!(k("cmd-s"), Some(VKey::Save));
        // Not ours: they do nothing while it's open.
        assert_eq!(k("cmd-k"), None);
        assert_eq!(k("alt-left"), None);
        assert_eq!(k("c"), None);
        // Ctrl elsewhere.
        assert_eq!(key(&Keystroke::parse("ctrl-=").unwrap(), false), Some(VKey::ZoomIn));
        assert_eq!(key(&Keystroke::parse("cmd-=").unwrap(), false), None);
    }

    #[test]
    fn details_line() {
        assert_eq!(details(Some((1280, 720)), 1_258_291, 1, 5), "1280×720 · 1.3 MB · 2 of 5");
        assert_eq!(details(None, 0, 0, 1), "");
        assert_eq!(zoom_label(1.), "Fit");
        assert_eq!(zoom_label(2.5), "2.5×");
        assert_eq!(zoom_label(2.), "2×");
    }
}
