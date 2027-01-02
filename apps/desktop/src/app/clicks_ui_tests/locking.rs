//! App lock in the window (crate::app_lock, app/locking.rs): while it's
//! locked nothing of the app is drawn, read out or reached, what was asked
//! for waits, a call can be answered, and it's all there after. The check is
//! the tests' own. The rules are core's and tested there
//! (guild_core::app_lock).

use super::*;
use crate::app_lock::{self, check::Check};
use guild_core::app_lock::words::{LOCKED_MESSAGE, LOCK_NOW};
use guild_core::app_lock::{Able, Answer, Change, Do};
use tokio::sync::oneshot;

/// The system's check, made up: it answers when told.
#[derive(Clone, Default)]
struct Asked {
    up: Rc<RefCell<Vec<oneshot::Sender<Answer>>>>,
    why: Rc<RefCell<Vec<&'static str>>>,
}

impl Check for Asked {
    fn able(&self) -> Able {
        Able::Yes
    }
    fn ask(&self, reason: &'static str) -> oneshot::Receiver<Answer> {
        let (tx, rx) = oneshot::channel();
        self.up.borrow_mut().push(tx);
        self.why.borrow_mut().push(reason);
        rx
    }
    fn take_down(&self) {
        self.up.borrow_mut().clear();
    }
}

impl Asked {
    fn answers(&self, s: &Sweep, a: Answer) {
        let up = self.up.borrow_mut().pop().expect("the check is up");
        let _ = up.send(a);
        s.draw();
    }

    fn is_up(&self) -> bool {
        !self.up.borrow().is_empty()
    }
}

/// `scene`, with App lock there, and `on` or not.
fn start(cx: &mut TestAppContext, scene: Scene, on: bool) -> (Sweep, Asked) {
    let mut s = Sweep::new(cx);
    let check = Asked::default();
    let c = check.clone();
    s.cx.update(|cx| app_lock::init(None, Box::new(c), false, cx));
    s.open(scene);
    tell(&s, Do::InSight { call: false });
    if on {
        tell(&s, Do::Set(Change { on: Some(true), after: Some(0), ..Default::default() }));
        check.answers(&s, Answer::Yes);
        assert!(!app_lock::locked());
    }
    (s, check)
}

fn tell(s: &Sweep, what: Do) {
    s.cx.update(|cx| app_lock::debug_tell(what, cx));
    s.draw();
}

fn see(s: &Sweep, selector: &'static str) -> bool {
    s.vcx().debug_bounds(selector).is_some()
}

fn click_on(s: &Sweep, selector: &'static str) {
    let at = s.vcx().debug_bounds(selector).unwrap_or_else(|| panic!("no {selector}")).center();
    s.vcx().simulate_click(at, Modifiers::default());
    s.draw();
}

/// All a screen reader gets.
fn read_out(s: &Sweep) -> String {
    s.vcx().simulate_accessibility_activation();
    s.draw();
    s.vcx().update(|w, _| w.debug_a11y_tree_json()).expect("the tree")
}

/// The lock, and not a bit of the app.
fn covered(s: &Sweep) {
    assert!(app_lock::locked());
    assert!(see(s, "app-lock"), "the lock's drawn");
    for of_the_app in ["self-line", "toasts", "app-lock-settings", "welcome-icon", "home-button"] {
        assert!(!see(s, of_the_app), "{of_the_app} is drawn");
    }
}

fn open(s: &Sweep) {
    assert!(!app_lock::locked() && !see(s, "app-lock") && see(s, "self-line"));
}

#[gpui_kit::test]
fn nothing_of_the_app_is_there_while_locked(cx: &mut TestAppContext) {
    let (s, check) = start(cx, Scene::General, true);
    s.update(|a, w, cx| a.composer.update(cx, |c, cx| {
        c.focus(w, cx);
        c.set_value("half a thought", w, cx);
        c.set_selected_range(14..14, cx);
    }));
    s.draw();
    open(&s);
    let before = read_out(&s);
    assert!(before.contains("half a thought"), "a reader reads the app: {before}");

    tell(&s, Do::Lock);
    covered(&s);
    assert!(!check.is_up(), "locked on purpose, it doesn't ask at once");
    let heard = read_out(&s);
    // Its title, its line ("Unlock with …") and its button.
    for its in ["sigcord is locked", "Unlock ", "\"Unlock\""] {
        assert!(heard.contains(its), "{its} isn't read out: {heard}");
    }
    assert!(!heard.contains("half a thought") && !heard.contains("general"), "{heard}");

    // Typing, our shortcuts, a click where the chat was: nothing.
    let talked = |s: &Sweep| s.see(|a| (a.messages.len(), a.selected_group.clone(), a.nav.switcher.is_some(), a.composer_picker.is_some()));
    let was = talked(&s);
    s.vcx().simulate_input("x");
    for k in ["y", "cmd-k", "ctrl-k", "cmd-e", "ctrl-e", "cmd-shift-l", "ctrl-shift-l", "alt-down", "cmd-/", "ctrl-/", "cmd-v", "escape"] {
        s.vcx().simulate_keystrokes(k);
        s.draw();
        covered(&s);
    }
    s.vcx().simulate_click(point(px(600.), px(300.)), Modifiers::default());
    s.draw();
    assert_eq!(talked(&s), was);
    assert_eq!(s.typed(), "half a thought");

    // Enter asks; cancelled, it stays; asked again and answered, it's all
    // as it was, the keyboard too.
    s.vcx().simulate_keystrokes("enter");
    s.draw();
    assert!(check.is_up(), "also after a click beside the button");
    check.answers(&s, Answer::No);
    covered(&s);
    click_on(&s, "app-unlock");
    check.answers(&s, Answer::Yes);
    open(&s);
    s.vcx().simulate_input("!");
    s.draw();
    assert_eq!(s.typed(), "half a thought!");
}

/// Settings that can't be read: locked, saying so, and the check opens it.
#[gpui_kit::test]
fn settings_that_cant_be_read_lock_it(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("sg-lock-ui-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(guild_core::app_lock::FILE), "{").unwrap();
    let mut s = Sweep::new(cx);
    let check = Asked::default();
    let (c, at) = (check.clone(), dir.clone());
    s.cx.update(|cx| app_lock::init(Some(at), Box::new(c), false, cx));
    s.open(Scene::General);
    tell(&s, Do::InSight { call: false });
    covered(&s);
    let heard = read_out(&s);
    assert!(heard.contains("read its App lock settings") && !heard.contains("general"), "{heard}");
    check.answers(&s, Answer::Yes);
    open(&s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Away for as long as was chosen, it's locked before it's seen again; and
/// nobody's reading behind it.
#[gpui_kit::test]
fn away_and_back(cx: &mut TestAppContext) {
    let (s, check) = start(cx, Scene::General, true);
    s.front(true);
    tell(&s, Do::OutOfSight);
    covered(&s);
    assert!(!s.see(|a| a.chat_in_sight()), "in front, and locked");
    s.ada_posts("general", "psst", 2);
    s.draw();
    assert_eq!(s.unread("general"), 2, "not read behind the lock");
    tell(&s, Do::InSight { call: false });
    covered(&s);
    check.answers(&s, Answer::Yes);
    open(&s);
    s.until("read", |a| a.chat_in_sight());
    assert_eq!(s.unread("general"), 0);
}

/// A notification says who, and can't be answered; clicked, its chat waits
/// for the check, the newest alone, and opens once.
#[gpui_kit::test]
fn a_notification_waits(cx: &mut TestAppContext) {
    let (s, check) = start(cx, Scene::General, true);
    s.post_to_the_system();
    // The friend map's says who in its title: it goes.
    s.update(|a, _, cx| a.map_toast("You're with Ada".into(), "The first time on the map".into(), cx));
    let up = |s: &Sweep| s.cx.delivered_system_notifications().iter().any(|n| n.title.contains("Ada"));
    assert!(up(&s));
    tell(&s, Do::Lock);
    assert!(!up(&s));
    s.ada_posts("memes", "secret", 1);
    let memes = s.gid("memes").to_base64();
    s.until("its notification", |_| s.cx.delivered_system_notifications().iter().any(|n| *n.tag == *memes));
    let note = s.cx.delivered_system_notifications().into_iter().find(|n| *n.tag == *memes).unwrap();
    assert!(note.body.contains(LOCKED_MESSAGE.text()) && !note.body.contains("secret") && note.actions.is_empty(), "{note:?}");

    let here = s.see(|a| a.selected_group.clone());
    let quiet = s.gid("announcements").to_base64();
    for tag in [&quiet, &memes] {
        s.click_note(tag);
        covered(&s);
        assert_eq!(s.see(|a| a.selected_group.clone()), here, "nothing moves behind the lock");
    }
    tell(&s, Do::Unlock);
    check.answers(&s, Answer::Yes);
    s.until("the newest one's chat", |a| a.selected_group.as_deref() == Some(memes.as_str()));
    // Gone from there and locked again, it doesn't come back.
    s.update(|a, _, cx| a.debug_select_channel("general", cx));
    tell(&s, Do::Lock);
    tell(&s, Do::Unlock);
    check.answers(&s, Answer::Yes);
    open(&s);
    assert_eq!(s.see(|a| a.selected_group.clone()), here);
}

/// A scheduled message goes while it's locked. The box one was being changed
/// in isn't drawn or read out, nor is a folder's name, and what was typed
/// is there after.
#[gpui_kit::test]
fn a_scheduled_message_goes_and_its_dialog_waits(cx: &mut TestAppContext) {
    use guild_core::scheduled::Draft;
    use guild_core::server_folders::Op;
    let (s, check) = start(cx, Scene::General, true);
    let you = s.demo.you.clone();
    let general = s.gid("general");
    let later = |text: &str| {
        let draft = Draft { text: text.into(), ..Default::default() };
        s.runtime.block_on(you.schedule(&general, draft, notify::now_ms() + 3_600_000)).unwrap()
    };
    let (goes, edited) = (later("while it's locked"), later("helo"));
    let folder = you.arrange(&Op::NewFolder { server: s.demo.server.0.clone() }).unwrap().expect("a folder");
    you.arrange(&Op::Style { folder, name: "Moth club".into(), color: None }).unwrap();
    let there = |selector: &'static str| {
        let from = Instant::now();
        while !see(&s, selector) {
            assert!(from.elapsed() < crate::test_wait::WAIT, "{selector} never came");
            s.cx.executor().advance_clock(Duration::from_millis(50));
            s.draw();
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    there("scheduled-bar");
    there("rail-folder-Moth club");
    click_on(&s, "scheduled-bar");
    click_on(&s, Box::leak(format!("scheduled-Edit-{edited}").into_boxed_str()));
    there("scheduled-editing");
    s.vcx().simulate_keystrokes("secondary-a");
    s.vcx().simulate_input("hello, changed");
    s.draw();

    tell(&s, Do::Lock);
    covered(&s);
    let hidden = |when: &str| {
        for of_ours in ["scheduled-editing", "scheduled-bar", "rail-folder-Moth club"] {
            assert!(!see(&s, of_ours), "{of_ours} is drawn {when}");
        }
        let heard = read_out(&s);
        assert!(!heard.contains("hello, changed") && !heard.contains("Moth club"), "{when}: {heard}");
    };
    hidden("while locked");
    you.debug_scheduled_due(goes, notify::now_ms()).unwrap();
    s.until("it goes, locked or not", |_| you.messages(&general, 50, None).iter().any(|m| m.is_me && m.body == "while it's locked"));
    covered(&s);
    hidden("as it went");
    assert!(s.cx.delivered_system_notifications().iter().all(|n| !n.body.contains("while it's locked")));

    tell(&s, Do::Unlock);
    check.answers(&s, Answer::Yes);
    assert!(see(&s, "scheduled-editing"), "as it was left");
    // The box has the keyboard again, not only its dialog.
    s.vcx().simulate_input("!");
    s.vcx().simulate_keystrokes("enter");
    s.draw();
    let left = you.scheduled(Some(&general), None).items;
    assert_eq!(left.iter().map(|v| (v.id, v.source.as_str())).collect::<Vec<_>>(), [(edited, "hello, changed!")]);
}

/// Pressed before it locked and fetched only now, a file would open another
/// app's window over the lock: after unlocking, once.
#[gpui_kit::test]
fn a_file_waits(cx: &mut TestAppContext) {
    let (s, check) = start(cx, Scene::General, true);
    tell(&s, Do::Lock);
    s.update(|_, _, cx| crate::dialogs::open(std::path::Path::new("/owl.png"), cx));
    covered(&s);
    assert_eq!(s.cx.opened_path(), None);
    tell(&s, Do::Unlock);
    check.answers(&s, Answer::Yes);
    open(&s);
    s.until("the file", |_| s.cx.opened_path().is_some_and(|p| p.ends_with("owl.png")));
}

/// A reply typed in one from before it locked isn't sent by whoever has the
/// computer: it waits in the message box, after what was there.
#[gpui_kit::test]
fn a_typed_reply_waits_in_the_box(cx: &mut TestAppContext) {
    let (s, check) = start(cx, Scene::General, true);
    s.update(|a, w, cx| a.composer.update(cx, |c, cx| c.set_value("half", w, cx)));
    let general = s.gid("general");
    let said = s.demo.you.messages(&general, 50, None).len();
    tell(&s, Do::Lock);
    let tag = general.to_base64();
    notify::stash_typed(tag.clone(), "on my way".into());
    let resp = SystemNotificationResponse { tag: tag.into(), action_id: Some(guild_core::notify_buttons::REPLY_ID.into()) };
    s.update(|a, w, cx| a.notification_response(resp, w, cx));
    s.draw();
    covered(&s);
    tell(&s, Do::Unlock);
    check.answers(&s, Answer::Yes);
    open(&s);
    assert_eq!(s.typed(), "half\non my way");
    assert_eq!(s.demo.you.messages(&general, 50, None).len(), said, "nothing's sent");
}

/// Two replies to two chats, and then a third is what's opened: each reply
/// waits in its own chat's box, after what was there.
#[gpui_kit::test]
fn every_reply_waits_in_its_own_box(cx: &mut TestAppContext) {
    let (s, check) = start(cx, Scene::General, true);
    let [general, memes, third] = ["general", "memes", "announcements"].map(|c| s.gid(c));
    let go = |g: &GroupId| {
        let tag = g.to_base64();
        s.update(|a, w, cx| a.arrive(&tag, w, cx));
        s.draw();
        assert_eq!(s.see(|a| a.selected_group.clone()), Some(tag));
    };
    go(&memes);
    s.update(|a, w, cx| a.composer.update(cx, |c, cx| c.set_value("half", w, cx)));
    go(&general);
    let said = [&general, &memes].map(|g| s.demo.you.messages(g, 50, None).len());
    tell(&s, Do::Lock);
    let press = |g: &GroupId, typed: Option<&str>| {
        let tag = g.to_base64();
        if let Some(t) = typed {
            notify::stash_typed(tag.clone(), t.into());
        }
        let resp = SystemNotificationResponse { tag: tag.into(), action_id: typed.map(|_| guild_core::notify_buttons::REPLY_ID.into()) };
        s.update(|a, w, cx| a.notification_response(resp, w, cx));
        s.draw();
    };
    press(&general, Some("on my way"));
    press(&memes, Some("count me in"));
    press(&general, Some("in ten"));
    press(&third, None);
    covered(&s);
    tell(&s, Do::Unlock);
    check.answers(&s, Answer::Yes);
    open(&s);
    assert_eq!(s.see(|a| a.selected_group.clone()), Some(third.to_base64()), "the newest is what opens");
    assert_eq!(s.typed(), "");
    go(&general);
    assert_eq!(s.typed(), "on my way\nin ten");
    go(&memes);
    assert_eq!(s.typed(), "half\ncount me in");
    assert_eq!([&general, &memes].map(|g| s.demo.you.messages(g, 50, None).len()), said, "nothing's sent");
}

/// What's being recorded as it locks stops, and waits in its chat, as when
/// that's left (and as Signal's does).
#[gpui_kit::test]
fn a_recording_stops_and_waits(cx: &mut TestAppContext) {
    let (s, check) = start(cx, Scene::General, true);
    s.update(|a, _, cx| a.debug_voice_record(false, cx));
    s.until("it records", |a| a.voice_rec.is_recording());
    s.update(|a, _, cx| a.debug_voice_skip(2_000, cx));
    tell(&s, Do::Lock);
    assert!(!s.see(|a| a.voice_rec.is_recording()));
    covered(&s);
    tell(&s, Do::Unlock);
    check.answers(&s, Answer::Yes);
    open(&s);
    assert!(see(&s, "voice-review-0"));
}

/// A call rings on the lock, and is answered, muted and ended there with
/// nothing else of the app.
#[gpui_kit::test]
fn a_call_is_answered_on_the_lock(cx: &mut TestAppContext) {
    let (s, check) = start(cx, Scene::General, true);
    tell(&s, Do::Lock);
    let calls = s.calls.clone().expect("a window");
    let grace = s.demo.bots[1].me();
    assert!(!see(&s, "app-lock-call"));
    // The question's up as it rings: it goes, off the call's buttons.
    tell(&s, Do::Unlock);
    assert!(check.is_up());
    {
        let _in = s.runtime.enter();
        calls.ring(&grace);
    }
    s.until("Grace's call", |a| a.call.state.direct.live.is_some());
    covered(&s);
    assert!(see(&s, "app-lock-call") && see(&s, "app-lock-decline"));
    assert!(!check.is_up());
    let heard = read_out(&s);
    assert!(heard.contains("Grace") && heard.contains("Accept") && !heard.contains("general"), "who's calling: {heard}");
    // Come for the call, the check stays off its buttons.
    tell(&s, Do::OutOfSight);
    tell(&s, Do::InSight { call: false });
    assert!(!check.is_up());
    click_on(&s, "app-lock-accept");
    s.until("answered", |a| a.call.state.direct.live.as_ref().is_some_and(|l| l.ours()));
    covered(&s);
    click_on(&s, "app-lock-mute");
    assert!(s.see(|a| a.call.state.direct.live.as_ref().is_some_and(|l| l.mute.mic_off())));
    click_on(&s, "app-lock-hangup");
    s.until("over", |a| a.call.state.direct.live.is_none());
    covered(&s);
}

/// Settings: turning it on and off asks, and cancelled it's as it was;
/// "Lock sigcord" is there while it's on. What was open is there after.
#[gpui_kit::test]
fn its_settings(cx: &mut TestAppContext) {
    let (s, check) = start(cx, Scene::UserSettings, false);
    assert!(see(&s, "app-lock-settings") && !see(&s, "app-lock-now"));
    set(&s, Change { on: Some(true), ..Default::default() });
    check.answers(&s, Answer::No);
    assert!(!see(&s, "app-lock-now"), "cancelled: off");
    set(&s, Change { on: Some(true), ..Default::default() });
    check.answers(&s, Answer::Yes);
    assert!(see(&s, "app-lock-now") && see(&s, "app-lock-after-0"));
    assert!(s.cx.update(|cx| cx.get_menus()).is_some_and(|m| m.iter().flat_map(|m| &m.items).any(|i| matches!(i, OwnedMenuItem::Action { name, .. } if name == LOCK_NOW.text()))));
    tell(&s, Do::Lock);
    covered(&s);
    tell(&s, Do::Unlock);
    check.answers(&s, Answer::Yes);
    assert!(see(&s, "app-lock-settings"), "the dialog's still open");
    set(&s, Change { on: Some(false), ..Default::default() });
    assert!(see(&s, "app-lock-now"), "asked, not off yet");
    check.answers(&s, Answer::Yes);
    assert!(!see(&s, "app-lock-now"));
    assert_eq!(*check.why.borrow().last().unwrap(), guild_core::app_lock::words::reason(guild_core::app_lock::Os::desktop(), guild_core::app_lock::words::Why::TurnOff));
}

fn set(s: &Sweep, c: Change) {
    tell(s, Do::Set(c));
}

/// Whatever comes, in whatever order: locked, there's the lock and nothing
/// else; open, there's the app.
#[gpui_kit::test]
fn whatever_comes(cx: &mut TestAppContext) {
    let (s, check) = start(cx, Scene::General, true);
    let general = s.gid("general").to_base64();
    // xorshift: the same walk each run.
    let mut x = 0x2545_f491_4f6c_dd1du64;
    let mut locks = 0;
    for step in 0..400 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        match x % 11 {
            0 => tell(&s, Do::Lock),
            1 => tell(&s, Do::SystemLocked),
            2 => tell(&s, Do::OutOfSight),
            3 => tell(&s, Do::InSight { call: false }),
            4 => tell(&s, Do::Unlock),
            5 => s.click_note(&general),
            6 => {
                s.vcx().simulate_keystrokes("a");
                s.draw();
            }
            7 => tell(&s, Do::Look),
            _ if check.is_up() => check.answers(&s, if x % 3 == 0 { Answer::No } else { Answer::Yes }),
            _ => tell(&s, Do::InSight { call: false }),
        }
        doing(format!("step {step}"));
        if app_lock::locked() {
            locks += 1;
            covered(&s);
        } else {
            open(&s);
        }
    }
    assert!((50..350).contains(&locks), "{locks} of 400 steps ended locked");
}
