//! A server event's form and its words, once for both apps (see
//! docs/design/shared-logic.md). Each app checked its own form and wrote
//! its own lines, and they drifted: the phone capped the name, description
//! and place at Discord's 100, 1000 and 100 and the computer didn't; the
//! phone let an event end the moment it starts; they offered different
//! channels and a new event started at different times; an ended event
//! said when on the computer only; "0 Events" on the phone was "Events" on
//! the computer.

use crate::when::{self, Local};
use crate::{lang, tr, tr_n};
use serde::{Deserialize, Serialize};

/// Discord's caps on an event's name, description and place.
pub const NAME_MAX: usize = 100;
pub const DESCRIPTION_MAX: usize = 1000;
pub const LOCATION_MAX: usize = 100;

/// What's wrong with an event's form, in the words both apps show under
/// it, or None if it may be saved. `channel` is the channel picked, if it's
/// in one; `location` the place typed, if not. Core's own create and edit
/// refuse what this refuses (`EventSpec`).
pub fn problem(name: &str, description: &str, start: u64, end: Option<u64>, channel: Option<&str>, location: &str) -> Option<String> {
    let len = |s: &str| s.trim().chars().count();
    if name.trim().is_empty() {
        return Some(tr!("Give the event a name.").into());
    }
    if len(name) > NAME_MAX {
        return Some(tr_n!(n = NAME_MAX, "Keep the name to 1 character.", "Keep the name to {n} characters.", in "of an event"));
    }
    if len(description) > DESCRIPTION_MAX {
        return Some(tr_n!(n = DESCRIPTION_MAX, "Keep the description to 1 character.", "Keep the description to {n} characters.", in "of an event"));
    }
    // Discord's rule: an end after the start, not at it.
    if end.is_some_and(|e| e <= start) {
        return Some(tr!("The event has to end after it starts.").into());
    }
    match channel {
        Some(c) if !c.is_empty() => None,
        _ if location.trim().is_empty() => Some(tr!("Say where it is: pick a channel, or type a place.", in "an event").into()),
        _ if len(location) > LOCATION_MAX => Some(tr_n!(n = LOCATION_MAX, "Keep the place to 1 character.", "Keep the place to {n} characters.", in "where an event is")),
        _ => None,
    }
}

/// When a new event starts: the next whole hour where it's being made.
pub fn default_start(now: Local) -> u64 {
    const HOUR: i64 = 3_600_000;
    let off = i64::from(now.offset) * 1000;
    let local = now.ms as i64 + off;
    ((local / HOUR + 1) * HOUR - off).max(0) as u64
}

/// An event's line on its card: "Happening now", "Ended · Today at
/// 9:00 PM", "Cancelled", or when it starts ("Tomorrow at 9:00 PM").
/// `status` is its view's.
pub fn status_line(status: &str, start: Local, end: Option<Local>, now: Local, clock24: bool) -> String {
    match status {
        "live" => tr!("Happening now", in "an event").into(),
        "cancelled" => tr!("Cancelled", in "an event").into(),
        "ended" => lang::facts([tr!("Ended", in "an event; when it did stands after it: Ended · Today at 9:00 PM").to_string(), when::when_label(end.unwrap_or(start), now, clock24)]),
        _ => when::when_label(start, now, clock24),
    }
}

/// The events row atop the channel list, and the events list's title.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct EventsSummary {
    /// Scheduled or happening now.
    pub upcoming: usize,
    /// One is happening now: the row's LIVE tag.
    pub live: bool,
    /// "Events", "1 Event", "3 Events".
    pub label: String,
}

/// From the events' statuses (their views', in any order).
pub fn summary(statuses: &[&str]) -> EventsSummary {
    let upcoming = statuses.iter().filter(|s| matches!(**s, "scheduled" | "live")).count();
    EventsSummary {
        upcoming,
        live: statuses.contains(&"live"),
        label: match upcoming {
            0 => tr!("Events", in "a button and the list it opens: a server's events").into(),
            n => tr_n!(n, "1 Event", "{n} Events", in "a button: how many events a server has coming up"),
        },
    }
}

/// A channel as a picker gets it from the channel tree (its view's fields).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelPick {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: String,
    /// We can't see it (role-gated).
    #[serde(default)]
    pub locked: bool,
    /// How a picker names it, in core's answers: "#general", but "Lounge"
    /// for a voice channel or a stage (`place::chat_name`). Both apps put
    /// "#" before every channel, a voice channel's too.
    #[serde(default)]
    pub label: String,
}

impl ChannelPick {
    /// With its picker's name.
    pub fn labeled(mut self) -> Self {
        self.label = crate::place::chat_name(&self.kind, &self.name);
        self
    }
}

/// The channels an event may be in: a server's channels we can see, not
/// a chat (Home's plain groups and 1:1 chats aren't the server's).
pub fn channels(all: &[ChannelPick]) -> Vec<ChannelPick> {
    all.iter().filter(|c| !c.locked && !matches!(c.kind.as_str(), "group" | "dm")).cloned().map(ChannelPick::labeled).collect()
}

/// The events list's line over its cards: how many are coming up.
pub fn upcoming_line(upcoming: usize) -> String {
    match upcoming {
        0 => tr!("Nothing coming up", in "a server's events").into(),
        n => tr_n!(n, "1 upcoming event", "{n} upcoming events"),
    }
}

/// An empty events list: its heading, and under it (`can_create`: we may
/// schedule one).
pub fn empty_text(can_create: bool) -> &'static str {
    if can_create {
        tr!("Schedule one for a watch party, a meeting or a game night.", in "under: No upcoming events")
    } else {
        tr!("When someone schedules one, it shows up here.", in "under: No upcoming events")
    }
}

/// How many are interested, or None for no one ("3 interested").
pub fn interested_line(n: u32) -> Option<String> {
    (n > 0).then(|| tr_n!(n, "{n} interested", in "how many members are, in an event"))
}

/// "Created by Ada".
pub fn created_by(name: &str) -> String {
    tr!("Created by {name}", in "an event")
}

/// A card's place: its channel (as `ChannelPick::label` names it) or the
/// place typed, and when it ends while it hasn't ("#general · until 11:00
/// PM"). Only the phone said when it ends.
pub fn place_line(place: &str, end: Option<Local>, over: bool, now: Local, clock24: bool) -> String {
    let until = end.filter(|_| !over).map(|e| tr!("until {when}", in "an event's end, after where it is: #general · until 11:00 PM", when = when::when_short(e, now, clock24)));
    lang::facts([place.trim().to_string(), until.unwrap_or_default()])
}

/// The events list's line and what it says empty, together (`sg_pure`'s
/// `event_list_lines`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ListLines {
    pub line: String,
    pub empty: &'static str,
}

pub fn list_lines(upcoming: usize, can_create: bool) -> ListLines {
    ListLines { line: upcoming_line(upcoming), empty: empty_text(can_create) }
}

/// A card's lines (`sg_pure`'s `event_card_lines`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CardLines {
    pub interested: Option<String>,
    pub created_by: String,
    pub place: String,
}

#[allow(clippy::too_many_arguments)]
pub fn card_lines(interested: u32, creator: &str, place: &str, end: Option<Local>, over: bool, now: Local, clock24: bool) -> CardLines {
    CardLines { interested: interested_line(interested), created_by: created_by(creator), place: place_line(place, end, over, now, clock24) }
}

/// The events list's, its cards' and the form's words, Discord's: the
/// phone wrote them in sentence case ("Create event", "Cancel event"), its
/// empty list and its card's "By Ada" its own way, and "Create an event"
/// over its form; the computer's card said only "Edit" and "Delete".
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub events: &'static str,
    pub create: &'static str,
    pub empty: &'static str,
    pub interested: &'static str,
    pub options: &'static str,
    pub edit: &'static str,
    pub cancel: &'static str,
    pub delete: &'static str,
    /// The banner on a live event's channel.
    pub live: &'static str,
    pub details: &'static str,
    /// The form's title and button when editing.
    pub edit_title: &'static str,
    pub save: &'static str,
    /// The form's fields, each with what its box says while empty.
    pub topic: &'static str,
    pub topic_hint: &'static str,
    pub description: &'static str,
    pub description_hint: &'static str,
    pub start: &'static str,
    pub end: &'static str,
    pub not_set: &'static str,
    pub clear: &'static str,
    #[serde(rename = "where")]
    pub where_: &'static str,
    pub in_channel: &'static str,
    pub elsewhere: &'static str,
    pub channel: &'static str,
    pub location: &'static str,
    pub location_hint: &'static str,
    pub note: &'static str,
}

pub fn words() -> Words {
    Words {
        events: tr!("Events", in "a button and the list it opens: a server's events"),
        create: tr!("Create Event", in "a button, and the form it opens"),
        empty: tr!("No upcoming events"),
        interested: tr!("Interested", in "a button: you are, in an event"),
        options: tr!("Event Options", in "a button: opens an event's menu"),
        edit: tr!("Edit Event", in "a menu's row, and the form it opens"),
        cancel: tr!("Cancel Event", in "a menu's row: it won't take place"),
        delete: tr!("Delete Event", in "a menu's row"),
        live: tr!("Happening now", in "an event"),
        details: tr!("Details", in "a button: an event's"),
        edit_title: tr!("Edit Event", in "a menu's row, and the form it opens"),
        save: tr!("Save Event", in "a button: what was changed about it"),
        topic: tr!("Event Topic", in "a box in an event's form: its name"),
        topic_hint: tr!("What's your event?", in "what the box for an event's name says while it's empty"),
        description: tr!("Description", in "a box in an event's form"),
        description_hint: tr!("Tell people a little more (optional)", in "what the box for an event's description says while it's empty"),
        start: tr!("Start Date and Time", in "in an event's form"),
        end: tr!("End Date and Time (Optional)", in "in an event's form"),
        not_set: tr!("Not set", in "when an event ends"),
        clear: tr!("Clear", in "a button: when an event ends, so it isn't set"),
        where_: tr!("Where", in "a heading in an event's form"),
        in_channel: tr!("In a Channel", in "where an event is: one of the server's"),
        elsewhere: tr!("Somewhere Else", in "where an event is: in no channel"),
        channel: tr!("Channel", in "a heading in an event's form: the channel it's in"),
        location: tr!("Location", in "a box in an event's form: where it is"),
        location_hint: tr!("Where is it? A place, a link…", in "what the box for where an event is says while it's empty"),
        note: tr!("Times are your local time. Members who mark it Interested get a notification when it starts.", in "under an event's form"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_forms_problems() {
        let ok = |n, s, e, c, l| problem(n, "", s, e, c, l);
        assert_eq!(ok("Movie night", 10, Some(20), Some("c1"), ""), None);
        assert_eq!(ok("Picnic", 10, None, None, "The park"), None);
        assert_eq!(ok("  ", 10, None, Some("c1"), "").as_deref(), Some("Give the event a name."));
        let (long, max) = ("x".repeat(101), "x".repeat(100));
        assert_eq!(ok(&long, 10, None, Some("c1"), "").as_deref(), Some("Keep the name to 100 characters."));
        assert_eq!(ok(&max, 10, None, Some("c1"), ""), None, "100 is allowed");
        assert_eq!(ok("A", 10, Some(10), Some("c1"), "").as_deref(), Some("The event has to end after it starts."), "not at the start");
        assert_eq!(ok("A", 10, Some(5), Some("c1"), "").as_deref(), Some("The event has to end after it starts."));
        assert_eq!(ok("A", 10, None, None, " ").as_deref(), Some("Say where it is: pick a channel, or type a place."));
        assert_eq!(ok("A", 10, None, Some(""), "").as_deref(), Some("Say where it is: pick a channel, or type a place."));
        let far = "p".repeat(101);
        assert_eq!(ok("A", 10, None, None, &far).as_deref(), Some("Keep the place to 100 characters."));
        assert_eq!(problem("A", &"d".repeat(1001), 10, None, Some("c"), "").as_deref(), Some("Keep the description to 1000 characters."));
    }

    #[test]
    fn a_new_event_starts_on_the_next_whole_hour_here() {
        // 14:20 UTC: 15:00 UTC; in India (+5:30) 19:50 there: 20:00 there.
        let at = 1_766_000_000_000 - 1_766_000_000_000 % 3_600_000 + 20 * 60_000;
        assert_eq!(default_start(Local::new(at, 0)), at - 20 * 60_000 + 3_600_000);
        let india = default_start(Local::new(at, 19_800));
        assert_eq!((india + 19_800_000) % 3_600_000, 0, "a whole hour there");
        assert!(india > at && india - at <= 3_600_000);
    }

    #[test]
    fn status_and_summary() {
        let (now, start) = (Local::new(1_766_000_000_000, 0), Local::new(1_766_000_000_000 + 3_600_000, 0));
        assert_eq!(status_line("live", start, None, now, false), "Happening now");
        assert_eq!(status_line("cancelled", start, None, now, false), "Cancelled");
        assert!(status_line("ended", start, None, now, false).starts_with("Ended · Today at "));
        assert_eq!(status_line("scheduled", start, None, now, true), when::when_label(start, now, true));
        assert_eq!(summary(&[]), EventsSummary { upcoming: 0, live: false, label: "Events".into() });
        assert_eq!(summary(&["ended", "scheduled"]).label, "1 Event");
        let s = summary(&["live", "scheduled", "cancelled"]);
        assert_eq!((s.upcoming, s.live, s.label.as_str()), (2, true, "2 Events"));
    }

    #[test]
    fn channels_for_an_event() {
        let c = |id: &str, kind: &str, locked| ChannelPick { id: id.into(), name: id.into(), kind: kind.into(), locked, ..Default::default() };
        let all = [c("a", "text", false), c("b", "voice", false), c("c", "text", true), c("d", "group", false), c("e", "dm", false), c("f", "forum", false), c("g", "stage", false)];
        let picked: Vec<_> = channels(&all).into_iter().map(|c| (c.id, c.label)).collect();
        let want = [("a", "#a"), ("b", "b"), ("f", "#f"), ("g", "g")].map(|(i, l)| (i.to_string(), l.to_string()));
        assert_eq!(picked, want, "no \"#\" before a voice channel or a stage");
    }

    #[test]
    fn the_lists_and_cards_words() {
        assert_eq!((upcoming_line(0), upcoming_line(1), upcoming_line(3)), ("Nothing coming up".into(), "1 upcoming event".into(), "3 upcoming events".into()));
        assert_eq!(interested_line(0), None);
        assert_eq!(interested_line(2).as_deref(), Some("2 interested"));
        assert_eq!(created_by("Ada"), "Created by Ada");
        let day = 20_000 * 86_400_000;
        let now = Local::new(day + 15 * 3_600_000, 0);
        let end = Local::new(day + 23 * 3_600_000, 0);
        assert_eq!(place_line("#general", Some(end), false, now, false), "#general · until 11:00 PM");
        assert_eq!(place_line("#general", Some(end), true, now, false), "#general", "not once it's over");
        assert_eq!(place_line("", Some(end), false, now, true), "until 23:00");
        assert_eq!(place_line(" ", None, false, now, true), "");
        let w = words();
        assert_eq!((w.create, w.cancel, w.save), ("Create Event", "Cancel Event", "Save Event"));
    }
}
