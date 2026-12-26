//! The friend map's Buzz for someone who doesn't share back: they've no
//! card to have it on, so it's beside their name in "You share with"
//! (docs/design/friend-map.md, Rates). A buzz that didn't send says so.

use super::*;
use guild_core::friend_map::{Share, ShareMode};

impl Sweep {
    fn bounds_of(&self, selector: &'static str) -> Option<Bounds<Pixels>> {
        self.draw();
        self.vcx().debug_bounds(selector)
    }
}

#[gpui_kit::test]
fn someone_who_doesnt_share_back_can_be_buzzed(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    // Everyone in the demo shares with us: someone who doesn't.
    s.demo.network.account("Sam");
    s.open(Scene::General);
    let you = s.demo.you.clone();
    let sam = s.runtime.block_on(you.contacts()).into_iter().find(|p| p.name == "Sam").unwrap().aci;
    s.runtime.block_on(you.map_share(&sam, Share { mode: Some(ShareMode::Ghost), ..Default::default() })).unwrap();
    let app = s.app();
    let map = s.vcx().update(|window, cx| crate::friend_map::open(app, window, cx));
    s.press("map-sharing");
    let said = |s: &Sweep| s.cx.read(|cx| map.read(cx).debug_said());
    // For a timeout: a press that never reached it, one core refused, and an
    // answer that was replaced all look alike from the wait alone.
    let seen = |s: &Sweep| {
        let ((answer, panel), (pressed, moment)) = s.cx.read(|cx| (map.read(cx).debug_said(), map.read(cx).debug_buzzes()));
        format!("(answer {answer:?}, panel {panel:?}, moment {moment:?}, Buzz pressed {pressed} time(s), its button at {:?})", s.bounds_of("map-buzz-Sam"))
    };

    // It says so when it didn't go, and the next may follow at once.
    s.demo.network.set_payloads_fail(&you.me(), true);
    s.press("map-buzz-Sam");
    s.until_or("the failure", |_| said(&s) == (None, Some("Couldn't buzz Sam. Check your connection and try again.".into())), || seen(&s));
    s.demo.network.set_payloads_fail(&you.me(), false);
    s.press("map-buzz-Sam");
    s.until_or("it went", |_| said(&s) == (Some("Buzzed Sam".into()), None), || seen(&s));
    // Ada and Linus share back: theirs is on their cards.
    assert!(s.bounds_of("map-buzz-Ada").is_none() && s.bounds_of("map-buzz-Linus").is_none());
    // The row under the button, which opens the share's settings, stayed shut.
    assert!(!s.cx.read(|cx| map.read(cx).debug_sharing().0));

    // Whether our location gets to them, under their name.
    assert!(s.bounds_of("map-share-went").is_some());

    // Not the source of our location: still there.
    s.runtime.block_on(you.map_set_source(false));
    s.until("the other device's", |_| s.cx.read(|cx| !map.read(cx).debug_sharing().1));
    assert!(s.bounds_of("map-buzz-Sam").is_some());
}
