//! Every spot in the main window's busy places is clicked, on the demo, in
//! a headless window (GPUI's test platform), and nothing may panic.
//!
//! Why: a click's listener runs while GPUI holds the app entity. Code under
//! it that reads or updates the app again through an `Entity<GuildApp>`
//! (a form's constructor, an `open(app, …)` that reads it) panics on GPUI's
//! double lease. On macOS that panic is inside a native event handler that
//! can't unwind, so the whole app aborts, taking a call with it. See
//! docs/design/desktop-structure.md, One update at a time.
//!
//! The controls aren't listed by hand, so a new button is covered the day
//! it lands. GPUI's test platform doesn't show a test the hitboxes or their
//! listeners, so each place is clicked on a grid instead: move the mouse
//! there (hover bars appear), press and let go. A click that changes
//! something (the app or the window's root, where dialogs live, is
//! notified, or a window opens) is followed by a fresh window and app set
//! up the same way, so every click lands on the scene as set up, never on
//! what the click before it opened. One such click per tile is enough: the
//! rest of a tile that reacted is skipped.
//!
//! The demo only: its calls are acted out by `DemoCalls`, its video is made
//! up and its clips are silent, nothing plays out loud (`sounds: false`),
//! and the test platform keeps its clipboard, URLs, file prompts and
//! "open with" to itself. The friend map draws its fixture tiles.

mod arriving;
mod attach_menu;
mod call_links;
mod card_video;
mod chat_style;
mod chat_words;
mod code_here;
mod core_rules;
mod data_storage;
mod dialogs;
mod discord_post;
mod dm_words;
mod enter_submits;
mod event_notes;
mod held;
mod little_room;
mod locking;
mod long_poll;
mod long;
mod map_buzz;
mod map_person;
mod map_story_words;
mod menu_buttons;
mod moving_emoji;
mod name_tag;
mod names;
mod narrow_boxes;
mod new_group;
mod older;
mod over_the_box;
mod own_username;
mod pane_handle;
mod people;
mod person_menu;
mod picture_memory;
mod picker_keys;
mod pictures;
mod plain_group;
mod reentry_lint;
mod removing;
mod reply_sends;
mod right_to_left;
mod ring_notes;
mod ringing;
mod rows;
mod screen_reader;
mod screen_words;
mod spoken_lint;
mod seen_notes;
mod several_lines;
mod share_contact;
mod thread_picks;
mod typed_shortcut;
mod unread_bar;
mod unsent;
mod small_window;
mod zoom;

use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;
use guild_core::calls::{CallControl, DemoCalls};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

const WINDOW: (f32, f32) = (1320., 840.);

thread_local! {
    /// What the sweep is doing, for the panic's message.
    static DOING: RefCell<String> = const { RefCell::new(String::new()) };
}

fn doing(what: String) {
    DOING.with(|d| *d.borrow_mut() = what);
}

/// Say which click it was when something panics.
fn hook() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            DOING.with(|d| {
                if let Ok(d) = d.try_borrow() {
                    if !d.is_empty() {
                        eprintln!("── click sweep: panicked {d}");
                    }
                }
            });
            previous(info)
        }));
    });
}

/// How the window is set up before a place is clicked.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Scene {
    /// The demo server, #general open, the member list showing.
    General,
    /// Its server menu open (Server Settings, Invite People, …).
    ServerMenu,
    /// Our status menu open, from the user panel.
    StatusMenu,
    /// Someone picked in the member list: their panel.
    Member,
    /// In the demo server's voice channel.
    Voice,
    /// The Call links dialog, one of ours open.
    CallLinks,
    /// In a 1:1 call with Ada.
    DmCall,
    /// Privacy & Safety open.
    UserSettings,
    /// Server Settings open.
    ServerSettings,
    /// #general's settings open.
    ChannelSettings,
    /// Home's Family (a plain Signal group we're an admin of) open, its
    /// menu, Group settings or Add people too (clicks_ui_tests/plain_group.rs).
    PlainGroup,
    PlainGroupMenu,
    GroupSettings,
    AddPeople,
}

struct Sweep {
    cx: TestAppContext,
    // The client's tasks run on it.
    runtime: tokio::runtime::Runtime,
    demo: guild_core::demo::Demo,
    rt: crate::bridge::Rt,
    window: Option<AnyWindowHandle>,
    app: Option<Entity<GuildApp>>,
    /// The window's demo call engine (to have someone call us).
    calls: Option<Arc<DemoCalls>>,
    /// Notifications of the app and of the window's root, since it opened.
    notes: Rc<Cell<usize>>,
    _watch: Vec<Subscription>,
}

impl Drop for Sweep {
    fn drop(&mut self) {
        doing(String::new());
    }
}

fn press(at: Point<Pixels>) -> MouseDownEvent {
    MouseDownEvent { position: at, modifiers: Modifiers::default(), button: MouseButton::Left, click_count: 1, first_mouse: false }
}

fn release(at: Point<Pixels>) -> MouseUpEvent {
    MouseUpEvent { position: at, modifiers: Modifiers::default(), button: MouseButton::Left, click_count: 1 }
}

fn hover(at: Point<Pixels>) -> MouseMoveEvent {
    MouseMoveEvent { position: at, modifiers: Modifiers::default(), pressed_button: None }
}

impl Sweep {
    fn new(cx: &mut TestAppContext) -> Self {
        hook();
        // The client runs on tokio, whose threads wake the window's tasks:
        // not GPUI's deterministic schedule.
        cx.executor().allow_parking();
        cx.update(gpui_kit::init);
        cx.update(crate::forms::init);
        // The theme in memory only: nothing saved.
        cx.update(|cx| crate::appearance::init(None, cx));
        // Toasts, never the OS's notifications.
        notify::disable_system_notifications();
        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build().unwrap();
        let demo = runtime.block_on(guild_core::demo::start(None, false)).unwrap();
        let rt = crate::bridge::Rt::new(runtime.handle().clone());
        Sweep { cx: cx.clone(), runtime, demo, rt, window: None, app: None, calls: None, notes: Rc::new(Cell::new(0)), _watch: vec![] }
    }

    fn vcx(&self) -> VisualTestContext {
        VisualTestContext::from_window(self.window.expect("a window"), &self.cx)
    }

    fn app(&self) -> Entity<GuildApp> {
        self.app.clone().expect("a window")
    }

    fn update<R>(&self, f: impl FnOnce(&mut GuildApp, &mut Window, &mut Context<GuildApp>) -> R) -> R {
        let app = self.app();
        self.vcx().update(|window, cx| app.update(cx, |a, cx| f(a, window, cx)))
    }

    fn draw(&self) {
        let mut cx = self.vcx();
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    /// Until `f` holds, letting the client's changes reach the window.
    fn until(&self, what: &str, f: impl FnMut(&GuildApp) -> bool) {
        self.until_or(what, f, String::new);
    }

    /// The same, and `seen` tells how things were if it never did.
    fn until_or(&self, what: &str, mut f: impl FnMut(&GuildApp) -> bool, seen: impl Fn() -> String) {
        let start = Instant::now();
        loop {
            self.cx.executor().advance_clock(Duration::from_millis(50));
            self.draw();
            let app = self.app();
            if self.cx.read(|cx| f(app.read(cx))) {
                return;
            }
            assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting for: {what} {}", seen());
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn windows(&self) -> Vec<AnyWindowHandle> {
        self.cx.update(|cx| cx.windows())
    }

    /// A fresh window and app, set up as `scene` says, drawn. Every other
    /// window (and whatever the last click opened) goes.
    fn open(&mut self, scene: Scene) {
        self._watch.clear();
        for old in self.windows() {
            let _ = self.cx.update_window(old, |_, window, _| window.remove_window());
        }
        self.cx.run_until_parked();
        let (client, rt) = (self.demo.you.clone(), self.rt.clone());
        // A fresh demo call engine too, so no call carries over from the
        // last window. It keeps the runtime's handle: made inside it.
        let calls = {
            let _in = self.runtime.enter();
            let calls = DemoCalls::new(client.clone());
            calls.seed_links();
            Arc::new(calls)
        };
        self.calls = Some(calls.clone());
        let setup = CallSetup { engine: Some(calls as Arc<dyn CallControl>), capture: Capture::MadeUp, sounds: false, ..Default::default() };
        let mut app = None;
        let window = self.cx.open_window(size(px(WINDOW.0), px(WINDOW.1)), |window, cx| {
            let a = cx.new(|cx| GuildApp::new(client, rt, setup, window, cx));
            app = Some(a.clone());
            gpui_kit::base::Root::new(a, window, cx)
        });
        self.window = Some(window.into());
        self.app = app;
        if !self.set_up(scene) {
            // The world ran out of what the scene needs (a click kicked or
            // banned everyone else): a new demo world, and again.
            self.demo = self.runtime.block_on(guild_core::demo::start(None, false)).unwrap();
            return self.open(scene);
        }
        // Let a dialog finish coming in.
        for _ in 0..4 {
            self.cx.executor().advance_clock(Duration::from_millis(150));
            self.draw();
        }
        let (app, notes) = (self.app(), self.notes.clone());
        self._watch = self.vcx().update(|window, cx| {
            let root = window.root::<gpui_kit::base::Root>().flatten().expect("the window's root");
            let n = notes.clone();
            vec![cx.observe(&app, move |_, _| notes.set(notes.get() + 1)), cx.observe(&root, move |_, _| n.set(n.get() + 1))]
        });
    }

    /// False if the demo world no longer has what `scene` needs.
    fn set_up(&mut self, scene: Scene) -> bool {
        let sid = self.demo.server.0.clone();
        self.update(|a, _, cx| {
            a.select_server(sid, cx);
            a.debug_select_channel("general", cx);
        });
        self.until("#general's messages and members", |a| a.current_channel().is_some_and(|c| c.name == "general") && !a.messages.is_empty() && a.members.sections.iter().any(|s| !s.members.is_empty()));
        match scene {
            Scene::General => {}
            Scene::ServerMenu => self.update(|a, _, cx| {
                a.server_menu = true;
                cx.notify()
            }),
            Scene::StatusMenu => self.update(|a, _, cx| a.debug_status_menu(true, cx)),
            Scene::Member => {
                // Whoever is still here. Its Kick and Ban ask first (the
                // dialog goes with the window), but other clicks may still
                // take someone out.
                let me = self.demo.you.me().0;
                let app = self.app();
                let other = self.cx.read(|cx| app.read(cx).members.sections.iter().flat_map(|s| s.members.iter()).find(|m| m.aci != me).map(|m| m.aci.clone()));
                let Some(other) = other else { return false };
                self.update(|a, _, cx| {
                    a.selected_member = Some(other);
                    cx.notify()
                });
            }
            Scene::Voice => {
                self.update(|a, _, cx| a.debug_join_voice("Lounge", cx));
                self.until("in the voice channel", |a| a.call.state.live.is_some());
            }
            Scene::CallLinks => self.open_call_links("Board meeting"),
            Scene::DmCall => {
                let ada = self.demo.bots[0].me();
                self.update(|a, _, cx| a.open_dm_with(ada, cx));
                self.until("Ada's chat", |a| a.current_channel().is_some_and(|c| c.kind == "dm"));
                self.update(|a, _, cx| a.debug_call_here(cx));
                self.until("calling Ada", |a| a.call.state.direct.live.is_some());
            }
            Scene::UserSettings => self.update(|_, w, cx| {
                safety::open_user_settings(cx.entity(), w, cx);
            }),
            Scene::ServerSettings => self.update(|a, w, cx| crate::settings::open(cx.entity(), a, None, w, cx)),
            Scene::ChannelSettings => self.update(|a, w, cx| {
                let id = a.current_channel().map(|c| c.id.clone()).unwrap_or_default();
                crate::forms::open_channel_settings(cx.entity(), a, id, w, cx);
            }),
            Scene::PlainGroup | Scene::PlainGroupMenu | Scene::GroupSettings | Scene::AddPeople => return self.set_up_plain_group(scene),
        }
        true
    }

    /// Hover at `at`, then click there. Whether the click changed anything
    /// the sweep can see.
    fn click(&mut self, scene: Scene, at: Point<Pixels>) -> bool {
        doing(format!("clicking in {scene:?} at ({:.0}, {:.0})", f32::from(at.x), f32::from(at.y)));
        let mut cx = self.vcx();
        cx.simulate_event(hover(at));
        cx.run_until_parked();
        let before = self.notes.get();
        cx.simulate_event(press(at));
        cx.simulate_event(release(at));
        // What it deferred, and its timers' first steps.
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        let window = self.window.expect("a window");
        self.notes.get() != before || self.windows() != [window]
    }

    /// Click every `step` px across `area` in `scene`, hovering first.
    /// Fails if fewer than `at_least` tiles reacted: the place has moved or
    /// gone, and the sweep would test nothing there.
    fn sweep(&mut self, scene: Scene, area: Bounds<Pixels>, step: f32, at_least: usize) {
        let start = Instant::now();
        let tile = step * 2.;
        let mut reacted = HashSet::new();
        let mut clicks = 0;
        self.open(scene);
        let mut y = f32::from(area.top()) + step / 2.;
        while y < f32::from(area.bottom()) {
            let mut x = f32::from(area.left()) + step / 2.;
            while x < f32::from(area.right()) {
                let key = ((x / tile) as i32, (y / tile) as i32);
                if !reacted.contains(&key) {
                    clicks += 1;
                    if self.click(scene, point(px(x), px(y))) {
                        reacted.insert(key);
                        self.open(scene);
                    }
                }
                x += step;
            }
            y += step;
        }
        doing(String::new());
        eprintln!("{scene:?} in {area:?}: {clicks} clicks, {} reacted, in {:.1?}", reacted.len(), start.elapsed());
        assert!(reacted.len() >= at_least, "{scene:?}: only {} spots reacted in {area:?}; has the layout moved?", reacted.len());
    }
}

// The main window's layout at 1320 × 840, under its title bar: the rail (72 px), the channel
// sidebar (240 px: its header 48, the user panel its bottom 52, a call's
// panel above that), the chat with its 48 px header and the composer at
// its foot, and the member list (240 px). Dialogs sit a tenth of the way
// down, centred.
fn area(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds { origin: point(px(x), px(y)), size: size(px(w), px(h)) }
}
const BAR: f32 = title_bar::HIGH;
/// With Home, over it in the title bar.
const RAIL: (f32, f32, f32, f32) = (0., 0., 72., 840.);
const SIDEBAR_HEADER: (f32, f32, f32, f32) = (72., BAR, 240., 48.);
const SIDEBAR: (f32, f32, f32, f32) = (72., BAR, 240., 840. - BAR);
const USER_PANEL: (f32, f32, f32, f32) = (72., 788., 240., 52.);
const CHANNEL_HEADER: (f32, f32, f32, f32) = (312., BAR, 768., 48.);
const MEMBERS: (f32, f32, f32, f32) = (1080., BAR, 240., 840. - BAR);
const MESSAGES: (f32, f32, f32, f32) = (312., BAR + 48., 768., 792. - BAR);
const MAIN: (f32, f32, f32, f32) = (312., BAR, 1008., 840. - BAR);
/// The server menu, under the sidebar's header.
const SERVER_MENU: (f32, f32, f32, f32) = (82., BAR + 52., 220., 560.);
/// The status menu, its bottom left corner above the user panel.
const STATUS_MENU: (f32, f32, f32, f32) = (80., 360., 280., 422.);

fn at(a: (f32, f32, f32, f32)) -> Bounds<Pixels> {
    area(a.0, a.1, a.2, a.3)
}

/// A dialog `w` wide, from its top to the window's bottom margin.
fn dialog(w: f32) -> Bounds<Pixels> {
    area((WINDOW.0 - w) / 2. + 4., WINDOW.1 / 10. + 4., w - 8., WINDOW.1 * 0.9 - 24.)
}

#[gpui_kit::test]
fn every_rail_button_clicks(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.sweep(Scene::General, at(RAIL), 8., 6);
}

#[gpui_kit::test]
fn every_server_menu_item_clicks(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.sweep(Scene::General, at(SIDEBAR_HEADER), 8., 1);
    s.sweep(Scene::ServerMenu, at(SERVER_MENU), 8., 4);
}

/// The server menu's Mark As Read, first in it: offered while a channel
/// has something to read (the demo's #memes), it reads the whole server
/// and closes, then rests until there's something new (the tree's
/// `can_mark_read`, from core).
#[gpui_kit::test]
fn the_server_menu_marks_the_server_read(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::ServerMenu);
    s.until("something to read", |a| a.tree.can_mark_read);
    // Its row: the menu's top, its padding, half a row down.
    let row = point(px(SERVER_MENU.0 + 60.), px(SERVER_MENU.1 + 6. + 16.));
    assert!(s.click(Scene::ServerMenu, row));
    s.until("read, and the menu closed", |a| !a.tree.can_mark_read && !a.server_menu);
    let unread: u32 = s.cx.read(|cx| s.app().read(cx).tree.categories.iter().flat_map(|c| &c.channels).map(|c| c.unread + c.mentions).sum());
    assert_eq!(unread, 0);
    // Resting: a click there does nothing, not even to the channel under
    // it.
    s.update(|a, _, cx| {
        a.server_menu = true;
        cx.notify()
    });
    s.draw();
    let open = |s: &Sweep| s.cx.read(|cx| s.app().read(cx).current_channel().map(|c| c.name.clone()));
    let before = open(&s);
    s.click(Scene::ServerMenu, row);
    s.draw();
    assert!(s.cx.read(|cx| s.app().read(cx).server_menu), "nothing to read: it rests, and the menu stays");
    assert_eq!(open(&s), before);
}

/// Leave Server asks core's question (`asks::leave_server_confirm`, the
/// phone's too) before anything goes, and closing it (what Cancel does)
/// leaves nothing.
#[gpui_kit::test]
fn leave_server_asks_and_cancel_keeps_us(cx: &mut TestAppContext) {
    use gpui_kit::component::WindowExt as _;
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let sid = s.demo.server.clone();
    let ask = guild_core::asks::leave_server_confirm(&s.cx.read(|cx| s.app().read(cx).server_name()));
    assert!(ask.title.starts_with("Leave '") && ask.danger, "{ask:?}");
    s.update(|a, w, cx| a.confirm_leave(w, cx));
    s.draw();
    let w = s.window.expect("a window");
    s.cx.update_window(w, |_, window, cx| {
        assert!(window.has_active_dialog(cx), "it asks first");
        window.close_dialog(cx);
    })
    .unwrap();
    s.draw();
    s.cx.update_window(w, |_, window, cx| assert!(!window.has_active_dialog(cx), "Cancel closes it")).unwrap();
    s.cx.executor().advance_clock(Duration::from_millis(500));
    s.draw();
    assert!(s.demo.you.servers().iter().any(|v| v.id == sid.0), "still in the server");
}

/// Delete Server (the owner's, last in Server Settings' sidebar) asks
/// core's question (`asks::delete_server_confirm`, the phone's too) with
/// the server's name to type. Pressed with anything else it stays open,
/// saying so (`typed_matches`); with the name, the server goes and we're
/// taken Home.
#[gpui_kit::test]
fn delete_server_wants_the_name_typed(cx: &mut TestAppContext) {
    use gpui_kit::component::WindowExt as _;
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let sid = s.demo.server.clone();
    assert!(s.cx.read(|cx| s.app().read(cx).tree().caps.delete), "the demo's server is ours");
    let ask = s.update(|a, w, cx| a.confirm_delete_server(w, cx)).expect("it asks");
    s.draw();
    let w = s.window.expect("a window");
    s.cx.update_window(w, |_, window, cx| {
        assert!(window.has_active_dialog(cx), "it asks first");
        ask.input.update(cx, |i, cx| i.set_value("night owls", window, cx));
        (ask.press)(window, cx);
        assert!(ask.wrong.get() && window.has_active_dialog(cx), "not its name: it stays open, saying so");
        ask.input.update(cx, |i, cx| i.set_value("Night Owls", window, cx));
        (ask.press)(window, cx);
        assert!(!window.has_active_dialog(cx), "its name: it goes ahead");
    })
    .unwrap();
    s.until("the server gone, and Home open", |a| a.selected_server == HOME && a.servers.iter().all(|v| v.id != sid.0));
    assert!(s.demo.you.servers().iter().all(|v| v.id != sid.0));
    assert!(s.demo.you.manifest(&sid).is_none());
}

#[gpui_kit::test]
fn every_channel_header_button_clicks(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.sweep(Scene::General, at(CHANNEL_HEADER), 8., 3);
}

#[gpui_kit::test]
fn every_user_panel_button_clicks(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.sweep(Scene::General, at(USER_PANEL), 6., 3);
    s.sweep(Scene::StatusMenu, at(STATUS_MENU), 8., 3);
}

#[gpui_kit::test]
fn every_member_list_spot_clicks(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.sweep(Scene::General, at(MEMBERS), 10., 3);
    s.sweep(Scene::Member, at(MEMBERS), 10., 3);
}

#[gpui_kit::test]
fn every_message_hover_action_clicks(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.sweep(Scene::General, at(MESSAGES), 12., 6);
}

#[gpui_kit::test]
fn every_voice_call_panel_control_clicks(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.sweep(Scene::Voice, at(SIDEBAR), 8., 3);
}

/// A 1:1 call as core's call state runs it here: it rings (its card on
/// top), is answered and hung up, and its end is said; one coming in
/// while we're in a voice channel's call is turned away busy, with no
/// card or ringtone, and left as missed.
#[gpui_kit::test]
fn a_direct_call_and_one_during_a_call(cx: &mut TestAppContext) {
    use guild_core::calls::Card;
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let grace = s.demo.bots[1].me();
    let ring = |s: &Sweep| {
        let _in = s.runtime.enter();
        s.calls.as_ref().expect("a window").ring(&grace)
    };
    ring(&s);
    s.until("Grace's call on top", |a| a.call.state.card() == Some(Card::Incoming) && a.call.state.alerting);
    s.update(|a, _, cx| a.accept_call(cx));
    s.until("connected", |a| a.debug_call_phase().as_deref() == Some("Connected") && a.call.state.card().is_none());
    s.update(|a, _, cx| a.hang_up(cx));
    s.until("why it ended, said", |a| a.call.state.direct.live.is_none() && a.call.state.direct.ended.is_some());

    s.open(Scene::Voice);
    ring(&s);
    let dm = guild_core::ids::dm_group(&grace).unwrap();
    s.until("Grace's call left as missed", |a| a.client.messages(&dm, 5, None).iter().any(|m| m.call.as_ref().is_some_and(|c| !c.outgoing && c.state == "missed")));
    s.until("still in the voice channel, nothing ringing", |a| a.call.state.live.is_some() && a.call.state.card().is_none() && !a.call.state.alerting && a.call.state.direct.idle());
}

#[gpui_kit::test]
fn every_voice_call_view_control_clicks(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.sweep(Scene::Voice, at(MAIN), 16., 3);
}

#[gpui_kit::test]
fn every_dm_call_control_clicks(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.sweep(Scene::DmCall, at(SIDEBAR), 8., 3);
    s.sweep(Scene::DmCall, at(MAIN), 16., 3);
}

#[gpui_kit::test]
fn every_privacy_and_safety_control_clicks(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.sweep(Scene::UserSettings, dialog(520.), 12., 2);
}

#[gpui_kit::test]
fn every_server_settings_control_clicks(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.sweep(Scene::ServerSettings, dialog(780.), 16., 2);
}

#[gpui_kit::test]
fn every_channel_settings_control_clicks(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.sweep(Scene::ChannelSettings, dialog(480.), 16., 2);
}

/// A row of the server menu takes the click, not the channel under it too.
#[gpui_kit::test]
fn a_click_in_the_server_menu_stays_in_it(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let open = |s: &Sweep| s.cx.read(|cx| s.app().read(cx).current_channel().map(|c| c.name.clone()));
    let before = open(&s);
    // Down the whole menu, which the channels are under.
    for y in (60..350).step_by(8) {
        s.update(|a, w, cx| {
            use gpui_kit::component::WindowExt as _;
            // (What the row before opened.)
            w.close_all_dialogs(cx);
            a.server_menu = true;
            a.server_menu_page = None;
            cx.notify()
        });
        s.draw();
        let at = point(px(SERVER_MENU.0 + 60.), px(BAR + y as f32));
        s.vcx().simulate_click(at, Modifiers::default());
        s.draw();
        assert_eq!(open(&s), before, "a click {y} px down");
    }
}
