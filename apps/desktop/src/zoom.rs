//! Zoom (docs/design/zoom.md): ⌘+, ⌘− and ⌘0 (Ctrl elsewhere), the View
//! menu and Settings → Appearance draw everything in the app's windows
//! bigger or smaller. The steps, their rule and the words are core's
//! (`guild_core::zoom`); GPUI lays the windows out at it, with our patch
//! (third_party/gpui-pre). The choice belongs to this computer: it's kept in
//! `zoom.json` beside the app's data and read before any window opens, so
//! the first frame has it.

use crate::says::{Says as _, Words as _};
use crate::theme as t;
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::prelude::*;
use gpui_kit::*;
use guild_core::zoom::{self as rule, Turn};
use std::path::{Path, PathBuf};
use std::time::Duration;

actions!(signal_guilds, [ZoomIn, ZoomOut, ActualSize]);

/// The least room the app's layout has all of itself in (app/narrow.rs, the
/// dialogs), in its own pixels. A window is never smaller, and is zoomed in
/// only as far as it still has that.
pub const LEAST: Size<Pixels> = size(px(500.), px(400.));

/// How long the note stays after the last change.
const NOTE_STAYS: Duration = Duration::from_millis(1500);

/// Each with ⌘ on a Mac, Ctrl elsewhere, and with or without Shift: which
/// of + and =, or − and _, a layout and a platform report differs. "add"
/// and "subtract" are Linux's number pad; the others' says + and −. The
/// first of each is the menu's.
const KEYS: [(&str, Turn); 7] =
    [("+", Turn::In), ("=", Turn::In), ("add", Turn::In), ("-", Turn::Out), ("_", Turn::Out), ("subtract", Turn::Out), ("0", Turn::Actual)];

/// What `k` does to the zoom: the app's, or while a picture is open the
/// picture's (app/viewer.rs).
pub fn key(k: &Keystroke, mac: bool) -> Option<Turn> {
    let m = &k.modifiers;
    let cmd = (if mac { m.platform && !m.control } else { m.control && !m.platform }) && !m.alt && !m.function;
    let turn = KEYS.into_iter().find(|(key, _)| cmd && *key == k.key).map(|(_, turn)| turn)?;
    // Only the signs may need Shift.
    (turn != Turn::Actual || !m.shift).then_some(turn)
}

/// The keys, and what they and the menu's items do in every window. The
/// browser zooms its own page (web.md).
pub fn keys(cx: &mut App) {
    cx.on_action(|_: &ZoomIn, cx| turn(Turn::In, cx));
    cx.on_action(|_: &ZoomOut, cx| turn(Turn::Out, cx));
    cx.on_action(|_: &ActualSize, cx| turn(Turn::Actual, cx));
    if cfg!(target_arch = "wasm32") {
        return;
    }
    let cmd = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
    for (key, turn) in KEYS {
        for shift in ["", "shift-"].into_iter().take(if turn == Turn::Actual { 1 } else { 2 }) {
            let action: Box<dyn Action> = match turn {
                Turn::In => Box::new(ZoomIn),
                Turn::Out => Box::new(ZoomOut),
                Turn::Actual => Box::new(ActualSize),
            };
            cx.bind_keys(KeyBinding::load(&format!("{cmd}-{shift}{key}"), action, None, false, None, cx));
        }
    }
}

/// The menu bar's View.
pub fn menu() -> Menu {
    let items = vec![
        MenuItem::action(Turn::In.label(), ZoomIn),
        MenuItem::action(Turn::Out.label(), ZoomOut),
        MenuItem::separator(),
        MenuItem::action(Turn::Actual.label(), ActualSize),
    ];
    Menu { name: guild_core::tr!("View", in "the menu bar").into(), items, disabled: false }
}

/// The step kept in `path`; actual size when there's none, or it can't be
/// read.
fn load(path: &Path) -> u16 {
    let kept = std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()).and_then(|v| v["zoom"].as_f64());
    kept.map_or(rule::ACTUAL_SIZE, rule::nearest)
}

fn save(path: &Path, percent: u16) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, serde_json::json!({ "zoom": percent }).to_string())
}

struct Zoom {
    percent: u16,
    /// None for the screenshots and tests: nothing is kept.
    file: Option<PathBuf>,
    /// The note is up, for the nth change.
    note: Option<usize>,
    changes: usize,
}

impl Global for Zoom {}

/// Before the first window: what was chosen last time.
pub fn init(file: Option<PathBuf>, cx: &mut App) {
    let percent = file.as_deref().map_or(rule::ACTUAL_SIZE, load);
    cx.set_global(Zoom { percent, file, note: None, changes: 0 });
    cx.set_window_zoom(rule::factor(percent), LEAST);
}

/// The step everything is drawn at.
pub fn percent(cx: &App) -> u16 {
    cx.try_global::<Zoom>().map_or(rule::ACTUAL_SIZE, |z| z.percent)
}

fn turn(turn: Turn, cx: &mut App) {
    choose(turn.from(percent(cx)), cx);
}

/// Every window at `percent`, from now on, and a note that says so: at
/// the last step too, where the key did nothing else.
pub fn choose(percent: u16, cx: &mut App) {
    if !cx.has_global::<Zoom>() {
        return;
    }
    let zoom = cx.global_mut::<Zoom>();
    zoom.changes += 1;
    zoom.note = Some(zoom.changes);
    let change = zoom.changes;
    if std::mem::replace(&mut zoom.percent, percent) != percent {
        if let Some(Err(e)) = zoom.file.as_deref().map(|f| save(f, percent)) {
            tracing::warn!("couldn't keep the zoom: {e}");
        }
        cx.set_window_zoom(rule::factor(percent), LEAST);
    }
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(NOTE_STAYS).await;
        cx.update(|cx| {
            let zoom = cx.global_mut::<Zoom>();
            // Another change's note stays its own time.
            if zoom.note == Some(change) {
                zoom.note = None;
                cx.refresh_windows();
            }
        });
    })
    .detach();
}

/// A size for a small window (linking, opening the files) that its contents
/// fit when they're drawn bigger, up to the screen's. The main one keeps
/// its size.
pub fn window_size(size: Size<Pixels>, cx: &App) -> Size<Pixels> {
    let zoom = cx.window_zoom();
    if zoom <= 1. {
        return size;
    }
    let bigger = size.map(|l| l * zoom);
    cx.primary_display().map_or(bigger, |d| bigger.min(&d.visible_bounds().size))
}

/// "125%" over everything in a window for a moment after a change, and to
/// a screen reader.
pub fn note(window: &Window, cx: &App) -> Option<AnyElement> {
    let zoom = cx.try_global::<Zoom>()?;
    let change = zoom.note?;
    let said = window.is_a11y_active().then(|| LiveRegion::new(("zoom-said", change), rule::spoken(zoom.percent)).absolute().size_0().overflow_hidden());
    let pill = div()
        .debug_selector(|| "zoom-note".into())
        .px_4()
        .py_2()
        .rounded(px(8.))
        .bg(t::menu())
        .border_1()
        .border_color(t::border())
        .shadow_lg()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t::text_strong())
        .child(rule::label(zoom.percent));
    // Over dialogs, menus and pictures; clicks go through it.
    let over = div().absolute().top(px(16.)).left_0().w_full().flex().justify_center().child(pill).children(said);
    Some(deferred(over).with_priority(100).into_any_element())
}

/// Settings → Appearance: the steps, side by side.
pub fn settings_row(cx: &App) -> Div {
    let now = percent(cx);
    let steps = rule::STEPS.map(|step| {
        let on = step == now;
        div()
            .id(("zoom", usize::from(step)))
            .debug_selector(move || format!("zoom-{step}"))
            .px_2()
            .py_1()
            .rounded(px(6.))
            .cursor_pointer()
            .text_sm()
            .map(|d| if on { d.bg(t::accent()).text_color(t::on_accent()) } else { d.bg(t::chip()).text_color(t::text()).hover(|s| s.bg(t::hover_strong())) })
            .child(rule::label(step))
            .says_on(rule::spoken(step), on)
            .on_click(move |_, _, cx| choose(step, cx))
    });
    div()
        .pb_4()
        .flex()
        .flex_col()
        .child(div().text_color(t::text_strong()).words(rule::TITLE.text()))
        .child(div().pt_1().flex().flex_wrap().gap_1p5().children(steps))
        .child(div().pt_1().text_sm().text_color(t::muted()).words(rule::ABOUT.text()))
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's glob brings its own `#[test]`.
    use super::{key, load, save};
    use gpui_kit::{Keystroke, OperatingSystem};
    use guild_core::zoom::{Turn, STEPS};

    #[test]
    fn the_step_round_trips_through_its_file() {
        let dir = std::env::temp_dir().join(format!("sg-zoom-{}", std::process::id()));
        let f = dir.join("zoom.json");
        assert_eq!(load(&f), 100, "none kept yet");
        for s in STEPS {
            save(&f, s).unwrap();
            assert_eq!(load(&f), s);
        }
        for (kept, then) in [("{\"zoom\": 130}", 125), ("{\"zoom\": 1e9}", 200), ("{\"zoom\": -3}", 50), ("{\"zoom\": \"big\"}", 100), ("{}", 100), ("not json", 100)] {
            std::fs::write(&f, kept).unwrap();
            assert_eq!(load(&f), then, "{kept}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_keys_with_and_without_shift_and_the_number_pads() {
        let on = |keys: &str, mac: bool| key(&Keystroke::parse_with_os(keys, if mac { OperatingSystem::Mac } else { OperatingSystem::Linux }).unwrap(), mac);
        for (keys, turn) in [("+", Turn::In), ("=", Turn::In), ("shift-=", Turn::In), ("shift-+", Turn::In), ("-", Turn::Out), ("shift--", Turn::Out), ("_", Turn::Out), ("shift-_", Turn::Out), ("0", Turn::Actual)] {
            assert_eq!((on(&format!("cmd-{keys}"), true), on(&format!("ctrl-{keys}"), false)), (Some(turn), Some(turn)), "{keys}");
            // Not the other platform's, nor with ⌥ or nothing held.
            assert_eq!((on(&format!("ctrl-{keys}"), true), on(&format!("cmd-{keys}"), false)), (None, None), "{keys}");
            assert_eq!((on(&format!("alt-cmd-{keys}"), true), on(keys, true)), (None, None), "{keys}");
        }
        assert_eq!((on("ctrl-add", false), on("ctrl-subtract", false)), (Some(Turn::In), Some(Turn::Out)));
        assert_eq!((on("cmd-shift-0", true), on("cmd-1", true)), (None, None));
    }
}
