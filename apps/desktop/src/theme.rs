//! Colour tokens, one set per theme. Widgets ask for a token (`t::chat()`),
//! never a colour, so switching theme is one store and a redraw.
//!
//! Discord's four themes come from its 2024 refresh (Light, Ash, Dark,
//! Onyx; values read from discord.com's own CSS). Nested is ours, from the
//! logo: ink panes framed inside each other, coral where Discord has
//! blurple, yellow for what wants your eye. The Flutter app has the same
//! tokens with the same values (`mobile/app/lib/theme.dart`); a test below
//! keeps the two in step.
//!
//! Not translated: themes by what settings keep, and fonts' names.

use gpui_kit::{px, rgb, rgba, Hsla, Rgba, Styled};
use guild_core::chat_style::ink::{readable, Ground, Look};
use guild_core::chat_style::skin::Surfaces;
use std::cell::Cell;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeId {
    Light,
    Ash,
    Dark,
    Onyx,
    Nested,
    NestedLight,
}

impl ThemeId {
    pub const ALL: [ThemeId; 6] = [ThemeId::Light, ThemeId::Ash, ThemeId::Dark, ThemeId::Onyx, ThemeId::Nested, ThemeId::NestedLight];

    /// How it's saved (the same words the phone saves).
    pub fn key(self) -> &'static str {
        match self {
            ThemeId::Light => "light",
            ThemeId::Ash => "ash",
            ThemeId::Dark => "dark",
            ThemeId::Onyx => "onyx",
            ThemeId::Nested => "nested",
            ThemeId::NestedLight => "nested-light",
        }
    }

    pub fn label(self) -> &'static str {
        guild_core::settings_words::theme(self.key())
    }

    pub fn palette(self) -> &'static Palette {
        match self {
            ThemeId::Light => &LIGHT,
            ThemeId::Ash => &ASH,
            ThemeId::Dark => &DARK,
            ThemeId::Onyx => &ONYX,
            ThemeId::Nested => &NESTED,
            ThemeId::NestedLight => &NESTED_LIGHT,
        }
    }
}

/// The app's look before themes, which is Discord's Ash.
pub const DEFAULT: ThemeId = ThemeId::Ash;

/// The monospace face (codes, keys, commands, links): Menlo on a Mac, and
/// elsewhere the one gpui-kit's theme picks for that platform, since Menlo
/// is only on Macs.
pub const MONO: &str = if cfg!(target_arch = "wasm32") {
    "IBM Plex Mono"
} else if cfg!(target_os = "macos") {
    "Menlo"
} else if cfg!(windows) {
    "Consolas"
} else {
    "DejaVu Sans Mono"
};

/// One theme's tokens, as 0xRRGGBB.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    /// The server rail and the window behind everything.
    pub rail: u32,
    /// Channel and member lists.
    pub sidebar: u32,
    /// The message pane.
    pub chat: u32,
    /// The composer and text boxes.
    pub input: u32,
    /// Your name and the call controls under the channel list.
    pub panel: u32,
    /// Dialogs.
    pub modal: u32,
    /// Menus, popups and tooltips.
    pub menu: u32,
    /// A message under the pointer.
    pub hover: u32,
    /// A list row under the pointer, and quiet fills and lines.
    pub hover_strong: u32,
    /// The open channel's row.
    pub selected: u32,
    pub border: u32,
    /// A reaction that isn't ours.
    pub chip: u32,
    pub text: u32,
    /// Names, headings, and text on its own.
    pub text_strong: u32,
    pub muted: u32,
    /// Timestamps, hints and empty-state icons.
    pub faint: u32,
    /// Discord's blurple; coral in Nested.
    pub accent: u32,
    pub accent_hover: u32,
    /// Text and icons on the accent.
    pub on_accent: u32,
    pub link: u32,
    /// A mention pill's text.
    pub mention_text: u32,
    /// The rail's pill and the dot beside an unread channel.
    pub unread: u32,
    /// The bar and tint of a message that mentions us.
    pub mention_bar: u32,
    /// Fills: badges, destructive buttons (white text on them).
    pub danger: u32,
    pub danger_hover: u32,
    /// Red text and icons.
    pub danger_text: u32,
    pub green: u32,
    pub warning: u32,
    /// A hidden spoiler.
    pub spoiler: u32,
    /// Nested only: the panes' frame.
    pub outline: Option<u32>,
    /// Nested only: the open channel's inset outline.
    pub ring: Option<u32>,
}

// Discord's values are its CSS custom properties: rail is
// --app-frame-background, sidebar --background-base-lowest, chat
// --background-base-lower, panel --background-base-low, modal
// --background-surface-high, menu --background-surface-higher, input
// --chat-background-default. Hover, selected, border and chip are its
// translucent --interactive-background-* and --border-subtle, worked out
// over the surface they sit on, so every token is a solid colour.

pub const LIGHT: Palette = Palette {
    dark: false,
    rail: 0xe8e8ea,
    sidebar: 0xf3f3f4,
    chat: 0xfbfbfb,
    // Discord's white composer needs its border to show; ours has none,
    // so it's the older --channeltextarea-background.
    input: 0xebedef,
    panel: 0xfbfbfb,
    modal: 0xffffff,
    menu: 0xffffff,
    hover: 0xefeff0,
    hover_strong: 0xe4e4e6,
    selected: 0xdddde0,
    border: 0xdfdfe1,
    chip: 0xefeff0,
    text: 0x2e2e34,
    text_strong: 0x28282d,
    // Discord's #6c6d76 is 4.2:1 on the rail and the composer, where we
    // put muted text; a shade darker passes 4.5.
    muted: 0x5c5d66,
    faint: 0x6c6d76,
    accent: 0x5865f2,
    accent_hover: 0x4752c4,
    on_accent: 0xffffff,
    link: 0x006dd4,
    mention_text: 0x2e3c88,
    unread: 0x28282d,
    mention_bar: 0xaf7615,
    danger: 0xd22d39,
    danger_hover: 0xa9232e,
    danger_text: 0xb92733,
    green: 0x24934e,
    warning: 0xaf7615,
    spoiler: 0x8f9097,
    outline: None,
    ring: None,
};

pub const ASH: Palette = Palette {
    dark: true,
    rail: 0x25262a,
    sidebar: 0x2c2d32,
    chat: 0x323339,
    input: 0x393a41,
    panel: 0x36373e,
    modal: 0x393a41,
    menu: 0x3c3d45,
    hover: 0x3e3f45,
    hover_strong: 0x3d3e43,
    selected: 0x414248,
    border: 0x3e3f45,
    chip: 0x3e3f45,
    text: 0xf3f3f4,
    text_strong: 0xffffff,
    muted: 0xabacb2,
    // Discord's --channels-default (#999aa1) is 4.49:1 on chat.
    faint: 0x9b9ca3,
    accent: 0x5865f2,
    accent_hover: 0x4752c4,
    on_accent: 0xffffff,
    link: 0x76aff6,
    mention_text: 0xcdd7ff,
    unread: 0xffffff,
    mention_bar: 0xf0b232,
    danger: 0xd22d39,
    danger_hover: 0xa9232e,
    danger_text: 0xffa09b,
    green: 0x23a55a,
    warning: 0xf0b232,
    spoiler: 0x7d7e87,
    outline: None,
    ring: None,
};

pub const DARK: Palette = Palette {
    dark: true,
    rail: 0x070709,
    sidebar: 0x121214,
    chat: 0x1a1a1e,
    input: 0x222327,
    panel: 0x202024,
    modal: 0x242429,
    menu: 0x28282d,
    hover: 0x29292d,
    hover_strong: 0x27272a,
    selected: 0x2d2d30,
    border: 0x29292d,
    chip: 0x29292d,
    text: 0xefeff1,
    text_strong: 0xfbfbfb,
    muted: 0x96979e,
    faint: 0x81828a,
    accent: 0x5865f2,
    accent_hover: 0x4752c4,
    on_accent: 0xffffff,
    link: 0x4d96ee,
    mention_text: 0xa9bbff,
    unread: 0xfbfbfb,
    mention_bar: 0xf0b232,
    danger: 0xd22d39,
    danger_hover: 0xa9232e,
    danger_text: 0xf87e7a,
    green: 0x23a55a,
    warning: 0xf0b232,
    spoiler: 0x666770,
    outline: None,
    ring: None,
};

pub const ONYX: Palette = Palette {
    dark: true,
    rail: 0x000000,
    // Onyx is black throughout and tells its panes apart by borders; ours
    // have none, so the lists sit on --background-surface-high and the
    // panel on --chat-background-default (our choice).
    sidebar: 0x0a0a0c,
    chat: 0x000000,
    input: 0x101013,
    panel: 0x101013,
    modal: 0x0a0a0c,
    menu: 0x121214,
    hover: 0x121213,
    hover_strong: 0x262629,
    selected: 0x2c2c2f,
    border: 0x1e1e20,
    chip: 0x121213,
    text: 0xd4d5d8,
    text_strong: 0xdcdcdf,
    muted: 0x81828a,
    faint: 0x7a7b83,
    accent: 0x5865f2,
    accent_hover: 0x4752c4,
    on_accent: 0xffffff,
    link: 0x2781e7,
    mention_text: 0x8ca0fd,
    unread: 0xdcdcdf,
    mention_bar: 0xf0b232,
    danger: 0xd22d39,
    danger_hover: 0xa9232e,
    danger_text: 0xeb5f5e,
    green: 0x23a55a,
    warning: 0xf0b232,
    spoiler: 0x595a63,
    outline: None,
    ring: None,
};

// Nested: the logo kit's ink #17181C, coral #E8503A, yellow #FFC53D and
// paper #F3F4F1. On ink, the logo draws its outlines in paper and puts
// yellow in the middle; on paper, it draws them in ink and puts coral in
// the middle, because yellow doesn't show on white. The two variants
// follow it.

pub const NESTED: Palette = Palette {
    dark: true,
    // The gap between the framed panes.
    rail: 0x0e0f12,
    sidebar: 0x17181c,
    chat: 0x1b1c21,
    input: 0x25272d,
    panel: 0x202127,
    modal: 0x1f2026,
    menu: 0x25272d,
    hover: 0x242529,
    hover_strong: 0x26272b,
    // Yellow, faintly, under the open channel.
    selected: 0x2e291f,
    border: 0x2b2d34,
    chip: 0x28292d,
    text: 0xe4e5e1,
    text_strong: 0xf3f4f1,
    muted: 0xa6a8ae,
    faint: 0x8d9098,
    accent: 0xe8503a,
    accent_hover: 0xf06a55,
    // White on coral is 3.7:1; ink is 4.8:1, and it's the icon's.
    on_accent: 0x17181c,
    link: 0xff8f78,
    mention_text: 0xffb8a8,
    unread: 0xffc53d,
    mention_bar: 0xffc53d,
    // Crimson, so a destructive button never looks like a coral one.
    danger: 0xc92a4f,
    danger_hover: 0xa8223f,
    danger_text: 0xff7a90,
    green: 0x3dba6e,
    warning: 0xffc53d,
    spoiler: 0x3a3c45,
    // Paper's outline, dimmed: framing, not shouting.
    outline: Some(0x454750),
    ring: Some(0xffc53d),
};

pub const NESTED_LIGHT: Palette = Palette {
    dark: false,
    rail: 0xe6e4dd,
    sidebar: 0xf3f4f1,
    chat: 0xfcfcfa,
    input: 0xe9e9e4,
    panel: 0xebebe6,
    modal: 0xffffff,
    menu: 0xffffff,
    hover: 0xf3f3f1,
    hover_strong: 0xe6e7e4,
    selected: 0xf7e4b2,
    border: 0xd9d9d2,
    chip: 0xf1f1ef,
    text: 0x2a2b31,
    text_strong: 0x17181c,
    muted: 0x5b5e67,
    faint: 0x6a6d76,
    accent: 0xe8503a,
    accent_hover: 0xf06a55,
    on_accent: 0x17181c,
    link: 0xb3361f,
    mention_text: 0xa3301b,
    // Thin marks in ink, as the logo's lines; yellow only as a fill.
    unread: 0x17181c,
    mention_bar: 0xa86f00,
    danger: 0xc42347,
    danger_hover: 0xa01d3a,
    danger_text: 0xb8203f,
    green: 0x1e8a4c,
    warning: 0xa86f00,
    spoiler: 0xc9c9c2,
    outline: Some(0x17181c),
    ring: Some(0x17181c),
};

/// Avatar colours for people with no picture or role colour, in every
/// theme: Discord's default avatars. Core picks which
/// (guild_core::fmt::avatar_index); theme.dart's `avatarColors` are the same.
pub const AVATAR_COLORS: [u32; guild_core::fmt::AVATAR_COLORS] = [0x5865f2, 0x3ba55d, 0xfaa61a, 0xed4245, 0xeb459e, 0x9b59b6];

static CURRENT: AtomicU8 = AtomicU8::new(DEFAULT as u8);

/// Switch every token to `id`. Windows need a refresh to show it.
pub fn set(id: ThemeId) {
    CURRENT.store(id as u8, Ordering::Relaxed);
}

pub fn current() -> ThemeId {
    ThemeId::ALL[CURRENT.load(Ordering::Relaxed) as usize]
}

fn p() -> Palette {
    ON_PAPER.get().map_or(*current().palette(), |on| on.palette)
}

/// What the tokens are while a chat with a wallpaper is drawn, or what's
/// beside it (docs/design/chat-colours.md, The whole screen).
#[derive(Clone, Copy)]
struct Worn {
    palette: Palette,
    /// 0xAARRGGBB, in the place of the theme's greys.
    surfaces: Surfaces,
    card: Option<u32>,
    line: u32,
    ground: Ground,
}

thread_local! {
    static ON_PAPER: Cell<Option<Worn>> = const { Cell::new(None) };
}

/// Until it's dropped, the tokens are core's for that wallpaper.
pub struct OnPaper(Option<Worn>);

impl Drop for OnPaper {
    fn drop(&mut self) {
        ON_PAPER.set(self.0);
    }
}

fn put_on(look: &Look, over: bool) -> OnPaper {
    let was = ON_PAPER.get();
    if let (Some(i), Some(ground), Some(skin)) = (look.inks, look.ground, &look.skin) {
        let palette = Palette {
            text: i.text,
            text_strong: i.text_strong,
            muted: i.muted,
            faint: i.faint,
            link: i.link,
            mention_text: i.mention_text,
            danger_text: i.danger_text,
            green: i.green,
            warning: i.warning,
            unread: i.unread,
            spoiler: i.spoiler,
            ..*current().palette()
        };
        let surfaces = if over { skin.over } else { skin.beside };
        ON_PAPER.set(Some(Worn { palette, surfaces, card: skin.card.filter(|_| over), line: i.line, ground }));
    }
    OnPaper(was)
}

/// For what lies on the wallpaper. Nothing changes for a look with none.
pub fn on_paper(look: &Look) -> OnPaper {
    put_on(look, true)
}

/// For what's beside it: the lists, a thread's pane, a forum.
pub fn beside_paper(look: &Look) -> OnPaper {
    put_on(look, false)
}

/// The pane where such a chat has no wallpaper behind it: a forum.
pub fn beside(look: &Look) -> Rgba {
    look.skin.map_or_else(chat, |s| argb(s.beside.chat))
}

/// The theme's own again: for a popup or a menu made while the chat is
/// drawn, which floats over it.
pub fn off_paper() -> OnPaper {
    OnPaper(ON_PAPER.take())
}

/// What's behind a run of messages, and any words between them, where the
/// wallpaper is as it is.
pub fn card() -> Option<Rgba> {
    ON_PAPER.get()?.card.map(argb)
}

/// `c` for something that lies on the wallpaper by itself, with no card of
/// messages under it.
pub fn alone(c: Rgba) -> Rgba {
    card().map_or(c, |under| under.blend(c))
}

/// 0xAARRGGBB.
pub fn argb(c: u32) -> Rgba {
    rgba(c << 8 | c >> 24)
}

fn surface(of: fn(&Surfaces) -> u32, theme: fn(&Palette) -> u32) -> Rgba {
    match ON_PAPER.get() {
        Some(on) => argb(of(&on.surfaces)),
        None => rgb(theme(current().palette())),
    }
}

/// A wallpaper is under what's being drawn: what's usually faded isn't.
pub fn is_on_paper() -> bool {
    ON_PAPER.get().is_some()
}

/// The theme that's on, as core works a chat's look out from it.
pub fn for_looks(high: bool) -> guild_core::chat_style::ink::Theme {
    let p = current().palette();
    guild_core::chat_style::ink::Theme {
        dark: p.dark,
        high,
        chat: p.chat,
        hover: p.hover,
        mention_bar: p.mention_bar,
        accent: p.accent,
        text: p.text,
        text_strong: p.text_strong,
        muted: p.muted,
        faint: p.faint,
        link: p.link,
        mention_text: p.mention_text,
        danger_text: p.danger_text,
        green: p.green,
        warning: p.warning,
        unread: p.unread,
        border: p.border,
        spoiler: p.spoiler,
    }
}

/// A token with an alpha byte: a wash.
fn alpha(c: u32, a: u8) -> Rgba {
    match ON_PAPER.get() {
        Some(on) => argb(on.surfaces.wash.of(c, a as f64 / 255.)),
        None => rgba((c << 8) | a as u32),
    }
}

pub fn is_dark() -> bool {
    p().dark
}
pub fn rail() -> Rgba {
    surface(|s| s.rail, |p| p.rail)
}
pub fn sidebar() -> Rgba {
    surface(|s| s.sidebar, |p| p.sidebar)
}
pub fn chat() -> Rgba {
    surface(|s| s.chat, |p| p.chat)
}
pub fn input_bg() -> Rgba {
    surface(|s| s.input, |p| p.input)
}
pub fn panel() -> Rgba {
    surface(|s| s.panel, |p| p.panel)
}
pub fn modal() -> Rgba {
    rgb(p().modal)
}
pub fn hover() -> Rgba {
    surface(|s| s.hover, |p| p.hover)
}
pub fn hover_strong() -> Rgba {
    surface(|s| s.hover_strong, |p| p.hover_strong)
}
pub fn selected() -> Rgba {
    surface(|s| s.selected, |p| p.selected)
}
pub fn text() -> Rgba {
    rgb(p().text)
}
pub fn text_strong() -> Rgba {
    rgb(p().text_strong)
}
pub fn muted() -> Rgba {
    rgb(p().muted)
}
pub fn faint() -> Rgba {
    rgb(p().faint)
}
/// A switch that's off: its track, under a white thumb.
pub fn switch_off() -> Rgba {
    rgb(off_track(&p()))
}
/// Seen on the page, and the thumb on it. `faint` is, except in Ash, where
/// it's too light for the thumb to say which way the switch is.
fn off_track(p: &Palette) -> u32 {
    if p.dark {
        0x8b8c94
    } else {
        p.faint
    }
}
pub fn accent() -> Rgba {
    rgb(p().accent)
}
pub fn accent_hover() -> Rgba {
    rgb(p().accent_hover)
}
pub fn on_accent() -> Rgba {
    rgb(p().on_accent)
}
/// A flash on a message just jumped to.
pub fn accent_tint() -> Rgba {
    alpha(p().accent, 0x33)
}
/// Signal's own blue, for the Signal home: the same in every theme.
pub fn signal_blue() -> Rgba {
    rgb(0x3a76f0)
}
pub fn danger() -> Rgba {
    rgb(p().danger)
}
pub fn danger_hover() -> Rgba {
    rgb(p().danger_hover)
}
/// Text and icons on danger, green, Signal blue, and dark washes over
/// pictures: white in every theme.
pub fn on_fill() -> Rgba {
    rgb(0xffffff)
}
/// A quiet red box behind an error.
pub fn danger_tint() -> Rgba {
    alpha(p().danger, 0x40)
}
pub fn green() -> Rgba {
    rgb(p().green)
}
/// Under white words. On a wallpaper `green` is for words, and pale.
pub fn green_fill() -> Rgba {
    rgb(current().palette().green)
}
pub fn green_tint() -> Rgba {
    alpha(p().green, 0x26)
}
pub fn warning() -> Rgba {
    rgb(p().warning)
}
/// A quiet yellow box behind a caution.
pub fn warning_tint() -> Rgba {
    alpha(p().warning, 0x26)
}
pub fn chip() -> Rgba {
    surface(|s| s.chip, |p| p.chip)
}
pub fn chip_me() -> Rgba {
    alpha(p().accent, 0x3d)
}
pub fn chip_me_border() -> Rgba {
    rgb(p().accent)
}
pub fn border() -> Rgba {
    surface(|s| s.border, |p| p.border)
}
/// A line across the messages themselves.
pub fn line() -> Rgba {
    ON_PAPER.get().map_or_else(border, |on| rgb(on.line))
}
/// Red text for destructive menu items.
pub fn danger_text() -> Rgba {
    rgb(p().danger_text)
}
/// Popup menus and tooltips.
pub fn menu() -> Rgba {
    rgb(p().menu)
}
pub fn link() -> Rgba {
    rgb(p().link)
}
pub fn unread() -> Rgba {
    rgb(p().unread)
}
pub fn mention_text() -> Rgba {
    rgb(p().mention_text)
}
/// A mention pill, stronger when it names us.
pub fn mention_pill(me: bool) -> Rgba {
    alpha(p().accent, if me { 0x99 } else { 0x4d })
}
/// The row tint and left bar of a message that mentions us.
pub fn mention_row(hover: bool) -> Rgba {
    alpha(p().mention_bar, if hover { 0x24 } else { 0x1a })
}
pub fn mention_bar() -> Rgba {
    rgb(p().mention_bar)
}
/// Selected text: the accent, faintly; Nested's yellow.
pub fn selection() -> Rgba {
    if nested() {
        rgba(0xffc53d66)
    } else {
        alpha(p().accent, 0x4d)
    }
}
pub fn spoiler() -> Rgba {
    rgb(p().spoiler)
}
/// A spoiler once shown: a faint wash over the text.
pub fn spoiler_shown() -> Rgba {
    if p().dark {
        alpha(0xffffff, 0x1a)
    } else {
        alpha(0x000000, 0x0f)
    }
}

/// Behind a mention of a role, in its colour.
pub fn role_tint(c: u32) -> Rgba {
    alpha(c, 0x24)
}

pub fn role_color(c: Option<u32>) -> Hsla {
    match c {
        Some(c) if c != 0 => rgb(ON_PAPER.get().map_or(c, |on| readable(c, on.ground))).into(),
        _ => text_strong().into(),
    }
}

/// A service's own colour (Discord's blurple), or the nearest to it its
/// mark stands out in here; `high` is the system's increased contrast.
pub fn brand(c: u32, high: bool) -> Rgba {
    use guild_core::chat_style::ink::{mark_ink, plain_ground};
    rgb(mark_ink(c, ON_PAPER.get().map_or_else(|| plain_ground(&for_looks(high)), |on| on.ground)))
}

// Nested's frames. Each pane is a rounded frame inset from the window, and
// the composer and your panel are frames inside it: the logo's bubbles,
// nested. Other themes get the element back unchanged, so these are free
// to call everywhere.

/// The gap between frames, and their corners.
const NEST_GAP: f32 = 6.;
const NEST_RADIUS: f32 = 12.;

pub fn nested() -> bool {
    p().outline.is_some()
}

/// The window: its colour shows in the gaps between the frames.
pub fn nest_window<E: Styled>(e: E) -> E {
    if nested() {
        e.bg(rail()).p(px(NEST_GAP)).gap(px(NEST_GAP))
    } else {
        e
    }
}

/// A pane (channels, chat, members). Its padding keeps square children
/// (a header's hover) inside the rounded corner: GPUI clips to rectangles.
pub fn nest_pane<E: Styled>(e: E) -> E {
    match p().outline {
        Some(c) => e.rounded(px(NEST_RADIUS)).border_2().border_color(rgb(c)).p(px(3.)),
        None => e,
    }
}

/// What fills a pane, in its rounded corners.
pub fn nest_inside<E: Styled>(e: E) -> E {
    if nested() {
        e.rounded(px(NEST_RADIUS - 2.))
    } else {
        e
    }
}

/// A see-through bar on a pane's wallpaper, inside its padding.
pub fn nest_bar<E: Styled>(e: E) -> E {
    if nested() {
        e.rounded(px(NEST_RADIUS - 5.))
    } else {
        e
    }
}

/// A box inside a pane: the composer, your panel.
pub fn nest_box<E: Styled>(e: E) -> E {
    match p().outline {
        Some(c) => e.rounded(px(NEST_RADIUS - 2.)).border_2().border_color(rgb(c)),
        None => e,
    }
}

/// A list row. The open one gets an inset outline; the others an
/// invisible one, so nothing shifts when it moves.
pub fn nest_row<E: Styled>(e: E, selected: bool) -> E {
    match p().ring {
        Some(c) => e.border_1().border_color(if selected { rgb(c) } else { rgba(0) }),
        None => e,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: u32) -> f64 {
        let ch = |v: u32| {
            let v = v as f64 / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(c >> 16 & 0xff) + 0.7152 * ch(c >> 8 & 0xff) + 0.0722 * ch(c & 0xff)
    }

    /// On a wallpaper and beside it the tokens are core's; after it, with
    /// none, and in what floats over it, they're the theme's.
    #[test]
    fn on_a_wallpaper_and_off_it() {
        use guild_core::chat_style::ink::{look, WornPaper, Worn};
        let worn = |dim| Worn { paper: Some(WornPaper::Colors(guild_core::chat_style::palette::Ramp { degrees: 180, from: 0x0090ff, to: 0x104060 })), color: None, dim };
        let (on, off) = (look(&worn(true), &for_looks(false)), look(&Worn::default(), &for_looks(false)));
        let all = || (faint(), mention_row(false), line(), role_color(Some(0x203040)), [rail(), sidebar(), chat(), input_bg(), panel(), hover(), hover_strong(), selected(), chip(), border()], card());
        let plain = all();
        assert_eq!((plain.4[0], plain.4[1], plain.5), (rgb(ASH.rail), rgb(ASH.sidebar), None));
        let skin = on.skin.unwrap();
        {
            let _a = on_paper(&on);
            assert!(is_on_paper());
            assert_eq!((faint(), line()), (rgb(on.inks.unwrap().faint), rgb(on.inks.unwrap().line)));
            assert_eq!(green_fill(), rgb(ASH.green), "white is on it, there too");
            assert_eq!((chip(), input_bg(), sidebar(), card()), (argb(skin.over.chip), argb(skin.over.input), argb(skin.over.sidebar), None));
            assert_eq!(mention_row(false), argb(skin.over.wash.of(ASH.mention_bar, 0x1a as f64 / 255.)));
            assert_ne!(role_color(Some(0x203040)), plain.3, "a role's colour that can't be read there");
            {
                let _b = on_paper(&off);
                assert!(is_on_paper(), "a plain chat inside changes nothing");
                let _c = off_paper();
                assert_eq!(all(), plain, "a menu over it");
            }
            assert!(is_on_paper());
        }
        {
            let _a = beside_paper(&on);
            assert_eq!((sidebar(), selected(), sidebar().a), (argb(skin.beside.sidebar), argb(skin.beside.selected), 1.));
        }
        {
            let cards = look(&worn(false), &for_looks(false));
            let _a = on_paper(&cards);
            assert_eq!(card(), cards.skin.unwrap().card.map(argb));
            drop(_a);
            let _b = beside_paper(&cards);
            assert_eq!(card(), None, "no wallpaper there to be on");
        }
        assert_eq!(all(), plain);
        let _c = on_paper(&off);
        assert!(!is_on_paper());
    }

    /// WCAG 2's contrast ratio.
    pub(crate) fn contrast(a: u32, b: u32) -> f64 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn contrast_matches_wcag() {
        assert!((contrast(0x000000, 0xffffff) - 21.).abs() < 0.01);
        assert!((contrast(0x777777, 0xffffff) - 4.48).abs() < 0.01);
    }

    #[test]
    fn every_theme_has_its_tokens_and_keys() {
        let keys: std::collections::HashSet<_> = ThemeId::ALL.iter().map(|id| id.key()).collect();
        assert_eq!(keys.len(), ThemeId::ALL.len(), "each theme saves as its own word");
        for id in ThemeId::ALL {
            let p = id.palette();
            // The three panes are told apart, except Onyx's black chat
            // and rail (its sidebar is lifted instead).
            assert_ne!(p.sidebar, p.chat, "{id:?}");
            assert_ne!(p.rail, p.sidebar, "{id:?}");
            assert_ne!(p.selected, p.sidebar, "{id:?}");
            assert_ne!(p.hover_strong, p.sidebar, "{id:?}");
            assert_ne!(p.input, p.chat, "{id:?}");
            assert_ne!(p.accent, p.danger, "{id:?}");
            assert_eq!(p.outline.is_some(), p.ring.is_some(), "{id:?}");
            assert_eq!(p.outline.is_some(), matches!(id, ThemeId::Nested | ThemeId::NestedLight));
            assert_eq!(p.dark, luminance(p.chat) < 0.2, "{id:?}");
        }
        // Discord's blurple in all four of its themes; coral in ours.
        for id in [ThemeId::Light, ThemeId::Ash, ThemeId::Dark, ThemeId::Onyx] {
            assert_eq!(id.palette().accent, 0x5865f2);
        }
        assert_eq!(NESTED.accent, 0xe8503a);
        assert_eq!(NESTED.sidebar, 0x17181c);
        assert_eq!(NESTED.unread, 0xffc53d);
    }

    #[test]
    fn text_is_readable_on_every_surface() {
        for id in ThemeId::ALL {
            let p = id.palette();
            let surfaces = [
                ("rail", p.rail),
                ("sidebar", p.sidebar),
                ("chat", p.chat),
                ("input", p.input),
                ("panel", p.panel),
                ("modal", p.modal),
                ("menu", p.menu),
                ("hover", p.hover),
            ];
            let mut fail = vec![];
            let mut need = |what: &str, fg: u32, on: &str, bg: u32, min: f64| {
                let c = contrast(fg, bg);
                if c < min {
                    fail.push(format!("{what} on {on}: {c:.2}"));
                }
            };
            // WCAG AA: 4.5:1 for text.
            for (on, bg) in surfaces {
                need("text", p.text, on, bg, 4.5);
                need("text_strong", p.text_strong, on, bg, 4.5);
                need("muted", p.muted, on, bg, 4.5);
            }
            for (on, bg) in [("hover_strong", p.hover_strong), ("selected", p.selected)] {
                need("text", p.text, on, bg, 4.5);
                need("text_strong", p.text_strong, on, bg, 4.5);
            }
            for (on, bg) in [("chat", p.chat), ("sidebar", p.sidebar)] {
                need("faint", p.faint, on, bg, 4.5);
                need("link", p.link, on, bg, 4.5);
                need("mention_text", p.mention_text, on, bg, 4.5);
                need("danger_text", p.danger_text, on, bg, 4.5);
            }
            need("on_accent", p.on_accent, "accent", p.accent, 4.5);
            need("on_accent", p.on_accent, "accent_hover", p.accent_hover, 4.5);
            need("white", 0xffffff, "danger", p.danger, 4.5);
            // A switch that's off is seen, and seen to be off.
            for (on, bg) in surfaces {
                need("an off switch", off_track(p), on, bg, 3.);
            }
            need("the thumb", 0xffffff, "an off switch", off_track(p), 3.);
            // 3:1 for marks that carry meaning (WCAG's non-text contrast).
            need("unread", p.unread, "rail", p.rail, 3.);
            need("unread", p.unread, "sidebar", p.sidebar, 3.);
            need("mention_bar", p.mention_bar, "chat", p.chat, 3.);
            if let Some(ring) = p.ring {
                need("ring", ring, "selected", p.selected, 3.);
            }
            assert!(fail.is_empty(), "{id:?}: {}", fail.join(", "));
        }
    }

    /// The phone's tokens are the same: theme.dart spells each one as
    /// `name: Color(0xFFRRGGBB)` inside its `SigPalette(id: 'key', …)`.
    #[test]
    fn flutter_has_the_same_tokens() {
        let dart = include_str!("../../../mobile/app/lib/theme.dart");
        for id in ThemeId::ALL {
            let start = dart.find(&format!("id: '{}'", id.key())).unwrap_or_else(|| panic!("{} missing in theme.dart", id.key()));
            let block = &dart[start..start + dart[start..].find(");").expect("end of palette")];
            let get = |name: &str| -> Option<u32> {
                let at = block.find(&format!(" {name}: "))? + name.len() + 3;
                let v = &block[at..];
                if v.starts_with("null") {
                    return None;
                }
                let hex = v.strip_prefix("Color(0xFF").unwrap_or_else(|| panic!("{name} in {}", id.key()));
                Some(u32::from_str_radix(&hex[..6], 16).expect("hex"))
            };
            let p = id.palette();
            let want: [(&str, Option<u32>); 31] = [
                ("rail", Some(p.rail)),
                ("sidebar", Some(p.sidebar)),
                ("chat", Some(p.chat)),
                ("input", Some(p.input)),
                ("panel", Some(p.panel)),
                ("modal", Some(p.modal)),
                ("menu", Some(p.menu)),
                ("hover", Some(p.hover)),
                ("hoverStrong", Some(p.hover_strong)),
                ("selected", Some(p.selected)),
                ("divider", Some(p.border)),
                ("chip", Some(p.chip)),
                ("text", Some(p.text)),
                ("header", Some(p.text_strong)),
                ("muted", Some(p.muted)),
                ("faint", Some(p.faint)),
                ("accent", Some(p.accent)),
                ("accentHover", Some(p.accent_hover)),
                ("onAccent", Some(p.on_accent)),
                ("link", Some(p.link)),
                ("mentionText", Some(p.mention_text)),
                ("unread", Some(p.unread)),
                ("mentionBar", Some(p.mention_bar)),
                ("danger", Some(p.danger)),
                ("dangerHover", Some(p.danger_hover)),
                ("dangerText", Some(p.danger_text)),
                ("green", Some(p.green)),
                ("warning", Some(p.warning)),
                ("spoiler", Some(p.spoiler)),
                ("outline", p.outline),
                ("ring", p.ring),
            ];
            for (name, v) in want {
                assert_eq!(get(name), v, "{name} in {}", id.key());
            }
            assert_eq!(block.contains("dark: true"), p.dark, "dark in {}", id.key());
        }
        // And the avatar colours: `const avatarColors = [Color(0xFF…), …];`.
        let start = dart.find("const avatarColors = [").expect("avatarColors in theme.dart");
        let list = &dart[start..start + dart[start..].find("];").expect("end of avatarColors")];
        let colors: Vec<u32> = list.split("Color(0xFF").skip(1).map(|c| u32::from_str_radix(&c[..6], 16).expect("hex")).collect();
        assert_eq!(colors, AVATAR_COLORS, "avatarColors in theme.dart");
    }
}
