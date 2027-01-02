//! The handles that make the sidebar, the member list, a thread and what a
//! search found wider or narrower (docs/design/navigation.md, The sidebar's width): dragged,
//! clicked twice and moved by key, in windows with and without room. How far
//! each goes is core's (`pane_width.rs`, and its tests).

use super::screen_reader::Stop;
use super::zoom::sweep;
use super::*;
use core::prelude::v1::test;
use guild_core::lang;
use guild_core::pane_width::Pane;

const RAIL: f32 = 72.;

impl Sweep {
    pub(super) fn handle_at(&self, pane: Pane) -> Bounds<Pixels> {
        self.shown_at(&format!("pane-handle-{}", pane.key())).unwrap_or_else(|| panic!("no handle for {pane:?}"))
    }

    pub(super) fn mouse_down(&self, at: Point<Pixels>, clicks: usize) {
        self.vcx().simulate_event(MouseDownEvent { position: at, modifiers: Modifiers::default(), button: MouseButton::Left, click_count: clicks, first_mouse: false });
        self.draw();
    }

    pub(super) fn mouse_up(&self, at: Point<Pixels>, clicks: usize) {
        self.vcx().simulate_event(MouseUpEvent { position: at, modifiers: Modifiers::default(), button: MouseButton::Left, click_count: clicks });
        self.draw();
    }

    /// `pane`'s handle pulled by `by`, a little at a time, and let go.
    pub(super) fn pull(&self, pane: Pane, by: f32) {
        let from = self.handle_at(pane).center();
        self.mouse_to(from, None);
        self.mouse_down(from, 1);
        for step in 1..=4 {
            self.mouse_to(from + point(px(by * step as f32 / 4.), px(3.)), Some(MouseButton::Left));
        }
        self.mouse_up(from + point(px(by), px(3.)), 1);
    }

    /// How wide the sidebar is, by what's in it: the panel at its foot has 8
    /// at the left, the rest and a button at the right.
    fn sidebar(&self) -> f32 {
        let (panel, chat) = (self.shown_at("user-panel").expect("the sidebar"), self.handle_at(Pane::Channels));
        assert_eq!(f32::from(panel.left()), RAIL + 8.);
        f32::from(chat.right()) - RAIL
    }

    /// What's found for `what`, in its panel.
    fn find(&self, what: &'static str) {
        self.update(|a, w, cx| a.debug_search(what, w, cx));
        self.until("found", |a| a.search.as_ref().is_some_and(|f| !f.loading && !f.hits.is_empty()));
        self.draw();
    }

    fn width_of(&self, selector: &str) -> f32 {
        self.shown_at(selector).unwrap_or_else(|| panic!("no {selector}")).size.width.into()
    }
}

/// A file of its own for what's kept, gone with it.
struct File(PathBuf);

impl File {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("sigcord-panes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        File(dir.join("panes.json"))
    }

    fn says(&self) -> Option<String> {
        std::fs::read_to_string(&self.0).ok()
    }

    /// The app started, with this file.
    fn start(&self, s: &Sweep) {
        s.cx.update(|cx| crate::app::pane_handle::init(Some(self.0.clone()), cx));
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
    }
}

/// The edge goes where the pointer does, the chat gives the room, and only
/// letting go writes it down. Another start has it again, in every server
/// and in Home.
#[gpui_kit::test]
fn the_sidebar_is_dragged_wider_and_stays_so(cx: &mut TestAppContext) {
    let mut s = sweep(cx);
    let kept = File::new("drag");
    kept.start(&s);
    assert_eq!(s.sidebar(), 240., "as it was");
    let (chat, from) = (s.width_of("channel-composer"), s.handle_at(Pane::Channels).center());
    s.mouse_to(from, None);
    s.mouse_down(from, 1);
    for by in [1., 5., 30., 55., 80., -25., 70.] {
        // (The first is no more than a shaking hand.)
        s.mouse_to(from + point(px(by), px(200.)), Some(MouseButton::Left));
        let by = if by == 1. { 0. } else { by };
        assert_eq!((s.sidebar(), s.width_of("channel-composer")), (240. + by, chat - by));
        assert_eq!(kept.says(), None, "nothing's written on the way");
    }
    s.mouse_up(from + point(px(70.), px(200.)), 1);
    assert_eq!(kept.says().as_deref(), Some(r#"{"channels":310,"members":240,"search":420,"thread":440}"#));
    s.mouse_to(from + point(px(120.), px(0.)), None);
    assert_eq!(s.sidebar(), 310., "let go");

    s.update(|a, _, cx| a.select_server(HOME.into(), cx));
    s.draw();
    assert_eq!(s.sidebar(), 310., "Home's too");

    // Started again.
    s.cx.update(|cx| crate::app::pane_handle::init(None, cx));
    s.open(Scene::General);
    assert_eq!(s.sidebar(), 240.);
    kept.start(&s);
    s.open(Scene::General);
    assert_eq!(s.sidebar(), 310.);
}

/// No wider or narrower than it's good for, and the edge is under the
/// pointer again once that's back.
#[gpui_kit::test]
fn a_drag_stops_at_the_limits(cx: &mut TestAppContext) {
    let s = sweep(cx);
    let from = s.handle_at(Pane::Channels).center();
    s.mouse_to(from, None);
    s.mouse_down(from, 1);
    for (by, wide) in [(-30., 210.), (-300., 200.), (-600., 200.), (-20., 220.), (900., 400.), (5000., 400.), (100., 340.)] {
        s.mouse_to(from + point(px(by), px(0.)), Some(MouseButton::Left));
        assert_eq!(s.sidebar(), wide, "at {by}");
    }
    // Let go out of the window, and nobody said so.
    s.mouse_to(from + point(px(20.), px(0.)), None);
    assert_eq!(s.sidebar(), 340.);
    s.mouse_to(from + point(px(50.), px(0.)), Some(MouseButton::Left));
    assert_eq!(s.sidebar(), 340., "a drag of something else");
}

/// Twice on it, and once does nothing.
#[gpui_kit::test]
fn a_double_click_puts_it_back(cx: &mut TestAppContext) {
    let s = sweep(cx);
    let kept = File::new("double");
    kept.start(&s);
    for (pane, by) in [(Pane::Channels, 90.), (Pane::Members, -90.)] {
        s.pull(pane, by);
        let wide = |s: &Sweep| s.see(|a| a.pane_width(pane));
        assert_eq!(wide(&s), pane.usual() + 90.);
        let at = s.handle_at(pane).center();
        s.mouse_to(at, None);
        for clicks in [1, 2] {
            s.mouse_down(at, clicks);
            s.mouse_up(at, clicks);
            assert_eq!(wide(&s), if clicks == 1 { pane.usual() + 90. } else { pane.usual() }, "{clicks}");
        }
        assert_eq!(kept.says().as_deref(), Some(r#"{"channels":240,"members":240,"search":420,"thread":440}"#));
    }
}

/// Where there isn't room for what was picked there's as much as there is:
/// the chat keeps its 440, the member list or a thread what it needs. Given
/// room again, so is the sidebar.
#[gpui_kit::test]
fn a_small_window_only_holds_it_in(cx: &mut TestAppContext) {
    let s = sweep(cx);
    s.pull(Pane::Channels, 300.);
    assert_eq!(s.sidebar(), 400.);
    let to = |wide: f32| {
        s.vcx().simulate_resize(size(px(wide), px(WINDOW.1)));
        s.draw();
    };
    // The members beside it have at least 200.
    for (window, sidebar, members) in [(1152., 400., Some(240.)), (1120., 400., Some(208.)), (1000., 288., Some(200.)), (912., 200., Some(200.)), (911., 399., None), (800., 288., None), (712., 200., None)] {
        to(window);
        assert_eq!((s.sidebar(), s.shown_at("member-list").map(|m| f32::from(m.size.width))), (sidebar, members), "in {window}");
        let chat = window - RAIL - sidebar - members.unwrap_or(0.);
        assert!(chat >= 440., "{chat} in {window}");
        assert_eq!(s.see(|a| a.width_there()), chat);
    }
    // No room beside the chat at all: in its place, and as wide.
    to(711.);
    assert!(s.shown_at("user-panel").is_none() && s.shown_at("pane-handle-channels").is_none());
    s.update(|a, _, cx| a.show_channels(true, cx));
    s.draw();
    assert!(s.width_of("user-panel") > 500. && s.shown_at("pane-handle-channels").is_none());
    // Pulled at where it can't go: what was picked stays.
    to(800.);
    s.pull(Pane::Channels, 60.);
    assert_eq!(s.sidebar(), 288.);
    to(WINDOW.0);
    assert_eq!(s.sidebar(), 400., "what was picked");
    // And where it can, what's seen is.
    to(800.);
    s.pull(Pane::Channels, -20.);
    to(WINDOW.0);
    assert_eq!(s.sidebar(), 268.);

    // Zoomed in, a window is as small.
    s.pull(Pane::Channels, 300.);
    s.zoom_to(150);
    assert_eq!((s.sidebar(), s.viewport().width), (368., px(880.)));
    s.zoom_to(100);
    assert_eq!(s.sidebar(), 400.);
}

/// The same for what's at the chat's other side, whose handles are at their
/// left: no wider than leaves the chat and the sidebar as they are.
#[gpui_kit::test]
fn the_members_and_a_thread_have_theirs(cx: &mut TestAppContext) {
    let s = sweep(cx);
    s.pull(Pane::Members, -60.);
    assert_eq!((s.width_of("member-list"), s.sidebar()), (300., 240.));
    s.pull(Pane::Members, 500.);
    assert_eq!(s.width_of("member-list"), 200.);

    s.open_thread_on("owls?");
    s.draw();
    let thread = |s: &Sweep| WINDOW.0 - f32::from(s.handle_at(Pane::Thread).left());
    assert_eq!(thread(&s), 440., "as it was");
    s.pull(Pane::Thread, -60.);
    assert_eq!(thread(&s), 500.);
    s.pull(Pane::Thread, -900.);
    assert_eq!((thread(&s), s.sidebar()), (WINDOW.0 - RAIL - 240. - 440., 240.), "the chat's 440 stays");
    s.pull(Pane::Thread, 900.);
    assert_eq!(thread(&s), 360.);
    // Each has its own.
    s.update(|a, _, cx| a.close_thread(cx));
    s.draw();
    assert_eq!(s.width_of("member-list"), 200.);
    // Over the chat, where there's no room beside it, it has none.
    s.vcx().simulate_resize(size(px(800.), px(WINDOW.1)));
    s.keys("secondary-u");
    assert!(s.shown_at("member-list").is_some() && s.shown_at("pane-handle-members").is_none());
}

/// What a search found has one of its own too, and what was at its place has
/// its own width again once it's closed.
#[gpui_kit::test]
fn what_a_search_found_has_its_own(cx: &mut TestAppContext) {
    let mut s = sweep(cx);
    let kept = File::new("search");
    kept.start(&s);
    s.find("owls");
    let found = |s: &Sweep| s.width_of("search-panel");
    assert_eq!((found(&s), s.sidebar()), (420., 240.), "as it was");
    s.pull(Pane::Search, -60.);
    assert_eq!((found(&s), s.sidebar()), (480., 240.));
    assert_eq!(kept.says().as_deref(), Some(r#"{"channels":240,"members":240,"search":480,"thread":440}"#));
    s.pull(Pane::Search, -900.);
    assert_eq!((found(&s), s.sidebar()), (WINDOW.0 - RAIL - 240. - 440., 240.), "the chat's 440 stays");
    s.pull(Pane::Search, 900.);
    assert_eq!(found(&s), 360.);
    // Another search is as wide, and it's all still there to press.
    s.find("build");
    assert_eq!(found(&s), 360.);

    // By key, and back.
    s.go_to("tab", "Search results width");
    s.strike("left");
    assert_eq!(found(&s), 370.);
    s.press_key("enter");
    assert_eq!(found(&s), 420.);
    s.pull(Pane::Search, -50.);

    s.update(|a, w, cx| a.debug_close_search(w, cx));
    s.draw();
    assert_eq!(s.width_of("member-list"), 240.);
    s.open_thread_on("owls?");
    s.draw();
    assert_eq!(s.see(|a| a.pane_width(Pane::Thread)), 440.);
    // Started again.
    kept.start(&s);
    s.open(Scene::General);
    s.find("owls");
    assert_eq!(found(&s), 470.);
}

/// In a window without the room for it: held in first, then the sidebar,
/// each to its least, the chat at its 440; and only then over the chat,
/// where it has no handle.
#[gpui_kit::test]
fn a_small_window_holds_a_search_in(cx: &mut TestAppContext) {
    let s = sweep(cx);
    s.find("owls");
    s.pull(Pane::Search, -100.);
    let to = |wide: f32| {
        s.vcx().simulate_resize(size(px(wide), px(WINDOW.1)));
        s.draw();
    };
    for (window, sidebar, found) in [(1272., 240., 520.), (1271., 240., 519.), (1132., 240., 380.), (1112., 240., 360.), (1111., 239., 360.), (1072., 200., 360.)] {
        to(window);
        assert_eq!((s.sidebar(), s.width_of("search-panel")), (sidebar, found), "in {window}");
        assert_eq!(s.see(|a| a.width_there()), window - RAIL - sidebar - found);
        assert!(s.see(|a| a.width_there()) >= 440., "in {window}");
        let edge = s.handle_at(Pane::Search).left();
        assert_eq!(f32::from(edge), window - found, "the handle is at its edge, in {window}");
    }
    // Pulled at where it can't go: what was picked stays.
    s.pull(Pane::Search, -60.);
    assert_eq!(s.width_of("search-panel"), 360.);
    for (window, found) in [(1071., 520.), (832., 520.), (831., 519.), (711., 520.), (500., 428.)] {
        to(window);
        assert_eq!(s.width_of("search-panel"), found, "over the chat, in {window}");
        assert!(s.shown_at("pane-handle-search").is_none(), "in {window}");
    }
    to(WINDOW.0);
    assert_eq!(s.width_of("search-panel"), 520., "what was picked");
}

/// Nothing beside it loses a press: a channel's row, the chat to its very
/// edge, and the title bar over it. The wheel on it turns the list.
#[gpui_kit::test]
fn it_takes_only_its_own_presses(cx: &mut TestAppContext) {
    let s = sweep(cx);
    let (at, row) = (s.handle_at(Pane::Channels), s.shown_at("chan-row-memes").unwrap());
    assert!(row.right() <= at.left(), "{row:?} {at:?}");
    assert_eq!((at.top(), at.bottom()), (px(BAR), px(WINDOW.1)), "the title bar moves the window");
    s.press_at(point(row.right() - px(1.), row.center().y), MouseButton::Left);
    assert!(s.see(|a| a.current_channel().is_some_and(|c| c.name == "memes")));
    for beside in [at.left() - px(1.), at.right() + px(1.)] {
        let from = point(beside, px(500.));
        s.mouse_to(from, None);
        s.mouse_down(from, 1);
        s.mouse_to(from + point(px(50.), px(0.)), Some(MouseButton::Left));
        s.mouse_up(from + point(px(50.), px(0.)), 1);
        assert_eq!(s.sidebar(), 240., "a drag from {beside:?}");
    }

    s.vcx().simulate_resize(size(px(WINDOW.0), px(420.)));
    s.draw();
    let (at, was) = (s.handle_at(Pane::Channels), s.shown_at("chan-row-memes").unwrap().top());
    s.vcx().simulate_event(ScrollEvent { position: point(at.center().x, px(200.)), delta: ScrollDelta::Pixels(point(px(0.), px(-40.))), ..Default::default() });
    s.draw();
    assert_eq!(s.shown_at("chan-row-memes").unwrap().top(), was - px(40.));
}

/// A frame for each pixel it goes, none for less, and none past the limit.
#[gpui_kit::test]
fn nothing_is_drawn_for_nothing(cx: &mut TestAppContext) {
    let s = sweep(cx);
    let from = s.handle_at(Pane::Channels).center();
    s.mouse_to(from, None);
    s.mouse_down(from, 1);
    let drawn = |to: &[f32]| {
        let was = s.notes.get();
        for x in to {
            s.vcx().simulate_event(MouseMoveEvent { position: from + point(px(*x), px(0.)), modifiers: Modifiers::default(), pressed_button: Some(MouseButton::Left) });
        }
        s.notes.get() - was
    };
    assert_eq!(drawn(&[10., 10.1, 10.2, 10.3, 10.4, 11.]), 2);
    assert_eq!(drawn(&[500., 501., 600., 900.]), 1);
}

/// ← and → on it, Enter for the usual width, and a name for who can't see
/// it. Elsewhere the arrows do what they did.
#[gpui_kit::test]
fn the_keyboard_moves_it_too(cx: &mut TestAppContext) {
    let s = sweep(cx);
    let kept = File::new("keys");
    kept.start(&s);
    s.open_thread_on("owls?");
    s.draw();
    for (pane, name, wider, narrower) in [(Pane::Thread, "Thread width", "left", "right"), (Pane::Channels, "Sidebar width", "right", "left")] {
        let at = s.go_to("tab", name);
        assert_eq!(at.role, "Splitter");
        let wide = || s.see(|a| a.pane_width(pane));
        s.strike(wider);
        s.strike(wider);
        assert_eq!(wide(), pane.usual() + 20.);
        assert!(kept.says().unwrap().contains(&format!(r#""{}":{}"#, pane.key(), pane.usual() + 20.)), "{:?}", kept.says());
        for _ in 0..40 {
            s.strike(narrower);
        }
        assert_eq!((wide(), s.focus_says().as_str()), (pane.least(), name), "as far as it goes, and still on it");
        s.press_key("enter");
        assert_eq!(wide(), pane.usual());
    }
    // From it, on as from any control.
    s.strike("tab");
    assert_ne!(s.focus_says(), "Sidebar width");
}

/// At its narrowest, all there is to press in the sidebar is whole in it,
/// in the made-up longer words too: a server's, a call's panel and Home's.
/// So is a member's card in the member list, a thread's header, and what a
/// search found.
#[gpui_kit::test]
fn everything_fits_in_the_narrowest(cx: &mut TestAppContext) {
    let mut s = sweep(cx);
    let mut bad = vec![];
    for language in ["en", lang::MADE_UP] {
        lang::with(language, || {
            for (place, scene) in [("a server", Scene::General), ("a voice channel", Scene::Voice), ("a call", Scene::DmCall), ("Home", Scene::PlainGroup)] {
                s.open(scene);
                s.pull(Pane::Channels, -300.);
                let edge = RAIL + s.sidebar();
                assert_eq!(edge, RAIL + 200.);
                let scale = s.vcx().update(|w, _| w.scale_factor());
                let mut look = |place: &str, from: f32, to: f32| {
                    let over = |x: &Stop| x.at.map(|a| a.map(|l| l / scale)).is_some_and(|[left, top, right, _]| left >= from && left < to && top >= BAR && right > to + 0.1);
                    bad.extend(s.stops().iter().filter(|x| over(x)).map(|x| format!("{language}, {place}: {} {:?} at {:?}", x.role, x.says, x.at.map(|a| a.map(|l| l / scale)))));
                };
                look(place, RAIL, edge);
                if let Some(name) = s.shown_at("call-peer") {
                    assert!(name.size.width >= px(60.), "who it is can be read: {name:?}");
                }
                if scene == Scene::PlainGroup {
                    // (A row's own words don't say where they are.)
                    let count = s.shown_at("archived-unread").expect("an archived chat with something new");
                    assert!(count.right() <= px(edge), "{language}: {count:?}");
                    s.demo.you.set_hide_plain_chats(true);
                    s.until("hidden chats", |a| a.home.view.hidden);
                    look("Home, its chats hidden", RAIL, edge);
                    s.demo.you.set_hide_plain_chats(false);
                }
                if scene == Scene::General {
                    s.pull(Pane::Members, 300.);
                    s.update(|a, _, cx| a.debug_select_member("Ada", cx));
                    s.draw();
                    look("a member", WINDOW.0 - 200., WINDOW.0);
                    s.open_thread_on(&format!("owls, {language}?"));
                    s.draw();
                    s.pull(Pane::Thread, 300.);
                    look("a thread", WINDOW.0 - 360., WINDOW.0);
                    s.find("owls");
                    s.pull(Pane::Search, 300.);
                    look("what a search found", WINDOW.0 - 360., WINDOW.0);
                    s.update(|a, w, cx| a.debug_close_search(w, cx));
                }
            }
        });
    }
    assert!(bad.is_empty(), "out of the sidebar:\n{}", bad.join("\n"));
    // The server's menu is wider, and over the chat and the faces in it.
    s.open(Scene::ServerMenu);
    let (row, scale) = (s.shown_at("server-menu-menu-profile").unwrap(), s.vcx().update(|w, _| w.scale_factor()));
    let faces = s.stops().into_iter().filter(|x| x.says.starts_with("Profile of")).filter_map(|x| x.at);
    let face = faces.map(|[left, top, _, bottom]| point(px(left / scale + 4.), px((top + bottom) / scale / 2.))).find(|f| f.x < row.right() && f.y > px(100.) && f.y < row.bottom()).expect("a face under it");
    let pressed = |s: &Sweep| {
        s.press_at(face, MouseButton::Left);
        s.see(|a| a.user_card.is_some() || a.webhook_card.is_some())
    };
    assert!(!pressed(&s), "the menu was pressed, not {face:?}");
    s.open(Scene::General);
    assert!(pressed(&s), "which is there without it");
}
