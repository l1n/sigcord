//! What the apps say about encrypted files: once, here.

use super::{State, Stopped, Trouble};
use crate::lang::{self, Word};
use crate::{tr, word};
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

    fn on(self, w: &Devices) -> &'static str {
        match self {
            Os::Mac => w[0],
            Os::Linux | Os::Windows => w[1],
            Os::Android | Os::Ios => w[2],
        }
        .text()
    }

    fn kept(self, w: &Keepers) -> &'static str {
        match self {
            Os::Mac => w[0],
            Os::Ios => w[1],
            Os::Linux => w[2],
            Os::Windows => w[3],
            Os::Android => w[4],
        }
        .text()
    }
}

/// One sentence, said of a Mac, another computer and a phone: whole each
/// time, as another language may change more of it than the name.
type Devices = [Word; 3];
/// One sentence, said of where each system keeps a key: a Mac, an iPhone,
/// Linux, Windows, Android.
type Keepers = [Word; 5];

const FULL: Devices = [
    word!("This Mac's storage is full, so sigcord can't open your messages."),
    word!("This computer's storage is full, so sigcord can't open your messages."),
    word!("This phone's storage is full, so sigcord can't open your messages."),
];
const FULL_AT_FIRST: Devices = [
    word!("This Mac's storage is full, so sigcord can't keep your messages here."),
    word!("This computer's storage is full, so sigcord can't keep your messages here."),
    word!("This phone's storage is full, so sigcord can't keep your messages here."),
];
const MAKE_ROOM: Word = word!("Make some room and try again.", in "the storage is full");
const NO_KEY_MADE: Keepers = [
    word!("sigcord encrypts your messages on this Mac with a key kept by this Mac's key store, and couldn't make one."),
    word!("sigcord encrypts your messages on this phone with a key kept by the keychain, and couldn't make one."),
    word!("sigcord encrypts your messages on this computer with a key kept by the keyring, and couldn't make one."),
    word!("sigcord encrypts your messages on this computer with a key kept by Windows, and couldn't make one."),
    word!("sigcord encrypts your messages on this phone with a key kept by Android's key store, and couldn't make one."),
];
const RESTART: Devices = [
    word!("Try again; if it goes on, restart your Mac."),
    word!("Try again; if it goes on, restart your computer."),
    word!("Try again; if it goes on, restart your phone."),
];
const REFUSED: Keepers = [
    word!("sigcord needs its key from this Mac's key store to open your messages, and was refused."),
    word!("sigcord needs its key from the keychain to open your messages, and was refused."),
    word!("sigcord needs its key from the keyring to open your messages, and was refused."),
    word!("sigcord needs its key from Windows to open your messages, and was refused."),
    word!("sigcord needs its key from Android's key store to open your messages, and was refused."),
];
const MISSING: Keepers = [
    word!("Your messages on this Mac are encrypted, and their key isn't in this Mac's key store any more: it was deleted, or these files came from another Mac."),
    word!("Your messages on this phone are encrypted, and their key isn't in the keychain any more: it was deleted, or these files came from another phone."),
    word!("Your messages on this computer are encrypted, and their key isn't in the keyring any more: it was deleted, or these files came from another computer."),
    word!("Your messages on this computer are encrypted, and their key isn't in Windows any more: it was deleted, or these files came from another computer."),
    word!("Your messages on this phone are encrypted, and their key isn't in Android's key store any more: it was deleted, or these files came from another phone."),
];
const WRONG: Keepers = [
    word!("The key in this Mac's key store isn't the one your messages on this Mac were encrypted with."),
    word!("The key in the keychain isn't the one your messages on this phone were encrypted with."),
    word!("The key in the keyring isn't the one your messages on this computer were encrypted with."),
    word!("The key in Windows isn't the one your messages on this computer were encrypted with."),
    word!("The key in Android's key store isn't the one your messages on this phone were encrypted with."),
];
const NOT_GOT: Keepers = [
    word!("sigcord couldn't get the key to your messages from this Mac's key store."),
    word!("sigcord couldn't get the key to your messages from the keychain."),
    word!("sigcord couldn't get the key to your messages from the keyring."),
    word!("sigcord couldn't get the key to your messages from Windows."),
    word!("sigcord couldn't get the key to your messages from Android's key store."),
];
const OVER: Devices = [
    word!("sigcord starts empty on this Mac and you link it to Signal again. The messages it can't read are kept in its folder, in case the key turns up. If you have a backup, you can restore it after linking."),
    word!("sigcord starts empty on this computer and you link it to Signal again. The messages it can't read are kept in its folder, in case the key turns up. If you have a backup, you can restore it after linking."),
    word!("sigcord starts empty on this phone and you link it to Signal again. The messages it can't read are kept in its folder, in case the key turns up. If you have a backup, you can restore it after linking."),
];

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

/// The storage is full, wherever something couldn't be kept for it: a send,
/// a setting.
pub fn full(os: Os) -> String {
    lang::sentences([os.on(&FULL_AT_FIRST), MAKE_ROOM.text()])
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
    let kept = tr!("Nothing was deleted.");
    let phone = matches!(os, Os::Android | Os::Ios);
    let mut text = match &s.trouble {
        // Only Linux has one that may not be there.
        Trouble::NoKeyStore if os == Os::Linux && s.fresh => vec![tr!("sigcord encrypts your messages on this computer with a key kept in a keyring, and no keyring is running. Set one up (GNOME Keyring, KWallet or KeePassXC) and try again, or go on without encryption for now: until there is one, anyone who can read this account's files can read your messages.")],
        Trouble::NoKeyStore if os == Os::Linux => vec![tr!("Your messages on this computer are encrypted, and their key is in your keyring, which isn't running. Start it (GNOME Keyring, KWallet or KeePassXC) and try again."), kept],
        Trouble::Locked if phone => vec![tr!("Unlock your phone once to open sigcord: its messages stay encrypted until then after a restart.")],
        Trouble::Busy => vec![tr!("sigcord is already opening your messages. Wait a moment and try again.")],
        Trouble::Full => {
            if s.fresh { vec![os.on(&FULL_AT_FIRST), MAKE_ROOM.text()] } else { vec![os.on(&FULL), MAKE_ROOM.text(), kept] }
        }
        _ if s.fresh => vec![os.kept(&NO_KEY_MADE), os.on(&RESTART), tr!("Or go on without encryption for now: until there's a key, anyone who can read this account's files can read your messages.")],
        Trouble::Locked => {
            let locked = match os {
                Os::Mac => tr!("Your messages on this Mac are encrypted, and their key is in this Mac's key store, which is locked."),
                Os::Windows => tr!("Your messages on this computer are encrypted, and their key is in Windows, which is locked."),
                _ => tr!("Your messages on this computer are encrypted, and their key is in the keyring, which is locked."),
            };
            vec![locked, tr!("Unlock it and try again.", in "where the key is kept"), kept]
        }
        Trouble::Refused => vec![os.kept(&REFUSED), tr!("Try again, and allow it when asked."), kept],
        Trouble::Missing => vec![os.kept(&MISSING), tr!("If you can bring it back, try again.", in "a key that was deleted"), tr!("If not, link sigcord again: the messages kept here can't be read without it.", in "if you can't bring the key back"), kept],
        Trouble::WrongKey => vec![os.kept(&WRONG), tr!("If you can bring the right one back, try again.", in "a key"), tr!("If not, link sigcord again: the messages kept here can't be read without it.", in "if you can't bring the key back"), kept],
        Trouble::NoKeyStore | Trouble::Failed(_) => vec![os.kept(&NOT_GOT), os.on(&RESTART), tr!("The debug log says why."), kept],
    };
    let mut buttons = vec![Button { what: Do::Retry, label: tr!("Try Again", in "a button").into() }];
    // A phone being unlocked, and another start, pass by themselves.
    let passes = s.trouble == Trouble::Busy || s.trouble == Trouble::Locked && phone;
    let gone = matches!(s.trouble, Trouble::Missing | Trouble::WrongKey);
    if s.stuck && !gone && !passes && s.trouble != Trouble::Full {
        text.push(tr!("If none of that helps, you can link sigcord again; the messages kept here stay unread until the key can be had."));
    }
    if s.trouble == Trouble::Full {
        // Nothing else would help either.
    } else if s.fresh {
        buttons.push(Button { what: Do::StayPlain, label: tr!("Go On Without Encryption", in "a button").into() });
    } else if gone || s.stuck && !passes {
        buttons.push(Button { what: Do::StartOver, label: tr!("Link Again", in "a button: links sigcord to Signal again").into() });
    }
    if !phone {
        buttons.push(Button { what: Do::Quit, label: tr!("Quit", in "a button: closes the app").into() });
    }
    Screen {
        title: if s.trouble == Trouble::Full { tr!("Storage full", in "a heading") } else if s.fresh { tr!("Can't encrypt your messages", in "a heading") } else { tr!("Can't open your messages", in "a heading") }.into(),
        text: lang::sentences(text),
        buttons,
        over_ask: os.on(&OVER).into(),
        passes: s.trouble == Trouble::Locked && phone,
    }
}

/// While a plain account is moved over.
pub fn moving(done: u64, total: u64, os: Os) -> String {
    let percent = if total == 0 { 0 } else { (done.min(total) as u128 * 100 / total as u128) as u64 };
    match os {
        Os::Mac => tr!("Encrypting the messages on this Mac: {percent}%. This happens once. You can close sigcord; it starts again next time, and nothing is lost."),
        Os::Linux | Os::Windows => tr!("Encrypting the messages on this computer: {percent}%. This happens once. You can close sigcord; it starts again next time, and nothing is lost."),
        Os::Android | Os::Ios => tr!("Encrypting the messages on this phone: {percent}%. This happens once. You can close sigcord; it starts again next time, and nothing is lost."),
    }
}

const ENCRYPTED: Keepers = [
    word!("Your messages on this Mac are encrypted, with a key kept by this Mac's key store. On another Mac, or once this one is erased, only a backup brings them back."),
    word!("Your messages on this phone are encrypted, with a key kept by the keychain. On another phone, or once this one is erased, only a backup brings them back."),
    word!("Your messages on this computer are encrypted, with a key kept by the keyring. On another computer, or once this one is erased, only a backup brings them back."),
    word!("Your messages on this computer are encrypted, with a key kept by Windows. On another computer, or once this one is erased, only a backup brings them back."),
    word!("Your messages on this phone are encrypted, with a key kept by Android's key store. On another phone, or once this one is erased, only a backup brings them back."),
];
const NOT_YET: Devices = [
    word!("Your messages on this Mac aren't encrypted yet. sigcord does it at one of its next starts: close it and open it again after a minute."),
    word!("Your messages on this computer aren't encrypted yet. sigcord does it at one of its next starts: close it and open it again after a minute."),
    word!("Your messages on this phone aren't encrypted yet. sigcord does it at one of its next starts: close it and open it again after a minute."),
];
const NOT: Devices = [
    word!("Your messages on this Mac aren't encrypted", in "before a colon, and why"),
    word!("Your messages on this computer aren't encrypted", in "before a colon, and why"),
    word!("Your messages on this phone aren't encrypted", in "before a colon, and why"),
];
const UNUSABLE: Keepers = [
    word!("sigcord couldn't use this Mac's key store", in "after a colon: why messages aren't encrypted"),
    word!("sigcord couldn't use the keychain", in "after a colon: why messages aren't encrypted"),
    word!("sigcord couldn't use the keyring", in "after a colon: why messages aren't encrypted"),
    word!("sigcord couldn't use Windows", in "after a colon: why messages aren't encrypted; Windows keeps the key"),
    word!("sigcord couldn't use Android's key store", in "after a colon: why messages aren't encrypted"),
];
const LOST: Keepers = [
    word!("this Mac's key store didn't keep the key", in "after a colon: why messages aren't encrypted"),
    word!("the keychain didn't keep the key", in "after a colon: why messages aren't encrypted"),
    word!("the keyring didn't keep the key", in "after a colon: why messages aren't encrypted"),
    word!("Windows didn't keep the key", in "after a colon: why messages aren't encrypted"),
    word!("Android's key store didn't keep the key", in "after a colon: why messages aren't encrypted"),
];
const NO_ROOM: Devices = [
    word!("this Mac's storage is full", in "after a colon: why messages aren't encrypted"),
    word!("this computer's storage is full", in "after a colon: why messages aren't encrypted"),
    word!("this phone's storage is full", in "after a colon: why messages aren't encrypted"),
];

/// The line in Privacy & Safety: whether they're encrypted, and if not, why
/// and what to do. None: nothing to say (it's off).
pub fn status(s: &State, os: Os) -> Option<String> {
    let keyring = || tr!("With GNOME Keyring, KWallet or KeePassXC set up, sigcord encrypts them at one of its next starts.", in "your messages");
    let next = || tr!("sigcord tries again at its next start.");
    let (why, then) = match s {
        State::Off => return None,
        State::Encrypted => return Some(os.kept(&ENCRYPTED).into()),
        State::Waiting => return Some(os.on(&NOT_YET).into()),
        State::Chosen if os == Os::Linux => (tr!("you went on without a keyring", in "after a colon: why messages aren't encrypted").into(), keyring()),
        State::Chosen => (tr!("you went on without a key", in "after a colon: why messages aren't encrypted").into(), tr!("sigcord tries again to make one each time it runs.", in "a key")),
        State::Trouble(Trouble::NoKeyStore) if os == Os::Linux => (tr!("no keyring is running to keep the key", in "after a colon: why messages aren't encrypted").into(), keyring()),
        State::Trouble(Trouble::Locked | Trouble::Refused) => (os.kept(&UNUSABLE).into(), tr!("It tries again at its next start.", in "sigcord does")),
        State::Trouble(Trouble::Full) => (os.on(&NO_ROOM).to_string(), next()),
        State::Trouble(_) => (os.kept(&LOST).into(), tr!("sigcord tries again.")),
        State::NoRoom(need) => (tr!("that needs {size} free for a while", in "after a colon: why messages aren't encrypted", size = size(*need)), next()),
        State::Failed(_) => (
            tr!("something went wrong, and they were left as they were", in "after a colon: why messages aren't encrypted").into(),
            tr!("sigcord tries again at a later start. If this goes on, send us the debug log, which says why."),
        ),
    };
    Some(lang::sentences([lang::ended(&lang::because(os.on(&NOT), &why)), then.into()]))
}

fn size(b: u64) -> String {
    const GB: u64 = 1 << 30;
    if b >= GB {
        tr!("{n} GB", n = lang::tenths((u128::from(b) * 10 + u128::from(GB / 2)) / u128::from(GB)))
    } else {
        tr!("{n} MB", n = b.div_ceil(1 << 20))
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
