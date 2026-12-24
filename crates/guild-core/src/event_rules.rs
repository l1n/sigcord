//! A server event's form and its words, once for both apps (see
//! docs/design/shared-logic.md). Each app checked its own form and wrote
//! its own lines, and they drifted: the phone capped the name, description
//! and place at Discord's 100, 1000 and 100 and the computer didn't; the
//! phone let an event end the moment it starts; they offered different
//! channels and a new event started at different times; an ended event
//! said when on the computer only; "0 Events" on the phone was "Events" on
//! the computer.

use crate::when::{self, Local};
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
        return Some("Give the event a name.".into());
    }
    if len(name) > NAME_MAX {
        return Some(format!("Keep the name to {NAME_MAX} characters."));
    }
    if len(description) > DESCRIPTION_MAX {
        return Some(format!("Keep the description to {DESCRIPTION_MAX} characters."));
    }
    // Discord's rule: an end after the start, not at it.
    if end.is_some_and(|e| e <= start) {
        return Some("The event has to end after it starts.".into());
    }
    match channel {
        Some(c) if !c.is_empty() => None,
        _ if location.trim().is_empty() => Some("Say where it is: pick a channel, or type a place.".into()),
        _ if len(location) > LOCATION_MAX => Some(format!("Keep the place to {LOCATION_MAX} characters.")),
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
        "live" => "Happening now".into(),
        "cancelled" => "Cancelled".into(),
        "ended" => format!("Ended · {}", when::when_label(end.unwrap_or(start), now, clock24)),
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
            0 => "Events".into(),
            1 => "1 Event".into(),
            n => format!("{n} Events"),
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
        0 => "Nothing coming up".into(),
        1 => "1 upcoming event".into(),
        n => format!("{n} upcoming events"),
    }
}

/// An empty events list: its heading, and under it (`can_create`: we may
/// schedule one).
pub fn empty_text(can_create: bool) -> &'static str {
    if can_create {
        "Schedule one for a watch party, a meeting or a game night."
    } else {
        "When someone schedules one, it shows up here."
    }
}

/// How many are interested, or None for no one ("3 interested").
pub fn interested_line(n: u32) -> Option<String> {
    (n > 0).then(|| format!("{n} interested"))
}

/// "Created by Ada".
pub fn created_by(name: &str) -> String {
    format!("Created by {name}")
}

/// A card's place: its channel (as `ChannelPick::label` names it) or the
/// place typed, and when it ends while it hasn't ("#general · until 11:00
/// PM"). Only the phone said when it ends.
pub fn place_line(place: &str, end: Option<Local>, over: bool, now: Local, clock24: bool) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !place.trim().is_empty() {
        parts.push(place.trim().to_string());
    }
    if let Some(e) = end.filter(|_| !over) {
        parts.push(format!("until {}", when::when_short(e, now, clock24)));
    }
    parts.join(" · ")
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
        events: "Events",
        create: "Create Event",
        empty: "No upcoming events",
        interested: "Interested",
        options: "Event Options",
        edit: "Edit Event",
        cancel: "Cancel Event",
        delete: "Delete Event",
        live: "Happening now",
        details: "Details",
        edit_title: "Edit Event",
        save: "Save Event",
        topic: "Event Topic",
        topic_hint: "What's your event?",
        description: "Description",
        description_hint: "Tell people a little more (optional)",
        start: "Start Date and Time",
        end: "End Date and Time (Optional)",
        not_set: "Not set",
        clear: "Clear",
        where_: "Where",
        in_channel: "In a Channel",
        elsewhere: "Somewhere Else",
        channel: "Channel",
        location: "Location",
        location_hint: "Where is it? A place, a link…",
        note: "Times are your local time. Members who mark it Interested get a notification when it starts.",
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
