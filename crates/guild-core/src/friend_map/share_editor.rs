//! What we share with one friend, as both apps' editors offer it (see
//! DESIGN.md, Shared logic): the modes and what each means, how long, and
//! the extras each mode allows. Each app had its own copy, and they
//! drifted: the computer said "as exactly as your device knows", the
//! phone "your phone"; which "how long" was chosen differed for a share
//! ending after an hour but before midnight (none on the computer, "Until
//! tomorrow" on the phone). Now one rule: an hour or less left is "1
//! hour", more is "Until tomorrow", none is "Always".

use crate::when::Local;
use serde::{Deserialize, Serialize};

/// The modes, in the editor's order ("off" first).
const MODES: [&str; 5] = ["off", "precise", "approximate", "frozen", "ghost"];

const HOUR_MS: u64 = 3_600_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModeChoice {
    /// "off", "precise", "approximate", "frozen" or "ghost".
    pub mode: String,
    pub label: String,
    pub chosen: bool,
    /// Frozen needs to know where we are.
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HowLong {
    pub label: String,
    /// The share's end if this is picked (ms); None: always.
    pub until: Option<u64>,
    pub chosen: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Toggle {
    pub label: String,
    pub enabled: bool,
}

/// The editor for a share in `mode` ending at `until`, at `now`;
/// `located`: whether we know where we are (for Frozen).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareEditor {
    pub title: String,
    pub modes: Vec<ModeChoice>,
    /// What the chosen mode shows them.
    pub explain: String,
    /// How long: empty when off.
    pub how_long: Vec<HowLong>,
    pub place_names: Toggle,
    pub weather: Toggle,
    /// What Save does with the mode chosen.
    pub save: String,
    /// Off, at once.
    pub stop: String,
    /// Said to someone who leaves with a choice not saved.
    pub unsaved: String,
}

impl ShareEditor {
    /// The same, saying whom it's for.
    pub fn named(mut self, name: &str) -> ShareEditor {
        let mode = self.modes.iter().find(|m| m.chosen).map_or("off", |m| m.mode.as_str());
        self.save = save(mode, Some(name));
        self.title = format!("Sharing with {name}");
        self.unsaved = format!("Nothing changed for {name}");
        self
    }
}

fn save(mode: &str, name: Option<&str>) -> String {
    let (what, joined) = match mode {
        "precise" => ("Share precisely", "with"),
        "approximate" => ("Share roughly", "with"),
        "frozen" => ("Stay at this spot", "for"),
        "ghost" => ("Be a ghost", "to"),
        _ => ("Stop sharing", "with"),
    };
    name.map_or(what.into(), |n| format!("{what} {joined} {n}"))
}

/// What a mode shows them.
pub fn explain(mode: &str) -> &'static str {
    match mode {
        "precise" => "Where you are, as exactly as your device knows.",
        "approximate" => "A spot on a grid about 3 km across: never closer, and never the moment you cross into a new square.",
        "frozen" => "Where you were when you chose this, until you change it.",
        "ghost" => "That you're on the map, but not where.",
        _ => "They see nothing.",
    }
}

/// The editor's how-long choices end "Until tomorrow" at local midnight
/// tonight. `probes`: [`crate::when::midnight_probes`]' moments with their
/// offsets, so a night the clocks change ends at the real midnight (it was
/// taken at today's offset, an hour off).
pub fn editor(mode: &str, until: Option<u64>, now: Local, located: bool, probes: &[Local]) -> ShareEditor {
    let mode = if MODES.contains(&mode) { mode } else { "off" };
    let modes = MODES
        .iter()
        .map(|&m| ModeChoice { mode: m.into(), label: super::words::mode_name(m).into(), chosen: m == mode, enabled: m != "frozen" || located })
        .collect();
    let how_long = if mode == "off" {
        vec![]
    } else {
        let hour = until.is_some_and(|u| u.saturating_sub(now.ms) <= HOUR_MS);
        vec![
            HowLong { label: "1 hour".into(), until: Some(now.ms + HOUR_MS), chosen: hour },
            HowLong { label: "Until tomorrow".into(), until: Some(crate::when::next_midnight(now, probes)), chosen: until.is_some() && !hour },
            HowLong { label: "Always".into(), until: None, chosen: until.is_none() },
        ]
    };
    ShareEditor {
        title: "Sharing your location".into(),
        modes,
        explain: explain(mode).into(),
        how_long,
        // A place's name would say more than an approximate spot does.
        place_names: Toggle { label: "Show my place names (Home, Work…)".into(), enabled: mode == "precise" },
        // Frozen and Ghost send no live spot to look the weather up for.
        weather: Toggle { label: "Include my weather (from Open-Meteo)".into(), enabled: matches!(mode, "precise" | "approximate") },
        save: save(mode, None),
        stop: "Stop sharing".into(),
        unsaved: "Nothing changed".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86_400_000;

    #[test]
    fn modes_and_extras() {
        let now = Local::new(20_000 * DAY + 15 * HOUR_MS, 0);
        let off = editor("off", None, now, false, &[]);
        assert_eq!(off.modes.iter().map(|m| m.label.as_str()).collect::<Vec<_>>(), ["Off", "Precise", "Approximate", "Frozen", "Ghost"]);
        assert!(off.modes[0].chosen && !off.modes[3].enabled, "Frozen needs a fix");
        assert!(off.how_long.is_empty());
        assert_eq!(off.explain, "They see nothing.");
        let p = editor("precise", None, now, true, &[]);
        assert!(p.modes[3].enabled && p.place_names.enabled && p.weather.enabled);
        let a = editor("approximate", None, now, true, &[]);
        assert!(!a.place_names.enabled && a.weather.enabled);
        let g = editor("ghost", None, now, true, &[]);
        assert!(!g.place_names.enabled && !g.weather.enabled);
        assert_eq!(g.explain, "That you're on the map, but not where.");
        assert_eq!(editor("nonsense", None, now, true, &[]).explain, "They see nothing.");
    }

    #[test]
    fn says_what_saving_does() {
        let now = Local::new(20_000 * DAY, 0);
        let said = |mode| {
            let e = editor(mode, None, now, true, &[]);
            (e.save.clone(), e.named("Ada").save)
        };
        assert_eq!(said("precise"), ("Share precisely".into(), "Share precisely with Ada".into()));
        assert_eq!(said("approximate").1, "Share roughly with Ada");
        assert_eq!(said("frozen").1, "Stay at this spot for Ada");
        assert_eq!(said("ghost").1, "Be a ghost to Ada");
        assert_eq!(said("off"), ("Stop sharing".into(), "Stop sharing with Ada".into()));
        let e = editor("precise", None, now, true, &[]);
        assert_eq!((e.stop.as_str(), e.unsaved.as_str()), ("Stop sharing", "Nothing changed"));
        assert_eq!(e.named("Ada").unsaved, "Nothing changed for Ada");
    }

    #[test]
    fn how_long() {
        // 3 PM, two hours east of UTC.
        let now = Local::new(20_000 * DAY + 13 * HOUR_MS, 7200);
        let chosen = |until| editor("precise", until, now, true, &[]).how_long.iter().position(|h| h.chosen);
        assert_eq!(chosen(None), Some(2), "always");
        assert_eq!(chosen(Some(now.ms + 30 * 60_000)), Some(0), "an hour or less");
        assert_eq!(chosen(Some(now.ms + 3 * HOUR_MS)), Some(1), "more: until tomorrow");
        let e = editor("precise", None, now, true, &[]);
        assert_eq!(e.how_long[0].until, Some(now.ms + HOUR_MS));
        assert_eq!(e.how_long[1].until, Some(20_001 * DAY - 2 * HOUR_MS), "local midnight");
        assert_eq!(e.how_long[2].until, None);
    }

    /// "Until tomorrow" on the night Berlin's clocks go forward (01:00
    /// UTC), chosen at 00:30 CET: Monday 00:00 CEST, 22:00 UTC Sunday,
    /// not 23:00 as by today's offset.
    #[test]
    fn until_tomorrow_across_a_change() {
        let sunday = crate::when::days_from_civil(2026, 3, 29) as u64 * DAY;
        let change = sunday + HOUR_MS;
        let at = |ms: u64| Local::new(ms, if ms < change { 3600 } else { 7200 });
        let now = at(sunday - 30 * 60_000);
        let probes = crate::when::midnight_probes(now).map(at);
        let e = editor("precise", None, now, true, &probes);
        assert_eq!(e.how_long[1].until, Some(sunday + 22 * HOUR_MS));
        assert_eq!(editor("precise", None, now, true, &[]).how_long[1].until, Some(sunday + 23 * HOUR_MS), "without probes: today's offset");
    }
}
