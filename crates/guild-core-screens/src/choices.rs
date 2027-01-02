//! The lengths people pick from, once for both apps (see DESIGN.md, Shared
//! logic): a member's Time Out, AutoMod's timeout, a mute, a channel's
//! slowmode and a 1:1 chat's disappearing timer; and the notification
//! levels beside a mute's lengths. Each app kept its own
//! list, and they drifted: the phone's labels were cased differently
//! ("For 15 minutes", the computer's "For 15 Minutes"), AutoMod's read
//! "For 1 minute" on the phone and "60 secs" on the computer, and only
//! the phone kept a slowmode or AutoMod timeout set elsewhere among the
//! choices. Labels are Discord's for Discord's features and Signal's for
//! the disappearing timer, in Signal's order. A mute menu's Mute and Unmute
//! too (notify_menu's rows): the phone cased them its own way ("Unmute
//! channel").

use crate::fmt::{long_duration, short_duration};
use crate::lang::Word;
use crate::views::NotifyLevel;
use crate::{tr, word};
use serde::{Deserialize, Serialize};

/// One choice: what to set (seconds), and what to call it. `secs` is None
/// for a list's "no length": Off, or "Until I turn it back on".
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub secs: Option<u64>,
    pub label: String,
}

impl Choice {
    fn new(secs: Option<u64>, label: impl Into<String>) -> Self {
        Choice { secs, label: label.into() }
    }
}

/// Discord's timeout lengths, for a member and for AutoMod alike.
pub const TIMEOUT_SECS: [u64; 6] = [60, 300, 600, 3_600, 86_400, 7 * 86_400];

/// Time Out's lengths on a member, as Discord's member menu names them.
pub fn timeout_choices() -> Vec<Choice> {
    const LABELS: [Word; 6] = [
        word!("60 Seconds", in "for how long a member is timed out"),
        word!("5 Minutes", in "for how long a member is timed out"),
        word!("10 Minutes", in "for how long a member is timed out"),
        word!("1 Hour", in "for how long a member is timed out"),
        word!("1 Day", in "for how long a member is timed out"),
        word!("1 Week", in "for how long a member is timed out"),
    ];
    TIMEOUT_SECS.iter().zip(LABELS).map(|(s, l)| Choice::new(Some(*s), l.text())).collect()
}

/// AutoMod's "time out the sender" lengths, as Discord's AutoMod names
/// them, after Off. One set elsewhere (a template, a bot) stays a choice
/// in its place, so saving another change keeps it.
pub fn automod_timeout_choices(current: Option<u64>) -> Vec<Choice> {
    const LABELS: [Word; 6] = [
        word!("60 secs", in "for how long AutoMod times somebody out, short"),
        word!("5 mins", in "for how long AutoMod times somebody out, short"),
        word!("10 mins", in "for how long AutoMod times somebody out, short"),
        word!("1 hour", in "for how long AutoMod times somebody out, short"),
        word!("1 day", in "for how long AutoMod times somebody out, short"),
        word!("1 week", in "for how long AutoMod times somebody out, short"),
    ];
    let mut out = vec![Choice::new(None, tr!("Off", in "for how long AutoMod times somebody out: it doesn't"))];
    out.extend(TIMEOUT_SECS.iter().zip(LABELS).map(|(s, l)| Choice::new(Some(*s), l.text())));
    keep(&mut out, current, long_duration);
    out
}

/// Mute's lengths, as Discord's menus name them (None: until turned back
/// on). Discord added For 3 Hours between 1 and 8.
pub fn mute_choices() -> Vec<Choice> {
    vec![
        Choice::new(Some(15 * 60), tr!("For 15 Minutes", in "how long to mute a chat for")),
        Choice::new(Some(3_600), tr!("For 1 Hour", in "how long to mute a chat for")),
        Choice::new(Some(3 * 3_600), tr!("For 3 Hours", in "how long to mute a chat for")),
        Choice::new(Some(8 * 3_600), tr!("For 8 Hours", in "how long to mute a chat for")),
        Choice::new(Some(24 * 3_600), tr!("For 24 Hours", in "how long to mute a chat for")),
        // For translators: what's turned back on is the chat's notifications.
        Choice::new(None, tr!("Until I turn it back on", in "how long to mute a chat for")),
    ]
}

/// Discord's slowmode lengths; 0 is off (what a channel's edit sends to
/// turn it off). One set elsewhere stays a choice, as AutoMod's does.
pub fn slowmode_choices(current: u64) -> Vec<Choice> {
    const SECS: [u64; 13] = [5, 10, 15, 30, 60, 120, 300, 600, 900, 1_800, 3_600, 7_200, 21_600];
    let mut out = vec![Choice::new(Some(0), tr!("Off", in "slowmode: how long each member waits between two messages"))];
    out.extend(SECS.iter().map(|s| Choice::new(Some(*s), short_duration(*s))));
    keep(&mut out, Some(current), short_duration);
    out
}

/// Signal's disappearing-message timers for a 1:1 chat, after Off (None),
/// longest first, as Signal's own apps list them (Android's
/// ExpireTimerSettingsScreen, Desktop's DEFAULT_DURATIONS_IN_SECONDS);
/// both apps here listed them shortest first. One set on another device
/// stays a choice, so the chat's current timer always has a label (the
/// phone shows it in the chat's menu).
pub fn disappearing_choices(current: Option<u64>) -> Vec<Choice> {
    const SECS: [u64; 7] = [28 * 86_400, 7 * 86_400, 86_400, 8 * 3_600, 3_600, 300, 30];
    let mut out = vec![Choice::new(None, tr!("Off", in "disappearing messages: after how long they go"))];
    out.extend(SECS.iter().map(|s| Choice::new(Some(*s), long_duration(*s))));
    // 0 is off too (a group's timer as Signal sends it).
    keep_longest_first(&mut out, current.filter(|s| *s > 0), long_duration);
    out
}

/// A notification level to pick, and whether it's the one on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelChoice {
    pub level: NotifyLevel,
    pub label: String,
    pub on: bool,
}

/// What a place's notification level follows while it has none of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Above {
    Server,
    Category,
}

/// The notification levels, in Discord's words, with `current`'s on, for
/// a place whose Default follows what's `above` it ("Use Server Default",
/// "Use Category Default", as Discord names a channel's in a category).
/// With None, nothing above it (a server, a plain group, a 1:1 chat), its
/// Default is every message and All Messages shows on. The phone cased
/// them its own way ("All messages").
pub fn levels_under(above: Option<Above>, current: NotifyLevel) -> Vec<LevelChoice> {
    let current = if above.is_none() && current == NotifyLevel::Default { NotifyLevel::All } else { current };
    let default = above.map(|a| match a {
        Above::Server => tr!("Use Server Default", in "what you're notified of in a channel or category: what the server's is set to"),
        Above::Category => tr!("Use Category Default", in "what you're notified of in a channel: what its category's is set to"),
    });
    let own = [
        (NotifyLevel::All, tr!("All Messages", in "what you're notified of")),
        (NotifyLevel::Mentions, tr!("Only @mentions", in "what you're notified of")),
        (NotifyLevel::Nothing, tr!("Nothing", in "what you're notified of")),
    ];
    default.map(|d| (NotifyLevel::Default, d)).into_iter().chain(own).map(|(level, label)| LevelChoice { level, label: label.into(), on: level == current }).collect()
}

/// `current` among `out`, in order of length, if it's a length that isn't
/// there yet (named by `label`).
fn keep(out: &mut Vec<Choice>, current: Option<u64>, label: fn(u64) -> String) {
    let Some(c) = current else { return };
    if out.iter().any(|x| x.secs == Some(c)) {
        return;
    }
    let at = out.iter().position(|x| x.secs.is_some_and(|s| s > c)).unwrap_or(out.len());
    out.insert(at, Choice::new(Some(c), label(c)));
}

/// [`keep`] for a list longest first (after its Off).
fn keep_longest_first(out: &mut Vec<Choice>, current: Option<u64>, label: fn(u64) -> String) {
    let Some(c) = current else { return };
    if out.iter().any(|x| x.secs == Some(c)) {
        return;
    }
    let at = out.iter().position(|x| x.secs.is_some_and(|s| s < c)).unwrap_or(out.len());
    out.insert(at, Choice::new(Some(c), label(c)));
}

/// A menu's Mute for a place of `kind` ("server", "category", a chat's
/// "dm" or "group", or a channel's), cased as Discord's ("Mute Server"); a
/// 1:1 chat's with `who` it's with ("Mute @Ada"). The phone wrote "Mute
/// channel".
pub fn mute_label(kind: &str, who: Option<&str>) -> String {
    match (kind, who) {
        ("dm", Some(name)) => return tr!("Mute @{name}"),
        ("dm", None) => tr!("Mute Conversation", in "a row in a menu: no more notifications from it"),
        ("server", _) => tr!("Mute Server", in "a row in a menu: no more notifications from it"),
        ("group", _) => tr!("Mute Group", in "a row in a menu: no more notifications from it"),
        ("category", _) => tr!("Mute Category", in "a row in a menu: no more notifications from its channels"),
        _ => tr!("Mute Channel", in "a row in a menu: no more notifications from it"),
    }
    .into()
}

/// [`mute_label`]'s Unmute, while it's muted.
pub fn unmute_label(kind: &str, who: Option<&str>) -> String {
    match (kind, who) {
        ("dm", Some(name)) => return tr!("Unmute @{name}"),
        ("dm", None) => tr!("Unmute Conversation", in "a row in a menu: notifications from it again"),
        ("server", _) => tr!("Unmute Server", in "a row in a menu: notifications from it again"),
        ("group", _) => tr!("Unmute Group", in "a row in a menu: notifications from it again"),
        ("category", _) => tr!("Unmute Category", in "a row in a menu: notifications from its channels again"),
        _ => tr!("Unmute Channel", in "a row in a menu: notifications from it again"),
    }
    .into()
}

/// Until when a mute holds, under Unmute: None for until it's turned
/// back on.
pub fn muted_until(until: Option<crate::when::Local>, now: crate::when::Local, clock24: bool) -> String {
    match until {
        Some(t) => tr!("Muted until {when}", when = crate::when::when_label(t, now, clock24)),
        None => tr!("Muted until you turn it back on").into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(c: &[Choice]) -> Vec<&str> {
        c.iter().map(|c| c.label.as_str()).collect()
    }

    fn secs(c: &[Choice]) -> Vec<Option<u64>> {
        c.iter().map(|c| c.secs).collect()
    }

    #[test]
    fn timeouts_are_discords() {
        assert_eq!(labels(&timeout_choices()), ["60 Seconds", "5 Minutes", "10 Minutes", "1 Hour", "1 Day", "1 Week"]);
        assert_eq!(secs(&timeout_choices()), TIMEOUT_SECS.map(Some));
        let am = automod_timeout_choices(None);
        assert_eq!(labels(&am), ["Off", "60 secs", "5 mins", "10 mins", "1 hour", "1 day", "1 week"]);
        assert_eq!(am[0].secs, None, "Off");
        assert_eq!(&secs(&am)[1..], TIMEOUT_SECS.map(Some), "the same lengths as a member's");
    }

    #[test]
    fn a_length_set_elsewhere_stays_in_its_place() {
        let am = automod_timeout_choices(Some(7_200));
        assert_eq!(labels(&am), ["Off", "60 secs", "5 mins", "10 mins", "1 hour", "2 hours", "1 day", "1 week"]);
        assert_eq!(automod_timeout_choices(Some(600)), automod_timeout_choices(None), "one of the list");
        assert_eq!(automod_timeout_choices(Some(28 * 86_400)).last().unwrap(), &Choice::new(Some(28 * 86_400), "4 weeks"));
        let slow = slowmode_choices(45);
        assert_eq!(&labels(&slow)[4..7], ["30s", "45s", "1m"]);
        assert_eq!(slowmode_choices(0), slowmode_choices(30), "Off and 30s are in it");
        let d = disappearing_choices(Some(2 * 86_400));
        assert_eq!(&labels(&d)[2..5], ["1 week", "2 days", "1 day"]);
        assert_eq!(disappearing_choices(Some(10)).last().unwrap(), &Choice::new(Some(10), "10 seconds"));
        assert_eq!(disappearing_choices(Some(56 * 86_400))[1], Choice::new(Some(56 * 86_400), "8 weeks"));
        assert_eq!(disappearing_choices(Some(0)), disappearing_choices(None), "0 is off");
    }

    #[test]
    fn notify_levels_follow_what_is_above_only_with_something_there() {
        let on = |c: &[LevelChoice]| c.iter().filter(|c| c.on).map(|c| c.label.clone()).collect::<Vec<_>>();
        let chan = levels_under(Some(Above::Server), NotifyLevel::Default);
        assert_eq!(labels_of(&chan), ["Use Server Default", "All Messages", "Only @mentions", "Nothing"]);
        assert_eq!(on(&chan), ["Use Server Default"]);
        assert_eq!(levels_under(Some(Above::Category), NotifyLevel::Default)[0].label, "Use Category Default");
        let chat = levels_under(None, NotifyLevel::Default);
        assert_eq!(labels_of(&chat), ["All Messages", "Only @mentions", "Nothing"]);
        assert_eq!(on(&chat), ["All Messages"], "nothing to follow: every message");
        assert_eq!(on(&levels_under(None, NotifyLevel::Mentions)), ["Only @mentions"]);
        assert_eq!(chat[2].level, NotifyLevel::Nothing);
    }

    fn labels_of(c: &[LevelChoice]) -> Vec<&str> {
        c.iter().map(|c| c.label.as_str()).collect()
    }

    #[test]
    fn mutes_slowmode_and_timers() {
        assert_eq!(labels(&mute_choices()), ["For 15 Minutes", "For 1 Hour", "For 3 Hours", "For 8 Hours", "For 24 Hours", "Until I turn it back on"]);
        assert_eq!(mute_choices().last().unwrap().secs, None, "until turned back on");
        let slow = slowmode_choices(0);
        assert_eq!(labels(&slow), ["Off", "5s", "10s", "15s", "30s", "1m", "2m", "5m", "10m", "15m", "30m", "1h", "2h", "6h"]);
        assert_eq!(slow[0].secs, Some(0), "0 turns it off");
        let d = disappearing_choices(None);
        assert_eq!(labels(&d), ["Off", "4 weeks", "1 week", "1 day", "8 hours", "1 hour", "5 minutes", "30 seconds"], "Signal's order");
        assert_eq!(d[0].secs, None);
    }

    #[test]
    fn mute_menus_name_the_place_as_discord_does() {
        let now = crate::when::Local::new(1_765_810_800_000, 0);
        let kinds = [("server", "Server"), ("text", "Channel"), ("voice", "Channel"), ("dm", "Conversation"), ("group", "Group"), ("category", "Category")];
        for (kind, name) in kinds {
            assert_eq!((mute_label(kind, None), unmute_label(kind, None)), (format!("Mute {name}"), format!("Unmute {name}")));
        }
        assert_eq!((mute_label("dm", Some("Ada")), unmute_label("dm", Some("Ada"))), ("Mute @Ada".into(), "Unmute @Ada".into()));
        assert_eq!(muted_until(None, now, false), "Muted until you turn it back on");
        let hour = crate::when::Local::new(1_765_810_800_000 + 3_600_000, 0);
        assert_eq!(muted_until(Some(hour), now, false), "Muted until Today at 4:00 PM");
    }
}
