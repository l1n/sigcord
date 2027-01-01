//! A chat's colour and wallpaper, as it's drawn
//! (docs/design/chat-colours.md). What it looks like is core's
//! (`Client::chat_look`): here it's kept until it changes, a photo is
//! decoded off the UI's thread, and both are painted.

use super::*;
use guild_core::chat_style::deep::Depth;
use guild_core::chat_style::ink::{Look, Mine, Paper, Theme};
use guild_core::chat_style::palette::Ramp;
use guild_core::chat_style::Place;
use std::rc::Rc;

pub(super) mod cards;
pub mod page;

/// The system asks for more contrast, read once: macOS's Increase
/// Contrast, GNOME's High Contrast, Windows' contrast themes.
/// `SIGNAL_GUILDS_HIGH_CONTRAST=1` (or 0) overrides it.
pub(super) fn more_contrast() -> bool {
    use std::sync::OnceLock;
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        if let Ok(v) = std::env::var("SIGNAL_GUILDS_HIGH_CONTRAST") {
            return v == "1" || v.eq_ignore_ascii_case("true");
        }
        #[cfg(windows)]
        return windows_contrast_theme();
        #[cfg(not(windows))]
        {
            let (prog, args, yes) = if cfg!(target_os = "macos") {
                ("defaults", ["read", "com.apple.universalaccess", "increaseContrast"], "1")
            } else {
                ("gsettings", ["get", "org.gnome.desktop.a11y.interface", "high-contrast"], "true")
            };
            let out = std::process::Command::new(prog).args(args).output().ok();
            out.and_then(|o| String::from_utf8(o.stdout).ok()).is_some_and(|s| s.trim() == yes)
        }
    })
}

#[cfg(windows)]
fn windows_contrast_theme() -> bool {
    /// HIGHCONTRASTW.
    #[repr(C)]
    struct HighContrast {
        size: u32,
        flags: u32,
        scheme: *mut u16,
    }
    #[link(name = "user32")]
    extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, pv: *mut core::ffi::c_void, win_ini: u32) -> i32;
    }
    const SPI_GETHIGHCONTRAST: u32 = 0x0042;
    const HCF_HIGHCONTRASTON: u32 = 1;
    let size = std::mem::size_of::<HighContrast>() as u32;
    let mut hc = HighContrast { size, flags: 0, scheme: std::ptr::null_mut() };
    // SAFETY: the action fills in the struct given, whose size it's told.
    let ok = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, size, (&mut hc as *mut HighContrast).cast(), 0) };
    ok != 0 && hc.flags & HCF_HIGHCONTRASTON != 0
}

/// What core works a look out from, now.
fn theme() -> Theme {
    t::for_looks(more_contrast())
}

/// The looks of the chats drawn, until one changes, and the open chat's
/// photo.
#[derive(Default)]
pub(super) struct ChatStyles {
    looks: HashMap<String, (Theme, Rc<Look>)>,
    picture: Picture,
    /// Which part of which card the message being drawn is on.
    pub(super) row: Option<cards::Row>,
}

/// A photo as some chat wears it: which, blurred or not, and how deep.
type Worn = (String, bool, Option<Depth>);

/// So many photos are kept decoded: back and forth between two chats with
/// one shows no flash of its plain colour.
const KEPT: usize = 3;

/// A wallpaper's photo, decoded, with the last ones shown.
#[derive(Default)]
pub(super) struct Picture {
    of: Option<Worn>,
    /// The latest last. None: it's being read, or can't be.
    images: Vec<(Worn, Option<Arc<RenderImage>>)>,
}

impl Picture {
    /// The photo in `paper`, once it's read. `at` finds this one again then.
    fn want<V: 'static>(&mut self, paper: Option<&Paper>, client: &Client, at: fn(&mut V) -> &mut Picture, cx: &mut Context<V>) -> Option<Arc<RenderImage>> {
        let of = match paper {
            Some(Paper::Photo { id, blur, depth, .. }) => Some((id.clone(), *blur, *depth)),
            _ => None,
        };
        if of != self.of {
            self.of = of.clone();
            if let Some(of) = of {
                let had = self.images.iter().position(|(o, _)| *o == of).map(|i| self.images.remove(i));
                let had = had.unwrap_or_else(|| {
                    let (client, (id, blur, depth)) = (client.clone(), of.clone());
                    let read = cx.background_executor().spawn(async move { client.wallpaper(&id, blur, depth).and_then(|b| decoded(&b)) });
                    let key = of.clone();
                    cx.spawn(async move |this, cx| {
                        let image = read.await;
                        let _ = this.update(cx, |this, cx| {
                            if let Some(p) = at(this).images.iter_mut().find(|(o, _)| *o == key) {
                                p.1 = image;
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                    (of, None)
                });
                self.images.push(had);
                while self.images.len() > KEPT {
                    if let Some(i) = self.images.remove(0).1 {
                        // And its place among the window's pictures.
                        cx.drop_image(i, None);
                    }
                }
            }
        }
        self.image()
    }

    /// All of them.
    fn let_go(&mut self, cx: &mut App) {
        self.of = None;
        for image in self.images.drain(..).filter_map(|i| i.1) {
            cx.drop_image(image, None);
        }
    }

    /// All but the one it shows: memory is short.
    fn let_go_of_the_rest(&mut self, cx: &mut App) {
        let (kept, gone) = std::mem::take(&mut self.images).into_iter().partition(|(o, _)| Some(o) == self.of.as_ref());
        self.images = kept;
        for image in gone.into_iter().filter_map(|i: (Worn, _)| i.1) {
            cx.drop_image(image, None);
        }
    }

    /// It's here, or there's none to wait for.
    #[cfg(any(test, feature = "screenshot"))]
    pub(super) fn debug_ready(&self) -> bool {
        self.of.is_none() || self.image().is_some()
    }

    fn image(&self) -> Option<Arc<RenderImage>> {
        let of = self.of.as_ref()?;
        self.images.iter().find(|(o, _)| o == of)?.1.clone()
    }
}

impl ChatStyles {
    pub(super) fn let_go_of_the_rest(&mut self, cx: &mut App) {
        self.picture.let_go_of_the_rest(cx);
    }
}

/// A JPEG in GPUI's BGRA order.
fn decoded(jpeg: &[u8]) -> Option<Arc<RenderImage>> {
    let mut rgba = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg).ok()?.into_rgba8();
    for px in rgba.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(rgba)])))
}

/// A colour or a gradient, to fill something with.
pub(super) fn fill(r: Ramp) -> Background {
    if r.is_solid() {
        return rgb(r.to).into();
    }
    linear_gradient(r.degrees as f32, linear_color_stop(rgb(r.from), 0.), linear_color_stop(rgb(r.to), 1.))
}

/// The wallpaper, behind everything else in its parent.
fn wallpaper(p: &Paper, image: Option<Arc<RenderImage>>, round: Option<Pixels>) -> Div {
    // A picture isn't cut to the corners of what it's in.
    fn shaped<E: Styled>(e: E, round: Option<Pixels>) -> E {
        match round {
            Some(r) => e.rounded(r),
            None => t::nest_inside(e),
        }
    }
    let layer = || shaped(div().absolute().inset_0(), round);
    let all = layer().overflow_hidden();
    match p {
        Paper::Colors { ramp } => all.bg(fill(*ramp)),
        Paper::Photo { scrim, behind, .. } => all.bg(rgb(*behind)).when_some(image, |d, i| {
            // Placed over it: in the flow, a photo higher than a low, wide
            // pane kept its own height, and ran out below.
            let photo = img(ImageSource::Render(i)).debug_selector(move || format!("paper-photo-{}", round.map_or(0., f32::from))).absolute().inset_0().size_full().object_fit(ObjectFit::Cover);
            d.child(shaped(photo, round))
                .when(scrim >> 24 > 0, |d| d.child(layer().bg(t::argb(*scrim))))
        }),
    }
}

/// The Send button: the arrow, or in a chat's colour, white on it.
pub(super) fn send_icon(mine: Option<Mine>, button: Stateful<Div>, size: Pixels) -> Stateful<Div> {
    let arrow = tw::icon("send-horizontal", size);
    match mine {
        Some(m) => button.bg(fill(m.send)).hover(|s| s.opacity(0.9)).child(arrow.text_color(rgb(0xffffff))),
        None => button.hover(|s| s.bg(t::hover_strong())).child(arrow.text_color(t::link())),
    }
}

impl GuildApp {
    /// How `chat` looks in the theme that's on.
    pub(super) fn chat_look(&mut self, chat: &str) -> Rc<Look> {
        let theme = theme();
        if let Some((of, look)) = self.styles.looks.get(chat) {
            if *of == theme {
                return look.clone();
            }
        }
        let look = Rc::new(group_id(chat).map(|g| self.client.chat_look(&g, &theme)).unwrap_or_default());
        self.styles.looks.insert(chat.to_string(), (theme, look.clone()));
        look
    }

    /// Ours, in the open chat or the open thread's.
    pub(super) fn chat_mine(&mut self, thread: bool) -> Option<Mine> {
        let chat = match thread {
            true => self.thread.as_ref().map(|t| t.group.clone()),
            false => self.selected_group.clone(),
        };
        self.chat_look(&chat?).mine
    }

    /// `Change::ChatStyle`.
    pub(super) fn chat_styles_changed(&mut self, cx: &mut Context<Self>) {
        self.styles.looks.clear();
        cx.notify();
    }

    /// The open chat's, if one is open.
    pub(super) fn open_look(&mut self) -> Rc<Look> {
        self.selected_group.clone().map(|g| self.chat_look(&g)).unwrap_or_default()
    }

    /// Behind all of the open chat.
    pub(super) fn chat_wallpaper(&mut self, look: &Look, cx: &mut Context<Self>) -> Option<Div> {
        let client = self.client.clone();
        let image = self.styles.picture.want(look.paper.as_ref(), &client, |a: &mut Self| &mut a.styles.picture, cx);
        look.paper.as_ref().map(|p| wallpaper(p, image, None).debug_selector(|| "wallpaper".into()))
    }

    /// Who wrote it, over the message: ours in the chat's colour, unless a
    /// role has given us one.
    pub(super) fn name_color(&mut self, m: &MessageView) -> Hsla {
        if m.webhook.is_some() {
            return t::text_strong().into();
        }
        let mine = m.is_me && m.author_color.is_none_or(|c| c == 0);
        match mine.then(|| self.chat_mine(self.in_thread.is_some())).flatten() {
            Some(m) => rgb(m.name).into(),
            None => t::role_color(m.author_color),
        }
    }

    /// The open chat's photo is here, or it has none.
    #[cfg(any(test, feature = "screenshot"))]
    pub fn debug_wallpaper_ready(&self) -> bool {
        self.styles.picture.debug_ready()
    }

    /// The open chat's photo, once it's read.
    #[cfg(test)]
    pub(super) fn debug_wallpaper(&self) -> Option<Arc<RenderImage>> {
        self.styles.picture.image()
    }

    /// The page for `place`, from a menu.
    pub(super) fn chat_style_row(&self, id: &'static str, place: Place, cx: &mut Context<Self>) -> Stateful<Div> {
        moderation::menu_item(id, guild_core::chat_style::page::MENU.text(), false).on_click(cx.listener(move |this, _, w, cx| {
            this.chan_menu = None;
            this.rail_menu = None;
            this.server_menu = false;
            page::open(cx.entity(), this, place.clone(), w, cx);
            cx.notify();
        }))
    }
}
