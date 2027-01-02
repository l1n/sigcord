//! The composer's pickers by their keys alone (app/keys.rs): in an open one
//! its own key shuts it and another's goes over to that, wherever in it the
//! keyboard is.

use super::*;

/// Without a GIPHY key, as for most people, the GIF picker has no search box;
/// with one it has it on a tab of its own. Either way the keyboard goes to
/// its first tab (found by the running app's own keys, shots 91).
#[gpui_kit::test]
fn each_key_switches_or_shuts_an_open_picker(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let key = |k: &str| format!("{}-{k}", if cfg!(target_os = "macos") { "cmd" } else { "ctrl" });
    for (at, giphy) in [(paste::Stage::Channel, None), (paste::Stage::Channel, Some("0123456789abcdefABCDEF0123456789")), (paste::Stage::Thread, None)] {
        s.demo.you.set_gif_search_key(giphy).unwrap();
        if at == paste::Stage::Thread {
            s.open_thread_on("owls?");
            s.type_in_thread("hm");
        } else {
            s.update(|a, w, cx| a.composer.update(cx, |b, cx| b.focus(w, cx)));
        }
        let (emoji, gifs, stickers) = (Some(ComposerPicker::Emoji(at)), Some(ComposerPicker::Gifs(at)), Some(ComposerPicker::Stickers(at)));
        for (i, (k, want)) in [
            ("g", gifs),
            ("g", None),
            ("g", gifs),
            ("s", stickers),
            ("g", gifs),
            ("e", emoji),
            ("s", stickers),
            ("s", None),
            ("e", emoji),
            ("g", gifs),
            ("g", None),
        ]
        .into_iter()
        .enumerate()
        {
            s.key(&key(k));
            s.draw();
            let (giphy, open) = (giphy.is_some(), s.see(|a| a.composer_picker.map(|p| (p.at(), p == want.unwrap_or(p)))));
            assert!(s.see(|a| a.composer_picker == want), "{at:?}, a GIPHY key: {giphy}, press {i}: {k}: {open:?}");
        }
        // Shut, the keyboard is back in the box it was opened from.
        s.vcx().simulate_input("owl");
        s.draw();
        let (chat, thread) = (s.box_text(), s.thread_text());
        assert_eq!((chat.as_str(), thread.as_str()), if at == paste::Stage::Thread { ("", "hmowl") } else { ("owl", "") });
        s.update(|a, w, cx| a.composer.update(cx, |b, cx| b.set_value("", w, cx)));
    }
}
