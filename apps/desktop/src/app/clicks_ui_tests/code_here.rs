//! A link code from our own phone, over the app (app/code_here.rs;
//! docs/design/linking.md, A computer shows the code). Which codes are told
//! of at all is core's (tests/stages.rs, a_link_code_of_our_own_…).

use super::*;
use guild_core::entry::arrived;
use guild_core::Change;

const CODE: &str = "sgnl://linkdevice?uuid=made-up&pub_key=BmadeupBmadeupBmadeupBmadeupBmadeup";

impl Sweep {
    /// Core tells of a code, good for `ms` more.
    fn code_came(&self, ms: u64) {
        let until = guild_core::ids::now_ms() + ms;
        self.update(|a, _, cx| a.on_changes(vec![Change::LinkCode { url: CODE.into(), until }], cx));
        self.draw();
    }
}

#[gpui_kit::test]
fn a_code_from_the_phone_is_over_everything(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.update(|a, w, cx| a.composer.update(cx, |c, cx| c.focus(w, cx)));
    s.vcx().simulate_input("half a th");
    s.code_came(60_000);

    // Large enough for a camera across the desk, whole, with its steps and
    // the line for who didn't ask for it.
    let code = s.vcx().debug_bounds("link-code").expect("the code");
    assert!(code.size.width >= px(200.) && code.top() >= px(BAR) && code.bottom() <= px(WINDOW.1), "{code:?}");
    assert!(s.shows("code-careful"));
    s.vcx().simulate_accessibility_activation();
    s.draw();
    let heard = s.vcx().update(|w, _| w.debug_a11y_tree_json()).expect("the tree");
    let a = arrived();
    for its in [&a.title, &a.careful, &a.close, &a.steps[0].aloud] {
        let its = serde_json::to_string(its).unwrap();
        assert!(heard.contains(its.trim_matches('"')), "{its} isn't read out: {heard}");
    }

    // Nothing under it hears a key or a click, and Tab stays in it.
    s.vcx().simulate_input("x");
    s.vcx().simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-k" } else { "ctrl-k" });
    s.draw();
    assert!(!s.see(|a| a.nav.switcher.is_some()));
    for _ in 0..3 {
        s.key("tab");
        assert!(s.vcx().update(|w, _| w.context_stack().iter().any(|c| c.contains(crate::popup::CONTEXT))));
    }
    s.vcx().simulate_click(point(px(600.), px(BAR + 20.)), Modifiers::default());
    s.draw();
    assert!(s.shows("code-here"));
    assert_eq!(s.typed(), "half a th");

    // Closed, the message goes on where it was.
    s.press("code-close");
    assert!(!s.shows("code-here"));
    s.vcx().simulate_input("ought");
    s.draw();
    assert_eq!(s.typed(), "half a thought");

    // And by the keyboard; a later code takes the last one's place.
    s.code_came(60_000);
    s.code_came(70_000);
    s.key("escape");
    assert!(!s.shows("code-here"));
}

/// Zoomed in, or in the smallest window: the code whole and in reach of a
/// camera, then its words, by the wheel, down to Close.
#[gpui_kit::test]
fn the_smallest_window_shows_the_whole_code(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let least = crate::zoom::LEAST;
    s.vcx().simulate_resize(least);
    s.code_came(60_000);
    let at = |s: &Sweep, what| s.vcx().debug_bounds(what).unwrap_or_else(|| panic!("no {what}"));
    let within = |b: Bounds<Pixels>| b.left() >= px(0.) && b.right() <= least.width && b.top() >= px(BAR) && b.bottom() <= least.height;
    assert!(within(at(&s, "link-code")), "{:?}", at(&s, "link-code"));
    assert!(within(at(&s, "code-careful")), "seen before it's scanned: {:?}", at(&s, "code-careful"));
    s.vcx().simulate_event(ScrollEvent { position: at(&s, "link-code").center(), delta: ScrollDelta::Pixels(point(px(0.), px(-2000.))), ..Default::default() });
    s.draw();
    assert!(within(at(&s, "code-close")), "{:?}", at(&s, "code-close"));
    s.press("code-close");
    assert!(!s.shows("code-here"));
}

#[gpui_kit::test]
fn a_code_goes_by_itself_when_its_over(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.update(|a, w, cx| a.composer.update(cx, |c, cx| c.focus(w, cx)));
    s.code_came(1_500);
    assert!(s.shows("code-here"));
    s.until("the code is over", |a| a.code_here.is_none());
    assert!(!s.shows("code-here"));
    s.vcx().simulate_input("back");
    s.draw();
    assert_eq!(s.typed(), "back", "the keyboard is the message's again");
}

/// Behind another app, a notification says it's here, once, and the window
/// stays where it is: a window that jumps forward takes the next key of
/// whatever they were typing.
#[gpui_kit::test]
fn the_window_stays_behind(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.vcx().update(|_, cx| cx.set_app_identity("org.signalguilds.desktop", "sigcord"));
    s.update(|a, _, _| a.system_notify = true);
    let ours = |s: &Sweep| s.vcx().delivered_system_notifications().into_iter().filter(|n| &*n.tag == "sigcord-code").map(|n| n.body.to_string()).collect::<Vec<_>>();
    s.front(true);
    s.code_came(60_000);
    assert!(ours(&s).is_empty(), "they're looking at it");
    s.press("code-close");

    s.front(false);
    s.code_came(60_000);
    assert_eq!(ours(&s), [arrived().notice]);
    assert!(!s.see(|a| a.window_active), "brought forward");
    assert!(s.shows("code-here"), "there when they come");
    s.press("code-close");
    let down = s.vcx().dismissed_system_notifications();
    assert!(down.iter().any(|t| &**t == "sigcord-code"), "{down:?}");
}
