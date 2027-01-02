//! The window as a screen reader and the keyboard have it
//! (docs/design/screen-readers.md, The tests): every place in it is opened
//! and what GPUI hands macOS is read. Whatever can be pressed there must have
//! a name, so a new button without one fails here, or in the lint at the end,
//! which reads the source for what no place here shows.
//!
//! `cargo test … screen_reader -- --nocapture` prints what's read out.

use super::*;
use crate::app::chat_style;
use core::prelude::v1::test;
use guild_core::chat_style::custom::Draft;
use guild_core::chat_style::{Color, Paper, Place};
use serde_json::Value;

/// One thing a screen reader stops at.
#[derive(Clone, Debug)]
pub(super) struct Stop {
    /// The same as long as it's there.
    pub(super) key: String,
    /// Where it's drawn, in the display's pixels: left, top, right, bottom.
    pub(super) at: Option<[f32; 4]>,
    pub(super) id: String,
    pub(super) role: String,
    /// What it reads: its name, or for words their value.
    pub(super) says: String,
    does: Vec<String>,
    /// Where it's drawn from.
    pub(super) from: String,
    aria: Value,
    depth: usize,
}

impl Stop {
    pub(super) fn pressed(&self) -> bool {
        self.does.iter().any(|a| a == "Click")
    }

    pub(super) fn on(&self) -> bool {
        self.aria["selected"] == true || self.aria["toggled"] == "True"
    }
}

impl Sweep {
    /// All a screen reader gets, in its order.
    pub(super) fn stops(&self) -> Vec<Stop> {
        self.vcx().simulate_accessibility_activation();
        self.draw();
        let tree = self.vcx().update(|w, _| w.debug_a11y_tree_json()).expect("the tree");
        let tree: Value = serde_json::from_str(&tree).unwrap();
        let mut out = vec![];
        read(&tree["nodes"], tree["root"].as_str().unwrap(), 0, &mut out);
        out
    }

    /// What's said by itself just now (news.rs).
    fn told(&self) -> Vec<String> {
        self.stops().into_iter().filter(|s| s.role == "Status").map(|s| s.says).collect()
    }

    /// What has the keyboard, by name.
    fn focused(&self) -> Option<Stop> {
        self.vcx().simulate_accessibility_activation();
        self.draw();
        let tree: Value = serde_json::from_str(&self.vcx().update(|w, _| w.debug_a11y_tree_json()).unwrap()).unwrap();
        let at = tree["gpui_focus"].as_str()?.to_string();
        let mut out = vec![];
        read(&tree["nodes"], &at, 0, &mut out);
        Some(out.remove(0))
    }

    pub(super) fn focus_says(&self) -> String {
        self.focused().map(|s| s.says).unwrap_or_default()
    }

    pub(super) fn strike(&self, keys: &str) {
        self.vcx().simulate_keystrokes(keys);
        self.draw();
        self.draw();
    }

    /// Pressed and let go: a control is pressed as its key comes up.
    pub(super) fn press_key(&self, key: &'static str) {
        let mut cx = self.vcx();
        let keystroke = Keystroke::parse(key).unwrap();
        cx.simulate_event(KeyDownEvent { keystroke: keystroke.clone(), is_held: false, prefer_character_input: false });
        cx.simulate_event(KeyUpEvent { keystroke });
        self.draw();
        self.draw();
    }
}

fn read(nodes: &Value, key: &str, depth: usize, out: &mut Vec<Stop>) {
    let n = &nodes[key];
    let aria = &n["aria"];
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let says = [&aria["label"], &aria["value"]].into_iter().map(text).find(|s| !s.trim().is_empty()).unwrap_or_default();
    let does = match &aria["on_action"] {
        Value::Array(a) => a.iter().map(text).collect(),
        one => vec![text(one)],
    };
    let role = text(&aria["role"]);
    if !matches!(role.as_str(), "Window" | "TextRun" | "GenericContainer" | "") {
        let at = n["bounds"].as_array().map(|b| [0, 1, 2, 3].map(|i| b[i].as_f64().unwrap() as f32));
        out.push(Stop { key: text(&n["accesskit_id"]), at, id: text(&n["element_id"]), role, says, does, from: text(&n["source_location"]), aria: aria.clone(), depth });
    }
    for c in n["children"].as_array().into_iter().flatten() {
        read(nodes, c.as_str().unwrap(), depth + 1, out);
    }
}

pub(super) type Set = fn(&mut GuildApp, &mut Window, &mut Context<GuildApp>);

/// The places read, each with what opens it from #general.
pub(super) const PLACES: &[(&str, Scene, Set)] = &[
    ("The main window", Scene::General, |_, _, _| {}),
    ("The server menu", Scene::ServerMenu, |_, _, _| {}),
    ("Our status menu", Scene::StatusMenu, |_, _, _| {}),
    ("Notification profiles, in it", Scene::StatusMenu, |a, _, cx| a.debug_profiles_menu(Some(""), cx)),
    ("A member's panel", Scene::Member, |_, _, _| {}),
    ("A voice channel's call", Scene::Voice, |_, _, _| {}),
    ("A 1:1 call", Scene::DmCall, |_, _, _| {}),
    ("Call links", Scene::CallLinks, |_, _, _| {}),
    ("Privacy & Safety", Scene::UserSettings, |_, _, _| {}),
    ("Channel settings", Scene::ChannelSettings, |_, _, _| {}),
    ("A plain group", Scene::PlainGroup, |_, _, _| {}),
    ("Its menu", Scene::PlainGroupMenu, |_, _, _| {}),
    ("Its settings", Scene::GroupSettings, |_, _, _| {}),
    ("Add people", Scene::AddPeople, |_, _, _| {}),
    ("Pins", Scene::General, |a, _, cx| {
        a.pins_open = true;
        cx.notify()
    }),
    ("The inbox", Scene::General, |a, _, cx| a.debug_inbox(true, cx)),
    ("The quick switcher", Scene::General, |a, w, cx| a.debug_switcher("g", w, cx)),
    ("Search", Scene::General, |a, w, cx| a.debug_search("owl", w, cx)),
    ("The threads", Scene::General, |a, _, cx| a.debug_threads_list(cx)),
    ("Photos, files and links", Scene::General, |a, _, cx| a.open_chat_media(None, cx)),
    ("The composer's emoji", Scene::General, |a, _, cx| {
        a.composer_picker = Some(ComposerPicker::Emoji(paste::Stage::Channel));
        cx.notify()
    }),
    ("Every smiley", Scene::General, |a, _, cx| {
        a.composer_picker = Some(ComposerPicker::Emoji(paste::Stage::Channel));
        a.debug_picker_category(1, cx)
    }),
    ("Its stickers", Scene::General, |a, _, cx| a.debug_composer_picker(true, cx)),
    ("Its GIFs", Scene::General, |a, _, cx| a.debug_gif_picker(cx)),
    ("Its menu of files, polls and contacts", Scene::General, |a, _, cx| a.debug_plus_menu(cx)),
    ("Reacting to a message", Scene::General, |a, _, cx| a.debug_open_picker_on_last(cx)),
    ("A message's menu", Scene::General, |a, _, cx| a.debug_message_menu(point(px(600.), px(400.)), cx)),
    ("A person's menu", Scene::General, |a, _, cx| a.debug_member_menu("Ada", cx)),
    ("A person's card", Scene::General, |a, _, cx| a.debug_show_user("Ada", cx)),
    ("A channel's menu", Scene::General, |a, _, cx| a.debug_chan_menu("general", point(px(200.), px(300.)), cx)),
    ("A category's menu", Scene::General, |a, _, cx| {
        let name = a.tree.categories.iter().find(|c| !c.name.is_empty()).map(|c| c.name.clone()).unwrap_or_default();
        a.debug_cat_menu(&name, point(px(200.), px(300.)), cx)
    }),
    ("A server's menu, on the rail", Scene::General, |a, _, cx| a.debug_rail_menu(point(px(60.), px(100.)), None, cx)),
    ("Who reacted", Scene::General, |a, w, cx| a.debug_open_reactors(w, cx)),
    ("Schedule a message", Scene::General, |a, w, cx| a.debug_schedule_menu("later", point(px(600.), px(600.)), w, cx)),
    ("Scheduled messages", Scene::General, |a, w, cx| a.debug_scheduled_list(w, cx)),
    ("Our custom status", Scene::General, |a, w, cx| a.debug_custom_status(w, cx)),
    ("Events", Scene::General, |a, w, cx| a.debug_open_events(w, cx)),
    ("A new event", Scene::General, |a, w, cx| a.open_event_form(None, w, cx)),
    ("New message", Scene::General, |a, w, cx| a.debug_new_message(w, cx)),
    ("New group", Scene::General, |a, w, cx| drop(a.debug_new_group(w, cx))),
    ("A poll", Scene::General, |a, w, cx| a.open_create_poll(w, cx)),
    ("The stories", Scene::General, |a, w, cx| a.debug_stories("list", w, cx)),
    ("The sticker maker", Scene::General, |a, w, cx| a.open_sticker_maker(w, cx)),
    ("The shortcuts", Scene::General, |a, w, cx| a.do_nav(keys::Nav::Shortcuts, w, cx)),
    ("The debug log", Scene::General, |a, w, cx| a.open_debug_log(w, cx)),
    ("The report inbox", Scene::General, |a, w, cx| drop(a.open_reports(w, cx))),
    ("A new channel", Scene::General, |a, w, cx| drop(crate::forms::open_create_channel(cx.entity(), a, w, cx))),
    ("A new role", Scene::General, |a, w, cx| crate::forms::open_create_role(cx.entity(), a, w, cx)),
    ("Invite people", Scene::General, |a, w, cx| crate::forms::open_invite(cx.entity(), a, w, cx)),
    ("A new server", Scene::General, |_, w, cx| {
        let app = cx.entity();
        w.defer(cx, move |w, cx| crate::forms::open_create_server(app, w, cx))
    }),
    ("Join a server", Scene::General, |_, w, cx| {
        let app = cx.entity();
        w.defer(cx, move |w, cx| drop(crate::invites::open_join(app, None, w, cx)))
    }),
    ("Discover", Scene::General, |_, w, cx| {
        let app = cx.entity();
        w.defer(cx, move |w, cx| drop(crate::discovery::open_discover(app, w, cx)))
    }),
    ("Manage storage", Scene::General, |_, w, cx| {
        let app = cx.entity();
        w.defer(cx, move |w, cx| drop(crate::app::data_storage::open_storage(app, w, cx)))
    }),
    ("The friend map", Scene::General, |_, w, cx| {
        let app = cx.entity();
        w.defer(cx, move |w, cx| drop(crate::friend_map::open(app, w, cx)))
    }),
    ("A story", Scene::General, |a, w, cx| a.debug_stories("row:Ada", w, cx)),
    ("A story of our own to write", Scene::General, |a, w, cx| a.debug_stories("compose:hoot", w, cx)),
    ("Turning stories off", Scene::General, |a, w, cx| a.debug_stories("ask:off", w, cx)),
    ("Forwarding", Scene::General, |a, w, cx| drop(a.debug_forward("", w, cx))),
    ("Reporting someone", Scene::General, |a, w, cx| drop(a.debug_report_member("Ada", w, cx))),
    ("Reporting a message", Scene::General, |a, w, cx| drop(a.debug_report_message("Ada", w, cx))),
    ("A safety number", Scene::DmCall, |a, w, cx| a.debug_safety_number(w, cx)),
    ("Disappearing messages", Scene::DmCall, |a, _, cx| a.debug_timer_menu(cx)),
    ("The spam check", Scene::General, |a, w, cx| a.debug_open_verify(w, cx)),
    ("Recording", Scene::General, |a, _, cx| a.debug_voice_record(false, cx)),
    ("A webhook's card", Scene::General, |a, _, cx| a.debug_open_webhook_card("Dee", cx)),
    ("The first questions", Scene::General, |a, w, cx| a.debug_open_onboarding(w, cx)),
    ("The rules", Scene::General, |a, w, cx| a.debug_open_rules(w, cx)),
    ("The reactions offered", Scene::General, |a, w, cx| a.debug_customize_reactions(w, cx)),
    ("A contact to send", Scene::General, |a, w, cx| drop(a.debug_share_contact(w, cx))),
    ("A thread to start", Scene::General, |a, w, cx| a.debug_prompt_thread("evening", w, cx)),
    ("The server menu's notifications", Scene::ServerMenu, |a, _, cx| a.debug_server_notify_menu(cx)),
    ("A post to write", Scene::General, |a, w, cx| a.debug_new_post(w, cx)),
    ("Following a channel", Scene::General, |a, w, cx| a.debug_open_follow(w, cx)),
    ("A chat's color and wallpaper", Scene::General, |a, w, cx| {
        let chat = Place::Chat(a.selected_gid().unwrap());
        a.client.save_color(&chat, &Draft { gradient: true, ..Draft::default() });
        a.client.set_wallpaper(&chat, Paper::Preset { id: "sunset".into() });
        chat_style::page::open(cx.entity(), a, chat, w, cx);
    }),
    ("A color of our own", Scene::General, |a, w, cx| {
        let page = chat_style::page::open(cx.entity(), a, Place::All, w, cx);
        page.update(cx, |p, cx| p.debug_edit(cx))
    }),
    ("A file waiting", Scene::General, |a, _, cx| {
        let f = std::env::temp_dir().join(format!("sg-reader-{}.txt", std::process::id()));
        std::fs::write(&f, "words").unwrap();
        a.debug_stage_file(f, cx)
    }),
];

/// More, each two steps in: what leads there, then what opens it.
pub(super) const FURTHER: &[(&str, Set, Set)] = &[
    ("A picture, large", |a, _, cx| a.debug_select_channel("memes", cx), |a, w, cx| a.debug_view_last_image(w, cx)),
    ("A sticker pack", |a, _, cx| a.debug_select_channel("memes", cx), |a, _, cx| a.debug_sticker_pack(cx)),
    ("A folder on the rail", |a, _, cx| a.debug_folder(Some(true), cx), |_, _, _| {}),
    ("A folder's menu", |a, _, cx| a.debug_folder(Some(true), cx), |a, w, cx| a.debug_folder_menu(false, point(px(60.), px(100.)), w, cx)),
    ("A folder's settings", |a, _, cx| a.debug_folder(Some(true), cx), |a, w, cx| a.debug_folder_menu(true, point(px(60.), px(100.)), w, cx)),
];

/// What's wrong with what's read there, as `place: what, from`.
fn wrong(place: &str, stops: &[Stop]) -> Vec<String> {
    let mut out = vec![];
    // The controls and rows this one is in, outermost first.
    let mut within: Vec<&Stop> = vec![];
    for s in stops {
        within.truncate(within.iter().take_while(|w| w.depth < s.depth).count());
        let what = |why: &str| format!("{place}: {} {} {:?} {why}, drawn at {}", s.role, s.id, s.says, s.from);
        // A name is letters, digits or an emoji: "✕" reads as "multiplication x".
        let emoji = || guild_core::emoji::segment(&s.says, None).iter().any(|x| matches!(x, guild_core::emoji::Segment::Emoji { .. }));
        let used = s.pressed() || matches!(s.role.as_str(), "Slider" | "Switch" | "CheckBox" | "TextInput" | "MultilineTextInput");
        if used && !s.says.chars().any(char::is_alphanumeric) && !emoji() {
            out.push(what("has no name"));
        }
        // (A panel is a group that takes clicks only to keep them.)
        if s.role == "Label" && within.iter().any(|w| (w.pressed() && w.role != "Group") || w.role == "ListItem") {
            out.push(what(&format!("is read twice, being in {:?}", within.last().map(|w| &w.says))));
        }
        within.push(s);
    }
    out
}

/// What a place asks the client for, and a dialog on its way in.
pub(super) fn settle(s: &Sweep) {
    for _ in 0..4 {
        s.cx.executor().advance_clock(Duration::from_millis(150));
        s.draw();
    }
}

/// The same, until something `new` is there; false if nothing came. Some
/// places ask the client first, on a thread of its own ("New message" whom
/// there is), and how long that takes is the machine's to say.
pub(super) fn settle_open(s: &Sweep, new: impl Fn(&Stop) -> bool) -> bool {
    settle(s);
    let start = Instant::now();
    while !s.stops().iter().any(&new) {
        if start.elapsed() > crate::test_wait::WAIT {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
        s.draw();
        if s.stops().iter().any(&new) {
            settle(s);
        }
    }
    true
}

fn walk(cx: &mut TestAppContext, part: usize) {
    let mut s = Sweep::new(cx);
    let mut bad = vec![];
    s.open(Scene::General);
    let main: Vec<String> = s.stops().into_iter().map(|x| x.says).collect();
    for (place, scene, set) in PLACES.iter().skip(part).step_by(4) {
        doing(format!("reading {place}"));
        s.open(*scene);
        s.update(|a, w, cx| set(a, w, cx));
        if *place == PLACES[0].0 {
            settle(&s);
        } else if !settle_open(&s, |x| !main.contains(&x.says)) {
            bad.push(format!("{place} didn't open"));
        }
        read_place(&s, place, &mut bad);
    }
    if part == 1 {
        let server = s.demo.server.clone();
        s.runtime.block_on(guild_core::demo::sticker_chat(&s.demo.you, &s.demo.bots[0], &server, "memes", 2)).unwrap();
        s.runtime.block_on(s.demo.you.create_server("Owl Hill", Some("🦉"))).unwrap();
        s.until("a second server", |a| a.servers.len() > 2);
        for (place, go, set) in FURTHER {
            doing(format!("reading {place}"));
            s.open(Scene::General);
            s.update(|a, w, cx| go(a, w, cx));
            settle(&s);
            let before: Vec<String> = s.stops().into_iter().map(|x| x.says).collect();
            s.update(|a, w, cx| set(a, w, cx));
            let seen = if place.ends_with("rail") { &main } else { &before };
            if !settle_open(&s, |x| !seen.contains(&x.says)) {
                bad.push(format!("{place} didn't open"));
            }
            read_place(&s, place, &mut bad);
        }
    }
    // Each page of a server's settings.
    if part == 0 {
        for tab in crate::settings::TABS {
            doing(format!("reading a server's {tab:?} settings"));
            s.open(Scene::General);
            s.update(|a, w, cx| crate::settings::open(cx.entity(), a, Some(tab), w, cx));
            settle(&s);
            read_place(&s, &format!("A server's settings, {tab:?}"), &mut bad);
        }
    }
    doing(String::new());
    assert!(bad.is_empty(), "not right for a screen reader (says.rs):\n{}", bad.join("\n"));
}

fn read_place(s: &Sweep, place: &str, bad: &mut Vec<String>) {
    let stops = s.stops();
    let lines = stops.iter().map(|x| format!("{}{} {:?}{}{}\n", "  ".repeat(x.depth), x.role, x.says, if x.on() { ", on" } else { "" }, if x.pressed() { "" } else { ", not pressed" }));
    // In one go: the tests beside this print too.
    eprintln!("== {place}\n{}", lines.collect::<String>());
    bad.extend(wrong(place, &stops));
    // And where it can be got at (cut_off.rs).
    let tree = s.vcx().update(|w, _| w.debug_a11y_tree_json()).expect("the tree");
    bad.extend(crate::cut_off::in_tree(&tree).into_iter().map(|c| format!("{place}: cut off: {c}")));
}

#[gpui_kit::test]
fn everything_to_press_has_a_name(cx: &mut TestAppContext) {
    walk(cx, 0);
}

#[gpui_kit::test]
fn everything_to_press_has_a_name_2(cx: &mut TestAppContext) {
    walk(cx, 1);
}

#[gpui_kit::test]
fn everything_to_press_has_a_name_3(cx: &mut TestAppContext) {
    walk(cx, 2);
}

#[gpui_kit::test]
fn everything_to_press_has_a_name_4(cx: &mut TestAppContext) {
    walk(cx, 3);
}

/// A chat's colour is chosen by its name, and one of our own is made with
/// the arrows, the colour it comes to said as it changes.
#[gpui_kit::test]
fn a_color_is_chosen_without_seeing_it(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let page = s.update(|a, w, cx| chat_style::page::open(cx.entity(), a, Place::All, w, cx));
    let on = |s: &Sweep| s.stops().into_iter().filter(|x| x.on() && x.id.contains("chat-color")).map(|x| x.says).collect::<Vec<_>>();
    s.until("the page", |_| true);
    assert_eq!(on(&s), ["Auto"]);
    let ember = s.stops().into_iter().find(|x| x.says == "Ember, orange to dark red").expect("ember");
    assert!(ember.pressed() && ember.role == "Tab", "{} {:?}", ember.role, ember.does);
    s.demo.you.set_chat_color(&Place::All, Color::Preset { id: "ember".into() });
    s.draw();
    assert_eq!(on(&s), ["Ember, orange to dark red"]);

    s.update(|_, _, cx| page.update(cx, |p, cx| p.debug_edit(cx)));
    s.draw();
    assert_eq!(s.told(), ["blue to purple"]);
    for _ in 0..40 {
        if s.focus_says() == "Hue" {
            break;
        }
        s.strike("tab");
    }
    assert_eq!(s.focus_says(), "Hue");
    for _ in 0..3 {
        s.strike("pagedown");
    }
    assert_eq!(s.told(), ["dark blue to purple"], "ten a press, from 226 to 196");
}

#[gpui_kit::test]
fn news_is_told_as_it_happens(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    s.vcx().simulate_accessibility_activation();
    s.draw();
    assert_eq!(s.told(), [""; 0], "what was there isn't news");

    // Someone else's message in the open chat, once, whole.
    s.ada_posts("general", "anyone up", 1);
    s.until("Ada's message", |a| a.messages.last().is_some_and(|m| m.body == "anyone up 1"));
    let told = s.told();
    assert!(told.len() == 1 && told[0].starts_with("Ada, ") && told[0].ends_with(", anyone up 1"), "{told:?}");
    s.cx.executor().advance_clock(Duration::from_secs(5));
    assert_eq!(s.told(), [""; 0], "gone before it's met by hand");

    // Ours isn't said, unless it didn't go.
    s.update(|a, w, cx| a.debug_send_text("me too", w, cx));
    s.until("ours", |a| a.messages.last().is_some_and(|m| m.body == "me too" && m.sending.is_none()));
    assert_eq!(s.told(), [""; 0]);
    s.demo.network.fail_sends(&s.demo.you.me(), 1);
    s.update(|a, w, cx| a.debug_send_text("still me", w, cx));
    s.until("ours, not sent", |a| a.messages.last().is_some_and(|m| m.sending.as_ref().is_some_and(|x| x.failed())));
    let told = s.told();
    assert!(told.len() == 1 && told[0].starts_with(&s.see(|a| a.messages.last().unwrap().sending.as_ref().unwrap().label())), "{told:?}");
    s.cx.executor().advance_clock(Duration::from_secs(5));

    // A refusal, a toast and a call.
    s.update(|a, _, cx| a.notify_error("The owls are asleep.", cx));
    assert_eq!(s.told(), ["The owls are asleep."]);
    s.cx.executor().advance_clock(Duration::from_secs(5));
    let calls = s.calls.clone().expect("a window");
    {
        let _in = s.runtime.enter();
        calls.ring(&s.demo.bots[1].me());
    }
    s.until("Grace's call", |a| a.call.state.card().is_some());
    assert!(s.told().contains(&"Grace, Incoming voice call".to_string()), "{:?}", s.told());
}

impl Sweep {
    /// Presses `key` until what has the keyboard is called `name`.
    pub(super) fn go_to(&self, key: &str, name: &str) -> Stop {
        let mut seen = vec![];
        for _ in 0..80 {
            self.strike(key);
            let at = self.focused();
            if let Some(at) = at.as_ref().filter(|a| a.says == name) {
                return at.clone();
            }
            seen.push(at.map(|a| a.says).unwrap_or_default());
        }
        panic!("{key} never came to {name:?}, but to {seen:?}");
    }

    fn in_the_box(&self) -> bool {
        self.focused().is_some_and(|f| f.role == "MultilineTextInput")
    }
}

#[gpui_kit::test]
fn f6_goes_from_part_to_part(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.update(|a, w, cx| a.debug_focus_composer(w, cx));
    assert!(s.in_the_box(), "{:?}", s.focused());
    let mut went = vec![];
    for _ in 0..5 {
        s.strike("f6");
        let at = s.focused().expect("somewhere");
        went.push((at.role.clone(), at.says.clone()));
    }
    let newest = s.see(|a| says::message(a.messages.last().unwrap()));
    assert_eq!(went[0], ("Tab".into(), "Ada, Moderator, sigcord".into()), "the members");
    assert_eq!(went[1].0, "Tab", "the rail");
    assert!(went[1].1.starts_with("Home"), "{went:?}");
    assert_eq!(went[2].1, "Night Owls", "the channels");
    assert_eq!(went[3], ("ListItem".into(), newest), "the newest message");
    assert_eq!(went[4].0, "MultilineTextInput", "and round to the box");
    s.strike("shift-f6");
    assert_eq!(s.focused().unwrap().role, "ListItem", "and back");
}

#[gpui_kit::test]
fn a_channel_opens_by_keyboard(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let to = s.go_to("tab", "announcements, announcement channel");
    assert_eq!((to.role.as_str(), to.on()), ("Tab", false));
    s.press_key("enter");
    s.until("announcements", |a| a.current_channel().is_some_and(|c| c.name == "announcements"));
    let there = s.stops().into_iter().find(|x| x.says == to.says).expect("still there");
    assert!(there.on(), "and said to be the one open");
}

#[gpui_kit::test]
fn a_message_is_one_stop_and_its_buttons_are_inside(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let words = |s: &Sweep, back: usize| s.see(|a| says::message(&a.messages[a.messages.len() - 1 - back]));
    let reply = |s: &Sweep| s.stops().iter().filter(|x| x.says == "Reply").count();
    assert_eq!(reply(&s), 0, "no message's buttons are read while nothing's on it");
    s.update(|a, w, cx| a.debug_focus_composer(w, cx));
    s.strike("shift-f6");
    assert_eq!(s.focus_says(), words(&s, 0));
    assert_eq!(reply(&s), 1, "its buttons, and only its");

    // Up and down: from message to message.
    s.strike("up");
    assert_eq!(s.focus_says(), words(&s, 1));
    s.strike("up");
    assert_eq!(s.focus_says(), words(&s, 2));
    s.strike("down");
    assert_eq!(s.focus_says(), words(&s, 1));

    // Right goes into it; up from in there, to the one before.
    s.go_to("right", "Reply");
    s.strike("up");
    assert_eq!(s.focus_says(), words(&s, 1), "out to the message itself");
    s.go_to("right", "Reply");
    s.press_key("enter");
    assert!(s.see(|a| a.reply.is_some()), "Reply was pressed");
    assert!(s.in_the_box(), "and the box has the keyboard");
}

/// Retry and Delete on a message that didn't go, and the keyboard is still
/// somewhere of use once they're gone.
#[gpui_kit::test]
fn a_message_that_didnt_go_is_sent_again_by_keyboard(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let last = |s: &Sweep| s.see(|a| says::message(a.messages.last().unwrap()));
    s.demo.network.fail_sends(&s.demo.you.me(), 2);
    s.update(|a, w, cx| a.debug_send_text("the owls are back", w, cx));
    let failed = |a: &GuildApp| a.messages.last().is_some_and(|m| m.body == "the owls are back" && m.sending.as_ref().is_some_and(|x| x.failed()));
    s.until("not sent", failed);
    s.update(|a, w, cx| a.debug_focus_composer(w, cx));
    s.strike("shift-f6");
    assert_eq!(s.focus_says(), last(&s));

    // Again, and it fails again: still there to press.
    s.go_to("right", "Retry");
    s.press_key("enter");
    s.until("not sent again", failed);
    assert_eq!(s.focus_says(), "Retry");
    s.press_key("enter");
    s.until("sent", |a| a.messages.last().is_some_and(|m| m.body == "the owls are back" && m.sending.is_none()));
    assert_eq!(s.focus_says(), last(&s));

    s.demo.network.fail_sends(&s.demo.you.me(), 1);
    s.update(|a, w, cx| a.debug_send_text("never mind", w, cx));
    s.until("not sent", |a| a.messages.last().is_some_and(|m| m.sending.as_ref().is_some_and(|x| x.failed())));
    s.update(|a, w, cx| a.debug_focus_composer(w, cx));
    s.strike("shift-f6");
    s.go_to("right", "Delete");
    s.press_key("enter");
    s.until("gone", |a| a.messages.iter().all(|m| m.body != "never mind"));
    assert!(s.in_the_box() || s.focus_says() == last(&s), "{:?}", s.focused());
}

#[gpui_kit::test]
fn the_menu_key_opens_a_messages_menu_and_esc_comes_back(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.update(|a, w, cx| a.debug_focus_composer(w, cx));
    s.strike("shift-f6");
    let message = s.focus_says();
    s.strike("shift-f10");
    s.until("its menu", |a| a.copy_menu.is_some());
    s.draw();
    let first = s.focus_says();
    assert_eq!(first, "Forward", "the keyboard is in it");
    // Round and round in it, not out.
    let mut there = vec![];
    for _ in 0..12 {
        s.strike("tab");
        there.push(s.focus_says());
    }
    assert!(there.contains(&first) && there.iter().all(|w| *w != message), "{there:?}");
    // (Not `strike`: that draws the window whether it's asked to or not.)
    s.vcx().simulate_keystrokes("escape");
    assert_eq!(says::lines(), 1, "the line's round the message again, at once");
    assert!(s.see(|a| a.copy_menu.is_none()), "Esc closes it");
    assert_eq!(s.focus_says(), message, "and the keyboard is back where it was");
    s.strike("escape");
    assert!(s.in_the_box(), "Esc again: the message box");

    // From each message, whatever of its own is under the menu.
    s.strike("shift-f6");
    let mut left = s.see(|a| a.messages.len());
    while left > 0 {
        left -= 1;
        let message = s.focus_says();
        s.strike("shift-f10");
        assert!(s.see(|a| a.copy_menu.is_some()), "no menu on {message}");
        s.strike("escape");
        assert_eq!(s.focus_says(), message);
        s.strike("up");
    }
}

/// A press of the mouse doesn't move the keyboard, with either button.
#[gpui_kit::test]
fn a_right_click_leaves_the_message_box_the_keyboard(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.update(|a, w, cx| a.debug_focus_composer(w, cx));
    // (Not `in_the_box`, which turns the tree on, as a screen reader does.)
    let in_the_box = |s: &mut Sweep| s.update(|a, w, cx| a.composer.read(cx).focus_handle(cx).is_focused(w));
    assert!(in_the_box(&mut s));
    // A message's row, its picture and its name.
    for x in [900., 348., 390.] {
        for button in [MouseButton::Right, MouseButton::Middle] {
            let at = point(px(x), px(WINDOW.1 - 100.));
            s.vcx().simulate_mouse_down(at, button, Modifiers::default());
            s.vcx().simulate_mouse_up(at, button, Modifiers::default());
            s.draw();
            assert!(in_the_box(&mut s), "{button:?} at {x}");
        }
    }
    assert!(s.see(|a| a.copy_menu.is_some() || a.member_menu.is_some()), "it was on a message");
}

/// VoiceOver's press comes as the mouse's (popup.rs): what opens would
/// open in silence.
#[gpui_kit::test]
fn a_menu_a_screen_reader_opens_takes_the_keyboard(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.update(|a, w, cx| a.debug_focus_composer(w, cx));
    let press = |s: &Sweep| {
        s.vcx().simulate_click(point(px(190.), px(BAR + 23.)), Modifiers::default());
        s.draw();
        s.draw();
        assert!(s.see(|a| a.server_menu));
    };
    press(&s);
    assert!(s.in_the_box(), "the mouse's: it stays in the message box");
    s.update(|a, _, cx| {
        a.server_menu = false;
        cx.notify();
    });
    s.draw();

    s.vcx().simulate_accessibility_activation();
    s.draw();
    press(&s);
    assert!(!s.in_the_box());
    assert_eq!(s.focus_says(), "Mark As Read");
    s.strike("escape");
    assert!(s.see(|a| !a.server_menu) && s.in_the_box(), "and it goes back");
}

#[gpui_kit::test]
fn a_persons_card_takes_the_keyboard_and_gives_it_back(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.update(|a, w, cx| a.debug_focus_composer(w, cx));
    s.strike("f6");
    let ada = s.focus_says();
    assert!(ada.starts_with("Ada, "), "{ada}");
    s.press_key("enter");
    assert_eq!(s.focus_says(), "Close, Ada");
    // On through the card and out of it: it isn't over anything.
    s.go_to("tab", &ada);
    s.go_to("shift-tab", "Close, Ada");
    s.press_key("enter");
    assert!(s.see(|a| a.selected_member.is_none()));
    assert_eq!(s.focus_says(), ada);
}

#[gpui_kit::test]
fn a_picker_takes_the_keyboard_and_gives_it_back(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.update(|a, w, cx| a.debug_focus_composer(w, cx));
    s.go_to("tab", "Select Emoji");
    s.press_key("enter");
    assert!(s.see(|a| a.composer_picker == Some(ComposerPicker::Emoji(paste::Stage::Channel))));
    assert_eq!(s.focus_says(), "Search emoji");
    s.strike("tab");
    assert_ne!(s.focus_says(), "Search emoji", "Tab goes on from the search");
    s.strike("escape");
    assert!(s.see(|a| a.composer_picker.is_none()));
    assert_eq!(s.focus_says(), "Select Emoji");
}

#[gpui_kit::test]
fn what_has_the_keyboard_is_in_sight(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.ada_posts("general", "a long night", 40);
    s.open(Scene::General);
    s.until("them all", |a| a.messages.len() > 40);
    s.update(|a, w, cx| a.debug_focus_composer(w, cx));
    s.strike("shift-f6");
    for n in 0..30 {
        s.strike("up");
        s.draw();
        let at = s.vcx().update(|window, cx| says::focused_at(window, cx)).expect("a message");
        assert!(at.top() >= px(BAR + 48.) && at.bottom() <= px(WINDOW.1 - 52.), "{n} up: {at:?} is out of sight");
        assert_eq!(says::lines(), 1, "{n} up: a line round the message, not round each button in it too");
    }
}

#[gpui_kit::test]
fn a_messages_buttons_are_over_the_line_round_it(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.update(|a, w, cx| a.debug_focus_composer(w, cx));
    s.strike("shift-f6");
    s.draw();
    let at = s.see(|a| a.messages.last().unwrap().sent_at);
    let buttons = s.vcx().debug_bounds(Box::leak(format!("message-buttons-{at}").into_boxed_str())).expect("its buttons");
    let (quads, scale, line) = s.vcx().update(|window, cx| (window.painted_quads(), window.scale_factor(), says::focused_at(window, cx).expect("the message")));
    // The quads are in the order they're painted.
    let line = quads.iter().rposition(|q| q.border_widths.top == px(2.).scale(scale) && q.bounds.contains(&line.center().scale(scale))).expect("the line round it");
    let row = quads.iter().position(|q| q.bounds == buttons.scale(scale)).expect("the row of buttons");
    assert!(quads[line].bounds.intersects(&quads[row].bounds), "they cross");
    assert!(line < row, "the line is under its buttons");
}

#[gpui_kit::test]
fn typing_on_a_control_goes_to_the_box(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.update(|a, w, cx| a.debug_focus_composer(w, cx));
    s.go_to("tab", "Select Emoji");
    s.vcx().simulate_input("hoo");
    s.draw();
    assert_eq!((s.typed().as_str(), s.in_the_box()), ("hoo", true));
    // And out of it again, with what's typed left there.
    s.strike("tab");
    assert_eq!((s.typed().as_str(), s.in_the_box()), ("hoo", false));
}
