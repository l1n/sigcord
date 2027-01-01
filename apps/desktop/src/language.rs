//! Which language the app's words are in (docs/design/languages.md): the
//! system's, or Settings › Language's choice, kept in `language.json`
//! beside the app's data. The words and the choosing are core's
//! (`guild_core::lang`); here is what a computer says its language is, and
//! what has to be drawn again when it changes.

use crate::says::{Says as _, Words as _};
use crate::theme as t;
use gpui_kit::prelude::*;
use gpui_kit::*;
use guild_core::{lang, settings_words as words};
use std::path::PathBuf;

struct Language {
    /// None for the screenshots: nothing is kept.
    dir: Option<PathBuf>,
}

impl Global for Language {}

/// What the computer asks for, its favourite first: System Settings' list
/// on a Mac (the app's own language there before it), Windows' display
/// languages, $LANGUAGE, $LC_ALL, $LC_MESSAGES and $LANG on Linux, and the
/// browser's. `SG_LANGUAGE=en-XA` is for us, in a debug build.
fn system(shots: bool) -> Vec<String> {
    if cfg!(debug_assertions) {
        if let Ok(l) = std::env::var("SG_LANGUAGE") {
            return vec![l];
        }
    }
    // Pictures are of English, whoever takes them.
    if shots {
        vec!["en".into()]
    } else {
        sys_locale::get_locales().collect()
    }
}

/// Before any words: the menu bar's are the first. `dir` is where the
/// app's choices are kept.
pub fn init(dir: Option<PathBuf>, cx: &mut App) {
    let code = lang::start(dir.as_deref(), &system(dir.is_none()));
    tracing::info!("language: {code}");
    cx.set_global(Language { dir });
    components(code);
}

/// The component library has a few words of its own (a date picker's), in
/// some languages.
fn components(code: &str) {
    gpui_kit::component::set_locale(match code {
        "zh-Hans" => "zh-CN",
        "zh-Hant" => "zh-TW",
        code => code,
    });
}

/// Settings' choice; none goes by the system's. Every window is drawn
/// again in it, and what the system holds for us is made again.
pub fn choose(choice: Option<&'static str>, cx: &mut App) {
    let Some(dir) = cx.try_global::<Language>().map(|l| l.dir.clone()) else { return };
    let system = system(dir.is_none());
    let code = match &dir {
        Some(dir) => lang::choose(dir, choice, &system).unwrap_or_else(|e| {
            tracing::warn!("couldn't keep the language: {e}");
            lang::start(None, &[choice.unwrap_or("en")])
        }),
        None => lang::start(None, &choice.map_or(system, |c| vec![c.to_string()])),
    };
    components(code);
    crate::app_lock::menu(cx);
    crate::app::notify::words_changed();
    cx.refresh_windows();
}

/// Settings › Language, once there's more than one to choose.
pub fn settings_row(cx: &App) -> Option<Div> {
    let all = lang::choices();
    if all.len() < 2 {
        return None;
    }
    let now = cx.try_global::<Language>().and_then(|l| lang::choice(l.dir.as_deref()?));
    let system = (None, words::SYSTEM_LANGUAGE.text());
    let choices = std::iter::once(system).chain(all.into_iter().map(|c| (Some(c.code), c.name))).map(|(code, name)| {
        let on = code == now;
        div()
            .id(SharedString::from(format!("language-{}", code.unwrap_or("system"))))
            .debug_selector(move || format!("language-{}", code.unwrap_or("system")))
            .px_2()
            .py_1()
            .rounded(px(6.))
            .cursor_pointer()
            .text_sm()
            .map(|d| if on { d.bg(t::accent()).text_color(t::on_accent()) } else { d.bg(t::chip()).text_color(t::text()).hover(|s| s.bg(t::hover_strong())) })
            .child(name)
            .says_on(name, on)
            .on_click(move |_, _, cx| choose(code, cx))
    });
    Some(
        div()
            .pb_4()
            .flex()
            .flex_col()
            .child(div().text_color(t::text_strong()).words(words::LANGUAGE.text()))
            .child(div().pt_1().flex().flex_wrap().gap_1p5().children(choices)),
    )
}
