//! When a desktop update installs itself, on the Mac, Linux and Windows
//! alike (see DESIGN.md, "Mac updates through the same group"): as the app
//! quits, or by restarting into it while nobody needs it. The rule is here,
//! once, so every desktop build waits for the same things; each app only
//! gathers what it asks about (the desktop's `app/update_hooks.rs`).

use super::Build;
use std::time::Duration;

/// No input on the computer for this long, and the person is away (as
/// presence's Idle).
pub const AWAY_AFTER: Duration = Duration::from_secs(10 * 60);

/// How often a ready update looks for its moment.
pub const CHECK_EVERY: Duration = Duration::from_secs(30);

/// What the app is doing, as far as a restart cares.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Activity {
    /// A call on, ringing, or being placed or switched; a group call
    /// joined, or a group's call ringing us.
    pub call: bool,
    /// The main window is key: in front, taking the keyboard.
    pub window_key: bool,
    /// Since the last keyboard, mouse or trackpad input anywhere on the
    /// computer. Unknown counts as none (zero): busy.
    pub idle: Duration,
    /// Our messages still on their way (an upload, or a text not yet
    /// gone), and attachments being saved.
    pub transfers: usize,
    /// Text typed in a composer and not sent, a message being edited,
    /// files picked for the next message, or a dialog open (a form half
    /// filled in). The desktop keeps no drafts across a restart, so these
    /// would be lost.
    pub unsent: bool,
}

/// Why an update doesn't install itself now (or at all).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// "Install updates automatically" is off: it only offers.
    Off,
    /// The app's folder can't be written (or macOS runs a translocated
    /// copy): the card says what to do instead.
    Blocked,
    /// Installing it by itself was tried once for this build already.
    Tried,
    /// Installing, or it failed and the card says so.
    Busy,
    Call,
    InUse,
    Transfer,
    Unsent,
}

impl Hold {
    /// For the log, which is where the integrator sees why it waited.
    // Not translated: for the log.
    pub fn why(self) -> &'static str {
        match self {
            Hold::Off => "Install updates automatically is off",
            Hold::Blocked => "its folder can't be written",
            Hold::Tried => "it was tried automatically once already",
            Hold::Busy => "it's installing, or failed",
            Hold::Call => "a call is on or ringing",
            Hold::InUse => "sigcord is in front and in use",
            Hold::Transfer => "something is uploading or saving",
            Hold::Unsent => "there's unsent text, a staged file or an open dialog",
        }
    }
}

/// Whether `build` may install itself at all, as the app quits or by a
/// restart: the setting is on, the app's folder can be written (not
/// `blocked`), and this build hasn't been tried automatically before
/// (`tried`: once per build, so a swap that fails, or a build that didn't
/// start, never loops).
pub fn may_install(on: bool, blocked: bool, build: Build, tried: Option<Build>) -> Result<(), Hold> {
    if !on {
        return Err(Hold::Off);
    }
    if blocked {
        return Err(Hold::Blocked);
    }
    if tried == Some(build) {
        return Err(Hold::Tried);
    }
    Ok(())
}

/// Whether now is the moment to restart into it: no call, nobody at the
/// window (it isn't key, or the computer has had no input for
/// [`AWAY_AFTER`]), nothing uploading or saving, nothing unsent.
pub fn may_restart_now(a: &Activity) -> Result<(), Hold> {
    if a.call {
        return Err(Hold::Call);
    }
    if a.window_key && a.idle < AWAY_AFTER {
        return Err(Hold::InUse);
    }
    if a.transfers > 0 {
        return Err(Hold::Transfer);
    }
    if a.unsent {
        return Err(Hold::Unsent);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(s: &str) -> Build {
        Build::parse(s).unwrap()
    }

    #[test]
    fn installs_itself_only_when_on_writable_and_untried() {
        assert_eq!(may_install(true, false, b("2"), None), Ok(()));
        assert_eq!(may_install(true, false, b("2"), Some(b("1"))), Ok(()), "an older build's try doesn't count");
        assert_eq!(may_install(false, false, b("2"), None), Err(Hold::Off), "the setting off: only offered");
        assert_eq!(may_install(true, false, b("2"), Some(b("2"))), Err(Hold::Tried), "once per build");
        assert_eq!(may_install(true, true, b("2"), None), Err(Hold::Blocked));
    }

    #[test]
    fn restarts_only_when_nobody_needs_it() {
        let away = Activity { idle: AWAY_AFTER, ..Default::default() };
        // In front but nobody there for ten minutes; or in front of nobody.
        assert_eq!(may_restart_now(&Activity { window_key: true, ..away.clone() }), Ok(()));
        assert_eq!(may_restart_now(&Activity { window_key: false, idle: Duration::ZERO, ..Default::default() }), Ok(()), "not key: whatever else they're doing");
        // In front and in use, or in front with the idle time unknown.
        let in_use = Activity { window_key: true, idle: AWAY_AFTER - Duration::from_secs(1), ..Default::default() };
        assert_eq!(may_restart_now(&in_use), Err(Hold::InUse));
        assert_eq!(may_restart_now(&Activity { window_key: true, ..Default::default() }), Err(Hold::InUse));
        // Each of these holds it, however long nobody's been there.
        for (a, why) in [
            (Activity { call: true, ..away.clone() }, Hold::Call),
            (Activity { transfers: 1, ..away.clone() }, Hold::Transfer),
            (Activity { unsent: true, ..away.clone() }, Hold::Unsent),
            (Activity { call: true, window_key: true, idle: Duration::from_secs(3600), ..Default::default() }, Hold::Call),
        ] {
            assert_eq!(may_restart_now(&a), Err(why), "{a:?}");
        }
    }
}
