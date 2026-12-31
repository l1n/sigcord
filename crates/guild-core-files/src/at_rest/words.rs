//! What the apps say about encrypted files: once, here.

use super::{State, Stopped, Trouble};
use serde::{Deserialize, Serialize};

/// Where this runs, for what its key store is called.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Mac,
    Linux,
    Windows,
    Android,
    Ios,
}

impl Os {
    pub fn here() -> Os {
        match std::env::consts::OS {
            "macos" => Os::Mac,
            "windows" => Os::Windows,
            "android" => Os::Android,
            "ios" => Os::Ios,
            _ => Os::Linux,
        }
    }

    fn device(self) -> &'static str {
        match self {
            Os::Mac => "Mac",
            Os::Linux | Os::Windows => "computer",
            Os::Android | Os::Ios => "phone",
        }
    }

    fn keeper(self) -> &'static str {
        match self {
            Os::Mac => "this Mac's key store",
            Os::Ios => "the keychain",
            Os::Linux => "the keyring",
            Os::Windows => "Windows",
            Os::Android => "Android's key store",
        }
    }
}

/// What the person can do about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Do {
    Retry,
    /// [`super::start_over`], after asking ([`Screen::over_ask`]).
    StartOver,
    /// [`super::stay_plain`].
    StayPlain,
    Quit,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Button {
    #[serde(rename = "do")]
    pub what: Do,
    pub label: String,
}

/// The screen instead of the app, while the files can't be opened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Screen {
    pub title: String,
    pub text: String,
    pub buttons: Vec<Button>,
    /// Asked before starting over.
    pub over_ask: String,
    /// It passes by itself (a phone being unlocked): try again then.
    pub passes: bool,
}

pub fn stopped(s: &Stopped, os: Os) -> Screen {
    let (dev, keeper) = (os.device(), os.keeper());
    let kept = "Nothing was deleted.";
    let text = match &s.trouble {
        Trouble::NoKeyStore if s.fresh => format!("sigcord encrypts your messages on this {dev} with a key kept in a keyring, and no keyring is running. Set one up (GNOME Keyring, KWallet or KeePassXC) and try again, or go on without encryption for now: until there is one, anyone who can read this account's files can read your messages."),
        Trouble::NoKeyStore => format!("Your messages on this {dev} are encrypted, and their key is in your keyring, which isn't running. Start it (GNOME Keyring, KWallet or KeePassXC) and try again. {kept}"),
        Trouble::Locked if matches!(os, Os::Android | Os::Ios) => "Unlock your phone once to open sigcord: its messages stay encrypted until then after a restart.".into(),
        Trouble::Busy => "sigcord is already opening your messages. Wait a moment and try again.".into(),
        Trouble::Full if s.fresh => format!("This {dev}'s storage is full, so sigcord can't keep your messages here. Make some room and try again."),
        Trouble::Full => format!("This {dev}'s storage is full, so sigcord can't open your messages. Make some room and try again. {kept}"),
        _ if s.fresh => format!("sigcord encrypts your messages on this {dev} with a key kept by {keeper}, and couldn't make one. Try again; if it goes on, restart your {dev}. Or go on without encryption for now: until there's a key, anyone who can read this account's files can read your messages."),
        Trouble::Locked => format!("Your messages on this {dev} are encrypted, and their key is in {keeper}, which is locked. Unlock it and try again. {kept}"),
        Trouble::Refused => format!("sigcord needs its key from {keeper} to open your messages, and was refused. Try again, and allow it when asked. {kept}"),
        Trouble::Missing => format!("Your messages on this {dev} are encrypted, and their key isn't in {keeper} any more: it was deleted, or these files came from another {dev}. If you can bring it back, try again. If not, link sigcord again: the messages kept here can't be read without it. {kept}"),
        Trouble::WrongKey => format!("The key in {keeper} isn't the one your messages on this {dev} were encrypted with. If you can bring the right one back, try again. If not, link sigcord again: the messages kept here can't be read without it. {kept}"),
        Trouble::Failed(_) => format!("sigcord couldn't get the key to your messages from {keeper}. Try again; if it goes on, restart your {dev}. The debug log says why. {kept}"),
    };
    let mut buttons = vec![Button { what: Do::Retry, label: "Try Again".into() }];
    // A phone being unlocked, and another start, pass by themselves.
    let phone = matches!(os, Os::Android | Os::Ios);
    let passes = s.trouble == Trouble::Busy || s.trouble == Trouble::Locked && phone;
    let gone = matches!(s.trouble, Trouble::Missing | Trouble::WrongKey);
    let text = if s.stuck && !gone && !passes && s.trouble != Trouble::Full { format!("{text} If none of that helps, you can link sigcord again; the messages kept here stay unread until the key can be had.") } else { text };
    if s.trouble == Trouble::Full {
        // Nothing else would help either.
    } else if s.fresh {
        buttons.push(Button { what: Do::StayPlain, label: "Go On Without Encryption".into() });
    } else if gone || s.stuck && !passes {
        buttons.push(Button { what: Do::StartOver, label: "Link Again".into() });
    }
    if !phone {
        buttons.push(Button { what: Do::Quit, label: "Quit".into() });
    }
    Screen {
        title: if s.trouble == Trouble::Full { "Storage full" } else if s.fresh { "Can't encrypt your messages" } else { "Can't open your messages" }.into(),
        text,
        buttons,
        over_ask: format!("sigcord starts empty on this {dev} and you link it to Signal again. The messages it can't read are kept in its folder, in case the key turns up. If you have a backup, you can restore it after linking."),
        passes: s.trouble == Trouble::Locked && phone,
    }
}

/// While a plain account is moved over.
pub fn moving(done: u64, total: u64, os: Os) -> String {
    let pct = if total == 0 { 0 } else { (done.min(total) as u128 * 100 / total as u128) as u64 };
    format!("Encrypting the messages on this {}: {pct}%. This happens once. You can close sigcord; it starts again next time, and nothing is lost.", os.device())
}

/// The line in Privacy & Safety: whether they're encrypted, and if not, why
/// and what to do. None: nothing to say (it's off).
pub fn status(s: &State, os: Os) -> Option<String> {
    let (dev, keeper) = (os.device(), os.keeper());
    let not = format!("Your messages on this {dev} aren't encrypted");
    let keyring = "With GNOME Keyring, KWallet or KeePassXC set up, sigcord encrypts them at one of its next starts.";
    Some(match s {
        State::Off => return None,
        State::Encrypted => format!("Your messages on this {dev} are encrypted, with a key kept by {keeper}. On another {dev}, or once this one is erased, only a backup brings them back."),
        State::Waiting => format!("{not} yet. sigcord does it at one of its next starts: close it and open it again after a minute."),
        State::Chosen if os == Os::Linux => format!("{not}: you went on without a keyring. {keyring}"),
        State::Chosen => format!("{not}: you went on without a key. sigcord tries again to make one each time it runs."),
        State::Trouble(Trouble::NoKeyStore) => format!("{not}: no keyring is running to keep the key. {keyring}"),
        State::Trouble(Trouble::Locked | Trouble::Refused) => format!("{not}: sigcord couldn't use {keeper}. It tries again at its next start."),
        State::Trouble(Trouble::Full) => format!("{not}: this {dev}'s storage is full. sigcord tries again at its next start."),
        State::Trouble(_) => format!("{not}: {keeper} didn't keep the key. sigcord tries again."),
        State::NoRoom(need) => format!("{not}: that needs {} free for a while. sigcord tries again at its next start.", size(*need)),
        State::Failed(_) => format!("{not}: something went wrong, and they were left as they were. sigcord tries again at a later start. If this goes on, send us the debug log, which says why."),
    })
}

fn size(b: u64) -> String {
    if b >= 1 << 30 {
        format!("{:.1} GB", b as f64 / (1u64 << 30) as f64)
    } else {
        format!("{} MB", b.div_ceil(1 << 20))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_trouble_has_a_sentence_and_a_way_on() {
        for os in [Os::Mac, Os::Linux, Os::Windows, Os::Android, Os::Ios] {
            for t in [Trouble::NoKeyStore, Trouble::Locked, Trouble::Refused, Trouble::Missing, Trouble::WrongKey, Trouble::Busy, Trouble::Full, Trouble::Failed("0x5".into())] {
                for (fresh, stuck) in [(true, false), (false, false), (false, true)] {
                    let s = stopped(&Stopped { trouble: t.clone(), fresh, stuck }, os);
                    assert!(!(fresh && s.text.contains("Nothing was deleted")), "nothing was there: {s:?}");
                    assert!(s.text.len() > 40 && s.buttons[0].what == Do::Retry, "{s:?}");
                    assert!(!s.text.contains("0x5"), "the system's words are the log's");
                    // Plain is only ever offered where nothing is kept yet,
                    // and giving up on files only when their key is gone or
                    // couldn't be had time after time.
                    // (With no room at all, neither would help.)
                    let full = t == Trouble::Full;
                    assert_eq!(s.buttons.iter().any(|b| b.what == Do::StayPlain), fresh && !full);
                    let passes = t == Trouble::Busy || t == Trouble::Locked && matches!(os, Os::Android | Os::Ios);
                    assert_eq!(s.buttons.iter().any(|b| b.what == Do::StartOver), !fresh && (matches!(t, Trouble::Missing | Trouble::WrongKey) || stuck && !passes && !full));
                    assert!(!full || s.text.contains("Make some room") && !s.text.contains("restart"), "{s:?}");
                }
                assert!(status(&State::Trouble(t), os).unwrap().contains("aren't encrypted"));
            }
        }
        assert_eq!(status(&State::Off, Os::Mac), None);
        assert!(moving(1, 4, Os::Mac).contains("25%") && moving(0, 0, Os::Mac).contains("0%"));
        assert!(status(&State::NoRoom(3 << 29), Os::Linux).unwrap().contains("1.5 GB"));
    }
}
