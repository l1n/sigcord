//! Privacy & Safety → Updates: "Install updates automatically", on by
//! default. Off, an update is only offered, with Restart to update. The
//! choice belongs to this computer, like the theme: `updates.json` beside
//! the app's data.

use crate::app::GuildApp;
use crate::says::Words as _;
use crate::theme as t;
use gpui_kit::prelude::*;
use gpui_kit::*;
use guild_core::{tr, update_words as words};
use std::path::{Path, PathBuf};

struct AutoInstall {
    on: bool,
    /// None for the screenshots: they save nothing.
    file: Option<PathBuf>,
}

impl Global for AutoInstall {}

/// The saved choice: on unless turned off.
pub fn load(path: &Path) -> bool {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v["install_automatically"].as_bool())
        .unwrap_or(true)
}

pub fn save(path: &Path, on: bool) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, serde_json::json!({ "install_automatically": on }).to_string())
}

pub fn init(file: Option<PathBuf>, cx: &mut App) {
    let on = file.as_deref().map(load).unwrap_or(true);
    cx.set_global(AutoInstall { on, file });
}

pub fn auto_install(cx: &App) -> bool {
    cx.try_global::<AutoInstall>().is_none_or(|a| a.on)
}

pub fn set_auto_install(on: bool, cx: &mut App) {
    let file = cx.try_global::<AutoInstall>().and_then(|a| a.file.clone());
    if let Some(f) = &file {
        if let Err(e) = save(f, on) {
            tracing::warn!("updates: couldn't save the setting: {e}");
        }
    }
    tracing::info!("updates: install automatically {}", if on { "on" } else { "off" });
    cx.set_global(AutoInstall { on, file });
    // The switch, and the card's line, show the change.
    cx.refresh_windows();
}

/// Only for a copy that updates itself (sigcord.app or Linux's or Windows'
/// packaged folder, a linked account, an update config): elsewhere it
/// would promise nothing. A build that can't update itself says so, in
/// core's words (none does now).
pub fn section(app: &Entity<GuildApp>, cx: &App) -> Option<Div> {
    let head = || div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(guild_core::lang::capitals(tr!("Updates", in "a heading in Settings")));
    if app.read(cx).updates.is_none() {
        let gap = guild_core::desktop_os::DesktopOs::current().missing(guild_core::desktop_os::Feature::SelfUpdate)?;
        return Some(div().flex().flex_col().child(head()).child(div().pt_1().pb_4().text_sm().text_color(t::muted()).child(gap)));
    }
    let on = auto_install(cx);
    Some(
        div()
            .flex()
            .flex_col()
            .child(head())
            .child(
                div()
                    .pt_1()
                    .pb_4()
                    .flex()
                    .items_start()
                    .gap_4()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(div().text_color(t::text_strong()).words(words::INSTALL_BY_ITSELF.text()))
                            .child(div().text_sm().text_color(t::muted()).words(tr!(
                                "A new version installs as you quit sigcord, or sigcord restarts into it while you're away: never during a call, while a file is on its way, or with a message half written. Off, it's only offered, with {button}.",
                                button = super::banner::RESTART
                            ))),
                    )
                    .child(div().flex_none().child(gpui_kit::component::switch::Switch::new("auto-install").accessibility_label(words::INSTALL_BY_ITSELF.text()).checked(on).on_click(|on: &bool, _, cx| set_auto_install(*on, cx)))),
            ),
    )
}
