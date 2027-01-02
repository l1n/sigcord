//! Stories and the friend map in another language (the made-up one, whose
//! phrases from core are in brackets): on each of their pages, all that's
//! written or read out is core's words, but for names, what people wrote
//! and a key's name.

use super::screen_reader::{settle, settle_open};
use super::zoom::sweep;
use super::*;
use crate::friend_map::{MapScreen, Tab};
use core::prelude::v1::test;
use guild_core::lang;

/// What's left of `says` without core's phrases (one may have another in
/// it) and `theirs`.
fn bare(says: &str, theirs: &[String]) -> String {
    let (mut deep, mut out) = (0, String::new());
    for c in says.chars() {
        match c {
            '[' => deep += 1,
            ']' => deep -= 1,
            _ if deep == 0 => out.push(c),
            _ => {}
        }
    }
    for t in theirs {
        out = out.replace(t, "");
    }
    out.chars().filter(|c| c.is_alphabetic()).collect()
}

/// What's read on `page`, and wasn't on the one `before` it, that's neither
/// core's nor somebody's.
fn ours(s: &Sweep, page: &str, before: &[String], theirs: &[String], bad: &mut Vec<String>) {
    let mut new = s.stops();
    new.retain(|x| !before.contains(&x.says));
    assert!(new.iter().any(|x| x.says.contains('[')), "{page} says something of ours");
    bad.extend(new.iter().filter(|x| !bare(&x.says, theirs).is_empty()).map(|x| format!("{page}: {} {:?}, drawn at {}", x.role, x.says, x.from)));
}

#[gpui_kit::test]
fn stories_and_the_map_say_cores_words(cx: &mut TestAppContext) {
    let mut s = sweep(cx);
    s.open(Scene::General);
    let you = s.demo.you.clone();
    let mut theirs: Vec<String> = s.runtime.block_on(you.contacts()).into_iter().map(|p| p.name).collect();
    let stories = lang::with(lang::MADE_UP, || you.stories());
    let rows = stories.rows.iter().chain(&stories.hidden);
    theirs.extend(rows.clone().map(|r| r.name.clone()));
    let written = stories.mine.iter().chain(rows.flat_map(|r| &r.stories)).map(|x| x.what.clone());
    theirs.extend(written.filter(|w| !w.is_empty() && !w.contains('[')));
    theirs.extend(you.map_view().places.into_iter().map(|p| p.name));
    // A story's caption, a group one can go to, and whose map it is.
    theirs.extend(["sunrise from the roof", "Book Club", "OpenFreeMap", "OpenMapTiles", "OpenStreetMap contributors"].map(String::from));
    // The longest first: one may be in another.
    theirs.sort_by_key(|t| std::cmp::Reverse(t.len()));
    let mut bad = vec![];
    lang::with(lang::MADE_UP, || {
        for what in ["list", "row:Ada", "compose:hoot", "ask:off", "ask:hide:Ada", "ask:delete", "mine", "views"] {
            s.open(Scene::General);
            let main: Vec<String> = s.stops().into_iter().map(|x| x.says).collect();
            s.update(|a, w, cx| a.debug_stories(what, w, cx));
            assert!(settle_open(&s, |x| !main.contains(&x.says)), "stories' {what} opened");
            ours(&s, what, &main, &theirs, &mut bad);
        }
        s.open(Scene::General);
        let main: Vec<String> = s.stops().into_iter().map(|x| x.says).collect();
        let app = s.app();
        let map: Entity<MapScreen> = s.vcx().update(|w, cx| crate::friend_map::open(app, w, cx));
        for tab in [Tab::Friends, Tab::Sharing, Tab::Places, Tab::Footprint, Tab::Settings, Tab::Explored, Tab::Closest, Tab::Listening, Tab::Favourites, Tab::Gates] {
            s.vcx().update(|_, cx| map.update(cx, |m, cx| m.debug_tab(tab, false, cx)));
            settle(&s);
            ours(&s, &format!("the map's {tab:?}"), &main, &theirs, &mut bad);
        }
    });
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
