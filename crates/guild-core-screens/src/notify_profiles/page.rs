//! What the apps draw of notification profiles, in Signal's words: the
//! list, one's page, the box for its name, and the sign that one is on.
//! What can be pressed carries the [`Op`] it does.

use super::*;
use crate::admin_view::Confirm;
use crate::lang::Word;
use crate::when::{time_of_day, when_label, Local};
use crate::word;

pub const TITLE: Word = word!("Notification Profiles");
/// One's own page.
pub const ONE: &str = "Notification Profile";
/// In the menu, under one: to its page.
pub const VIEW: &str = "View settings";
pub const INTRO: &str = "Create a profile to receive notifications and calls only from the people and groups you want to hear from.";
pub const NEW: &str = "New Profile";
pub const OURS: &str = "Profiles made here work on all your sigcord devices. Signal's own apps don't use them.";
pub const FROM: &str = "From Signal";
pub const SYNC_OFF: &str = "Your profiles in Signal stay on your phone: “Sync across devices” is off in its Notification profiles settings.";
pub const FROM_NOTE: &str = "This profile is from Signal. Change it there, on your phone. Turned on or off here, it's only so in sigcord.";
pub const NAME_TITLE: &str = "Name your profile";
pub const EDIT_TITLE: &str = "Edit this profile";
pub const NAME: &str = "Profile name";
pub const EMOJI: &str = "Emoji";
pub const COLOR: &str = "Color";
pub const CREATE: &str = "Create";
pub const SAVE: &str = "Save";
pub const ALLOWED: &str = "Allowed notifications";
pub const NOBODY: &str = "Add people and groups who you want notifications from when this profile is on.";
pub const ADD: &str = "Add people, groups or servers";
pub const EXCEPTIONS: &str = "Exceptions";
pub const CALLS: &str = "Allow all calls";
pub const MENTIONS: &str = "Notify for all mentions";
pub const SCHEDULE: &str = "Schedule";
pub const AUTOMATIC: &str = "Turn on automatically";
pub const AUTOMATIC_NOTE: &str = "Set up a schedule to enable this notification profile automatically.";
/// The same place on one of Signal's, where none can be set up.
pub const NO_SCHEDULE: &str = "It has no schedule.";
pub const START: &str = "Start";
pub const END: &str = "End";
pub const DELETE: &str = "Delete profile";
pub const SEARCH: &str = "Search";
pub const NO_RESULTS: &str = "No results found";
pub use super::WHILE_ON;
/// What a chat we don't know is called: a group from Signal's list that
/// hasn't come here yet, a server we've left.
pub const UNKNOWN: &str = "Not on this device";

/// To pick from: the roles'.
pub const COLORS: [u32; 9] = crate::manifest::ROLE_COLORS;
/// Signal's suggestions, with its emoji.
pub const SUGGESTED: [(&str, &str); 5] = [("💪", "Work"), ("😴", "Sleep"), ("🚗", "Driving"), ("😊", "Downtime"), ("💡", "Focus")];
/// For one without an emoji, as Signal draws it.
pub const MOON: &str = "🌙";

const SHORT_DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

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
            None => "On".into(),
            // The next such time: no need to say which day.
            Some(u) if u.saturating_sub(self.now) < 86_400_000 => format!("On until {}", time_of_day(self.here(u), self.clock24)),
            Some(u) => format!("On until {}", when_label(self.here(u), self.here(self.now), self.clock24)),
        }
    }

    /// "9:00 AM", for minutes into the day.
    fn minute(&self, m: u32) -> String {
        time_of_day(Local::new(u64::from(m) * 60_000, 0), self.clock24)
    }

    /// "Weekdays, 9:00 AM to 5:00 PM".
    pub fn schedule(&self, s: &Schedule) -> String {
        format!("{}, {} to {}{}", days(s.days), self.minute(s.start), self.minute(s.end), if s.end <= s.start { " the next day" } else { "" })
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
        EVERY_DAY => "Every day".into(),
        WEEKDAYS => "Weekdays".into(),
        WEEKENDS => "Weekends".into(),
        0 => "No days".into(),
        _ => (0..7).filter(|i| d & (1 << i) != 0).map(|i| SHORT_DAYS[i]).collect::<Vec<_>>().join(", "),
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
        None => "Off".into(),
    };
    let turn = |how| Op::On { id: p.id.clone(), how };
    let until = r.until();
    let from = p.from_signal().then(|| FROM.to_string());
    Row {
        id: p.id.clone(),
        name: p.name.clone(),
        emoji: if p.emoji.is_empty() { MOON.into() } else { p.emoji.clone() },
        color: p.color,
        on: on.is_some(),
        spoken: [Some(p.name.clone()), from.clone(), Some(line.clone())].into_iter().flatten().collect::<Vec<_>>().join(", "),
        line,
        from,
        toggle: if on.is_some() { Op::Off } else { turn(How::Open) },
        quick: vec![
            Press { label: "For 1 hour".into(), op: turn(How::Hour) },
            Press { label: format!("Until {}", time_of_day(r.here(until), r.clock24)), op: turn(How::Until { at: until }) },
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
        notes.push(OURS.to_string());
    }
    if signal.off {
        notes.push(SYNC_OFF.into());
    }
    List { title: TITLE.text().into(), intro: INTRO.into(), rows: all.iter().map(|p| row(p, active, r)).collect(), new: NEW.into(), view: VIEW.into(), notes }
}

pub fn sign(a: &Active, r: &Reading) -> Sign {
    let row = row(&a.profile, Some(a), r);
    Sign { spoken: format!("Notification profile {}, {}", row.name, row.line), id: row.id, name: row.name, emoji: row.emoji, color: row.color, line: row.line }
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
            place: place.unwrap_or_else(|| Place { name: UNKNOWN.into(), kind: if matches!(t, Target::Server(_)) { "server" } else { "group" }.into(), ..Default::default() }),
            on: true,
            op: can_edit.then(|| Op::Allow { id: id(), who: vec![t.clone()], on: false }),
        })
        .collect();
    let s = p.schedule;
    let schedule = |schedule| Op::Schedule { id: id(), schedule };
    Page {
        title: ONE.into(),
        row: row(p, active, r),
        note: (!can_edit).then(|| FROM_NOTE.into()),
        can_edit,
        allowed_title: ALLOWED.into(),
        nobody: if can_edit { NOBODY.into() } else { "Nobody".into() },
        allowed,
        add: ADD.into(),
        search: SEARCH.into(),
        no_results: NO_RESULTS.into(),
        exceptions: EXCEPTIONS.into(),
        calls: Switch { label: CALLS.into(), on: p.calls, op: Op::Calls { id: id(), on: !p.calls } },
        mentions: Switch { label: MENTIONS.into(), on: p.mentions, op: Op::Mentions { id: id(), on: !p.mentions } },
        times: Times {
            title: SCHEDULE.into(),
            note: if can_edit { AUTOMATIC_NOTE } else { NO_SCHEDULE }.into(),
            on: Switch { label: AUTOMATIC.into(), on: s.on, op: schedule(Schedule { on: !s.on, ..s }) },
            line: r.schedule(&s),
            days: (0..7)
                .map(|i| Day { label: SHORT_DAYS[i].into(), spoken: DAYS[i].into(), on: s.days & (1 << i) != 0, op: schedule(Schedule { days: s.days ^ (1 << i), ..s }) })
                .collect(),
            start: Time { label: START.into(), minute: s.start, text: r.minute(s.start) },
            end: Time { label: END.into(), minute: s.end, text: r.minute(s.end) },
            schedule: s,
        },
        edit: EDIT_TITLE.into(),
        delete: DELETE.into(),
        delete_confirm: Confirm { title: format!("Delete {}?", p.name), body: "Permanently delete this notification profile? It goes from all your sigcord devices.".into(), action: "Delete".into(), danger: true, reason: None },
    }
}

/// The box for a new one, or for changing `p`.
pub fn naming(p: Option<&Profile>) -> Naming {
    let color = p.map_or(COLORS[0], |p| p.color);
    Naming {
        title: if p.is_some() { EDIT_TITLE } else { NAME_TITLE }.into(),
        name_label: NAME.into(),
        name: p.map(|p| p.name.clone()).unwrap_or_default(),
        max_name: MAX_NAME,
        emoji_label: EMOJI.into(),
        emoji: p.map(|p| p.emoji.clone()).unwrap_or_default(),
        color_label: COLOR.into(),
        color,
        colors: std::iter::once(color).filter(|c| !COLORS.contains(c)).chain(COLORS).collect(),
        suggested: if p.is_some() { vec![] } else { SUGGESTED.iter().map(|(e, n)| Suggested { emoji: (*e).into(), name: (*n).into() }).collect() },
        save: if p.is_some() { SAVE } else { CREATE }.into(),
    }
}

#[cfg(test)]
#[path = "page_tests.rs"]
mod tests;
