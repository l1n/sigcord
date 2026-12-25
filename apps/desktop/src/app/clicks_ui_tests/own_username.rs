//! Our own username (app/own_username.rs): My Profile's copies and code, the
//! status menu's copy, and both following the phone.

use super::*;
use guild_core::own_username::OwnUsername;

impl Sweep {
    fn drawn(&self, selector: &'static str) -> Option<Bounds<Pixels>> {
        self.draw();
        self.vcx().debug_bounds(selector)
    }

    /// Our phone's new username, read here.
    fn phone_says(&self, u: OwnUsername) {
        let you = &self.demo.you;
        self.demo.network.set_own_username(&you.me(), u.clone());
        self.until("the phone's username", |_| you.chat_organisation().username.as_ref() == Some(&u));
    }

    fn copied(&self) -> Option<String> {
        self.cx.update(|cx| cx.read_from_clipboard()).and_then(|i| i.text())
    }
}

#[gpui_kit::test]
fn our_username_is_copied_and_follows_the_phone(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let you = s.demo.you.clone();
    let first = OwnUsername::of_record("moth.27", &[5; 32], &[6; 16]);
    s.phone_says(first.clone());

    // The status menu's one tap.
    s.open(Scene::StatusMenu);
    let row = s.drawn("status-copy-username").expect("Copy Username").center();
    s.vcx().simulate_click(row, Modifiers::default());
    assert_eq!(s.copied().as_deref(), Some("moth.27"));
    assert!(s.drawn("status-copy-username").is_none(), "the menu closed");

    // My Profile: the username, the link, and its code.
    s.open(Scene::General);
    let settings = s.update(|_, w, cx| safety::open_user_settings(cx.entity(), w, cx));
    for _ in 0..4 {
        s.cx.executor().advance_clock(Duration::from_millis(150));
        s.draw();
    }
    assert!(s.drawn("own-username-code").is_some() && s.drawn("own-username-none").is_none());
    for (button, text) in [("own-username-copy-link", first.link.clone().unwrap()), ("own-username-copy", "moth.27".into())] {
        // Perhaps below the fold: scrolled to the middle first.
        let y = s.drawn(button).expect(button).center().y;
        s.vcx().update(|_, cx| {
            let scroll = &settings.read(cx).scroll;
            let at = scroll.offset();
            scroll.set_offset(point(at.x, (at.y - (y - px(WINDOW.1 / 2.))).min(px(0.))));
        });
        let at = s.drawn(button).unwrap().center();
        s.vcx().simulate_click(at, Modifiers::default());
        assert_eq!(s.copied(), Some(text), "{button}");
    }

    // No link, then no username at all: said so, with nothing to copy.
    s.phone_says(OwnUsername { name: "owl.31".into(), link: None });
    assert!(s.drawn("own-username-code").is_none());
    assert!(s.drawn("own-username-copy").is_some() && s.drawn("own-username-copy-link").is_none());
    s.phone_says(OwnUsername::default());
    assert!(s.drawn("own-username-none").is_some());
    assert!(s.drawn("own-username-copy").is_none());
    assert_eq!(you.own_username().none, Some("No username yet"));
    s.open(Scene::StatusMenu);
    assert!(s.drawn("status-copy-username").is_none());
}
