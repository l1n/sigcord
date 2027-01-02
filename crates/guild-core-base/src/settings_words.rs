//! What Settings says by itself, on the phones and on a computer: the
//! list's rows, and Appearance. A row whose page has words of its own
//! (Chat color, Notification profiles) takes them from there.

use crate::lang::{self, Word};
use crate::{tr, tr_n, word};
use serde::Serialize;

pub const SETTINGS: Word = word!("Settings");
pub const DONE: Word = word!("Done");
pub const CHANGE: Word = word!("Change");

// -------------------------------------------------------------- Appearance

pub const APPEARANCE: Word = word!("Appearance");

/// What a theme's swatch says: its file's key, as `appearance.json` has it
/// ("system" follows the system).
pub fn theme(key: &str) -> &'static str {
    match key {
        "system" => tr!("Sync", in "a theme"),
        "light" => tr!("Light", in "a theme"),
        "ash" => tr!("Ash", in "a theme"),
        "dark" => tr!("Dark", in "a theme"),
        "onyx" => tr!("Onyx", in "a theme"),
        "nested" => tr!("Nested", in "a theme"),
        "nested-light" => tr!("Nested Light", in "a theme"),
        _ => "",
    }
}

/// The themes, in the order the pickers show them.
pub const THEMES: [&str; 7] = ["system", "light", "ash", "dark", "onyx", "nested", "nested-light"];

/// What's under Appearance's heading.
pub fn about_themes(computer: bool) -> &'static str {
    if computer {
        tr!("Discord's themes, and Nested: frames inside frames, as the logo's speech bubbles are. Only on this computer.")
    } else {
        tr!("Discord's themes, and Nested: frames inside frames, as the logo's speech bubbles are. Only on this device.")
    }
}

/// "Theme: Nested", under the phones' Appearance row.
pub fn theme_line(key: &str) -> String {
    tr!("Theme: {theme}", theme = theme(key))
}

/// Sync's tip on a computer, which has room to say how.
pub fn sync_tip(mac: bool) -> &'static str {
    if mac {
        tr!("Sync with the system: Light or Dark, as your Mac is")
    } else {
        tr!("Sync with the system: Light or Dark, as your computer is")
    }
}

// --------------------------------------------------------------- Language

pub const LANGUAGE: Word = word!("Language");

/// The choice that goes by the system's.
pub const SYSTEM_LANGUAGE: Word = word!("The same as the system");

// ------------------------------------------------------------- a computer

/// The window's title, from before it had more in it.
pub const PRIVACY_AND_SAFETY: Word = word!("Privacy & Safety");
/// A heading, and a row of the phones' list.
pub const MY_PROFILE: Word = word!("My profile");
pub const ONLINE_STATUS: Word = word!("Online status");
pub const SHARE_STATUS: Word = word!("Share my status with my servers");
pub const ABOUT_STATUS: Word = word!("Tells everyone in your servers when you're online, idle, or set to Do Not Disturb, as Discord does. Signal has nothing like it, so it's off until you turn it on. Members on the regular Signal app never see it.");
pub const VOICE_AND_VIDEO: Word = word!("Voice & video");
pub const CAMERA_STARTING: Word = word!("Starting the camera…");
pub const CAMERA_PREVIEW: Word = word!("Camera preview");
pub const CAMERA_MADE_UP: Word = word!("The demo shows a made-up picture: it never opens your camera.");
pub const TEST_VIDEO: Word = word!("Test Video");
pub const STOP_VIDEO: Word = word!("Stop Video");
pub const NONE_BLOCKED: Word = word!("You haven't blocked anyone.");
pub const ABOUT_BLOCKED: Word = word!("Blocked people can't message or call you, and their messages are hidden in every chat and server. Signal syncs this list with your phone.");

/// "BLOCKED USERS — 2", over them.
pub fn blocked_heading(n: usize) -> String {
    lang::capitals(&tr_n!(n, "Blocked users — {n}")).into_owned()
}

// ------------------------------------------------------------- the phones

/// Messages and calls while closed.
#[derive(Serialize)]
pub struct Background {
    /// An iPhone's page, which has no switch.
    pub iphone: Word,
    pub loading: Word,
    pub stay: Word,
    pub about_staying: Word,
    pub battery: Word,
    pub about_battery: Word,
    pub lock_screen: Word,
    pub about_lock_screen: Word,
}

const BACKGROUND: Background = Background {
    iphone: word!("iOS lets only Signal’s own app wake for calls and messages, so this app gets them while it’s open."),
    loading: word!("Loading…", in "in place of a page that isn't there yet"),
    stay: word!("Stay connected", in "a setting: to Signal, while sigcord is closed"),
    about_staying: word!("Get messages and calls while the app is closed. A quiet notification shows while it’s on."),
    battery: word!("Let it run in the background", in "a row: opens Android's question about sigcord"),
    about_battery: word!("Android’s battery saving cuts the connection otherwise."),
    lock_screen: word!("Show calls on the lock screen", in "a row: opens Android's settings"),
    about_lock_screen: word!("Android asks you to allow full-screen notifications for calls."),
};

/// A row of the phones' list. What it says under its name goes by how it
/// stands in some: each has a note of its own.
#[derive(Serialize)]
pub struct Row {
    pub title: Word,
    pub note: Word,
}

macro_rules! rows {
    ($($name:ident: $title:expr, $note:expr;)*) => {
        /// The phones' list, by name, for Dart.
        #[derive(Serialize)]
        pub struct Rows {
            $(pub $name: Row,)*
        }
        const ROWS: Rows = Rows { $($name: Row { title: $title, note: $note },)* };
    };
}

rows! {
    profile: MY_PROFILE, word!("Your name, photo, About and username on Signal");
    blocked: word!("Blocked"), word!("People whose messages you don’t see");
    hide_plain: word!("Hide and mute plain Signal chats"), word!("DMs and groups that aren’t servers: off Home, no notifications, no badge. Only on this phone.");
    stories: word!("Stories"), word!("Share and view stories for 24 hours");
    gifs: word!("GIF search"), word!("With your own GIPHY API key");
    background: word!("Messages and calls while closed"), word!("Stay connected in the background");
    play_updates: word!("Updates"), word!("From Google Play");
    updates: word!("Install updates automatically"), word!("When you’re not using the app or in a call. Off: you tap Install, and Android asks.");
    move_here: word!("Move to the new sigcord"), word!("It’s on this phone. Your servers, settings and history come along");
    old_app: word!("The old sigcord"), word!("Still running on this phone. What you can do");
    old_app_stopped: word!("Uninstall the old sigcord"), word!("It has stopped. In Android’s App info, tap Uninstall.");
    backup: word!("Create backup"), word!("Servers, settings and history, encrypted");
    debug_log: word!("Debug log"), word!("What the app did, to share when something goes wrong");
    shake: word!("Shake to open debug log"), word!("From anywhere but a call. Only on this phone.");
    developer: word!("Developer Mode"), word!("Adds Copy ID items to long-press menus: servers, categories, channels, threads, messages, people, emoji and sticker packs. IDs only go to your clipboard. Only on this phone.");
}

/// Everything the phones' Settings and Appearance say that doesn't depend
/// on anything.
#[derive(Serialize)]
pub struct Words {
    pub title: Word,
    pub appearance: Word,
    pub about_themes: &'static str,
    /// By the themes' keys.
    pub themes: Vec<(&'static str, &'static str)>,
    /// What a screen reader says for Sync's swatch.
    pub sync: Word,
    pub rows: Rows,
    /// Notes of rows that stand otherwise.
    pub off: Word,
    pub updates_by_hand: Word,
    pub move_there: Word,
    pub no_sensor: Word,
    pub encryption: Word,
    pub about: Word,
    pub language: Word,
    pub system_language: Word,
    pub background: Background,
}

pub fn words() -> Words {
    Words {
        title: SETTINGS,
        appearance: APPEARANCE,
        about_themes: about_themes(false),
        themes: THEMES.iter().map(|k| (*k, theme(k))).collect(),
        sync: word!("Sync with the system"),
        rows: ROWS,
        off: word!("Off"),
        updates_by_hand: word!("Needs Android 12 or later. Here you tap Install, and Android asks."),
        move_there: word!("With your servers, settings and history"),
        no_sensor: word!("This phone has no motion sensor."),
        encryption: word!("Encryption on this phone"),
        about: word!("About sigcord"),
        language: LANGUAGE,
        system_language: SYSTEM_LANGUAGE,
        background: BACKGROUND,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_english() {
        assert_eq!(theme_line("nested-light"), "Theme: Nested Light");
        assert_eq!((blocked_heading(1).as_str(), blocked_heading(12).as_str()), ("BLOCKED USERS — 1", "BLOCKED USERS — 12"));
        assert_eq!(lang::capitals(VOICE_AND_VIDEO.text()), "VOICE & VIDEO");
        assert!(THEMES.iter().all(|k| !theme(k).is_empty()));
    }

    /// Nothing bare is among them, and nothing glued.
    #[test]
    fn made_up() {
        lang::with(lang::MADE_UP, || {
            let all = serde_json::to_value(words()).unwrap();
            let mut todo = vec![&all];
            let mut seen = 0;
            while let Some(v) = todo.pop() {
                match v {
                    serde_json::Value::Object(o) => todo.extend(o.values()),
                    // ("dark", "[Đåŕķ]"): the key stays.
                    serde_json::Value::Array(a) if a.len() == 2 && a[0].is_string() => todo.push(&a[1]),
                    serde_json::Value::Array(a) => todo.extend(a),
                    serde_json::Value::String(s) => {
                        seen += 1;
                        assert!(s.starts_with('[') && s.ends_with(']') && s.matches('[').count() == 1, "{s}");
                    }
                    other => panic!("{other}"),
                }
            }
            assert!(seen > 53, "{seen}");
            assert!(theme_line("dark").starts_with('['), "{}", theme_line("dark"));
        });
    }
}
