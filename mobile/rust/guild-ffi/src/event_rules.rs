//! A server event's form and words (`guild_core::event_rules`), for the
//! phone: pure, answered through `sg_pure` as pure.rs's are, in their own
//! door as choices.rs's are.
//!
//! ```text
//! event_limits                       → {name, description, location} (Discord's caps)
//! event_problem {name, description, start, end?, channel?, location} → why it can't be saved, or null
//! event_default_start {now}          → ms: the next whole hour where it's made
//! event_status_line {status, start, end?, now, clock24} → "Happening now", "Ended · …", when it starts
//!   (start, end, now: {ms, offset}, as guild_core::when has them)
//! events_summary {statuses}          → {upcoming, live, label}
//! event_channels {channels}          → [{id, name, kind, locked}] (those an event may be in)
//! event_words                        → {events, create, empty, interested, edit, cancel, delete, …}
//! event_list_lines {upcoming, can_create} → {line: "2 upcoming events", empty}
//! event_card_lines {interested, creator, place, end?, over, now, clock24}
//!                                    → {interested: "3 interested" or null, created_by, place}
//!   (place: the channel's label or the place typed; end, now: {ms, offset})
//! ```

use crate::refusal::bad_request;
use guild_core::event_rules as e;
use guild_core::when::Local;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    EventLimits,
    EventProblem {
        name: String,
        #[serde(default)]
        description: String,
        start: u64,
        #[serde(default)]
        end: Option<u64>,
        #[serde(default)]
        channel: Option<String>,
        #[serde(default)]
        location: String,
    },
    EventDefaultStart {
        now: Local,
    },
    EventStatusLine {
        status: String,
        start: Local,
        #[serde(default)]
        end: Option<Local>,
        now: Local,
        #[serde(default)]
        clock24: bool,
    },
    EventsSummary {
        statuses: Vec<String>,
    },
    EventChannels {
        channels: Vec<e::ChannelPick>,
    },
    EventWords,
    EventListLines {
        upcoming: usize,
        #[serde(default)]
        can_create: bool,
    },
    EventCardLines {
        #[serde(default)]
        interested: u32,
        creator: String,
        #[serde(default)]
        place: String,
        #[serde(default)]
        end: Option<Local>,
        #[serde(default)]
        over: bool,
        now: Local,
        #[serde(default)]
        clock24: bool,
    },
    #[serde(other)]
    Other,
}

/// The methods answered here.
pub(crate) const METHODS: [&str; 9] = [
    "event_limits",
    "event_problem",
    "event_default_start",
    "event_status_line",
    "events_summary",
    "event_channels",
    "event_words",
    "event_list_lines",
    "event_card_lines",
];

/// One of ours, answered; None for every other method.
pub(crate) fn route(request: &str) -> Option<String> {
    if !METHODS.iter().any(|m| request.contains(m)) {
        return None;
    }
    let out: Value = match serde_json::from_str::<Req>(request) {
        Ok(Req::EventLimits) => json!({"ok": {"name": e::NAME_MAX, "description": e::DESCRIPTION_MAX, "location": e::LOCATION_MAX}}),
        Ok(Req::EventProblem { name, description, start, end, channel, location }) => {
            json!({"ok": e::problem(&name, &description, start, end, channel.as_deref(), &location)})
        }
        Ok(Req::EventDefaultStart { now }) => json!({"ok": e::default_start(now)}),
        Ok(Req::EventStatusLine { status, start, end, now, clock24 }) => json!({"ok": e::status_line(&status, start, end, now, clock24)}),
        Ok(Req::EventsSummary { statuses }) => json!({"ok": e::summary(&statuses.iter().map(String::as_str).collect::<Vec<_>>())}),
        Ok(Req::EventChannels { channels }) => json!({"ok": e::channels(&channels)}),
        Ok(Req::EventWords) => json!({"ok": e::words()}),
        Ok(Req::EventListLines { upcoming, can_create }) => json!({"ok": e::list_lines(upcoming, can_create)}),
        Ok(Req::EventCardLines { interested, creator, place, end, over, now, clock24 }) => {
            json!({"ok": e::card_lines(interested, &creator, &place, end, over, now, clock24)})
        }
        Ok(Req::Other) => return None,
        Err(err) => {
            let head: Value = serde_json::from_str(request).ok()?;
            if !METHODS.contains(&head.get("method")?.as_str()?) {
                return None;
            }
            json!({"err": bad_request(err).to_string()})
        }
    };
    Some(out.to_string())
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    fn ask(req: Value) -> Value {
        serde_json::from_str(&crate::pure::pure(&req.to_string())).unwrap()
    }

    #[test]
    fn through_the_pure_door() {
        assert_eq!(ask(json!({"method": "event_limits"}))["ok"], json!({"name": 100, "description": 1000, "location": 100}));
        assert_eq!(ask(json!({"method": "event_problem", "name": "A", "start": 10, "end": 10, "channel": "c"}))["ok"], "The event has to end after it starts.");
        assert_eq!(ask(json!({"method": "event_problem", "name": "A", "start": 10, "location": "Roof"}))["ok"], Value::Null);
        assert_eq!(ask(json!({"method": "event_default_start", "now": {"ms": 3_600_001, "offset": 0}}))["ok"], 7_200_000);
        assert_eq!(ask(json!({"method": "events_summary", "statuses": ["live"]}))["ok"], json!({"upcoming": 1, "live": true, "label": "1 Event"}));
        let ch = ask(json!({"method": "event_channels", "channels": [{"id": "a", "name": "a", "kind": "dm"}, {"id": "b", "name": "b", "kind": "text"}]}));
        assert_eq!(ch["ok"][0]["id"], "b");
        assert!(ask(json!({"method": "event_status_line", "status": "live"}))["err"].as_str().unwrap().starts_with("bad request"));
        assert!(super::route(r#"{"method":"events"}"#).is_none(), "sg_call's");
        assert_eq!(ask(json!({"method": "event_words"}))["ok"]["create"], "Create Event");
        assert_eq!(ask(json!({"method": "event_list_lines", "upcoming": 0}))["ok"]["line"], "Nothing coming up");
        let card = ask(json!({"method": "event_card_lines", "interested": 0, "creator": "Ada", "place": "#general", "now": {"ms": 0, "offset": 0}}));
        assert_eq!(card["ok"], json!({"interested": null, "created_by": "Created by Ada", "place": "#general"}));
    }
}
