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

    /// Press the Buzz beside Linus, once it's there.
    fn buzz_linus(&self) {
        let start = Instant::now();
        let at = loop {
            self.cx.executor().advance_clock(Duration::from_millis(50));
            if let Some(b) = self.bounds_of("map-buzz-Linus") {
                break b.center();
            }
            assert!(start.elapsed() < crate::test_wait::WAIT, "no Buzz beside Linus");
            std::thread::sleep(Duration::from_millis(10));
        };
        self.vcx().simulate_click(at, Modifiers::default());
    }
}

#[gpui_kit::test]
fn someone_who_doesnt_share_back_can_be_buzzed(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let you = s.demo.you.clone();
    let linus = s.runtime.block_on(you.contacts()).into_iter().find(|p| p.name == "Linus").unwrap().aci;
    s.runtime.block_on(you.map_share(&linus, Share { mode: Some(ShareMode::Ghost), ..Default::default() })).unwrap();
    let app = s.app();
    let map = s.vcx().update(|window, cx| crate::friend_map::open(app, window, cx));
    let said = |s: &Sweep| s.cx.read(|cx| map.read(cx).debug_said());

    // It says so when it didn't go, and the next may follow at once.
    s.demo.network.set_payloads_fail(&you.me(), true);
    s.buzz_linus();
    s.until("the failure", |_| said(&s) == (None, Some("Couldn't buzz Linus. Check your connection and try again.".into())));
    s.demo.network.set_payloads_fail(&you.me(), false);
    s.buzz_linus();
    s.until("it went", |_| said(&s) == (Some("Buzzed Linus".into()), None));
    // Ada and Grace share back: theirs is on their cards.
    assert!(s.bounds_of("map-buzz-Ada").is_none() && s.bounds_of("map-buzz-Grace").is_none());
    // The row under the button, which opens the share's settings, stayed shut.
    assert!(!s.cx.read(|cx| map.read(cx).debug_sharing().0));

    // Whether our location gets to them, under their name.
    assert!(s.bounds_of("map-share-went").is_some());

    // Not the source of our location: still there.
    s.runtime.block_on(you.map_set_source(false));
    s.until("the other device's", |_| s.cx.read(|cx| !map.read(cx).debug_sharing().1));
    assert!(s.bounds_of("map-buzz-Linus").is_some());
}
