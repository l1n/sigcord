//! Buzz and Share Location in a person's menu and on their card, "Share
//! with someone…" on the map, and many groups in common.

use super::*;
use guild_core::friend_map::{Share, ShareMode};
use guild_core::lang;
use guild_core::Backend as _;

const BUZZ: &str = "menu-item-Buzz";
const SHARE: &str = "menu-item-Share Location…";

impl Sweep {
    fn aci(&self, name: &str) -> Aci {
        self.runtime.block_on(self.demo.you.contacts()).into_iter().find(|p| p.name == name).unwrap().aci
    }

    fn sees(&self, selector: &'static str) -> bool {
        self.draw();
        self.vcx().debug_bounds(selector).is_some()
    }

    /// Waits for it, brings it into sight if it's further down the map's
    /// panel, then clicks its middle.
    pub(super) fn press(&self, selector: &'static str) {
        let start = Instant::now();
        while !self.sees(selector) {
            assert!(start.elapsed() < crate::test_wait::WAIT, "no {selector} on screen");
            self.cx.executor().advance_clock(Duration::from_millis(50));
            std::thread::sleep(Duration::from_millis(10));
        }
        let at = self.vcx().debug_bounds(selector).unwrap().center();
        let below = self.vcx().debug_bounds("map-panel").filter(|p| at.x > p.left() && at.x < p.right()).map(|p| at.y - p.center().y);
        if let Some(by) = below.filter(|by| *by > px(0.)) {
            let position = self.vcx().debug_bounds("map-panel").unwrap().center();
            self.vcx().simulate_event(ScrollEvent { position, delta: ScrollDelta::Pixels(point(px(0.), -by)), ..Default::default() });
            self.draw();
        }
        let at = self.vcx().debug_bounds(selector).unwrap().center();
        self.vcx().simulate_click(at, Modifiers::default());
        self.draw();
    }

    fn gone(&self, selector: &'static str) {
        let start = Instant::now();
        while self.sees(selector) {
            assert!(start.elapsed() < crate::test_wait::WAIT, "{selector} is still on screen");
            self.cx.executor().advance_clock(Duration::from_millis(50));
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn menu_of(&self, who: &Aci) {
        self.update(|a, _, cx| a.open_member_menu(who.0.clone(), false, point(px(400.), px(200.)), cx));
        self.draw();
    }

    /// `n` plain groups with Ada, each known to us.
    fn groups_with_ada(&self, n: usize) -> Aci {
        let ada = self.demo.bots[0].me();
        for i in 0..n {
            self.runtime.block_on(self.demo.vanilla.create_group(&format!("Group {i:03}"), "", &[self.demo.you.me(), ada.clone()])).unwrap();
        }
        let start = Instant::now();
        while self.demo.you.groups_in_common(&ada).groups.len() < n + 1 {
            assert!(start.elapsed() < crate::test_wait::WAIT, "the groups");
            std::thread::sleep(Duration::from_millis(10));
        }
        ada
    }
}

#[gpui_kit::test]
fn a_persons_menu_buzzes_and_shares(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let you = s.demo.you.clone();
    let ada = s.aci("Ada");
    s.runtime.block_on(you.map_share(&ada, Share::default())).unwrap();
    s.menu_of(&ada);
    assert!(s.sees(BUZZ) && s.sees(SHARE));
    s.press(BUZZ);
    s.until("it says so", |a| a.notice.as_ref().is_some_and(|(t, at)| t == "Buzzed Ada" && a.notice_good == Some(*at)));
    // Again at once: core's own words for its limit.
    s.menu_of(&ada);
    s.press(BUZZ);
    s.until("the limit", |a| a.notice.as_ref().is_some_and(|(t, at)| t.contains("before buzzing again") && a.notice_good != Some(*at)));

    // Share Location: the map's editor for her, and nothing shared by it.
    s.menu_of(&ada);
    s.press(SHARE);
    s.press("map-share-Ada");
    assert!(you.map_view().shares.iter().all(|x| x.aci != ada || !x.on));

    // The same two on her card.
    s.open(Scene::General);
    s.update(|a, _, cx| a.show_user(ada.0.clone(), point(px(400.), px(200.)), cx));
    assert!(s.sees("person-buzz") && s.sees("person-share-location"));
}

/// In a longer language: "Sharing Location: Precise…" takes a second line in
/// the member panel, which it ran out of, and a saved place's buttons go
/// under its name on the map.
#[gpui_kit::test]
fn long_words_stay_in_their_panels(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let ada = s.aci("Ada");
    s.runtime.block_on(s.demo.you.map_share(&ada, Share { mode: Some(ShareMode::Precise), ..Default::default() })).unwrap();
    let at = |s: &Sweep, selector: &'static str| {
        assert!(s.sees(selector), "{selector} is drawn");
        s.vcx().debug_bounds(selector).unwrap()
    };
    let inside = |s: &Sweep, selector: &'static str, whole: &'static str| {
        let (a, b) = (at(s, selector), at(s, whole));
        assert!(a.left() >= b.left() && a.right() <= b.right() && a.bottom() <= b.bottom(), "{selector} {a:?} in {whole} {b:?}");
    };
    lang::with(lang::MADE_UP, || {
        s.update(|a, _, cx| {
            a.selected_member = Some(ada.0.clone());
            cx.notify();
        });
        let (buzz, share) = (at(&s, "person-buzz-words"), at(&s, "person-share-location-words"));
        assert!(share.size.height > buzz.size.height * 1.5, "on two lines: {share:?}, {buzz:?}");
        inside(&s, "person-share-location-words", "person-share-location");
        inside(&s, "person-share-location", "member-list");
        let app = s.app();
        s.vcx().update(|w, cx| crate::friend_map::open(app, w, cx).update(cx, |m, cx| m.debug_tab(crate::friend_map::Tab::Places, false, cx)));
        for (does, place) in [("map-place-does-0", "map-place-0"), ("map-place-does-1", "map-place-1")] {
            inside(&s, does, place);
            inside(&s, place, "map-panel");
        }
    });
}

/// The map's off: Share Location leads to turning it on, and turns nothing
/// on by itself. Buzz isn't offered.
#[gpui_kit::test]
fn sharing_with_the_map_off_asks_first(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let you = s.demo.you.clone();
    let ada = s.aci("Ada");
    s.runtime.block_on(you.map_enable(false));
    s.menu_of(&ada);
    assert!(!s.sees(BUZZ));
    s.press(SHARE);
    assert!(!s.sees("map-share-someone") && !s.sees("map-share-Ada"));
    assert!(!you.map_view().enabled);
}

/// "Share with someone…": the search, then the editor, then a mode. Only
/// those we share with are listed.
#[gpui_kit::test]
fn someone_new_is_picked_from_a_search(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    for i in 0..60 {
        let sam = s.demo.network.account(&format!("Sam {i:02}"));
        s.demo.network.set_number(&sam, &format!("+1 555 010 1{i:03}"));
    }
    s.open(Scene::General);
    let you = s.demo.you.clone();
    s.until("their numbers", |a| a.client.map_pick("sam").len() == 60);
    let app = s.app();
    let map = s.vcx().update(|window, cx| crate::friend_map::open(app, window, cx));
    let picking = |s: &Sweep| s.cx.read(|cx| map.read(cx).debug_picking());
    s.press("map-sharing");
    assert!(!s.sees("map-share-Sam 07"), "not listed: nothing is shared with them");
    s.press("map-share-someone");
    assert!(picking(&s).0.len() > 60);
    s.vcx().update(|window, cx| map.update(cx, |m, cx| m.debug_find("sam 07", window, cx)));
    let found = picking(&s).0;
    assert_eq!((found.len(), found[0].line.as_deref()), (1, Some("+1 555 010 1007")));
    s.press("map-pick-0");
    assert_eq!(picking(&s), (vec![], Some(found[0].aci.clone())));
    assert!(s.sees("map-share-Sam 07"));
    assert!(you.map_view().shares.iter().all(|x| x.aci != found[0].aci), "nothing until a mode is chosen");
}

/// A card shows a few, and the rest are a click and a search away.
#[gpui_kit::test]
fn a_hundred_groups_in_common(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    let ada = s.groups_with_ada(100);
    s.open(Scene::General);
    s.update(|a, _, cx| a.show_user(ada.0.clone(), point(px(400.), px(100.)), cx));
    assert!(s.sees("in-common-server-0") && s.sees("in-common-group-2") && !s.sees("in-common-group-3"));
    s.press("in-common-show-all");
    assert!(s.sees("in-common-all") && s.sees("in-common-group-3"));
    s.update(|a, _, _| assert!(a.user_card.is_none()));
    // An entry opens it, and closes the list.
    s.press("in-common-group-0");
    s.until("the group", |a| a.selected_server == HOME);
    s.gone("in-common-all");
}

#[gpui_kit::test]
fn a_few_in_common_have_no_show_all(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let ada = s.aci("Ada");
    s.update(|a, _, cx| a.show_user(ada.0.clone(), point(px(400.), px(100.)), cx));
    assert!(s.sees("in-common-group-0") && !s.sees("in-common-show-all"));
}
