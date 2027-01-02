//! Privacy & Safety → Debug log (see docs/design/debug-log.md). What the
//! app did, scrubbed (crates/guild-log), in the Mac's usual place for logs,
//! ~/Library/Logs/sigcord: its size and last lines, Open Log Folder, Copy
//! Log, Clear, and Send to Developer when update.json names one.
//!
//! The phone opens it with a shake; a computer has Help → Debug Log and
//! Ctrl/⌘+Shift+L (keys.rs), which open it in a dialog of its own.

use super::GuildApp;
use crate::says::Words as _;
use crate::theme as t;
use crate::twemoji as tw;
use gpui_kit::component::button::*;
use gpui_kit::component::{Disableable as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use guild_core::debug_log_words::PAGE;
use guild_core::{tr, Aci, ClientError};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The folder: SG_LOG_DIR if set; a temp folder for the screenshots (they
/// never touch the real one); else the platform's place for logs.
pub fn log_dir(shots: bool) -> PathBuf {
    if let Some(d) = std::env::var_os("SG_LOG_DIR") {
        return d.into();
    }
    if shots {
        return std::env::temp_dir().join(format!("sigcord-shots-logs-{}", std::process::id()));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    if cfg!(target_os = "macos") {
        home.join("Library/Logs/sigcord")
    } else if cfg!(windows) {
        // Not translated: Windows' own name for it.
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or(home).join("sigcord").join("logs")
    } else {
        std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local/state")).join("sigcord")
    }
}

/// "0.1.0 (20261215.1432)" from sigcord.app; a bare binary is a dev build.
// Not translated: numbers, and a build of ours.
pub fn app_version() -> String {
    match crate::installed::Installed::running() {
        Some(i) => format!("{} ({})", i.info.name, i.info.build),
        None => format!("{} (dev)", env!("CARGO_PKG_VERSION")),
    }
}

/// The terminal as before (RUST_LOG, colours), and the debug log beside it
/// from the first line on.
pub fn init_logging(terminal: tracing_subscriber::EnvFilter) {
    use tracing_subscriber::prelude::*;
    let shots = std::env::args().any(|a| a == "--screenshot");
    let file = guild_log::layer(guild_log::Options::new(log_dir(shots), app_version()));
    tracing_subscriber::registry().with(tracing_subscriber::fmt::layer().with_filter(terminal)).with(file).init();
    guild_log::install_panic_hook();
    guild_log::started();
}

#[cfg(not(feature = "app-store"))]
const UPDATE_JSON: &str = include_str!("../../../../mobile/app/assets/update.json");
/// A store build's copy names no update group (scripts/store_check.py
/// blanks it for scripts/mac-store.sh, which says where it is).
#[cfg(feature = "app-store")]
const UPDATE_JSON: &str = include_str!(env!("SG_STORE_UPDATE_JSON"));

/// Who Send to Developer sends to: update.json's "developer", an ACI.
/// Empty, missing or not an ACI: there's no such button.
pub fn developer() -> Option<Aci> {
    parse_developer(UPDATE_JSON)
}

/// Read by core, as the phone reads it.
fn parse_developer(text: &str) -> Option<Aci> {
    guild_core::updates::developer(text).map(Aci)
}

/// What a log sent to the developer says with it.
// Not translated: it leaves the device, and the developer reads it.
fn line() -> String {
    let os = if cfg!(target_os = "macos") { "macOS" } else { std::env::consts::OS };
    format!("sigcord debug log {} {os}", guild_log::app())
}

actions!(signal_guilds, [OpenDebugLog]);

/// Help → Debug Log's key, as GPUI writes it. In the main window keys.rs
/// takes it first, wherever focus is; bound to the menu item too, so the
/// menu shows it and the link window has it.
pub const DEBUG_LOG_KEY: &str = if cfg!(target_os = "macos") { "cmd-shift-l" } else { "ctrl-shift-l" };

/// The main window, once it's open (main.rs), for Help → Debug Log.
struct MainWindow {
    handle: AnyWindowHandle,
    app: WeakEntity<GuildApp>,
}

impl Global for MainWindow {}

pub fn main_window_opened(handle: AnyWindowHandle, app: WeakEntity<GuildApp>, cx: &mut App) {
    cx.set_global(MainWindow { handle, app });
}

/// Help → Debug Log (or its key outside the main window): the main
/// window's dialog; before linking, when there's no main window and
/// nothing to send with, the log's folder.
pub fn open_from_menu(cx: &mut App) {
    // Its window is the app's, and that's behind App lock.
    if crate::app_lock::locked() {
        return;
    }
    let main = cx.try_global::<MainWindow>().and_then(|m| Some((m.handle, m.app.upgrade()?)));
    match main {
        Some((handle, app)) => {
            let _ = handle.update(cx, |_, window, cx| {
                window.activate_window();
                app.update(cx, |a, cx| a.open_debug_log(window, cx));
            });
        }
        None => {
            if let Some(d) = guild_log::dir() {
                cx.open_with_system(&d);
            }
        }
    }
}

pub struct DebugLogSettings {
    app: Entity<GuildApp>,
    size: u64,
    tail: String,
    read_at: Option<Instant>,
    copied: bool,
    /// After Send: what happened, and whether it went wrong.
    status: Option<(String, bool)>,
    sending: bool,
}

impl DebugLogSettings {
    pub fn new(app: Entity<GuildApp>) -> Self {
        DebugLogSettings { app, size: 0, tail: String::new(), read_at: None, copied: false, status: None, sending: false }
    }

    fn demo(&self, cx: &App) -> bool {
        self.app.read(cx).call.capture == super::Capture::MadeUp
    }

    // Not translated: it's for whoever reads the log.
    fn backend(&self, cx: &App) -> &'static str {
        if self.demo(cx) {
            "demo"
        } else {
            "Signal"
        }
    }

    /// Settings redraws with every message: read the file at most every
    /// couple of seconds.
    fn refresh(&mut self, force: bool) {
        if force || self.read_at.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            self.size = guild_log::size();
            self.tail = guild_log::tail(6);
            self.read_at = Some(Instant::now());
        }
    }

    /// Ask, then send (the shots call this to show the question).
    pub fn ask_to_send(&mut self, developer: Aci, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity();
        // Core's question, the phone's too.
        crate::forms::confirm_asked(window, cx, guild_core::debug_log_words::send_confirm(), None, move |_, cx| {
            me.update(cx, |v, cx| v.send(developer.clone(), cx));
        });
    }

    fn send(&mut self, developer: Aci, cx: &mut Context<Self>) {
        let (client, rt) = {
            let a = self.app.read(cx);
            (a.client.clone(), a.rt.clone())
        };
        let backend = self.backend(cx);
        self.sending = true;
        self.status = None;
        cx.notify();
        let out = std::env::temp_dir().join(format!("sigcord-debug-log-{}", std::process::id()));
        let h = rt.spawn(async move {
            let path = guild_log::export(&out, backend).map_err(|e| ClientError::Invalid(e.to_string().into()))?;
            // Core removes the file once it's sent (or dropped).
            client.send_debug_log(&developer, &path.to_string_lossy(), &line()).await
        });
        cx.spawn(async move |this, cx| {
            let r = crate::outcome::of(h.await);
            let _ = this.update(cx, |v, cx| {
                v.sending = false;
                v.status = Some(match r {
                    Ok(_) => (guild_core::debug_log_words::SENT.text().into(), false),
                    Err(why) => (guild_core::debug_log_words::not_sent(&why), true),
                });
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for DebugLogSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh(false);
        let dir = guild_log::dir();
        let developer = developer().filter(|_| !self.demo(cx));
        let where_ = match &dir {
            Some(d) => tr!("{size} in {folder}", in "the debug log: how big it is, and where", size = guild_core::fmt::size_text(self.size), folder = d.display()),
            None => PAGE.off.text().into(),
        };
        let tail = if self.tail.is_empty() { PAGE.empty.to_string() } else { self.tail.clone() };
        let mut buttons = div()
            .pt_2()
            .flex()
            .flex_wrap()
            .gap_2()
            // A page has no folders to show.
            .when(!cfg!(target_arch = "wasm32"), |d| {
                d.child(Button::new("debug-log-folder").label(tr!("Open Log Folder", in "a button: the debug log's")).disabled(dir.is_none()).on_click(move |_, _, cx| {
                    if let Some(d) = guild_log::dir() {
                        cx.open_with_system(&d);
                    }
                }))
            })
            .child(Button::new("debug-log-copy").label(if self.copied { crate::copied::COPIED } else { PAGE.copy }.text()).on_click(cx.listener(|v, _, _, cx| {
                // The newest of it (core's size, the phone's too). The whole
                // log is in the folder.
                let log = guild_log::report(v.backend(cx), Some(guild_core::debug_log_words::COPY_BYTES));
                crate::copied::copy(log, crate::copied::What::Text, cx);
                v.copied = true;
                cx.notify();
            })))
            .child(Button::new("debug-log-clear").label(tr!("Clear", in "a button: deletes what's in the debug log")).on_click(cx.listener(|_, _, w, cx| {
                // Core's question first, as the phone asks: it deletes.
                let me = cx.entity();
                crate::forms::confirm_asked(w, cx, guild_core::debug_log_words::clear_confirm(), None, move |_, cx| {
                    let _ = guild_log::clear();
                    me.update(cx, |v, cx| {
                        v.copied = false;
                        v.refresh(true);
                        cx.notify();
                    });
                });
            })));
        if let Some(dev) = developer {
            buttons = buttons.child(
                Button::new("debug-log-to-dev")
                    .primary()
                    .label(if self.sending { tr!("Sending…", in "on a button, while the debug log goes").to_string() } else { guild_core::debug_log_words::send_confirm().title })
                    .disabled(self.sending)
                    .on_click(cx.listener(move |v, _, w, cx| v.ask_to_send(dev.clone(), w, cx))),
            );
        }
        div()
            .flex()
            .flex_col()
            .pb_4()
            .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(guild_core::lang::capitals(PAGE.title.text())))
            .child(div().pt_1().text_color(t::text_strong()).words(PAGE.about.text()))
            .child(div().text_sm().text_color(t::muted()).words(guild_core::debug_log_words::NOTE.text()))
            .child(div().pt_1().text_xs().text_color(t::faint()).words(where_))
            .child(
                div()
                    .id("debug-log-tail")
                    .debug_selector(|| "debug-log-tail".into())
                    .mt_2()
                    .p_2()
                    .rounded(px(6.))
                    .bg(t::input_bg())
                    .font_family(crate::theme::MONO)
                    .text_xs()
                    .text_color(t::text())
                    .max_h(px(120.))
                    .overflow_y_scroll()
                    .words(tail),
            )
            .child(buttons)
            .children(self.status.clone().map(|(text, bad)| {
                div()
                    .pt_1()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_sm()
                    .text_color(if bad { t::danger() } else { t::muted() })
                    .child(tw::icon(if bad { "triangle-alert" } else { "circle-check" }, px(14.)))
                    .words(text)
            }))
    }
}

impl GuildApp {
    /// Help → Debug Log and Ctrl/⌘+Shift+L (keys.rs): the log in a dialog
    /// of its own, as quick as the phone's shake. Not over another dialog:
    /// it may be waiting for an answer (Privacy & Safety has the log anyway).
    pub fn open_debug_log(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) || window.has_active_sheet(cx) {
            return;
        }
        let me = cx.entity();
        let view = cx.new(|_| DebugLogSettings::new(me));
        window.open_dialog(cx, move |d, _, _| {
            d.title(PAGE.title.text()).w(px(560.)).child(view.clone()).footer(
                div().flex().justify_end().pt_3().child(Button::new("done").primary().label(guild_core::button_words::DONE.text()).on_click(|_, w, cx| w.close_dialog(cx))),
            )
        });
    }

    /// Privacy & Safety, open (the shots then scroll it to the debug log).
    #[allow(dead_code)]
    pub fn debug_debug_log(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<super::safety::UserSettings> {
        super::safety::open_user_settings(cx.entity(), window, cx)
    }

    /// Send to Developer's question over it, for a made-up developer: the
    /// demo never shows the button, and nothing is sent from here.
    #[allow(dead_code)]
    pub fn debug_debug_log_send(&mut self, form: &Entity<super::safety::UserSettings>, window: &mut Window, cx: &mut Context<Self>) {
        let dev = Aci("00000000-0000-4000-8000-00000000d0e5".into());
        let view = form.read(cx).debug_log.clone();
        view.update(cx, |v, cx| v.ask_to_send(dev, window, cx));
    }
}

impl super::safety::UserSettings {
    /// Down to the debug log, at the bottom.
    #[allow(dead_code)]
    pub fn debug_scroll_to_bottom(&mut self, cx: &mut Context<Self>) {
        self.scroll.scroll_to_bottom();
        cx.notify();
    }

    /// The `n`th section from the end at the top.
    #[allow(dead_code)]
    pub fn debug_scroll_to_last(&mut self, n: usize, cx: &mut Context<Self>) {
        self.scroll.scroll_to_top_of_item(self.scroll.children_count().saturating_sub(n));
        cx.notify();
    }
}

#[cfg(test)]
mod ui_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn developer_comes_from_update_json() {
        // Shipped empty: no button.
        assert_eq!(developer(), parse_developer(UPDATE_JSON));
        assert_eq!(parse_developer(r#"{"invite_link": ""}"#), None);
        assert_eq!(parse_developer(r#"{"developer": ""}"#), None);
        assert_eq!(parse_developer(r#"{"developer": "not an aci"}"#), None);
        assert_eq!(parse_developer(r#"{"developer": "+15551234567"}"#), None);
        assert_eq!(
            parse_developer(r#"{"developer": " 1B9E4A2C-3D4F-4A5B-8C6D-7E8F9A0B1C2D "}"#),
            Some(Aci("1b9e4a2c-3d4f-4a5b-8c6d-7e8f9a0b1c2d".into()))
        );
        assert_eq!(parse_developer("not json"), None);
    }

    #[test]
    fn log_folder() {
        if std::env::var_os("SG_LOG_DIR").is_none() && cfg!(target_os = "macos") {
            assert!(log_dir(false).ends_with("Library/Logs/sigcord"));
        }
        assert!(log_dir(true).starts_with(std::env::temp_dir()));
    }
}
