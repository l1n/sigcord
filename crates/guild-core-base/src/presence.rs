//! Presence and custom status (Discord's), which Signal deliberately lacks.
//! Sharing presence is opt-in. A custom status is shared whenever one is
//! set. Both go to each server's control group when they change, and an
//! online state is renewed every 20 minutes and lapses after 30 without
//! renewal, so a closed app goes offline without saying so.

use crate::lang::Word;
use crate::{tr, word};
use serde::{Deserialize, Serialize};

pub const RENEW_MS: u64 = 20 * 60_000;
pub const LAPSE_MS: u64 = 30 * 60_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresenceState {
    /// The default choice: sharing shows you online.
    #[default]
    Online,
    Idle,
    /// Do not disturb.
    Dnd,
    Offline,
}

impl PresenceState {
    pub fn as_str(&self) -> &'static str {
        match self {
            PresenceState::Online => "online",
            PresenceState::Idle => "idle",
            PresenceState::Dnd => "dnd",
            PresenceState::Offline => "offline",
        }
    }
    pub fn parse(s: &str) -> Option<PresenceState> {
        Some(match s {
            "online" => PresenceState::Online,
            "idle" => PresenceState::Idle,
            "dnd" => PresenceState::Dnd,
            "offline" | "invisible" => PresenceState::Offline,
            _ => return None,
        })
    }
}

/// What one person shares, as sent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Presence {
    /// None: presence isn't shared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<PresenceState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emoji: Option<String>,
    /// The custom status clears itself then (ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<u64>,
    /// When it was sent (ms).
    pub at: u64,
}

impl Presence {
    /// The state as of `now`: online states lapse unrenewed.
    pub fn state_at(&self, now: u64) -> Option<PresenceState> {
        match self.state {
            Some(PresenceState::Offline) | None => self.state,
            Some(s) if now > self.at + LAPSE_MS => {
                let _ = s;
                Some(PresenceState::Offline)
            }
            s => s,
        }
    }

    /// The custom status as of `now` (text, emoji), unless it expired.
    pub fn status_at(&self, now: u64) -> Option<(Option<String>, Option<String>)> {
        if self.until.is_some_and(|u| now >= u) || (self.text.is_none() && self.emoji.is_none()) {
            return None;
        }
        Some((self.text.clone(), self.emoji.clone()))
    }
}

/// Our own choices, kept across restarts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MyPresence {
    #[serde(default)]
    pub share: bool,
    /// The state we chose (closing the app doesn't change it).
    #[serde(default)]
    pub state: PresenceState,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub emoji: Option<String>,
    #[serde(default)]
    pub until: Option<u64>,
    /// What we last sent, and when.
    #[serde(default)]
    pub sent: Option<Presence>,
}

impl MyPresence {
    /// What to send now (`offline`: the app is closing).
    pub fn event(&self, now: u64, offline: bool) -> Presence {
        let status = self.until.is_none_or(|u| now < u);
        Presence {
            state: self.share.then_some(if offline { PresenceState::Offline } else { self.state }),
            text: self.text.clone().filter(|_| status),
            emoji: self.emoji.clone().filter(|_| status),
            until: self.until.filter(|_| status),
            at: now,
        }
    }

    /// Do Not Disturb: core holds back our notifications (engine's
    /// `maybe_notify`). Only a state we share: with sharing off the picker
    /// is off too, so a Do Not Disturb left from before mustn't silence us.
    pub fn do_not_disturb(&self) -> bool {
        self.share && self.state == PresenceState::Dnd
    }

    /// Whether `next` needs sending: it differs from what we last sent, or
    /// an online state is due for renewal. Nothing shared and nothing sent
    /// before: nothing to say.
    pub fn due(&self, next: &Presence, now: u64) -> bool {
        let quiet = next.state.is_none() && next.text.is_none() && next.emoji.is_none();
        match &self.sent {
            None => !quiet,
            Some(s) => {
                let same = (s.state, &s.text, &s.emoji, s.until) == (next.state, &next.text, &next.emoji, next.until);
                !same || (matches!(next.state, Some(st) if st != PresenceState::Offline) && now >= s.at + RENEW_MS)
            }
        }
    }
}

/// The states we can choose, in the picker's order, with what each means
/// (Discord's words; Do Not Disturb holds back every app's notifications).
pub const CHOICES: [(PresenceState, Option<Word>); 4] = [
    (PresenceState::Online, None),
    (PresenceState::Idle, None),
    (PresenceState::Dnd, Some(word!("You won't get notifications.", in "what it is to choose: Do Not Disturb"))),
    (PresenceState::Offline, Some(word!("You'll show as offline, but can use everything.", in "what it is to choose: Invisible"))),
];

/// When a custom status clears, Discord's choices in its order; the
/// first is the default.
pub const CLEAR_AFTER: [Word; 5] = [
    word!("Today", in "when what you say of yourself is cleared: tonight at midnight"),
    word!("4 hours", in "how long what you say of yourself stays"),
    word!("1 hour", in "how long what you say of yourself stays"),
    word!("30 minutes", in "how long what you say of yourself stays"),
    word!("Don't clear", in "what you say of yourself: it stays until you change it"),
];

/// When choice `choice` of [`CLEAR_AFTER`] clears a status set at `now`
/// (ms); None: it doesn't. "Today" is local midnight tonight
/// ([`crate::when::next_midnight`], from `probes`: an hour off by
/// `now`'s offset on a night the clocks change).
pub fn clear_at(choice: usize, now: crate::when::Local, probes: &[crate::when::Local]) -> Option<u64> {
    const MIN: u64 = 60_000;
    match choice {
        0 => Some(crate::when::next_midnight(now, probes)),
        1 => Some(now.ms + 240 * MIN),
        2 => Some(now.ms + 60 * MIN),
        3 => Some(now.ms + 30 * MIN),
        _ => None,
    }
}

/// A custom status as one line: "🦉 on owl watch", "🦉", "on owl watch",
/// or None for none.
pub fn status_line(text: Option<&str>, emoji: Option<&str>) -> Option<String> {
    let parts: Vec<&str> = [emoji, text].into_iter().flatten().map(str::trim).filter(|s| !s.is_empty()).collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// One state in our status picker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateChoice {
    pub state: String,
    pub label: String,
    /// What it means, or "".
    pub hint: String,
}

/// Our own presence, as both apps show it: the user panel's line and dot,
/// the status picker and the custom status, with an expired status gone.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MyPresenceView {
    /// We share our state with our servers.
    pub share: bool,
    /// The state we chose ("online", "idle", "dnd", "offline"), shared or not.
    pub state: String,
    /// Its name for us: "Online", "Do Not Disturb", "Invisible".
    pub state_label: String,
    /// The dot on our avatar: what our servers see ("" when we don't share).
    pub dot: String,
    /// Our custom status, unless it ran out. It's sent whether or not we
    /// share our state, so it's shown and edited either way.
    pub text: Option<String>,
    pub emoji: Option<String>,
    /// When it clears (ms).
    pub until: Option<u64>,
    /// It as one line ("🦉 on owl watch").
    pub status_line: Option<String>,
    /// The line under our name: "Not connected", else the custom status,
    /// else our state when shared, else "Connected to Signal", or on the
    /// demo's made-up network [`DEMO_LINE`].
    pub line: String,
    /// Which of those it is, for its colour: "disconnected", "status",
    /// "state", "connected" or "demo".
    pub line_kind: String,
    /// Do Not Disturb holds back our notifications.
    pub dnd: bool,
    /// The picker's states.
    pub choices: Vec<StateChoice>,
    /// When a new custom status may clear ([`CLEAR_AFTER`]; the first is
    /// the default, `clear_at` gives the time).
    pub clear_after: Vec<String>,
}

/// The line under our name on the demo's made-up network, where
/// "Connected to Signal" isn't so. Short: the desktop gives it 136 px.
pub const DEMO_LINE: Word = word!("Demo: nothing sent", in "under your name, in the demo");

/// Our presence as of `now` (ms), `connected` to Signal or not, or on a
/// `made_up` network ([`crate::backend::Backend::made_up`]).
pub fn my_view(p: &MyPresence, now: u64, connected: bool, made_up: bool) -> MyPresenceView {
    let live = p.until.is_none_or(|u| now < u);
    let text = p.text.clone().filter(|_| live);
    let emoji = p.emoji.clone().filter(|_| live);
    let status_line = status_line(text.as_deref(), emoji.as_deref());
    let state = p.state.as_str();
    let state_label = crate::fmt::presence_label(state, true).to_string();
    let (line, line_kind) = if !connected {
        (tr!("Not connected", in "under your name: to Signal").to_string(), "disconnected")
    } else if let Some(s) = &status_line {
        (s.clone(), "status")
    } else if p.share {
        (state_label.clone(), "state")
    } else if made_up {
        (DEMO_LINE.text().to_string(), "demo")
    } else {
        (tr!("Connected to Signal", in "under your name").to_string(), "connected")
    };
    MyPresenceView {
        share: p.share,
        state: state.into(),
        state_label,
        dot: if p.share { state.into() } else { String::new() },
        until: p.until.filter(|_| live && status_line.is_some()),
        text,
        emoji,
        status_line,
        line,
        line_kind: line_kind.into(),
        dnd: p.do_not_disturb(),
        choices: CHOICES
            .iter()
            .map(|(s, hint)| StateChoice { state: s.as_str().into(), label: crate::fmt::presence_label(s.as_str(), true).into(), hint: hint.map(Word::text).unwrap_or_default().into() })
            .collect(),
        clear_after: CLEAR_AFTER.iter().map(|s| s.to_string()).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_own_line_and_dot() {
        let mut p = MyPresence::default();
        let v = my_view(&p, 0, true, false);
        assert_eq!((v.line.as_str(), v.line_kind.as_str(), v.dot.as_str(), v.dnd), ("Connected to Signal", "connected", "", false));
        assert_eq!(my_view(&p, 0, false, false).line, "Not connected");
        // A status shows, and is ours to edit, with sharing off: it's sent anyway.
        (p.text, p.emoji, p.until) = (Some("on owl watch".into()), Some("🦉".into()), Some(1000));
        let v = my_view(&p, 999, true, false);
        assert_eq!((v.line.as_str(), v.line_kind.as_str(), v.until), ("🦉 on owl watch", "status", Some(1000)));
        let v = my_view(&p, 1000, true, false);
        assert_eq!((v.text.as_deref(), v.status_line.as_deref(), v.until, v.line.as_str()), (None, None, None, "Connected to Signal"), "expired");
        p.until = None;
        p.share = true;
        p.state = PresenceState::Dnd;
        let v = my_view(&p, 5000, true, false);
        assert_eq!((v.dot.as_str(), v.dnd, v.state_label.as_str()), ("dnd", true, "Do Not Disturb"));
        p.text = None;
        p.emoji = None;
        p.state = PresenceState::Offline;
        let v = my_view(&p, 5000, true, false);
        assert_eq!((v.line.as_str(), v.line_kind.as_str(), v.dot.as_str()), ("Invisible", "state", "offline"));
        assert_eq!(v.choices.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["Online", "Idle", "Do Not Disturb", "Invisible"]);
        // Do Not Disturb left on when sharing went off: not in force.
        p.state = PresenceState::Dnd;
        p.share = false;
        assert!(!p.do_not_disturb() && !my_view(&p, 0, true, false).dnd);
    }

    #[test]
    fn the_demo_says_it_is_one() {
        let mut p = MyPresence::default();
        let v = my_view(&p, 0, true, true);
        assert_eq!((v.line.as_str(), v.line_kind.as_str(), v.dot.as_str()), (DEMO_LINE.text(), "demo", ""));
        // What we chose to show still shows, and so does being cut off.
        assert_eq!(my_view(&p, 0, false, true).line, "Not connected");
        p.share = true;
        assert_eq!(my_view(&p, 0, true, true).line, "Online");
    }

    #[test]
    fn clears_tonight_or_later() {
        use crate::when::Local;
        // 2026-12-20 22:00 in New York (UTC-5): midnight there is 05:00 UTC.
        let now = Local::new(1_797_822_000_000, -5 * 3600);
        assert_eq!(clear_at(0, now, &[]), Some(1_797_829_200_000));
        assert_eq!(clear_at(3, now, &[]), Some(now.ms + 30 * 60_000));
        assert_eq!(clear_at(4, now, &[]), None);
        // "Today" set at 00:30 on the night New York's clocks go forward
        // (2026-03-08 07:00 UTC): Monday 00:00 EDT, 04:00 UTC, not 05:00.
        let sunday = crate::when::days_from_civil(2026, 3, 8) as u64 * 86_400_000;
        let at = |ms: u64| Local::new(ms, if ms < sunday + 7 * 3_600_000 { -5 * 3600 } else { -4 * 3600 });
        let now = at(sunday + 5 * 3_600_000 + 1_800_000);
        assert_eq!(clear_at(0, now, &crate::when::midnight_probes(now).map(at)), Some(sunday + 28 * 3_600_000));
        assert_eq!(CLEAR_AFTER[4].text(), "Don't clear");
        assert_eq!(status_line(Some("  "), Some(" 🦉 ")).as_deref(), Some("🦉"));
        assert_eq!(status_line(None, None), None);
    }

    #[test]
    fn lapses_expiry_and_renewal() {
        let p = Presence { state: Some(PresenceState::Dnd), text: Some("Coding".into()), emoji: None, until: Some(100_000), at: 0 };
        assert_eq!(p.state_at(LAPSE_MS), Some(PresenceState::Dnd));
        assert_eq!(p.state_at(LAPSE_MS + 1), Some(PresenceState::Offline));
        assert_eq!(p.status_at(99_999), Some((Some("Coding".into()), None)));
        assert_eq!(p.status_at(100_000), None);

        let mut me = MyPresence::default();
        assert!(!me.due(&me.event(0, false), 0), "nothing shared, nothing to say");
        me.share = true;
        me.state = PresenceState::Online;
        let e = me.event(0, false);
        assert!(me.due(&e, 0));
        me.sent = Some(e);
        assert!(!me.due(&me.event(60_000, false), 60_000));
        assert!(me.due(&me.event(RENEW_MS, false), RENEW_MS), "renewed while online");
        assert!(me.due(&me.event(60_000, true), 60_000), "going offline is news");
        me.sent = Some(me.event(60_000, true));
        assert!(!me.due(&me.event(RENEW_MS * 3, true), RENEW_MS * 3), "offline isn't renewed");
        // Turning sharing off says so once.
        me.sent = Some(me.event(0, false));
        me.share = false;
        let off = me.event(1, false);
        assert!(off.state.is_none() && me.due(&off, 1));
    }
}
