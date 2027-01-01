//! The smallest window there is, which is also what a bigger one zoomed in
//! has to lay out in (docs/design/zoom.md, A narrow window): in every place
//! the screen reader's test opens, all there is to press is in the window,
//! or a wheel brings it there.

use super::screen_reader::{settle, settle_open, Stop, FURTHER, PLACES};
use super::*;
use core::prelude::v1::test;
use std::collections::HashSet;

/// How far `s` is from being all in the window, across and down; none for
/// what isn't pressed, or is itself bigger than the window.
fn out_by(s: &Stop, scale: f32) -> Option<(f32, f32)> {
    // (A panel is a group that takes clicks only to keep them.)
    let used = (s.pressed() && s.role != "Group") || matches!(s.role.as_str(), "Slider" | "Switch" | "CheckBox" | "TextInput" | "MultilineTextInput");
    let [left, top, right, bottom] = s.at.filter(|_| used)?.map(|l| l / scale);
    let (w, h) = (f32::from(crate::zoom::LEAST.width), f32::from(crate::zoom::LEAST.height));
    // (A few pixels of a control's own margin may be out.)
    let by = |from: f32, to: f32, room: f32| if to - from > room { 0. } else if from < -4. { from } else if to > room + 4. { to - room } else { 0. };
    (right > left && bottom > top).then(|| (by(left, right, w), by(top, bottom, h)))
}

/// What can't be brought into the window there, but for what was there
/// `before` it opened: that's behind it now.
fn unreachable(s: &Sweep, place: &str, before: &HashSet<String>) -> Vec<String> {
    let scale = s.vcx().update(|w, _| w.scale_factor());
    let look = |missing: &mut Vec<Stop>| {
        let now = s.stops();
        let inside: HashSet<String> = now.iter().filter(|x| out_by(x, scale) == Some((0., 0.))).map(|x| x.key.clone()).collect();
        missing.retain(|m| !inside.contains(&m.key));
        now
    };
    let mut missing: Vec<Stop> = s.stops().into_iter().filter(|x| !before.contains(&name(x)) && out_by(x, scale).is_some_and(|by| by != (0., 0.))).collect();
    let mut bad = vec![];
    let (w, h) = (f32::from(crate::zoom::LEAST.width), f32::from(crate::zoom::LEAST.height));
    // The last first: on the way to it the others come by.
    while let Some(m) = missing.pop() {
        missing.push(m.clone());
        'places: for down in [0.5, 0.8, 0.3, 0.65] {
            for _ in 0..60 {
                let now = look(&mut missing);
                if !missing.iter().any(|x| x.key == m.key) {
                    break 'places;
                }
                let find = |now: &[Stop]| now.iter().find(|x| x.key == m.key).and_then(|x| Some((x.at?, out_by(x, scale)?)));
                let far = |by: (f32, f32)| by.0.abs() + by.1.abs();
                let Some((at, by)) = find(&now) else { break };
                let position = point(px(((at[0] + at[2]) / 2. / scale).clamp(8., w - 8.)), px(h * down));
                let delta = point(px(-by.0.clamp(-w / 2., w / 2.)), px(-by.1.clamp(-h / 2., h / 2.)));
                s.vcx().simulate_event(MouseMoveEvent { position, pressed_button: None, modifiers: Modifiers::default() });
                s.vcx().simulate_event(ScrollEvent { position, delta: ScrollDelta::Pixels(delta), ..Default::default() });
                s.draw();
                if find(&look(&mut missing)).is_none_or(|(_, then)| far(then) > far(by) - 1.) {
                    break;
                }
            }
        }
        if let Some(ix) = missing.iter().position(|x| x.key == m.key) {
            let m = missing.remove(ix);
            if bad.len() == 12 {
                bad.push(format!("{place}: and more like these"));
                break;
            }
            let last = s.stops().into_iter().find(|x| x.key == m.key).and_then(|x| x.at);
            bad.push(format!("{place}: {} {} {:?} at {:?}, then {:?}, drawn at {}", m.role, m.id, m.says, m.at.map(|a| a.map(|l| l / scale)), last.map(|a| a.map(|l| l / scale)), m.from));
        }
    }
    bad
}

/// All that's there to press, by names that are the same in another window.
fn keys(s: &Sweep) -> HashSet<String> {
    s.stops().iter().map(name).collect()
}

fn name(s: &Stop) -> String {
    // (Numbered as they're drawn, so by what came before them.)
    let id = if s.id.contains("emoji-open") { "emoji-open" } else { s.id.as_str() };
    format!("{id} {} {}", s.says, s.from)
}

/// Places that are the window itself: nothing's behind them.
const WHOLE: [&str; 5] = ["The main window", "A member's panel", "A voice channel's call", "A 1:1 call", "A plain group"];

/// What was just opened there, once it is.
fn open(s: &Sweep, place: &str, before: &HashSet<String>, bad: &mut Vec<String>) {
    if !settle_open(s, |x| !before.contains(&name(x))) {
        bad.push(format!("{place} didn't open"));
    }
    bad.extend(unreachable(s, place, before));
}

fn walk(cx: &mut TestAppContext, part: usize) {
    let mut s = Sweep::new(cx);
    s.cx.update(|cx| crate::zoom::init(None, cx));
    let mut bad = vec![];
    let small = |s: &mut Sweep, scene: Scene| {
        s.open(scene);
        // In the channels' own place: they take turns with the chat.
        s.vcx().simulate_resize(crate::zoom::LEAST);
        if matches!(scene, Scene::ServerMenu | Scene::StatusMenu) {
            s.update(|a, _, cx| a.show_channels(true, cx));
        }
        s.draw();
    };
    for (place, scene, set) in PLACES.iter().skip(part).step_by(4) {
        doing(format!("reaching {place}"));
        // The chat it opens over, or the channels in its place.
        let mut before = HashSet::new();
        if !WHOLE.contains(place) {
            small(&mut s, if matches!(scene, Scene::PlainGroupMenu | Scene::GroupSettings | Scene::AddPeople) { Scene::PlainGroup } else { Scene::General });
            before.extend(keys(&s));
            if matches!(scene, Scene::ServerMenu | Scene::StatusMenu) {
                s.update(|a, _, cx| a.show_channels(true, cx));
                before.extend(keys(&s));
            }
        }
        small(&mut s, *scene);
        if !WHOLE.contains(place) && matches!(scene, Scene::DmCall) {
            before.extend(keys(&s));
        }
        s.update(|a, w, cx| set(a, w, cx));
        open(&s, place, &before, &mut bad);
    }
    if part == 1 {
        let server = s.demo.server.clone();
        s.runtime.block_on(guild_core::demo::sticker_chat(&s.demo.you, &s.demo.bots[0], &server, "memes", 2)).unwrap();
        s.runtime.block_on(s.demo.you.create_server("Owl Hill", Some("🦉"))).unwrap();
        s.until("a second server", |a| a.servers.len() > 2);
        for (place, go, set) in FURTHER {
            doing(format!("reaching {place}"));
            small(&mut s, Scene::General);
            let chat = keys(&s);
            s.update(|a, w, cx| go(a, w, cx));
            settle(&s);
            let before = if place.ends_with("rail") { chat } else { keys(&s) };
            s.update(|a, w, cx| set(a, w, cx));
            open(&s, place, &before, &mut bad);
        }
    }
    if part == 0 {
        for tab in crate::settings::TABS {
            doing(format!("reaching a server's {tab:?} settings"));
            small(&mut s, Scene::General);
            let before = keys(&s);
            s.update(|a, w, cx| crate::settings::open(cx.entity(), a, Some(tab), w, cx));
            open(&s, &format!("A server's settings, {tab:?}"), &before, &mut bad);
        }
    }
    doing(String::new());
    assert!(bad.is_empty(), "out of reach in the smallest window:\n{}", bad.join("\n"));
}

#[gpui_kit::test]
fn everything_is_in_reach_in_the_smallest_window(cx: &mut TestAppContext) {
    walk(cx, 0);
}

#[gpui_kit::test]
fn everything_is_in_reach_in_the_smallest_window_2(cx: &mut TestAppContext) {
    walk(cx, 1);
}

#[gpui_kit::test]
fn everything_is_in_reach_in_the_smallest_window_3(cx: &mut TestAppContext) {
    walk(cx, 2);
}

#[gpui_kit::test]
fn everything_is_in_reach_in_the_smallest_window_4(cx: &mut TestAppContext) {
    walk(cx, 3);
}

/// The channels, the panels beside the chat and the members, in theirs.
#[gpui_kit::test]
fn what_takes_the_chats_place_is_in_reach_too(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.cx.update(|cx| crate::zoom::init(None, cx));
    s.open(Scene::General);
    s.vcx().simulate_resize(crate::zoom::LEAST);
    let chat = keys(&s);
    s.update(|a, _, cx| a.show_channels(true, cx));
    let mut bad = unreachable(&s, "The channels", &chat);
    s.update(|a, _, cx| {
        a.show_channels(false, cx);
        a.toggle_members(cx)
    });
    bad.extend(unreachable(&s, "The members", &chat));
    assert!(bad.is_empty(), "out of reach in the smallest window:\n{}", bad.join("\n"));
}
