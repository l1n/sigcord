//! Signal's chat limits: "Keep messages" for so long, and a chat's length
//! limit (docs/design/storage-and-downloads.md, Chat limits). Both off
//! until chosen, for every chat here, on this device only. The engine does
//! it (`engine/data_settings.rs`).

use crate::admin_view::Confirm;
use serde::{Deserialize, Serialize};

const DAY: u64 = 86_400_000;

/// Signal's choices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Keep {
    #[default]
    Forever,
    Year,
    SixMonths,
    Month,
}

impl Keep {
    pub const ALL: [Keep; 4] = [Keep::Forever, Keep::Year, Keep::SixMonths, Keep::Month];

    pub fn label(self) -> &'static str {
        match self {
            Keep::Forever => "Forever",
            Keep::Year => "1 year",
            Keep::SixMonths => "6 months",
            Keep::Month => "30 days",
        }
    }

    /// How long, in ms, as Signal counts it.
    pub fn ms(self) -> Option<u64> {
        match self {
            Keep::Forever => None,
            Keep::Year => Some(365 * DAY),
            Keep::SixMonths => Some(183 * DAY),
            Keep::Month => Some(30 * DAY),
        }
    }
}

/// A chat's length limit: Signal's choices; none, no limit.
pub const LENGTHS: [Option<u32>; 5] = [None, Some(5000), Some(1000), Some(500), Some(100)];

pub fn length_label(n: Option<u32>) -> String {
    n.map_or_else(|| "None".into(), |n| format!("{} messages", grouped(n)))
}

/// "5,000".
fn grouped(n: u32) -> String {
    match n {
        0..1000 => n.to_string(),
        n => format!("{},{:03}", grouped(n / 1000), n % 1000),
    }
}

/// What's chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    #[serde(default)]
    pub keep: Keep,
    #[serde(default)]
    pub length: Option<u32>,
}

impl Limits {
    pub fn any(&self) -> bool {
        self.keep != Keep::Forever || self.length.is_some()
    }

    /// Whether `next` deletes more than this does: then it's asked first.
    pub fn stricter(&self, next: &Limits) -> bool {
        next.keep > self.keep || next.length.is_some_and(|n| self.length.is_none_or(|had| n < had))
    }
}

pub const TITLE: &str = "Chat limits";
pub const KEEP: &str = "Keep messages";
pub const KEEP_NOTE: &str = "Messages older than the selected time will be permanently deleted from this device, with their files.";
pub const LENGTH: &str = "Chat length limit";
pub const LENGTH_NOTE: &str = "Messages exceeding the selected length will be permanently deleted from this device, with their files.";
const HERE: &str = "This device only: your other devices and everyone else in the chats keep theirs. It can't be undone.";

/// The question before `next` takes `now`'s place, if it deletes more.
pub fn confirm(now: &Limits, next: &Limits) -> Option<Confirm> {
    if !now.stricter(next) {
        return None;
    }
    let mut what = vec![];
    if next.keep > now.keep {
        what.push(format!("All messages and their files older than {} will be deleted, in every chat, from now on.", next.keep.label()));
    }
    if let Some(n) = next.length.filter(|n| now.length.is_none_or(|had| *n < had)) {
        what.push(format!("Every chat will be cut to its {} most recent messages, from now on. The files of the rest go too.", grouped(n)));
    }
    Some(Confirm { title: "Delete older messages?".into(), body: format!("{} {HERE}", what.join(" ")), action: "Delete".into(), danger: true, reason: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asked_only_when_more_goes() {
        let l = |keep, length| Limits { keep, length };
        let none = Limits::default();
        assert!(!none.any());
        assert_eq!(confirm(&none, &none), None);
        let year = confirm(&none, &l(Keep::Year, None)).unwrap();
        assert!(year.danger && year.body.starts_with("All messages and their files older than 1 year") && year.body.contains("This device only"), "{}", year.body);
        assert_eq!(confirm(&l(Keep::Month, None), &l(Keep::Year, None)), None, "longer than now");
        assert_eq!(confirm(&l(Keep::Month, Some(500)), &l(Keep::Forever, None)), None);
        assert!(confirm(&l(Keep::Forever, Some(5000)), &l(Keep::Forever, Some(1000))).unwrap().body.contains("1,000 most recent"));
        assert_eq!(confirm(&l(Keep::Forever, Some(500)), &l(Keep::Forever, Some(5000))), None);
        // One stricter, the other not: only what's new is said.
        let q = confirm(&l(Keep::Month, None), &l(Keep::Forever, Some(100))).unwrap();
        assert!(!q.body.contains("older than") && q.body.contains("100 most recent"));
    }

    #[test]
    fn signals_choices() {
        assert_eq!(Keep::ALL.map(Keep::label), ["Forever", "1 year", "6 months", "30 days"]);
        assert_eq!(LENGTHS.map(length_label), ["None", "5,000 messages", "1,000 messages", "500 messages", "100 messages"]);
        assert_eq!(serde_json::to_value(Limits { keep: Keep::SixMonths, length: Some(100) }).unwrap(), serde_json::json!({"keep": "six_months", "length": 100}));
        assert_eq!(serde_json::from_str::<Limits>("{}").unwrap(), Limits::default());
    }
}
