//! A photo or video waiting above a composer, or in New Post, opens full
//! size from its thumbnail (viewer/waiting.rs): by a click or the keyboard,
//! with Remove and nothing that would need it sent, and the chat as it was
//! once it closes.

use super::*;
use crate::app::paste::Stage;

/// A folder of files to wait, gone with the test.
struct Files(PathBuf);

impl Files {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("sigcord-unsent-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Files(dir)
    }

    fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.0.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    fn picture(&self, name: &str) -> PathBuf {
        self.put(name, &guild_core::png::encode_rgba(300, 120, &vec![200u8; 300 * 120 * 4]))
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn click(s: &Sweep, selector: &'static str) {
    let at = s.vcx().debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is drawn")).center();
    s.vcx().simulate_click(at, Modifiers::default());
    s.draw();
}

fn keys(s: &Sweep, keys: &str) {
    s.vcx().simulate_keystrokes(keys);
    s.draw();
}

/// Pressed and let go: a focused button is clicked as its key comes up.
fn press_key(s: &Sweep, key: &'static str) {
    let mut cx = s.vcx();
    let keystroke = Keystroke::parse(key).unwrap();
    cx.simulate_event(KeyDownEvent { keystroke: keystroke.clone(), is_held: false, prefer_character_input: false });
    cx.simulate_event(KeyUpEvent { keystroke });
    s.draw();
}

fn shows(s: &Sweep) -> Option<(String, usize, usize)> {
    let app = s.app();
    s.cx.read(|cx| app.read(cx).viewer_shows())
}

fn waiting(s: &Sweep, at: Stage) -> Vec<String> {
    let app = s.app();
    s.cx.read(|cx| app.read(cx).staged(at).iter().map(|f| f.path.file_name().unwrap().to_string_lossy().into_owned()).collect())
}

#[gpui_kit::test]
fn a_waiting_picture_opens_and_the_chat_is_as_it_was(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let dir = Files::new("chat");
    let paths = vec![dir.picture("owl.png"), dir.put("notes.txt", b"hi"), dir.picture("moon.png"), dir.picture("fox.png")];
    let app = s.app();
    let composer = s.cx.read(|cx| app.read(cx).composer.clone());
    s.update(|a, window, cx| {
        a.stage_files(Stage::Channel, paths, cx);
        a.composer.update(cx, |b, cx| {
            b.focus(window, cx);
            b.set_value("from the roof", window, cx);
            b.set_selected_range(4..4, cx);
        });
    });
    s.draw();
    let state = |s: &Sweep| s.vcx().update(|window, cx| (composer.read(cx).value().to_string(), composer.read(cx).selected_range(), composer.read(cx).focus_handle(cx).is_focused(window), app.read(cx).scroll.offset()));
    let before = state(&s);
    assert!(before.2, "typing in the box");
    assert!(s.vcx().debug_bounds("waiting-open-1").is_none(), "a text file isn't opened");

    // The one clicked, among the pictures waiting.
    click(&s, "waiting-open-2");
    assert_eq!(shows(&s), Some(("moon.png".into(), 1, 3)));
    s.until("it's in", |a| a.viewer_dims() == Some((300, 120)));
    keys(&s, "right");
    assert_eq!(shows(&s), Some(("fox.png".into(), 2, 3)));
    // Nothing to copy: the clipboard is left alone.
    s.vcx().write_to_clipboard(ClipboardItem::new_string("kept".into()));
    keys(&s, if cfg!(target_os = "macos") { "cmd-c" } else { "ctrl-c" });
    assert_eq!(s.vcx().read_from_clipboard().and_then(|c| c.text()).as_deref(), Some("kept"));

    // Esc: the text, the caret, the keyboard, the messages and the files as
    // they were.
    keys(&s, "escape");
    assert_eq!(shows(&s), None);
    assert_eq!(state(&s), before);
    assert_eq!(waiting(&s, Stage::Channel), ["owl.png", "notes.txt", "moon.png", "fox.png"]);
    s.vcx().simulate_input("!");
    s.draw();
    assert_eq!(state(&s).0, "from! the roof");

    // Remove takes the one shown; the next shows, then the one before.
    click(&s, "waiting-open-2");
    click(&s, "viewer-remove");
    assert_eq!(shows(&s), Some(("fox.png".into(), 1, 2)));
    assert_eq!(waiting(&s, Stage::Channel), ["owl.png", "notes.txt", "fox.png"]);
    click(&s, "viewer-remove");
    assert_eq!(shows(&s), Some(("owl.png".into(), 0, 1)));
    click(&s, "viewer-remove");
    assert_eq!(shows(&s), None, "none left to show");
    assert_eq!(waiting(&s, Stage::Channel), ["notes.txt"]);
    assert!(state(&s).2, "back in the box");
}

/// Shift+Tab from the box reaches a thumbnail; Enter or Space opens it, and
/// the keyboard is back on it after. The card's small button removes it and
/// never opens it.
#[gpui_kit::test]
fn the_keyboard_opens_one_and_the_small_button_only_removes(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let dir = Files::new("keys");
    let paths = vec![dir.picture("owl.png"), dir.picture("moon.png")];
    s.update(|a, window, cx| {
        a.stage_files(Stage::Channel, paths, cx);
        a.composer.update(cx, |b, cx| b.focus(window, cx));
    });
    s.draw();
    let in_box = |s: &Sweep| {
        let app = s.app();
        s.vcx().update(|window, cx| app.read(cx).composer.read(cx).focus_handle(cx).is_focused(window))
    };
    // Off the box to what's before it: the switches and thumbnails above.
    let on_a_thumbnail = |s: &Sweep| {
        let at = s.vcx().update(|window, cx| crate::says::focused_at(window, cx));
        let thumb = s.vcx().debug_bounds("waiting-open-1").expect("the second's");
        at.is_some_and(|at| thumb.contains(&at.center()))
    };
    let mut there = false;
    for _ in 0..8 {
        keys(&s, "shift-tab");
        assert!(!in_box(&s), "Shift+Tab leaves the box");
        there = on_a_thumbnail(&s);
        if there {
            break;
        }
    }
    assert!(there, "Shift+Tab reaches a thumbnail");
    for key in ["enter", "space"] {
        press_key(&s, key);
        let opened = shows(&s);
        assert!(opened.is_some(), "{key} opens it");
        keys(&s, "escape");
        assert_eq!(shows(&s), None);
    }

    // The small button's, at the card's top right corner.
    let card = s.vcx().debug_bounds("unstage-card-0").expect("the card");
    s.vcx().simulate_click(point(card.right() - px(6.), card.top() + px(6.)), Modifiers::default());
    s.draw();
    assert_eq!(shows(&s), None, "removed, not opened");
    assert_eq!(waiting(&s, Stage::Channel), ["moon.png"]);
}

/// A video waiting plays in the viewer's own player, from where it is. Not on
/// a Mac: AVPlayer wants the main thread, which no test has.
#[cfg(not(target_os = "macos"))]
#[gpui_kit::test]
fn a_waiting_video_plays(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let dir = Files::new("video");
    let paths = vec![dir.put("flight.mp4", guild_core::demo::clips::FLIGHT)];
    s.update(|a, _, cx| a.stage_files(Stage::Channel, paths, cx));
    s.draw();
    click(&s, "waiting-open-0");
    s.until("a frame of it", |a| a.debug_viewer_video().is_some_and(|(frame, _)| frame));
    keys(&s, "escape");
    let app = s.app();
    assert!(s.cx.read(|cx| app.read(cx).debug_viewer_video().is_none()), "its player goes");
    assert_eq!(waiting(&s, Stage::Channel), ["flight.mp4"]);
}

/// New Post's picture opens over its dialog; Esc closes the viewer alone,
/// and Remove leaves the form with nothing chosen.
#[gpui_kit::test]
fn new_posts_picture_opens_over_the_dialog(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let dir = Files::new("post");
    let pic = dir.picture("orion.png");
    s.update(|a, window, cx| a.debug_new_media_post(pic, window, cx));
    let dialog = |s: &Sweep| s.vcx().update(|window, cx| gpui_kit::component::WindowExt::has_active_dialog(window, cx));
    for _ in 0..4 {
        s.cx.executor().advance_clock(Duration::from_millis(150));
        s.draw();
    }
    click(&s, "post-file-open");
    assert_eq!(shows(&s), Some(("orion.png".into(), 0, 1)));
    keys(&s, "escape");
    assert_eq!(shows(&s), None);
    assert!(dialog(&s), "the form is still open");

    // The viewer is on top: its button gets the click, not the dialog.
    click(&s, "post-file-open");
    click(&s, "viewer-remove");
    assert_eq!(shows(&s), None);
    assert!(dialog(&s));
    assert!(s.vcx().debug_bounds("post-file-open").is_none(), "nothing chosen now");
}
