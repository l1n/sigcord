//! The friend map on a person: Buzz and Share Location in their menu and on
//! their card (see `crate::person_menu`), and whom "Share with someone…"
//! offers. Which are offered, and their words, for both apps.
//!
//! Share Location only opens the map's share editor for them: nothing is
//! shared until a mode is chosen there, and with the map off, its own
//! turning-on step comes first.

use super::*;
use crate::lang::Word;
use crate::{tr, word};

pub use crate::app_words::BUZZ;

/// Which form ticks people ([`crate::Client::map_tick`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TickFor {
    Trip,
    Sticker,
    /// Our close friends (`gates`).
    Close,
}

/// Someone "Share with someone…" offers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Pick {
    pub aci: Aci,
    pub name: String,
    /// What tells them from someone of the same name: their number, or the
    /// groups we're both in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Under the name in the picker: that, and what we share with them
    /// already.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PickWords {
    /// The row that opens it, and its title.
    pub open: Word,
    /// Over whom we share with already, and what's there when it's no one.
    pub section: Word,
    pub nobody: Word,
    pub search: Word,
    /// A search that finds no one.
    pub empty: Word,
}

pub const PICK_WORDS: PickWords = PickWords {
    open: word!("Share with someone…", in "your location"),
    section: word!("You share with", in "a heading over who sees your location"),
    nobody: word!("No one yet.", in "under: You share with"),
    search: word!("Search people", in "in an empty search field"),
    empty: word!("No one by that name among your chats and Signal contacts."),
};

impl FriendMap {
    /// Whether a buzz to `who` would go: the map's on, and they're on it.
    pub fn can_buzz(&self, who: &Aci, now: u64) -> bool {
        // Whom we've heard from outlives the map being on.
        self.state.enabled && self.is_friend(who, now)
    }

    /// Share Location's words for `who`, whichever of our devices sends it.
    pub fn share_row(&self, who: &Aci, now: u64) -> String {
        match self.chosen_mode(who, now) {
            Some(m) => tr!("Sharing Location: {how}…", in "in a friend's menu: Sharing Location: Precise…", how = words::mode_name(m.as_str())),
            None => tr!("Share Location…", in "in somebody's menu").into(),
        }
    }

    /// What `who` gets from us now, for a list of people; None for nothing.
    pub fn share_line(&self, who: &Aci, now: u64) -> Option<String> {
        self.chosen_mode(who, now).map(|m| tr!("Sharing: {how}", in "what somebody gets of where you are: Sharing: Precise", how = words::mode_name(m.as_str())))
    }
}

/// Which of `names` could be taken for another of them: the same first
/// word, ignoring case ("Sam" and "Sam Lee").
pub fn alike(names: &[&str]) -> Vec<bool> {
    let first = |n: &str| n.split_whitespace().next().unwrap_or("").to_lowercase();
    let mut count: HashMap<String, usize> = HashMap::new();
    for n in names {
        *count.entry(first(n)).or_default() += 1;
    }
    names.iter().map(|n| count[&first(n)] > 1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: u64 = 1_700_000_000_000;

    #[test]
    fn names_that_could_be_mistaken() {
        assert_eq!(alike(&["Sam", "Ada", "sam Lee", "Samir"]), [true, false, true, false]);
        assert!(alike(&[]).is_empty());
    }

    #[test]
    fn the_rows_follow_the_map() {
        let (ada, bea) = (Aci("ada".into()), Aci("bea".into()));
        let mut m = FriendMap::new(MapState::default(), Timings::default());
        let precise = Share { mode: Some(ShareMode::Precise), until: Some(T0 + 60_000), ..Default::default() };
        // Off: no buzz, and sharing leads to turning it on.
        assert!(!m.can_buzz(&ada, T0));
        assert_eq!(m.share_row(&ada, T0), "Share Location…");
        m.set_enabled(true, T0);
        assert!(!m.can_buzz(&ada, T0), "not on the map yet");
        m.set_share(&ada, precise, T0).unwrap();
        assert!(m.can_buzz(&ada, T0) && !m.can_buzz(&bea, T0));
        assert_eq!(m.share_row(&ada, T0), "Sharing Location: Precise…");
        assert_eq!(m.share_line(&ada, T0).unwrap(), "Sharing: Precise");
        // Run out: as before.
        assert!(!m.can_buzz(&ada, T0 + 60_000));
        assert_eq!(m.share_row(&ada, T0 + 60_000), "Share Location…");
        // Another of our devices sends it: it still says so.
        m.set_share(&ada, Share { mode: Some(ShareMode::Ghost), ..Default::default() }, T0).unwrap();
        m.set_source(false, T0);
        assert_eq!(m.share_row(&ada, T0), "Sharing Location: Ghost…");
        m.set_enabled(false, T0);
        assert!(!m.can_buzz(&ada, T0));
        assert_eq!(m.share_row(&ada, T0), "Share Location…");
    }
}
