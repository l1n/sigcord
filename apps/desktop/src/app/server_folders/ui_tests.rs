//! The rail's folders on the demo, in a headless window: one server
//! dropped on another makes a folder, its tile opens and closes it, what's
//! dragged goes where the mark says, and the menus do it all without a
//! drag.

use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;

struct World {
    _runtime: tokio::runtime::Runtime,
    _demo: guild_core::demo::Demo,
    app: Entity<GuildApp>,
}

/// The app as the demo's you, with three more servers of ours.
fn open(cx: &mut TestAppContext) -> (World, &mut VisualTestContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    // Enter leaves a dialog be, as in the app: else it closes the one on top.
    cx.update(crate::forms::init);
    cx.update(|cx| crate::appearance::init(None, cx));
    notify::disable_system_notifications();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build().unwrap();
    let demo = runtime.block_on(guild_core::demo::start(None, false)).unwrap();
    let client = demo.you.clone();
    runtime.block_on(async {
        for n in ["Zebras 1", "Zebras 2", "Zebras 3"] {
            client.create_server(n, None).await.unwrap();
        }
    });
    let rt = crate::bridge::Rt::new(runtime.handle().clone());
    let mut app = None;
    let window = cx.open_window(size(px(1320.), px(840.)), |window, cx| {
        let view = cx.new(|cx| GuildApp::new(client, rt, CallSetup::default(), window, cx));
        app = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    let w = World { _runtime: runtime, _demo: demo, app: app.unwrap() };
    draw(cx);
    assert!(rail(&w, cx).ends_with("Zebras 1, Zebras 2, Zebras 3"), "{}", rail(&w, cx));
    (w, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

/// "Ants, [Bees, Cats]".
fn rail(w: &World, cx: &mut VisualTestContext) -> String {
    let app = w.app.clone();
    cx.update(|_, cx| {
        let a = app.read(cx);
        let name = |id: &String| a.servers.iter().find(|s| s.id == *id).map(|s| s.name.clone()).unwrap_or_default();
        let row = |r: &RailItem| match r {
            RailItem::Server { id } => name(id),
            RailItem::Folder(f) => format!("[{}]", f.servers.iter().map(name).collect::<Vec<_>>().join(", ")),
        };
        a.rail.items.iter().map(row).collect::<Vec<_>>().join(", ")
    })
}

fn bounds(cx: &mut VisualTestContext, selector: &str) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(Box::leak(selector.to_string().into_boxed_str()))
}

fn at(cx: &mut VisualTestContext, selector: &str) -> Point<Pixels> {
    bounds(cx, selector).unwrap_or_else(|| panic!("{selector} is drawn")).center()
}

fn press(cx: &mut VisualTestContext, at: Point<Pixels>, button: MouseButton) {
    cx.simulate_event(MouseMoveEvent { position: at, modifiers: Modifiers::default(), pressed_button: None });
    cx.simulate_event(MouseDownEvent { position: at, modifiers: Modifiers::default(), button, click_count: 1, first_mouse: false });
    cx.simulate_event(MouseUpEvent { position: at, modifiers: Modifiers::default(), button, click_count: 1 });
    draw(cx);
}

fn click(cx: &mut VisualTestContext, selector: &str) {
    let p = at(cx, selector);
    press(cx, p, MouseButton::Left);
}

/// Drag `what` to `dy` from the middle of `on`; `shows` is marked there
/// before it's let go, or nothing is.
fn drag(cx: &mut VisualTestContext, what: &str, on: &str, dy: f32, shows: Option<&str>) {
    let (from, to) = (at(cx, what), at(cx, on) + point(px(0.), px(dy)));
    let m = Modifiers::default();
    cx.simulate_event(MouseMoveEvent { position: from, modifiers: m, pressed_button: None });
    cx.simulate_event(MouseDownEvent { position: from, modifiers: m, button: MouseButton::Left, click_count: 1, first_mouse: false });
    for p in [from + point(px(6.), px(6.)), to - point(px(0.), px(1.)), to] {
        cx.simulate_event(MouseMoveEvent { position: p, modifiers: m, pressed_button: Some(MouseButton::Left) });
        draw(cx);
    }
    for mark in ["drop-before", "drop-after", "drop-on"] {
        assert_eq!(bounds(cx, mark).is_some(), shows == Some(mark), "{mark}, {what} over {on}");
    }
    cx.simulate_event(MouseUpEvent { position: to, modifiers: m, button: MouseButton::Left, click_count: 1 });
    draw(cx);
    assert!(["drop-before", "drop-after", "drop-on"].iter().all(|m| bounds(cx, m).is_none()), "nothing's marked after");
}

const ONE: &str = "rail-server-Zebras 1";
const TWO: &str = "rail-server-Zebras 2";
const THREE: &str = "rail-server-Zebras 3";

#[gpui_kit::test]
fn dropped_on_another_makes_a_folder(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let selected = |w: &World, cx: &mut VisualTestContext| cx.update(|_, cx| w.app.read(cx).selected_server.clone());
    let before = selected(&w, cx);
    drag(cx, THREE, ONE, 0., Some("drop-on"));
    assert!(rail(&w, cx).ends_with("[Zebras 1, Zebras 3], Zebras 2"), "{}", rail(&w, cx));
    assert_eq!(selected(&w, cx), before, "a drag doesn't open it");
    let folder = "rail-folder-Zebras 1, Zebras 3";
    assert!(bounds(cx, folder).is_some() && bounds(cx, ONE).is_none(), "closed: small icons only");

    click(cx, folder);
    assert!(bounds(cx, ONE).is_some() && bounds(cx, THREE).is_some(), "open");
    // Above the first in it.
    drag(cx, TWO, ONE, -12., Some("drop-before"));
    assert!(rail(&w, cx).ends_with("[Zebras 2, Zebras 1, Zebras 3]"), "{}", rail(&w, cx));
    // Under them all, the last on the rail: out. Low on its tile: in again.
    drag(cx, ONE, "rail-end-Zebras 2, Zebras 1, Zebras 3", 0., Some("drop-after"));
    assert!(rail(&w, cx).ends_with("[Zebras 2, Zebras 3], Zebras 1"), "{}", rail(&w, cx));
    drag(cx, ONE, "rail-folder-Zebras 2, Zebras 3", 22., Some("drop-on"));
    assert!(rail(&w, cx).ends_with("[Zebras 2, Zebras 3, Zebras 1]"), "{}", rail(&w, cx));
    // Out again, above the folder: the last one takes the folder along.
    for z in [ONE, THREE, TWO] {
        let title = cx.update(|_, cx| w.app.read(cx).rail.items.iter().find_map(|r| match r { RailItem::Folder(f) => Some(f.title.clone()), _ => None }));
        drag(cx, z, &format!("rail-folder-{}", title.expect("still a folder")), -22., Some("drop-before"));
    }
    assert!(!rail(&w, cx).contains('['), "{}", rail(&w, cx));
}

#[gpui_kit::test]
fn a_folder_goes_beside_never_into_another(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    drag(cx, THREE, TWO, 0., Some("drop-on"));
    let folder = "rail-folder-Zebras 2, Zebras 3";
    drag(cx, folder, ONE, -4., Some("drop-before"));
    assert!(rail(&w, cx).ends_with("[Zebras 2, Zebras 3], Zebras 1"), "{}", rail(&w, cx));
    click(cx, folder);
    drag(cx, folder, THREE, 0., None);
    drag(cx, folder, "rail-end-Zebras 2, Zebras 3", 0., None);
    assert!(rail(&w, cx).ends_with("[Zebras 2, Zebras 3], Zebras 1"), "{}", rail(&w, cx));
}

#[gpui_kit::test]
fn the_menus_do_it_all_without_a_drag(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    // Into a folder of its own, from its own menu.
    let p = at(cx, TWO);
    press(cx, p, MouseButton::Right);
    click(cx, "menu-item-Add to Folder");
    click(cx, "menu-item-New Folder");
    assert!(rail(&w, cx).ends_with("Zebras 1, [Zebras 2], Zebras 3"), "{}", rail(&w, cx));
    let p = at(cx, THREE);
    press(cx, p, MouseButton::Right);
    click(cx, "menu-item-Add to Folder");
    click(cx, "menu-item-Zebras 2");
    assert!(rail(&w, cx).ends_with("Zebras 1, [Zebras 2, Zebras 3]"), "{}", rail(&w, cx));

    // The folder's: its name and colour, its place, and taking it apart.
    let p = at(cx, "rail-folder-Zebras 2, Zebras 3");
    press(cx, p, MouseButton::Right);
    click(cx, "menu-item-Folder Settings");
    cx.simulate_input("Stripes");
    draw(cx);
    click(cx, "folder-color-3066993");
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert!(!cx.update(|window, cx| window.has_active_dialog(cx)), "Enter saves it");
    let app = w.app.clone();
    let folder = cx.update(|_, cx| app.read(cx).rail.items.iter().find_map(|r| match r { RailItem::Folder(f) => Some(f.clone()), _ => None })).unwrap();
    assert_eq!((folder.title.as_str(), folder.color), ("Stripes", 3066993));
    let p = at(cx, "rail-folder-Stripes");
    press(cx, p, MouseButton::Right);
    click(cx, "menu-item-Move Up");
    assert!(rail(&w, cx).ends_with("[Zebras 2, Zebras 3], Zebras 1"), "{}", rail(&w, cx));
    let p = at(cx, "rail-folder-Stripes");
    press(cx, p, MouseButton::Right);
    click(cx, "menu-item-Remove Folder");
    assert!(rail(&w, cx).ends_with("Zebras 2, Zebras 3, Zebras 1"), "{}", rail(&w, cx));
}
