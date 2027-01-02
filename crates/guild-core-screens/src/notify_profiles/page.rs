//! What the apps draw of notification profiles, in Signal's words: the
//! list, one's page, the box for its name, and the sign that one is on.
//! What can be pressed carries the [`Op`] it does.

use super::*;
use crate::admin_view::Confirm;
use crate::lang::{self, Word};
use crate::when::{time_of_day, time_said, when_label, Local};
use crate::{tr, word};

pub const TITLE: Word = word!("Notification Profiles");
/// One's own page.
pub const ONE: Word = word!("Notification Profile", in "a title: one of them");
/// In the menu, under one: to its page.
pub const VIEW: Word = word!("View settings", in "a row under a notification profile: opens its page");
pub const INTRO: Word = word!("Create a profile to receive notifications and calls only from the people and groups you want to hear from.");
pub const NEW: Word = word!("New Profile", in "a button: makes a notification profile");
pub const OURS: Word = word!("Profiles made here work on all your sigcord devices. Signal's own apps don't use them.");
pub const FROM: Word = word!("From Signal", in "beside a notification profile: made in Signal's app");
pub const SYNC_OFF: Word = word!("Your profiles in Signal stay on your phone: “Sync across devices” is off in its Notification profiles settings.");
pub const FROM_NOTE: Word = word!("This profile is from Signal. Change it there, on your phone. Turned on or off here, it's only so in sigcord.");
pub const NAME_TITLE: Word = word!("Name your profile", in "a title, for a new notification profile");
pub const EDIT_TITLE: Word = word!("Edit this profile", in "a title and a button: its name, emoji and color");
pub const NAME: Word = word!("Profile name", in "over the box for a notification profile's name");
pub const EMOJI: Word = word!("Emoji", in "over the box for a notification profile's emoji");
pub const COLOR: Word = word!("Color", in "over the colors a notification profile can have");
pub const CREATE: Word = word!("Create", in "a button: makes the notification profile");
pub const SAVE: Word = word!("Save", in "a button: keeps what was changed about a notification profile");
pub const ALLOWED: Word = word!("Allowed notifications", in "a heading: who gets through while a notification profile is on");
pub const NOBODY: Word = word!("Add people and groups who you want notifications from when this profile is on.");
pub const ADD: Word = word!("Add people, groups or servers", in "a button, and the title of what it opens");
pub const EXCEPTIONS: Word = word!("Exceptions", in "a heading: what else gets through while a notification profile is on");
pub const CALLS: Word = word!("Allow all calls", in "a switch of a notification profile");
pub const MENTIONS: Word = word!("Notify for all mentions", in "a switch of a notification profile");
pub const SCHEDULE: Word = word!("Schedule", in "a heading: when a notification profile turns itself on");
pub const AUTOMATIC: Word = word!("Turn on automatically", in "a switch of a notification profile: by its schedule");
pub const AUTOMATIC_NOTE: Word = word!("Set up a schedule to enable this notification profile automatically.");
/// The same place on one of Signal's, where none can be set up.
pub const NO_SCHEDULE: Word = word!("It has no schedule.", in "a notification profile that was made in Signal's app");
pub const START: Word = word!("Start", in "over a time of day: when a notification profile turns on");
pub const END: Word = word!("End", in "over a time of day: when a notification profile turns off");
pub const DELETE: Word = word!("Delete profile", in "a button: a notification profile");
pub const SEARCH: Word = word!("Search", in "an empty box to search in: people, groups and servers");
pub const NO_RESULTS: Word = word!("No results found", in "a search that found nobody");
/// What a chat we don't know is called: a group from Signal's list that
/// hasn't come here yet, a server we've left.
pub const UNKNOWN: Word = word!("Not on this device", in "in place of a chat's name: this device doesn't have it");

/// To pick from: the roles'.
pub const COLORS: [u32; 9] = crate::manifest::ROLE_COLORS;
/// Signal's suggestions, with its emoji.
// Not translated: it's the name our other devices get.
pub const SUGGESTED: [(&str, &str); 5] = [("💪", "Work"), ("😴", "Sleep"), ("🚗", "Driving"), ("😊", "Downtime"), ("💡", "Focus")];
/// For one without an emoji, as Signal draws it.
pub const MOON: &str = "🌙";

const SHORT_DAYS: [Word; 7] = [
    word!("Sun", in "a weekday alone or in a list, short"),
    word!("Mon", in "a weekday alone or in a list, short"),
    word!("Tue", in "a weekday alone or in a list, short"),
    word!("Wed", in "a weekday alone or in a list, short"),
    word!("Thu", in "a weekday alone or in a list, short"),
    word!("Fri", in "a weekday alone or in a list, short"),
    word!("Sat", in "a weekday alone or in a list, short"),
];
const DAYS: [Word; 7] = [
    word!("Sunday", in "a weekday alone"),
    word!("Monday", in "a weekday alone"),
    word!("Tuesday", in "a weekday alone"),
    word!("Wednesday", in "a weekday alone"),
    word!("Thursday", in "a weekday alone"),
    word!("Friday", in "a weekday alone"),
    word!("Saturday", in "a weekday alone"),
];

/// Where and when it's drawn.
pub struct Reading<'a> {
    pub zone: &'a Zone,
    pub now: u64,
    pub clock24: bool,
}

impl Reading<'_> {
    fn here(&self, ms: u64) -> Local {
        self.zone.at(ms)
    }

    /// "On", "On until 5:00 PM".
    fn on(&self, until: Option<u64>) -> String {
        match until {
            None => tr!("On", in "a notification profile").into(),
            Some(u) => {
                // The next such time: no need to say which day.
                let soon = u.saturating_sub(self.now) < 86_400_000;
                tr!("On until {when}", in "a notification profile", when = if soon { time_said(self.here(u), self.clock24) } else { when_label(self.here(u), self.here(self.now), self.clock24) })
            }
        }
    }

    /// "9:00 AM", for minutes into the day.
    fn minute(&self, m: u32) -> String {
        time_of_day(Local::new(u64::from(m) * 60_000, 0), self.clock24)
    }

    /// "Weekdays, 9:00 AM to 5:00 PM".
    pub fn schedule(&self, s: &Schedule) -> String {
        let (days, start, end) = (days(s.days), self.minute(s.start), self.minute(s.end));
        if s.end <= s.start {
            tr!("{days}, {start} to {end} the next day", in "when a notification profile is on: Weekdays, 9:00 PM to 7:00 AM the next day")
        } else {
            tr!("{days}, {start} to {end}", in "when a notification profile is on: Weekdays, 9:00 AM to 5:00 PM")
        }
    }

    /// Signal's second choice: until six in the evening, or once that's
    /// past, until eight in the morning.
    fn until(&self) -> u64 {
        let here = self.here(self.now);
        let (day, eight, six) = (here.day(), 8 * 60, 18 * 60);
        [(day, eight), (day, six), (day + 1, eight)].into_iter().map(|(d, m)| moment(self.zone, d, m)).find(|t| *t > self.now).unwrap_or(self.now + 3_600_000)
    }
}

/// "Weekdays", "Every day", "Mon, Wed".
fn days(d: u8) -> String {
    match d {
        EVERY_DAY => tr!("Every day", in "when a notification profile is on, before the hours").into(),
        WEEKDAYS => tr!("Weekdays", in "when a notification profile is on, before the hours").into(),
        WEEKENDS => tr!("Weekends", in "when a notification profile is on, before the hours").into(),
        0 => tr!("No days", in "when a notification profile is on, before the hours").into(),
        _ => lang::commas(&(0..7).filter(|i| d & (1 << i) != 0).map(|i| SHORT_DAYS[i].text()).collect::<Vec<_>>()),
    }
}

/// Something to press.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Press {
    pub label: String,
    pub op: Op,
}

/// Something to turn on and off, `op` doing the other.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Switch {
    pub label: String,
    pub on: bool,
    pub op: Op,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub id: String,
    pub name: String,
    /// Its own, or the moon.
    pub emoji: String,
    pub color: u32,
    pub on: bool,
    /// "On until 5:00 PM", else when it turns itself on, else "Off".
    pub line: String,
    /// "From Signal", on one of Signal's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// Pressing it: on till it's turned off, or off.
    pub toggle: Op,
    /// "For 1 hour", "Until 6:00 PM".
    pub quick: Vec<Press>,
    pub spoken: String,
}

/// The list, in the menu and in Settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct List {
    pub title: String,
    /// While there are none.
    pub intro: String,
    pub rows: Vec<Row>,
    pub new: String,
    /// Under one's times to turn it on for: to its page.
    pub view: String,
    /// Under it, in Settings: where they work.
    pub notes: Vec<String>,
}

/// The one that's on, by our own name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sign {
    pub id: String,
    pub name: String,
    pub emoji: String,
    pub color: u32,
    /// "On until 5:00 PM".
    pub line: String,
    pub spoken: String,
}

/// Somewhere a profile lets through, or could.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub name: String,
    /// "server", or its chat's ("dm", "group", "text"…), for its picture.
    pub kind: String,
    /// "Signal", or its server's name; empty for a server.
    #[serde(default)]
    pub under: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// A 1:1 chat's other person, and a group, for their photo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Allowed {
    pub place: Place,
    /// In it (in the picker, one may not be).
    pub on: bool,
    /// Takes it out, or puts it in; none where it can't be changed here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op: Option<Op>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Times {
    pub title: String,
    pub note: String,
    pub on: Switch,
    /// "Weekdays, 9:00 AM to 5:00 PM".
    pub line: String,
    pub days: Vec<Day>,
    pub start: Time,
    pub end: Time,
    /// To send back with a time changed.
    pub schedule: Schedule,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Day {
    /// "Mon", and to a screen reader "Monday".
    pub label: String,
    pub spoken: String,
    pub on: bool,
    pub op: Op,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Time {
    pub label: String,
    /// Minutes into the day, and as it's read.
    pub minute: u32,
    pub text: String,
}

/// One's page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub title: String,
    pub row: Row,
    /// Signal's: why nothing here can be changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub can_edit: bool,
    pub allowed_title: String,
    /// While nobody's in it.
    pub nobody: String,
    pub allowed: Vec<Allowed>,
    /// Picking who else: its title, its search and what that says when it
    /// finds none.
    pub add: String,
    pub search: String,
    pub no_results: String,
    pub exceptions: String,
    pub calls: Switch,
    pub mentions: Switch,
    pub times: Times,
    pub edit: String,
    pub delete: String,
    pub delete_confirm: Confirm,
}

/// The box for a name, an emoji and a colour.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Naming {
    pub title: String,
    pub name_label: String,
    pub name: String,
    pub max_name: usize,
    pub emoji_label: String,
    pub emoji: String,
    pub color_label: String,
    pub color: u32,
    pub colors: Vec<u32>,
    /// For a new one: what to call it, with an emoji.
    pub suggested: Vec<Suggested>,
    pub save: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suggested {
    pub emoji: String,
    pub name: String,
}

pub fn row(p: &Profile, active: Option<&Active>, r: &Reading) -> Row {
    let on = active.filter(|a| a.profile.id == p.id);
    let line = match on {
        Some(a) => r.on(a.until),
        None if p.schedule.on => r.schedule(&p.schedule),
        None => tr!("Off", in "a notification profile").into(),
    };
    let turn = |how| Op::On { id: p.id.clone(), how };
    let until = r.until();
    let from = p.from_signal().then(|| FROM.text().to_string());
    Row {
        id: p.id.clone(),
        name: p.name.clone(),
        emoji: if p.emoji.is_empty() { MOON.into() } else { p.emoji.clone() },
        color: p.color,
        on: on.is_some(),
        spoken: lang::said([p.name.clone(), from.clone().unwrap_or_default(), line.clone()]),
        line,
        from,
        toggle: if on.is_some() { Op::Off } else { turn(How::Open) },
        quick: vec![
            Press { label: tr!("For 1 hour", in "a button: turns a notification profile on").into(), op: turn(How::Hour) },
            Press { label: tr!("Until {time}", in "a button: turns a notification profile on", time = time_of_day(r.here(until), r.clock24)), op: turn(How::Until { at: until }) },
        ],
    }
}

/// Every profile there is: Signal's order, the newest first.
pub fn list(ours: &Shared, signal: &SignalProfiles, active: Option<&Active>, r: &Reading) -> List {
    let mut all = ours.list();
    all.extend(signal.usable().iter().cloned());
    all.sort_by(|a, b| (b.created, &b.id).cmp(&(a.created, &a.id)));
    let mut notes = vec![];
    if all.iter().any(|p| !p.from_signal()) || all.is_empty() {
        notes.push(OURS.text().to_string());
    }
    if signal.off {
        notes.push(SYNC_OFF.text().into());
    }
    List { title: TITLE.text().into(), intro: INTRO.text().into(), rows: all.iter().map(|p| row(p, active, r)).collect(), new: NEW.text().into(), view: VIEW.text().into(), notes }
}

pub fn sign(a: &Active, r: &Reading) -> Sign {
    let row = row(&a.profile, Some(a), r);
    Sign { spoken: lang::said([tr!("Notification profile {name}", in "what a screen reader says of the sign that one is on", name = row.name), row.line.clone()]), id: row.id, name: row.name, emoji: row.emoji, color: row.color, line: row.line }
}

/// `place_of` knows what a target is called; one it doesn't know is still
/// listed, so that it can be taken out.
pub fn page(p: &Profile, active: Option<&Active>, r: &Reading, place_of: impl Fn(&Target) -> Option<Place>) -> Page {
    let can_edit = !p.from_signal();
    let id = || p.id.clone();
    let mut allowed: Vec<(&Target, Option<Place>)> = p.allowed.iter().map(|t| (t, place_of(t))).collect();
    // By name, those it has none for last.
    allowed.sort_by_key(|(_, place)| (place.is_none(), place.as_ref().map(|p| (p.name.to_lowercase(), p.under.clone()))));
    let allowed = allowed
        .into_iter()
        .map(|(t, place)| Allowed {
            place: place.unwrap_or_else(|| Place { name: UNKNOWN.text().into(), kind: if matches!(t, Target::Server(_)) { "server" } else { "group" }.into(), ..Default::default() }),
            on: true,
            op: can_edit.then(|| Op::Allow { id: id(), who: vec![t.clone()], on: false }),
        })
        .collect();
    let s = p.schedule;
    let schedule = |schedule| Op::Schedule { id: id(), schedule };
    Page {
        title: ONE.text().into(),
        row: row(p, active, r),
        note: (!can_edit).then(|| FROM_NOTE.text().into()),
        can_edit,
        allowed_title: ALLOWED.text().into(),
        nobody: if can_edit { NOBODY.text() } else { tr!("Nobody", in "who gets through while a notification profile is on") }.into(),
        allowed,
        add: ADD.text().into(),
        search: SEARCH.text().into(),
        no_results: NO_RESULTS.text().into(),
        exceptions: EXCEPTIONS.text().into(),
        calls: Switch { label: CALLS.text().into(), on: p.calls, op: Op::Calls { id: id(), on: !p.calls } },
        mentions: Switch { label: MENTIONS.text().into(), on: p.mentions, op: Op::Mentions { id: id(), on: !p.mentions } },
        times: Times {
            title: SCHEDULE.text().into(),
            note: if can_edit { AUTOMATIC_NOTE } else { NO_SCHEDULE }.text().into(),
            on: Switch { label: AUTOMATIC.text().into(), on: s.on, op: schedule(Schedule { on: !s.on, ..s }) },
            line: r.schedule(&s),
            days: (0..7)
                .map(|i| Day { label: SHORT_DAYS[i].text().into(), spoken: DAYS[i].text().into(), on: s.days & (1 << i) != 0, op: schedule(Schedule { days: s.days ^ (1 << i), ..s }) })
                .collect(),
            start: Time { label: START.text().into(), minute: s.start, text: r.minute(s.start) },
            end: Time { label: END.text().into(), minute: s.end, text: r.minute(s.end) },
            schedule: s,
        },
        edit: EDIT_TITLE.text().into(),
        delete: DELETE.text().into(),
        delete_confirm: Confirm { title: tr!("Delete {name}?", in "a notification profile", name = p.name), body: tr!("Permanently delete this notification profile? It goes from all your sigcord devices.").into(), action: tr!("Delete", in "a button: deletes the notification profile").into(), danger: true, reason: None },
    }
}

/// The box for a new one, or for changing `p`.
pub fn naming(p: Option<&Profile>) -> Naming {
    let color = p.map_or(COLORS[0], |p| p.color);
    Naming {
        title: if p.is_some() { EDIT_TITLE } else { NAME_TITLE }.text().into(),
        name_label: NAME.text().into(),
        name: p.map(|p| p.name.clone()).unwrap_or_default(),
        max_name: MAX_NAME,
        emoji_label: EMOJI.text().into(),
        emoji: p.map(|p| p.emoji.clone()).unwrap_or_default(),
        color_label: COLOR.text().into(),
        color,
        colors: std::iter::once(color).filter(|c| !COLORS.contains(c)).chain(COLORS).collect(),
        suggested: if p.is_some() { vec![] } else { SUGGESTED.iter().map(|(e, n)| Suggested { emoji: (*e).into(), name: (*n).into() }).collect() },
        save: if p.is_some() { SAVE } else { CREATE }.text().into(),
    }
}

#[cfg(test)]
#[path = "page_tests.rs"]
mod tests;
