//! Windows' side as far as Wine has it: COM, through which a press comes
//! back, and the registry. Wine has no toasts (no Windows.UI.Notifications
//! and no Windows.Data.Xml.Dom), so showing one is checked only to fail
//! cleanly there. On Windows itself these don't run: they'd post one.

use super::super::super::own::{Command, Event, Kind, Note};
use super::super::{press_args, Keeper};
use super::*;
use core::prelude::v1::test;
use tokio::sync::mpsc::unbounded_channel;
use windows::Win32::System::Com::CoCreateInstance;

/// What Windows does for a press on a toast in its list: asks COM for the
/// class our app id names, and calls it with what's typed.
#[test]
fn a_press_reaches_us_through_com() {
    if !crate::wine_exit::under_wine() {
        return;
    }
    enter();
    let (events, mut heard) = unbounded_channel();
    let (commands, _posts) = unbounded_channel();
    let class = serve(&Presses::new(events, commands)).unwrap();
    // SAFETY: our own class, asked for as Windows does.
    let ours: INotificationActivationCallback = unsafe { CoCreateInstance(&CLASS, None, CLSCTX_LOCAL_SERVER) }.unwrap();
    let press = |args: &str, typed: &str| {
        let (key, value) = (HSTRING::from(BOX), HSTRING::from(typed));
        let data = [NOTIFICATION_USER_INPUT_DATA { Key: PCWSTR(key.as_ptr()), Value: PCWSTR(value.as_ptr()) }];
        // SAFETY: strings and inputs that outlive the call.
        unsafe { ours.Activate(&HSTRING::from(APP_ID), &HSTRING::from(args), &data) }.unwrap();
    };
    press(&press_args("reply", 1, "g1+/="), "on my wäy 👋");
    press(&press_args("read", 2, "g1+/="), "");
    // SAFETY: as above; no inputs, as for a toast without a box.
    unsafe { ours.Activate(&HSTRING::from(APP_ID), &HSTRING::from(press_args("open", 3, "event:e1")), &[]) }.unwrap();
    let mut all = vec![];
    while let Ok(Event::Pressed { tag, action, typed, .. }) = heard.try_recv() {
        all.push((tag, action, typed));
    }
    assert_eq!(all, [("g1+/=".into(), Some("reply".into()), Some("on my wäy 👋".into())), ("g1+/=".into(), Some("read".into()), None), ("event:e1".into(), None, None)]);
    drop(class);
}

/// No toasts here: the note comes back for our own window to show.
#[test]
fn without_toasts_the_note_comes_back() {
    if !crate::wine_exit::under_wine() {
        return;
    }
    enter();
    let (events, mut heard) = unbounded_channel();
    let (commands, _posts) = unbounded_channel();
    let mut k = Keeper::new(Toasts::new(Presses::new(events.clone(), commands)), None, events);
    k.on(Command::Show(Box::new(Note { tag: "g1".into(), title: "Ada".into(), body: "hi".into(), buttons: vec![], photo: None, kind: Kind::Chat, quiet: false, silent: false, toast: None })));
    assert!(matches!(heard.try_recv(), Ok(Event::NotShown(n)) if n.tag == "g1"));
    k.on(Command::Dismiss("g1".into()));
}

#[test]
fn windows_can_find_us() {
    assert_eq!(format!("{{{CLASS:?}}}"), "{4491327E-6849-4C1E-B2F5-4314460E2D81}");
    if !crate::wine_exit::under_wine() {
        return;
    }
    introduce();
    let read = |key: &str, name: &str| {
        let out = std::process::Command::new("reg").args(["query", &format!(r"HKCU\{key}")]).args(if name.is_empty() { vec!["/ve"] } else { vec!["/v", name] }).output().unwrap();
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    let app = r"Software\Classes\AppUserModelId\org.signalguilds.desktop";
    assert!(read(app, "DisplayName").contains("sigcord"));
    assert!(read(app, "CustomActivator").contains("{4491327E-6849-4C1E-B2F5-4314460E2D81}"));
    let exe = std::env::current_exe().unwrap();
    let server = read(r"Software\Classes\CLSID\{4491327E-6849-4C1E-B2F5-4314460E2D81}\LocalServer32", "");
    assert!(server.contains(&format!("\"{}\" -ToastActivated", exe.display())), "{server}");
}
