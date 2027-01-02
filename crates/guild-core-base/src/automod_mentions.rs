//! AutoMod's mention limit, once for both apps (see DESIGN.md, Shared
//! logic): its range, where it starts, and its words. Each app had its
//! own: "Block mention spam … more than N mentions" on the computer,
//! "Limit mentions per message … At most N people and roles" on the
//! phone, the same rule ([`crate::manifest::Manifest`] flags more than N)
//! said two ways (and the computer added a third line). Discord's rule
//! is "Block Mention Spam", up to 50; its words.

use serde::{Deserialize, Serialize};

/// The fewest mentions the limit allows.
pub const MIN: u32 = 1;
/// Discord's most; core refuses more.
pub const MAX: u32 = 50;
/// Where the limit starts when it's turned on.
pub const START: u32 = 5;

/// The limit's row in AutoMod's settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MentionLimit {
    pub title: String,
    /// What it does now: "Off", or what it flags.
    pub summary: String,
    pub min: u32,
    pub max: u32,
    /// The limit shown: the one set, or where it starts.
    pub value: u32,
}

/// The row for the limit `limit` (None: off).
pub fn mention_limit(limit: Option<u32>) -> MentionLimit {
    let summary = match limit {
        None => crate::tr!("Off", in "AutoMod's limit on mentions").into(),
        Some(n) => crate::tr_n!(
            n,
            "Blocks messages with more than 1 mention of people and roles. @everyone and @here count as one.",
            "Blocks messages with more than {n} mentions of people and roles. @everyone and @here count as one."
        ),
    };
    MentionLimit { title: crate::tr!("Block mention spam", in "a setting of AutoMod's").into(), summary, min: MIN, max: MAX, value: clamp(limit.unwrap_or(START) as i64) }
}

/// A limit stepped or slid to `n`, kept in range.
pub fn clamp(n: i64) -> u32 {
    n.clamp(MIN as i64, MAX as i64) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_range() {
        let off = mention_limit(None);
        assert_eq!((off.title.as_str(), off.summary.as_str(), off.value, off.min, off.max), ("Block mention spam", "Off", 5, 1, 50));
        assert_eq!(mention_limit(Some(1)).summary, "Blocks messages with more than 1 mention of people and roles. @everyone and @here count as one.");
        assert_eq!(mention_limit(Some(12)).value, 12);
        assert_eq!(mention_limit(Some(99)).value, 50);
        assert_eq!((clamp(0), clamp(-3), clamp(7), clamp(51)), (1, 1, 7, 50));
    }
}
