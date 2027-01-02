//! Why this computer can't say where it is, in words the friend map shows
//! where it would say it's sharing. A system's location service gives a
//! position or one of these ([`NoLocation`]); nothing else about the map
//! is the platform's. While there's a reason nothing goes out, and the
//! words say so: our phone has stopped sending by then (one device is the
//! source), so silence would look like sharing.

use crate::desktop_os::DesktopOs;
use crate::tr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoLocation {
    /// The system's switch is off, for everything or for apps like ours.
    SwitchedOff,
    /// The person, or the system's settings, said no to sigcord.
    Denied,
    /// Linux: GeoClue runs, but nothing on this desktop can say yes for
    /// the person (it asks an agent, which most desktops start).
    NoAgent,
    /// No location service here at all.
    NoService,
    /// There's a service and we may ask, but it knows no position.
    NoFix,
}

impl NoLocation {
    /// Worth asking again by itself: the reason can go without the person
    /// answering us, and asking puts nothing in front of them. A no stands
    /// until they share again.
    pub fn may_pass(self) -> bool {
        self != NoLocation::Denied
    }

    pub fn words(self, os: DesktopOs) -> &'static str {
        match (self, os) {
            // For translators: the settings as Windows calls them in your
            // language.
            (NoLocation::SwitchedOff, DesktopOs::Windows) => tr!("Location is off for sigcord. In Settings › Privacy & security › Location, turn on Location services and Let desktop apps access your location. Nothing is shared until then."),
            (NoLocation::SwitchedOff, _) => tr!("Location is switched off on this computer. Turn it on in your system's privacy settings. Nothing is shared until then."),
            // For translators: the settings as Windows calls them in your
            // language.
            (NoLocation::Denied, DesktopOs::Windows) => tr!("Windows didn't let sigcord use your location, so nothing is shared. Allow it in Settings › Privacy & security › Location, then stop and share again."),
            (NoLocation::Denied, _) => tr!("Your system didn't let sigcord use your location, so nothing is shared. Allow it in your system's privacy settings, then stop and share again."),
            (NoLocation::NoAgent, _) => tr!("Your desktop has nothing running that can allow apps to use your location, so nothing is shared. GeoClue, the location service, comes with one: start its agent."),
            (NoLocation::NoService, DesktopOs::Linux) => tr!("This computer has no location service, so nothing is shared. Install GeoClue (the package is geoclue or geoclue-2.0) to share from here."),
            (NoLocation::NoService, _) => tr!("This computer has no location service, so nothing is shared."),
            (NoLocation::NoFix, _) => tr!("This computer can't tell where it is right now, so nothing is shared until it can."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::friend_map::Capture;

    const ALL: [NoLocation; 5] = [NoLocation::SwitchedOff, NoLocation::Denied, NoLocation::NoAgent, NoLocation::NoService, NoLocation::NoFix];

    /// Each says that nothing goes out, and names the place to fix it by
    /// the system's own words.
    #[test]
    fn every_reason_says_nothing_is_shared() {
        for os in [DesktopOs::Linux, DesktopOs::Windows] {
            for why in ALL {
                let w = why.words(os);
                assert!(w.to_lowercase().contains("nothing is shared") && w.ends_with('.'), "{os:?} {why:?}: {w}");
                assert!(!w.contains("Mac"), "{w}");
            }
            assert!(NoLocation::SwitchedOff.words(os).contains("settings") || NoLocation::SwitchedOff.words(os).contains("Settings"));
        }
        assert!(NoLocation::SwitchedOff.words(DesktopOs::Windows).contains("Let desktop apps access your location"));
        assert!(NoLocation::NoService.words(DesktopOs::Linux).contains("GeoClue"));
        assert!(!NoLocation::NoService.words(DesktopOs::Windows).contains("GeoClue"));
    }

    #[test]
    fn a_no_is_not_asked_again() {
        assert!(!NoLocation::Denied.may_pass());
        assert!(ALL.iter().filter(|w| w.may_pass()).count() == ALL.len() - 1);
    }

    /// Off asks for nothing; the more that's shared, the more is asked for.
    #[test]
    fn what_a_service_is_asked_for() {
        assert_eq!(Capture::Off.ask(), None);
        let (f, b, l) = (Capture::Foreground.ask().unwrap(), Capture::Background.ask().unwrap(), Capture::Live.ask().unwrap());
        assert!(l.best && !f.best && !b.best);
        assert!(l.moved_m < f.moved_m && f.moved_m < b.moved_m);
        assert!(l.every_ms <= f.every_ms && f.every_ms < b.every_ms);
    }

    /// Of a service that says where we are every second: the first, a
    /// better one, one after a while and one some way off.
    #[test]
    fn which_positions_say_more() {
        use crate::friend_map::Fix;
        let b = Capture::Background.ask().unwrap();
        let first = Fix { lat: 48.0, lon: 2.0, acc: 3_000.0, at: 1_000_000, ..Default::default() };
        assert!(b.worth(None, &first));
        let soon = Fix { at: first.at + 1_000, ..first };
        assert!(!b.worth(Some(&first), &soon));
        assert!(b.worth(Some(&first), &Fix { acc: 30.0, ..soon }), "a rough one made way for a good one");
        assert!(b.worth(Some(&first), &Fix { lat: 48.01, ..soon }), "a kilometre off");
        assert!(!b.worth(Some(&first), &Fix { lat: 48.0001, ..soon }), "11 m is no move");
        assert!(b.worth(Some(&first), &Fix { at: first.at + b.every_ms, ..first }));
    }
}
