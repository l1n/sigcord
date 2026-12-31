//! Settings → Appearance: Discord's four themes, Nested (ours, from the
//! logo), and "Sync with the system". The choice belongs to this computer:
//! it's kept in `appearance.json` beside the app's data, read before any
//! window opens, and applied at once when changed.

use crate::says::{Says as _, Words as _};
use crate::theme::{self as t, Palette, ThemeId};
use crate::twemoji as tw;
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    /// Light or Dark, as the system is (Discord's "Sync with computer").
    System,
    Theme(ThemeId),
}

impl Choice {
    /// In the order the picker shows them.
    pub const ALL: [Choice; 7] = [
        Choice::System,
        Choice::Theme(ThemeId::Light),
        Choice::Theme(ThemeId::Ash),
        Choice::Theme(ThemeId::Dark),
        Choice::Theme(ThemeId::Onyx),
        Choice::Theme(ThemeId::Nested),
        Choice::Theme(ThemeId::NestedLight),
    ];

    pub fn key(self) -> &'static str {
        match self {
            Choice::System => "system",
            Choice::Theme(id) => id.key(),
        }
    }

    pub fn from_key(k: &str) -> Option<Choice> {
        Choice::ALL.into_iter().find(|c| c.key() == k)
    }

    pub fn label(self) -> &'static str {
        match self {
            Choice::System => "Sync",
            Choice::Theme(id) => id.label(),
        }
    }

    /// The theme it shows. A dark system gets Discord's Dark, as Discord's
    /// own sync does.
    pub fn resolve(self, system_dark: bool) -> ThemeId {
        match self {
            Choice::System if system_dark => ThemeId::Dark,
            Choice::System => ThemeId::Light,
            Choice::Theme(id) => id,
        }
    }
}

/// The saved choice; the default look when there's none or it's unreadable.
pub fn load(path: &Path) -> Choice {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v["theme"].as_str().and_then(Choice::from_key))
        .unwrap_or(Choice::Theme(t::DEFAULT))
}

pub fn save(path: &Path, c: Choice) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, serde_json::json!({ "theme": c.key() }).to_string())
}

struct Appearance {
    choice: Choice,
    /// None for the screenshots: they always draw the default and save
    /// nothing.
    file: Option<PathBuf>,
}

impl Global for Appearance {}

/// Before the first window: the saved theme, in our tokens and in the
/// component library's (dialogs, buttons, switches).
pub fn init(file: Option<PathBuf>, cx: &mut App) {
    let choice = file.as_deref().map(load).unwrap_or(Choice::Theme(t::DEFAULT));
    cx.set_global(Appearance { choice, file });
    apply(cx);
}

pub fn choice(cx: &App) -> Choice {
    cx.try_global::<Appearance>().map(|a| a.choice).unwrap_or(Choice::Theme(t::DEFAULT))
}

/// Pick a theme: saved, and every window redrawn in it.
pub fn choose(c: Choice, cx: &mut App) {
    let Some(a) = cx.try_global::<Appearance>() else { return };
    if let Some(f) = &a.file {
        if let Err(e) = save(f, c) {
            tracing::warn!("couldn't save the theme: {e}");
        }
    }
    let file = a.file.clone();
    cx.set_global(Appearance { choice: c, file });
    apply(cx);
}

/// While "Sync" is chosen, follow the system as it changes.
pub fn follow_system(window: &Window) {
    window
        .observe_window_appearance(|_, cx| {
            if choice(cx) == Choice::System {
                apply(cx);
            }
        })
        .detach();
}

fn system_dark(cx: &App) -> bool {
    matches!(cx.window_appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark)
}

fn apply(cx: &mut App) {
    t::set(choice(cx).resolve(system_dark(cx)));
    Theme::change(if t::is_dark() { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    // Then our colours over the library's (this refreshes every window).
    Theme::update(cx, components);
}

/// What a text box says while it's empty is in the library's grey, in every
/// box: with a wallpaper round the composer it's core's ink for there.
pub fn quiet_words(look: &guild_core::chat_style::ink::Look, cx: &mut App) {
    let to: Hsla = look.inks.map_or_else(t::muted, |i| rgb(i.muted)).into();
    if Theme::global(cx).muted_foreground != to {
        Theme::global_mut(cx).muted_foreground = to;
    }
}

/// The component library's colours, from our tokens, so its dialogs and
/// controls match the theme around them.
fn components(th: &mut Theme) {
    let c = |v: Rgba| -> Hsla { v.into() };
    th.background = c(t::modal());
    th.foreground = c(t::text());
    th.border = c(t::border());
    th.input = c(t::border());
    th.popover = c(t::menu());
    th.popover_foreground = c(t::text());
    th.muted = c(t::input_bg());
    th.muted_foreground = c(t::muted());
    th.accent = c(t::hover_strong());
    th.accent_foreground = c(t::text_strong());
    th.primary = c(t::accent());
    th.primary_hover = c(t::accent_hover());
    th.primary_active = c(t::accent_hover());
    th.primary_foreground = c(t::on_accent());
    th.button_primary = th.primary;
    th.button_primary_hover = th.primary_hover;
    th.button_primary_active = th.primary_active;
    th.button_primary_foreground = th.primary_foreground;
    th.secondary = c(t::hover_strong());
    th.secondary_hover = c(t::selected());
    th.secondary_active = c(t::selected());
    th.secondary_foreground = c(t::text_strong());
    th.button = th.secondary;
    th.button_hover = th.secondary_hover;
    th.button_active = th.secondary_active;
    th.button_foreground = th.secondary_foreground;
    th.button_secondary = th.secondary;
    th.button_secondary_hover = th.secondary_hover;
    th.button_secondary_active = th.secondary_active;
    th.button_secondary_foreground = th.secondary_foreground;
    th.danger = c(t::danger());
    th.danger_hover = c(t::danger_hover());
    th.danger_active = c(t::danger_hover());
    th.danger_foreground = c(t::on_fill());
    th.button_danger = th.danger;
    th.button_danger_hover = th.danger_hover;
    th.button_danger_active = th.danger_active;
    th.button_danger_foreground = th.danger_foreground;
    th.ring = c(t::accent());
    th.selection = c(t::selection());
    th.caret = c(t::text_strong());
    th.link = c(t::link());
    th.link_hover = c(t::link());
    th.link_active = c(t::link());
    th.list_active = c(t::selected());
    th.list_hover = c(t::hover_strong());
    th.switch = c(t::faint());
    th.switch_thumb = c(rgb(0xffffff));
    th.scrollbar_thumb = c(t::spoiler());
    th.scrollbar_thumb_hover = c(t::faint());
    th.title_bar = c(t::rail());
}

/// User Settings → Appearance: a swatch per choice, each a small picture
/// of the app in that theme.
pub fn settings_section(cx: &App) -> Div {
    let now = choice(cx);
    let swatch = |c: Choice| {
        let on = c == now;
        div()
            .id(SharedString::from(format!("theme-{}", c.key())))
            .w(px(76.))
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .cursor_pointer()
            .child(
                div()
                    .relative()
                    .p(px(2.))
                    .rounded(px(12.))
                    .border_2()
                    .border_color(if on { t::accent() } else { rgba(0) })
                    .child(preview(c))
                    .when(on, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(-6.))
                                .right(px(-6.))
                                .size(px(18.))
                                .rounded_full()
                                .bg(t::accent())
                                .border_2()
                                .border_color(t::modal())
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(tw::icon("check", px(10.)).text_color(t::on_accent())),
                        )
                    }),
            )
            .child(div().text_xs().text_color(if on { t::text_strong() } else { t::muted() }).child(c.label()))
            .says_tip(match c {
                Choice::System => if cfg!(target_os = "macos") { "Sync with the system: Light or Dark, as your Mac is" } else { "Sync with the system: Light or Dark, as your computer is" },
                Choice::Theme(id) => id.label(),
            })
            .on_click(move |_, _, cx| choose(c, cx))
    };
    let row = |cs: &[Choice]| div().flex().flex_wrap().gap_2().children(cs.iter().map(|c| swatch(*c)));
    let [sync, light, ash, dark, onyx, nested, nested_light] = Choice::ALL;
    div()
        .flex()
        .flex_col()
        .pb_4()
        .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words("APPEARANCE"))
        .child(div().pt_1().text_sm().text_color(t::muted()).words("Discord's themes, and Nested: frames inside frames, as the logo's speech bubbles are. Only on this computer."))
        .child(div().pt_3().flex().flex_col().gap_3().child(row(&[sync, light, ash, dark, onyx])).child(row(&[nested, nested_light])))
}

/// A 64×44 picture of the app: the rail, the channel list, and a chat with
/// a few lines and a mention.
fn preview(c: Choice) -> Div {
    let frame = div().w(px(64.)).h(px(44.)).rounded(px(9.)).overflow_hidden().flex();
    match c {
        // Half light, half dark.
        Choice::System => frame
            .child(div().w(px(32.)).h_full().overflow_hidden().child(mini(&t::LIGHT)))
            .child(div().relative().w(px(32.)).h_full().overflow_hidden().child(mini(&t::DARK).absolute().left(px(-32.)))),
        Choice::Theme(id) => frame.child(mini(id.palette())),
    }
}

fn mini(p: &Palette) -> Div {
    let line = |w: f32, c: u32| div().w(px(w)).h(px(3.)).rounded_full().bg(rgb(c));
    let chat = |nested: bool| {
        div()
            .flex_1()
            .h_full()
            .bg(rgb(p.chat))
            .p(px(4.))
            .flex()
            .flex_col()
            .gap(px(3.))
            .child(line(14., p.text_strong))
            .child(line(22., p.text))
            .child(div().flex().child(div().w(px(2.)).h(px(5.)).bg(rgb(p.mention_bar))).child(div().w(px(18.)).h(px(5.)).bg(rgba((p.mention_bar << 8) | 0x40))))
            .child(div().mt_auto().h(px(6.)).rounded(px(2.)).bg(rgb(p.input)).when_some(p.outline.filter(|_| nested), |d, o| d.border_1().border_color(rgb(o))))
    };
    let rail = div().w(px(9.)).h_full().bg(rgb(p.rail)).pt(px(4.)).flex().flex_col().items_center().gap(px(3.)).child(div().size(px(5.)).rounded_full().bg(rgb(p.accent))).child(div().size(px(5.)).rounded_full().bg(rgb(p.sidebar)));
    let side = div().w(px(15.)).h_full().bg(rgb(p.sidebar)).p(px(3.)).flex().flex_col().gap(px(3.)).child(line(8., p.muted)).child(div().h(px(4.)).rounded(px(1.)).bg(rgb(p.selected)));
    match p.outline {
        // Nested: the panes as frames on the window, the chat with a framed
        // composer, as in the app.
        Some(o) => div()
            .w(px(64.))
            .h(px(44.))
            .bg(rgb(p.rail))
            .p(px(2.))
            .gap(px(2.))
            .flex()
            .child(rail.w(px(6.)).bg(rgb(p.rail)))
            .child(side.rounded(px(3.)).border_1().border_color(rgb(o)))
            .child(div().flex_1().h_full().flex().rounded(px(3.)).border_1().border_color(rgb(o)).overflow_hidden().child(chat(true))),
        None => div().w(px(64.)).h(px(44.)).flex().child(rail).child(side).child(chat(false)),
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's glob brings its own `#[test]`.
    use super::{load, save, Choice};
    use crate::theme::ThemeId;

    #[test]
    fn choices_round_trip_through_their_file() {
        let dir = std::env::temp_dir().join(format!("sg-appearance-{}", std::process::id()));
        let f = dir.join("appearance.json");
        // Nothing saved yet: the app's own look.
        assert_eq!(load(&f), Choice::Theme(ThemeId::Ash));
        for c in Choice::ALL {
            save(&f, c).unwrap();
            assert_eq!(load(&f), c);
        }
        std::fs::write(&f, "{\"theme\": \"midnight\"}").unwrap();
        assert_eq!(load(&f), Choice::Theme(ThemeId::Ash), "an unknown theme falls back");
        std::fs::write(&f, "not json").unwrap();
        assert_eq!(load(&f), Choice::Theme(ThemeId::Ash));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_follows_the_system_as_discord_does() {
        assert_eq!(Choice::System.resolve(true), ThemeId::Dark);
        assert_eq!(Choice::System.resolve(false), ThemeId::Light);
        assert_eq!(Choice::Theme(ThemeId::Nested).resolve(false), ThemeId::Nested);
        assert_eq!(Choice::Theme(ThemeId::Onyx).resolve(true), ThemeId::Onyx);
        // The same words the phone saves.
        let keys: Vec<_> = Choice::ALL.iter().map(|c| c.key()).collect();
        assert_eq!(keys, ["system", "light", "ash", "dark", "onyx", "nested", "nested-light"]);
    }
}
