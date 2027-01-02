//! How wide what's beside a computer's chat is (docs/design/navigation.md,
//! The sidebar's width): what each can be made, what it gets where there
//! isn't room for all of it, and the words. The app draws it and keeps what
//! was picked. The phones have none: theirs are drawers.
//!
//! All in the window's own pixels, and whole ones.

use crate::tr;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pane {
    /// A server's channels, or Home's chats.
    Channels,
    Members,
    /// What a search found.
    Search,
    Thread,
}

impl Pane {
    pub const ALL: [Pane; 4] = [Pane::Channels, Pane::Members, Pane::Search, Pane::Thread];

    /// Everything in it still fits, and a name can be told from the next.
    pub const fn least(self) -> f32 {
        match self {
            Pane::Channels | Pane::Members => 200.,
            Pane::Search | Pane::Thread => 360.,
        }
    }

    /// Until another is picked, and after a double click.
    pub const fn usual(self) -> f32 {
        match self {
            Pane::Channels | Pane::Members => 240.,
            Pane::Search => 420.,
            Pane::Thread => 440.,
        }
    }

    /// Wide enough for the longest names, and messages to be read as in a chat.
    pub const fn most(self) -> f32 {
        match self {
            Pane::Channels | Pane::Members => 400.,
            Pane::Search | Pane::Thread => 800.,
        }
    }

    /// Its name in the kept file.
    // Not translated: names for the program.
    pub const fn key(self) -> &'static str {
        match self {
            Pane::Channels => "channels",
            Pane::Members => "members",
            Pane::Search => "search",
            Pane::Thread => "thread",
        }
    }

    /// What a screen reader calls its handle, before how wide it is.
    pub fn handle(self) -> &'static str {
        match self {
            Pane::Channels => tr!("Sidebar width"),
            Pane::Members => tr!("Member list width"),
            Pane::Search => tr!("Search results width"),
            Pane::Thread => tr!("Thread width"),
        }
    }

    fn held(self, width: f32) -> f32 {
        if width.is_finite() { width.round().clamp(self.least(), self.most()) } else { self.usual() }
    }
}

/// And after it: what the keys do there.
pub fn how() -> &'static str {
    tr!("Left and Right change it, Enter puts it back")
}

/// The widths picked, or the usual ones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picked([f32; 4]);

impl Default for Picked {
    fn default() -> Self {
        Picked(Pane::ALL.map(Pane::usual))
    }
}

impl Picked {
    pub fn of(&self, pane: Pane) -> f32 {
        self.0[pane as usize]
    }

    /// With `pane` as near to `width` as it can be.
    pub fn with(mut self, pane: Pane, width: f32) -> Self {
        self.0[pane as usize] = pane.held(width);
        self
    }

    /// What was kept, which another version (or a person) may have written.
    pub fn read(kept: &Value) -> Self {
        Pane::ALL.into_iter().filter_map(|p| Some((p, kept[p.key()].as_f64()?))).fold(Self::default(), |w, (p, width)| w.with(p, width as f32))
    }

    pub fn kept(&self) -> Value {
        Pane::ALL.into_iter().map(|p| (p.key().to_string(), Value::from(self.of(p) as u32))).collect::<serde_json::Map<_, _>>().into()
    }
}

/// What each of `wants` (its least, and what was picked) gets of `room`:
/// its least, then the first as much as it wants of what's over, then the
/// next. None where there isn't room for the least of each.
pub fn share<const N: usize>(room: f32, wants: [(f32, f32); N]) -> Option<[f32; N]> {
    let mut over = (room - wants.iter().map(|w| w.0).sum::<f32>()).floor();
    (over >= 0.).then(|| {
        wants.map(|(least, picked)| {
            let more = (picked - least).clamp(0., over);
            over -= more;
            least + more
        })
    })
}

/// A width being changed: what was drawn and what was picked as it began.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub pane: Pane,
    pub drawn: f32,
    pub picked: f32,
}

impl Change {
    /// What's picked with the handle at `to`, where `draws` says how wide a
    /// picked width is drawn: what's seen. Nothing seen to change, as in a
    /// window that holds it in, nothing is picked.
    pub fn to(&self, to: f32, draws: impl FnOnce(f32) -> f32) -> f32 {
        let now = draws(self.pane.held(to));
        if now == self.drawn { self.picked } else { now }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_width_stays_between_its_least_and_its_most() {
        for p in Pane::ALL {
            assert!(p.least() < p.usual() && p.usual() < p.most(), "{p:?}");
            let to = |w: f32| Picked::default().with(p, w).of(p);
            assert_eq!((to(0.), to(1e9), to(p.usual() + 3.4)), (p.least(), p.most(), p.usual() + 3.), "{p:?}");
            assert_eq!((to(f32::NAN), to(f32::INFINITY)), (p.usual(), p.usual()), "{p:?}");
            // And nothing else.
            for q in Pane::ALL.into_iter().filter(|q| *q != p) {
                assert_eq!(Picked::default().with(p, 1e9).of(q), q.usual());
            }
        }
    }

    #[test]
    fn whats_kept_is_read_back() {
        let w = Picked::default().with(Pane::Channels, 311.).with(Pane::Thread, 600.);
        assert_eq!(w.kept(), json!({ "channels": 311, "members": 240, "search": 420, "thread": 600 }));
        assert_eq!(Picked::read(&w.kept()), w);
        // By a version whose search results had one width.
        assert_eq!(Picked::read(&json!({ "channels": 311, "members": 240, "thread": 600 })), w);
        for (kept, channels) in [(json!({ "channels": 5 }), 200.), (json!({ "channels": 1e300 }), 240.), (json!({ "channels": "wide" }), 240.), (json!([1]), 240.), (json!(null), 240.), (json!({ "channels": 300.4, "more": 1 }), 300.)] {
            assert_eq!(Picked::read(&kept), Picked::default().with(Pane::Channels, channels), "{kept}");
        }
    }

    #[test]
    fn a_small_window_holds_them_in_the_side_first() {
        let wants = [(200., 300.), (360., 600.)];
        assert_eq!(share(2000., wants), Some([300., 600.]));
        assert_eq!(share(900., wants), Some([300., 600.]), "just room");
        assert_eq!(share(800., wants), Some([300., 500.]));
        assert_eq!(share(660., wants), Some([300., 360.]));
        assert_eq!(share(600.7, wants), Some([240., 360.]), "in whole pixels");
        assert_eq!(share(560., wants), Some([200., 360.]));
        assert_eq!(share(559., wants), None);
        assert_eq!(share(f32::MAX, wants), Some([300., 600.]), "before the window has a size");
    }

    #[test]
    fn whats_seen_is_whats_picked() {
        // Held in to 288 by the window, and 350 picked before.
        let (held, began) = (|w: f32| w.min(288.), Change { pane: Pane::Channels, drawn: 288., picked: 350. });
        assert_eq!(began.to(300., held), 350., "pulled where there's no room: nothing moved");
        assert_eq!(began.to(250.4, held), 250.);
        assert_eq!(began.to(288., held), 350., "and back again");
        let free = Change { pane: Pane::Channels, drawn: 250., picked: 250. };
        assert_eq!((free.to(350., held), free.to(10., held), free.to(999., |w| w)), (288., 200., 400.));
    }

    #[test]
    fn the_words_are_each_their_own() {
        let mut words = Pane::ALL.map(Pane::handle).to_vec();
        words.push(how());
        words.sort_unstable();
        words.dedup();
        assert_eq!(words.len(), 5);
    }
}
