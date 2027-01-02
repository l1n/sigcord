//! The app zoomed (docs/design/zoom.md): the keys wherever the keyboard is,
//! and that what's drawn is what a click, a drag, a wheel and a hover meet.
//! The mouse here is the system's, in its points, as the real one is; what's
//! drawn is in the window's own pixels, `zoom` points each.

use super::data_storage::until_drawn;
use super::*;
use gpui_kit::component::WindowExt as _;
use guild_core::zoom::{Turn, STEPS};

/// The app's keys, menu actions and zoom, nothing kept.
pub(super) fn sweep(cx: &mut TestAppContext) -> Sweep {
    let mut s = Sweep::new(cx);
    s.cx.update(|cx| {
        crate::zoom::init(None, cx);
        crate::zoom::keys(cx);
    });
    s.open(Scene::General);
    s.front(true);
    s
}

impl Sweep {
    pub(super) fn zoom_to(&self, percent: u16) {
        self.cx.update(|cx| crate::zoom::choose(percent, cx));
        self.draw();
    }

    fn percent(&self) -> u16 {
        self.cx.read(crate::zoom::percent)
    }

    pub(super) fn viewport(&self) -> Size<Pixels> {
        self.vcx().update(|w, _| w.viewport_size())
    }

    pub(super) fn keys(&self, keys: &str) {
        self.vcx().simulate_keystrokes(keys);
        self.draw();
    }

    pub(super) fn shown_at(&self, selector: &str) -> Option<Bounds<Pixels>> {
        self.vcx().debug_bounds(Box::leak(selector.to_string().into_boxed_str()))
    }

    /// The system's point that shows the window's pixel `at`.
    pub(super) fn on_screen(&self, at: Point<Pixels>) -> Point<Pixels> {
        at.map(|l| l * f32::from(self.percent()) / 100.)
    }

    pub(super) fn mouse_to(&self, at: Point<Pixels>, button: Option<MouseButton>) {
        self.vcx().simulate_event(MouseMoveEvent { position: at, modifiers: Modifiers::default(), pressed_button: button });
        self.draw();
    }

    pub(super) fn press_at(&self, at: Point<Pixels>, button: MouseButton) {
        self.mouse_to(at, None);
        self.vcx().simulate_event(MouseDownEvent { position: at, modifiers: Modifiers::default(), button, click_count: 1, first_mouse: false });
        self.vcx().simulate_event(MouseUpEvent { position: at, modifiers: Modifiers::default(), button, click_count: 1 });
        self.draw();
    }

    pub(super) fn middle(&self, selector: &str) -> Point<Pixels> {
        self.on_screen(self.shown_at(selector).unwrap_or_else(|| panic!("no {selector}")).center())
    }
}

/// In and out from the composer, a dialog, a field in it, a menu, the
/// switcher and the inbox; with and without Shift; and back to 100%.
#[gpui_kit::test]
fn the_keys_work_wherever_the_keyboard_is(cx: &mut TestAppContext) {
    let s = sweep(cx);
    let tried = |s: &Sweep, place: &str| {
        for (keys, then) in [("=", 110), ("+", 125), ("shift-=", 150), ("-", 125), ("shift--", 110), ("0", 100), ("-", 90), ("_", 80), ("0", 100)] {
            s.keys(&format!("secondary-{keys}"));
            assert_eq!(s.percent(), then, "{keys} in {place}");
            assert!((s.viewport().width - px(WINDOW.0 * 100. / f32::from(then))).abs() < px(0.01), "{keys} in {place}: {:?}", s.viewport());
        }
    };
    s.update(|a, w, cx| a.composer.update(cx, |c, cx| c.focus(w, cx)));
    s.vcx().simulate_input("half a sentence");
    tried(&s, "the composer");
    assert_eq!(s.typed(), "half a sentence", "nothing typed, nothing lost");

    s.update(|a, w, cx| crate::forms::open_create_channel(cx.entity(), a, w, cx));
    s.draw();
    tried(&s, "a dialog's field");
    assert!(s.vcx().update(|w, cx| w.has_active_dialog(cx)), "still open");
    s.vcx().update(|w, cx| w.close_all_dialogs(cx));
    s.update(|_, w, cx| {
        safety::open_user_settings(cx.entity(), w, cx);
    });
    s.draw();
    tried(&s, "settings");
    s.vcx().update(|w, cx| w.close_all_dialogs(cx));
    s.draw();

    s.press_at(s.middle("channel-composer"), MouseButton::Left);
    s.update(|a, _, cx| a.debug_message_menu(point(px(600.), px(300.)), cx));
    s.draw();
    tried(&s, "a menu");
    assert!(s.shown_at("message-forward").is_some(), "still open");
    s.update(|a, _, cx| a.debug_close_menus(cx));
    s.update(|a, w, cx| a.open_switcher(w, cx));
    s.draw();
    tried(&s, "the switcher");
    assert!(s.see(|a| a.nav.switcher.is_some()), "still open");
}

/// A picture open over the app takes the same keys for itself, all of
/// them; the menu's items still zoom the app.
#[gpui_kit::test]
fn the_picture_open_has_the_keys(cx: &mut TestAppContext) {
    let s = sweep(cx);
    let photo = std::env::temp_dir().join(format!("sigcord-zoom-{}.png", std::process::id()));
    std::fs::write(&photo, guild_core::png::encode_rgba(300, 200, &vec![200u8; 300 * 200 * 4])).unwrap();
    s.update(|a, w, cx| {
        a.stage_files(paste::Stage::Channel, vec![photo.clone()], cx);
        a.debug_view_unsent(0, w, cx);
    });
    s.draw();
    s.until("its pixels", |a| a.viewing.open.as_ref().is_some_and(|v| v.debug_zoom().1));
    let zoom = |s: &Sweep| s.see(|a| a.viewing.open.as_ref().map(|v| v.debug_zoom().0)).expect("open");
    let mut was = zoom(&s);
    for keys in ["=", "+", "shift-="] {
        s.keys(&format!("secondary-{keys}"));
        assert!(zoom(&s) > was, "{keys}: the picture's");
        was = zoom(&s);
    }
    for keys in ["-", "_", "shift--"] {
        s.keys(&format!("secondary-{keys}"));
        assert!(zoom(&s) < was, "{keys}: the picture's");
        was = zoom(&s);
    }
    s.keys("secondary-= secondary-0");
    assert_eq!((zoom(&s), s.percent()), (1., 100));
    s.vcx().dispatch_action(crate::zoom::ZoomIn);
    assert_eq!(s.percent(), 110, "from the menu");
    let _ = std::fs::remove_file(photo);
}

/// At every step the window's pixels are the system's points over it, and
/// a press on the very edge of what's drawn meets it, one past doesn't.
#[gpui_kit::test]
fn clicks_land_where_things_are_drawn(cx: &mut TestAppContext) {
    let s = sweep(cx);
    let scale = s.vcx().update(|w, _| w.scale_factor());
    for percent in STEPS {
        s.zoom_to(percent);
        let zoom = f32::from(percent) / 100.;
        assert!((s.viewport().height - px(WINDOW.1 / zoom)).abs() < px(0.01));
        assert_eq!(s.vcx().update(|w, _| w.scale_factor()), scale * zoom, "sharp: drawn at the display's pixels");
        s.update(|a, w, cx| a.debug_appearance(w, cx));
        for _ in 0..4 {
            s.cx.executor().advance_clock(Duration::from_millis(150));
            s.draw();
        }
        // Not the one it's at.
        let to = if percent == 90 { 80 } else { 90 };
        let chip = s.shown_at(&format!("zoom-{to}")).unwrap();
        let inside = chip.origin + point(px(1.), chip.size.height / 2.);
        s.press_at(s.on_screen(inside - point(px(2.), px(0.))), MouseButton::Left);
        assert_eq!(s.percent(), percent, "just beside it, at {percent}%");
        s.press_at(s.on_screen(inside), MouseButton::Left);
        assert_eq!(s.percent(), to, "at {percent}%");
        s.vcx().update(|w, cx| w.close_all_dialogs(cx));
    }
}

/// A drag on the rail, a wheel's turn over the messages, and a tooltip and
/// a menu by the window's bottom edge, at 50, 125 and 200%.
#[gpui_kit::test]
fn drags_wheels_tips_and_menus_follow_it(cx: &mut TestAppContext) {
    let s = sweep(cx);
    s.runtime.block_on(async {
        for n in ["Zebras 1", "Zebras 2", "Zebras 3", "Zebras 4", "Zebras 5", "Zebras 6"] {
            s.demo.you.create_server(n, None).await.unwrap();
        }
    });
    s.ada_posts("general", "and this", 60);
    s.until("them all", |a| a.servers.iter().any(|x| x.name == "Zebras 6") && a.messages.iter().any(|m| m.body == "and this 60"));
    for (n, percent) in [50, 125, 200].into_iter().enumerate() {
        s.zoom_to(percent);
        // One server onto another: a folder of the two.
        let (what, on) = (format!("rail-server-Zebras {}", n * 2 + 1), format!("rail-server-Zebras {}", n * 2 + 2));
        if percent == 200 {
            // Down the rail, which is taller than the window by now.
            let rail = s.on_screen(point(px(36.), px(200.)));
            s.vcx().simulate_event(ScrollEvent { position: rail, delta: ScrollDelta::Pixels(point(px(0.), px(-2000.))), ..Default::default() });
            s.draw();
        }
        let (from, to) = (s.middle(&what), s.middle(&on));
        s.mouse_to(from, None);
        s.vcx().simulate_event(MouseDownEvent { position: from, modifiers: Modifiers::default(), button: MouseButton::Left, click_count: 1, first_mouse: false });
        for p in [from + point(px(12.), px(12.)), to - point(px(0.), px(1.)), to] {
            s.mouse_to(p, Some(MouseButton::Left));
        }
        assert!(s.shown_at("drop-on").is_some(), "marked at {percent}%");
        s.vcx().simulate_event(MouseUpEvent { position: to, modifiers: Modifiers::default(), button: MouseButton::Left, click_count: 1 });
        s.draw();
        let folder = [n * 2 + 2, n * 2 + 1].map(|z| format!("Zebras {z}"));
        let there = s.see(|a| {
            let names = |ids: &[String]| ids.iter().filter_map(|id| a.servers.iter().find(|x| x.id == *id)).map(|x| x.name.clone()).collect::<Vec<_>>();
            a.rail.items.iter().filter_map(|i| if let guild_core::server_folders::RailItem::Folder(f) = i { Some(names(&f.servers)) } else { None }).collect::<Vec<_>>()
        });
        assert!(there.iter().any(|f| *f == folder), "{there:?} at {percent}%");

        // As far as the fingers go on the screen, the messages go.
        let (y, middle) = s.see(|a| (a.scroll.offset().y, a.scroll.bounds().center()));
        s.vcx().simulate_event(ScrollEvent { position: s.on_screen(middle), delta: ScrollDelta::Pixels(point(px(0.), px(100.))), ..Default::default() });
        s.draw();
        let moved = (s.see(|a| a.scroll.offset().y) - y) * f32::from(percent) / 100.;
        assert!((moved - px(100.)).abs() < px(0.1), "{moved:?} at {percent}%");
        s.vcx().simulate_event(ScrollEvent { position: s.on_screen(middle), delta: ScrollDelta::Pixels(point(px(0.), px(-100.))), ..Default::default() });
        s.draw();

        // By the bottom edge: all of each inside the window, and the menu
        // by the pointer.
        let window = Bounds { origin: point(px(0.), px(0.)), size: s.viewport() };
        s.update(|a, w, cx| message_box::put(&a.composer, "later".to_string(), w, cx));
        s.draw();
        let send = s.middle("send");
        s.mouse_to(send, None);
        s.cx.executor().advance_clock(Duration::from_secs(2));
        s.draw();
        let tip = s.shown_at("tip").expect("a tooltip");
        assert!(tip.is_contained_within(&window), "{tip:?} in {window:?} at {percent}%");
        s.press_at(send, MouseButton::Right);
        let last = s.shown_at(&format!("menu-item-{}", guild_core::scheduled::PICK)).expect("its last row");
        assert!(last.is_contained_within(&window), "{last:?} in {window:?} at {percent}%");
        let near = (last.center() - s.shown_at("send").unwrap().center()).map(|l| l.abs());
        assert!(near.x < px(250.) && near.y < px(120.), "{near:?} from the pointer at {percent}%");
        s.keys("escape");
        s.update(|a, w, cx| {
            a.debug_close_menus(cx);
            message_box::put(&a.composer, String::new(), w, cx);
        });
        s.mouse_to(point(px(1.), px(1.)), None);
    }
}

/// The message read stays where it is as the zoom changes, and at the
/// newest the newest stays.
#[gpui_kit::test]
fn the_messages_keep_their_place(cx: &mut TestAppContext) {
    let s = sweep(cx);
    for i in 1..=110 {
        s.ada_posts("general", &format!("line {i}, which goes on for long enough to wrap where the chat is narrow, and on a bit more, so that the rows above change their height"), 1);
    }
    s.until("them all", |a| a.messages.iter().any(|m| m.body.starts_with("line 110")));
    s.zoom_to(100);
    let newest = |s: &Sweep| s.see(|a| a.scroll.max_offset().y + a.scroll.offset().y);
    for turn in [Turn::In, Turn::In, Turn::In, Turn::In, Turn::Out, Turn::Out, Turn::Actual, Turn::Out, Turn::Out, Turn::Actual] {
        let to = turn.from(s.percent());
        s.zoom_to(to);
        s.draw();
        assert!(newest(&s) < px(0.5), "at the newest, {:?} short at {to}%", newest(&s));
    }
    // Up at the 20th.
    let there = |s: &Sweep, n: usize| {
        s.see(|a| {
            let ix = a.messages.iter().position(|m| m.body.starts_with(&format!("line {n},")))?;
            Some(a.scroll.bounds_for_item(a.item_of(ix))?.top() + a.scroll.offset().y - a.scroll.bounds().top())
        })
    };
    let (middle, by) = (s.see(|a| a.scroll.bounds().center()), px(30.) - there(&s, 20).unwrap());
    s.vcx().simulate_event(ScrollEvent { position: middle, delta: ScrollDelta::Pixels(point(px(0.), by)), ..Default::default() });
    s.draw();
    assert!((there(&s, 20).unwrap() - px(30.)).abs() < px(0.1));
    for percent in [110, 125, 150, 200, 100, 67, 50, 100] {
        // The first line that starts in view stays (app/place.rs).
        let (n, at) = (1..=110).filter_map(|n| Some((n, there(&s, n)?))).find(|(_, y)| *y >= px(0.)).unwrap();
        s.zoom_to(percent);
        s.draw();
        let now = there(&s, n).unwrap();
        assert!((now - at).abs() < px(0.1), "line {n}: {now:?} from {at:?} at {percent}%");
    }
}

/// Kept on this computer, and there from a window's very first frame; a
/// second window has it too, and both change.
#[gpui_kit::test]
fn kept_and_shared_by_every_window(cx: &mut TestAppContext) {
    let file = std::env::temp_dir().join(format!("sigcord-zoom-{}", std::process::id())).join("zoom.json");
    let mut s = sweep(cx);
    let first = s.window.unwrap();
    s.cx.update(|cx| crate::zoom::init(Some(file.clone()), cx));
    s.keys("secondary-= secondary-=");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), r#"{"zoom":125}"#);

    // Started again: what the file says, from the first frame.
    s.cx.update(|cx| crate::zoom::init(None, cx));
    s.draw();
    assert_eq!(s.percent(), 100);
    s.cx.update(|cx| crate::zoom::init(Some(file.clone()), cx));
    let frames: Rc<RefCell<Vec<Size<Pixels>>>> = Rc::default();
    struct Frames(Rc<RefCell<Vec<Size<Pixels>>>>);
    impl Render for Frames {
        fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.0.borrow_mut().push(window.viewport_size());
            div()
        }
    }
    let seen = frames.clone();
    let second = s.cx.open_window(size(px(1000.), px(750.)), |_, _| Frames(seen));
    assert_eq!(frames.borrow().first(), Some(&size(px(800.), px(600.))), "its first frame");
    let size_of = |s: &Sweep, w: AnyWindowHandle| s.cx.clone().update(|cx| w.update(cx, |_, w, _| w.viewport_size()).unwrap());
    assert_eq!(size_of(&s, first).width, px(WINDOW.0 / 1.25));
    s.window = Some(second.into());
    s.vcx().simulate_keystrokes("secondary-0");
    s.cx.run_until_parked();
    assert_eq!((size_of(&s, first).width, size_of(&s, second.into()).width), (px(WINDOW.0), px(1000.)));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), r#"{"zoom":100}"#);
    s.window = Some(first);
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// What it's at shows for a moment over the window, and is said; at the
/// last step too. Settings has the same steps.
#[gpui_kit::test]
fn a_note_says_what_its_at(cx: &mut TestAppContext) {
    let s = sweep(cx);
    s.vcx().simulate_accessibility_activation();
    let read = |s: &Sweep| s.vcx().update(|w, _| w.debug_a11y_tree_json()).expect("the tree");
    assert!(s.shown_at("zoom-note").is_none(), "nothing before it changes");
    s.keys("secondary-=");
    assert!(s.shown_at("zoom-note").is_some());
    assert!(read(&s).contains("Zoom 110%"), "said");
    s.cx.executor().advance_clock(Duration::from_millis(1000));
    s.keys("secondary-=");
    s.cx.executor().advance_clock(Duration::from_millis(1000));
    s.draw();
    assert!(s.shown_at("zoom-note").is_some(), "its own time, not the first's");
    s.cx.executor().advance_clock(Duration::from_millis(1000));
    s.draw();
    assert!(s.shown_at("zoom-note").is_none() && !read(&s).contains("Zoom 125%"));
    s.zoom_to(200);
    s.cx.executor().advance_clock(Duration::from_secs(2));
    s.draw();
    s.keys("secondary-=");
    assert!(s.percent() == 200 && s.shown_at("zoom-note").is_some(), "as far as it goes");
}

/// The smallest window at 200%, and a small one at 200%: it's zoomed only
/// as far as the app still has room, never out.
#[gpui_kit::test]
fn a_small_window_keeps_room_for_the_app(cx: &mut TestAppContext) {
    let s = sweep(cx);
    s.zoom_to(200);
    for (points, drawn) in [((1320., 840.), (660., 420.)), ((800., 840.), (500., 525.)), ((1320., 500.), (1056., 400.)), ((500., 400.), (500., 400.)), ((400., 300.), (400., 300.)), ((1000., 800.), (500., 400.))] {
        s.vcx().simulate_resize(size(px(points.0), px(points.1)));
        s.draw();
        let got = s.viewport();
        assert!((got.width - px(drawn.0)).abs() < px(0.01) && (got.height - px(drawn.1)).abs() < px(0.01), "{points:?} shows {got:?}");
    }
    s.zoom_to(50);
    s.vcx().simulate_resize(size(px(500.), px(400.)));
    s.draw();
    assert_eq!(s.viewport(), size(px(1000.), px(800.)), "out as far as asked");
}

/// At 200% there's no room for them all: the channels take turns with the
/// chat, the members come over it, and a thread takes its place. Nothing is
/// drawn past the window's edge.
#[gpui_kit::test]
fn what_doesnt_fit_gives_way(cx: &mut TestAppContext) {
    let s = sweep(cx);
    let has = |s: &Sweep, what: &str| s.shown_at(what).is_some();
    assert!(has(&s, "user-panel") && has(&s, "channel-composer") && has(&s, "member-list") && !has(&s, "to-channels"), "all of it at 100%");
    s.zoom_to(125);
    assert!(has(&s, "user-panel") && has(&s, "channel-composer") && has(&s, "member-list"), "and at 125%");
    s.zoom_to(150);
    assert!(has(&s, "user-panel") && has(&s, "channel-composer") && !has(&s, "member-list") && !has(&s, "to-channels"));
    s.zoom_to(200);
    assert!(!has(&s, "user-panel") && has(&s, "channel-composer") && !has(&s, "member-list"));
    let inside = |s: &Sweep, what: &str| {
        let (at, window) = (s.shown_at(what).unwrap_or_else(|| panic!("no {what}")), Bounds { origin: point(px(0.), px(0.)), size: s.viewport() });
        let near = px(0.1);
        assert!(at.left() >= -near && at.top() >= -near && at.right() <= window.right() + near && at.bottom() <= window.bottom() + near, "{what} at {at:?} in {window:?}");
    };

    // To the channels, and by one of them back to a chat.
    inside(&s, "to-channels");
    s.press_at(s.middle("to-channels"), MouseButton::Left);
    assert!(has(&s, "user-panel") && !has(&s, "channel-composer"));
    inside(&s, "user-panel");
    let general = s.see(|a| a.selected_group.clone());
    s.press_at(s.middle("chan-row-memes"), MouseButton::Left);
    assert!(!has(&s, "user-panel") && has(&s, "channel-composer") && s.see(|a| a.selected_group.clone()) != general);
    // The one that's open brings its chat back too.
    s.press_at(s.middle("to-channels"), MouseButton::Left);
    s.press_at(s.middle("chan-row-memes"), MouseButton::Left);
    assert!(has(&s, "channel-composer"));

    // A search is typed in the chat's header.
    assert!(has(&s, "chat-name"));
    s.press_at(s.middle("to-channels"), MouseButton::Left);
    s.keys("secondary-f");
    assert!(has(&s, "channel-composer") && !has(&s, "user-panel"));
    assert!(!has(&s, "chat-name"), "the box needs its room");

    // The members, over the chat, by their key; another chat has none.
    s.keys("secondary-u");
    assert!(has(&s, "channel-composer"));
    inside(&s, "member-list");
    s.press_at(s.middle("to-channels"), MouseButton::Left);
    assert!(!has(&s, "member-list") && has(&s, "user-panel"), "the channels, with nothing over them");
    s.press_at(s.middle("chan-row-memes"), MouseButton::Left);
    assert!(!has(&s, "member-list") && has(&s, "channel-composer"));
    s.keys("secondary-u");
    assert!(has(&s, "member-list"));
    s.keys("secondary-u");
    assert!(!has(&s, "member-list"));
    s.zoom_to(100);
    assert!(has(&s, "member-list") && has(&s, "user-panel"), "as it was, with room again");
}

/// The usual window at 100% has its header as it was, a thread open too: the
/// search box, not its button. Open, the box leaves the rest its room.
#[gpui_kit::test]
fn the_usual_window_keeps_its_search_box(cx: &mut TestAppContext) {
    let s = sweep(cx);
    let wide = |s: &Sweep, what: &str| s.shown_at(what).unwrap_or_else(|| panic!("no {what}")).size.width;
    assert_eq!(wide(&s, "search-box"), px(200.));
    s.open_thread_on("owls?");
    // 568 of the window either way.
    for percent in [100, 150] {
        s.update(|a, w, cx| a.composer.update(cx, |c, cx| c.focus(w, cx)));
        if percent == 150 {
            s.update(|a, _, cx| a.close_thread(cx));
            s.zoom_to(150);
        }
        s.draw();
        assert!(!s.see(|a| a.tight_header()) && s.shown_at("channel-composer").is_some());
        let end = s.shown_at("header-inbox").unwrap().right();
        assert_eq!(wide(&s, "search-box"), px(200.), "{percent}");
        s.keys("secondary-f");
        s.draw();
        assert!(wide(&s, "search-box") > px(200.), "{percent}");
        assert_eq!(s.shown_at("header-inbox").unwrap().right(), end, "{percent}: nothing is pushed out");
        // A short one's: "general" is 58 in the app's own font.
        assert!(wide(&s, "chat-name") >= px(60.), "{percent}: and the name has its room");
    }
}

/// A word or a link wider than its row breaks at the row's edge, in a chat
/// and in what a search found; a short one stays on its line.
#[gpui_kit::test]
fn a_long_link_stays_in_its_row(cx: &mut TestAppContext) {
    let s = sweep(cx);
    let (link, word) = (format!("https://signal.group/#{}", "Ab1_".repeat(10)), "owl".repeat(20));
    let ada = s.demo.bots[0].clone();
    let body = format!("moths: {link} {word}");
    s.runtime.block_on(ada.send_text(&s.gid("general"), &body, None)).unwrap();
    s.until("the message", |a| a.messages.last().is_some_and(|m| m.body == body));
    // Wide enough, it's all on one line, as ever.
    s.draw();
    let one = s.shown_at(&format!("word-{link}")).expect("the link").size;
    assert!(one.height < px(30.), "{one:?}");
    s.vcx().simulate_resize(crate::zoom::LEAST);
    let inside = |edge: Pixels, whose: &str| {
        s.draw();
        for what in [&link, &word] {
            let at = s.shown_at(&format!("word-{what}")).unwrap_or_else(|| panic!("no {what} {whose}"));
            assert!(at.left() >= px(0.) && at.right() <= edge && at.size.height > px(40.), "{whose}: {what} at {at:?}, the row to {edge:?}");
        }
    };
    inside(s.viewport().width, "in the chat");
    s.update(|a, w, cx| a.debug_search("moths", w, cx));
    s.until("found", |a| a.search.as_ref().is_some_and(|f| !f.loading && !f.hits.is_empty()));
    // The list's edge and the card's: 12 and 13.
    inside(s.viewport().width - px(25.), "in what a search found");
}

/// A chat's photo is behind all of its pane at any zoom, not more, and its
/// cards are in the pane; the page where it's chosen fits, with a message
/// of the preview to see.
#[gpui_kit::test]
fn a_wallpaper_fills_the_chat(cx: &mut TestAppContext) {
    use guild_core::chat_style::{page::SwitchId, Place};
    let s = sweep(cx);
    let chat = Place::Chat(s.gid("general"));
    // Wide, as a window is: cut at its sides in a high pane, and at its top
    // and bottom in the page's low preview.
    let photo = guild_core::png::encode_rgba(320, 200, &[90; 320 * 200 * 4]);
    s.runtime.block_on(s.demo.you.set_wallpaper_photo(&chat, photo, (320, 200))).unwrap();
    s.demo.you.set_wallpaper_switch(&chat, SwitchId::Dim, false);
    until_drawn(&s, "paper-photo-0", true);
    let place = |what: &str, percent: u16| s.shown_at(what).unwrap_or_else(|| panic!("no {what} at {percent}%"));
    let same = |a: Bounds<Pixels>, b: Bounds<Pixels>| [a.left() - b.left(), a.top() - b.top(), a.right() - b.right(), a.bottom() - b.bottom()].iter().all(|d| d.abs() < px(1.));
    for percent in [100, 50, 150, 200] {
        s.zoom_to(percent);
        s.draw();
        let (all, paper) = (s.viewport(), place("wallpaper", percent));
        let bar = s.vcx().update(|w, _| title_bar::room(w).top());
        let (left, members) = (s.see(|a| a.left_width()), s.shown_at("member-list").map_or(all.width, |b| b.left()));
        assert!((paper.left() - px(left)).abs() < px(2.) && (paper.right() - members).abs() < px(2.) && (paper.top() - bar).abs() < px(1.) && (paper.bottom() - all.height).abs() < px(1.), "{paper:?} in {all:?} at {percent}%");
        let photo = place("paper-photo-0", percent);
        assert!(same(photo, paper), "{photo:?} for {paper:?} at {percent}%");
        let card = place("message-card", percent);
        assert!(card.left() > paper.left() && card.right() <= paper.right(), "{card:?} in {paper:?} at {percent}%");
        let page = s.update(|a, w, cx| crate::app::chat_style::page::open(cx.entity(), a, chat.clone(), w, cx));
        s.until("the page's photo", |_| s.cx.read(|cx| page.read(cx).debug_ready()));
        // And the dialog where it stays.
        for _ in 0..6 {
            s.cx.executor().advance_clock(Duration::from_millis(100));
            s.draw();
        }
        // The preview's, by its corners: a swatch has one too.
        let (preview, message, photo) = (place("chat-style-preview", percent), place("preview-message", percent), place("paper-photo-11", percent));
        assert!(same(photo, preview.inset(px(1.))), "{photo:?} in {preview:?} at {percent}%");
        assert!(preview.left() >= px(0.) && preview.right() <= all.width && preview.top() >= px(0.) && preview.bottom() <= all.height, "{preview:?} in {all:?} at {percent}%");
        let under = s.shown_at("preview-head").map_or(preview.top(), |h| h.bottom());
        // 62: its name and a line. The tests' font is wide, and its text takes
        // two in a low preview.
        let seen = message.bottom() - message.top().max(under);
        assert!(seen >= message.size.height.min(px(62.)) && message.bottom() <= preview.bottom(), "{message:?} in {preview:?} at {percent}%");
        s.vcx().update(|w, cx| w.close_all_dialogs(cx));
        s.draw();
    }
}

/// A call joined from the channels is there to see.
#[gpui_kit::test]
fn a_voice_channel_shows_its_call(cx: &mut TestAppContext) {
    let s = sweep(cx);
    s.zoom_to(200);
    // Tall enough to have it in view, under the title bar and over the call.
    s.vcx().simulate_resize(size(px(WINDOW.0), px(1800. + 2. * BAR)));
    s.draw();
    s.press_at(s.middle("to-channels"), MouseButton::Left);
    s.press_at(s.middle("chan-row-Lounge"), MouseButton::Left);
    s.until("in it", |a| a.call.state.live.is_some());
    assert!(s.shown_at("user-panel").is_some(), "the channels stay, with the call under them");
    s.press_at(s.middle("chan-row-Lounge"), MouseButton::Left);
    s.until("the call", |a| a.call_view_open());
    assert!(s.shown_at("user-panel").is_none(), "in the channels' place");
}

/// A thread in the chat's place hides what comes in the chat: that isn't
/// read till the chat is seen again.
#[gpui_kit::test]
fn a_chat_under_its_thread_isnt_read(cx: &mut TestAppContext) {
    let s = sweep(cx);
    let (g, you) = (s.gid("general"), s.demo.you.clone());
    s.ada_posts("general", "owls", 1);
    let root = you.messages(&g, 5, None).iter().find(|m| m.body == "owls 1").map(|m| MessageRef { group: g.clone(), author: Aci(m.author.clone()), sent_at: m.sent_at }).unwrap();
    let id = s.runtime.block_on(async { you.create_thread(&root, "Owls").await.unwrap() });
    s.zoom_to(200);
    s.update(|a, w, cx| a.open_thread(id, w, cx));
    s.until("the thread", |a| a.thread.as_ref().is_some_and(|t| t.view.is_some()));
    s.draw();
    assert!(s.shown_at("thread-composer").is_some() && s.shown_at("channel-composer").is_none(), "in the chat's place");
    let composer = s.see(|a| a.thread.as_ref().map(|t| t.composer.clone())).unwrap();
    assert_eq!(s.vcx().update(|_, cx| composer.read(cx).presentation().placeholder().to_string()), "Message Owls", "opened with the chat never drawn beside it");
    s.ada_posts("general", "a barn owl", 1);
    s.until("heard", |a| a.messages.iter().any(|m| m.body == "a barn owl 1"));
    assert_eq!(s.unread("general"), 1);
    // A search is typed in the chat's header: the thread goes.
    s.keys("secondary-f");
    s.until("seen", |_| s.unread("general") == 0);
    assert!(s.shown_at("channel-composer").is_some());
}
