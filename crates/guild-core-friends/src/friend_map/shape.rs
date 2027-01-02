//! What the screens read of the map's livelier half: what a friend is doing,
//! who's looking, the last day's stories, bursts, asks, shaking and "How Ada
//! sees you" (docs/design/friend-map.md, What the screens read). Only the
//! shapes: each one's logic is in its own module. Words are core's, so an app
//! draws them as they come.

use super::stickers::ShelfArt;
use super::{FriendView, Person};
use crate::backend::Sticker;
use crate::ids::Aci;
use crate::lang::{self, Word};
use crate::word;
use serde::{Deserialize, Serialize};

/// What someone is doing, in one line.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StatusView {
    /// Which picture goes with it (each app draws its own): "home", "work",
    /// "place", "friend_home", "spot", "walking", "cycling", "driving",
    /// "train", "plane", "with", "on_my_way", "arriving", "offline",
    /// "approximate", "frozen", "ghost".
    pub icon: &'static str,
    /// "At home", "Walking", "With Bea", "On the way to you".
    pub line: String,
    /// The same where there's little room, under a face: "On the way".
    /// None where `line` is as short as it gets.
    pub short: Option<String>,
    /// What to draw where there's room: `line`, which is bold, and since when
    /// or how long still, where that's known: "At home for 2 h", "On the way
    /// to you · about 10 min to go".
    pub full: lang::Line,
    /// Since when (ms). None where it isn't known.
    pub since: Option<u64>,
    /// `full` says "just now": a card that says so below already has `line`.
    #[serde(skip)]
    pub just: bool,
    /// A smaller line under it, on a few of them: "The kettle has been on".
    pub aside: Option<String>,
    /// The place the line names, as they call it: a card needn't again.
    #[serde(skip)]
    pub place: Option<String>,
}

/// A friend's story, as their pin and card show it: how many moments, and how
/// many of them we haven't opened. No ring at all with none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct StoryBadge {
    pub count: usize,
    pub unseen: usize,
}

/// What we can do with someone from the map; an app shows a button for each
/// that's true.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Play {
    /// A buzz, held or not, and bursts of emoji and stickers.
    pub buzz: bool,
    pub burst: bool,
    /// "Want to hang out?"
    pub ask_hang: bool,
    /// "Share your location with me?": only to someone who doesn't yet.
    pub ask_location: bool,
    /// Their buzzes, bursts and asks are kept quiet here. They aren't told.
    pub muted: bool,
}

/// A line of the map's introduction.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct IntroLine {
    /// "pick", "looking", "story", "stop".
    pub icon: &'static str,
    pub title: Word,
    pub text: Word,
}

/// A moment of someone's last 24 hours.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StoryItem {
    /// Which it is, among theirs.
    pub id: String,
    /// "home", "work", "place", "friend_home", "spot", "walking", "cycling",
    /// "driving", "train", "plane", "trip", "arrived" or "met".
    pub kind: &'static str,
    /// "At the studio", "Walked 1.2 km", "Met Bea".
    pub line: String,
    /// "for 40 min", "about 5 km/h"…
    pub detail: Option<String>,
    /// When it began (ms), and ended (None: still going on).
    pub at: u64,
    pub until: Option<u64>,
    /// "3 h ago".
    pub when: String,
    /// Where to put the map for it.
    pub lat: f64,
    pub lon: f64,
    /// The way they went, for a journey: a handful of points, else empty.
    pub path: Vec<(f64, f64)>,
    /// Who they met: a friend, or us (`with_us`, and nobody here).
    pub with: Vec<Person>,
    pub with_us: bool,
    /// We've opened it before.
    pub seen: bool,
}

/// Someone's last 24 hours, oldest first.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StoryView {
    /// None: ours.
    pub aci: Option<Aci>,
    pub name: String,
    /// "Ada's last 24 hours".
    pub title: String,
    pub items: Vec<StoryItem>,
    /// What stands there with no items.
    pub empty: Option<String>,
    /// Where it comes from, for the foot of it.
    pub note: &'static str,
}

/// A row (or a ring) of the list of stories.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StoryHead {
    /// None: ours.
    pub aci: Option<Aci>,
    pub name: String,
    pub count: usize,
    pub unseen: usize,
    /// The newest moment, in words, and when.
    pub line: String,
    pub at: u64,
    pub when: String,
}

/// What a burst is of.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BurstArt {
    /// A buzz, held.
    Buzz,
    Emoji(String),
    Sticker(Sticker),
}

/// A burst going on, or just over (it stays for a few seconds).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BurstView {
    /// The other one: who it's from, or for.
    pub aci: Aci,
    pub name: String,
    pub mine: bool,
    /// Which burst: a new one between the same two has another.
    pub id: u32,
    /// "buzz", "emoji" or "sticker"; `art` draws the last two.
    pub kind: &'static str,
    pub art: Option<ShelfArt>,
    pub count: u32,
    /// "×12".
    pub counter: String,
    /// "Ada to you", "You to Ada".
    pub line: String,
    /// More may come.
    pub going: bool,
    /// The count can't grow any more.
    pub full: bool,
    /// When it last grew (ms).
    pub at: u64,
}

/// How an app counts a burst. It adds one a tap, or one every `hold_ms`
/// while held, and says so at once ([`FriendMap::burst`]); what's sent, and
/// when, is core's.
///
/// [`FriendMap::burst`]: super::FriendMap::burst
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BurstRules {
    pub hold_ms: u64,
    /// A press this long is a hold.
    pub press_ms: u64,
    /// With nothing added for this long, it's over.
    pub idle_ms: u64,
    /// The most in one.
    pub most: u32,
    /// The wheel: what to offer first. The person's own choice, or ours.
    pub quick: Vec<ShelfArt>,
    /// How many it holds.
    pub quick_most: usize,
    /// Its editor's title, and the button that puts ours back.
    pub quick_title: &'static str,
    pub quick_reset: &'static str,
    /// Under the button: "Tap fast, or hold".
    pub hint: &'static str,
    pub mute: &'static str,
    pub unmute: &'static str,
    pub buzz_back: &'static str,
}

/// What came of adding to a burst.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Burst {
    pub id: u32,
    pub count: u32,
    pub counter: String,
    /// The count can't grow any more: stop the animation.
    pub full: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskKind {
    Location,
    Hang,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Yes,
    Later,
    /// Don't let them ask again. They hear "later".
    Never,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AnswerButton {
    pub id: Answer,
    pub label: String,
    /// For a row of one line, where the label is too long.
    pub short: Option<&'static str>,
}

/// An ask that's open, or answered lately: theirs of us, or ours of them.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AskView {
    pub aci: Aci,
    pub name: String,
    pub kind: AskKind,
    pub mine: bool,
    pub at: u64,
    pub title: String,
    pub body: String,
    /// Empty for ours, and once answered.
    pub answers: Vec<AnswerButton>,
    pub answer: Option<Answer>,
}

/// What answering came to.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Answered {
    /// Yes to "share your location with me?": open the share editor for
    /// them. Nothing's shared, and they hear nothing, until it's chosen there.
    pub open_share: bool,
    /// To say, if anything.
    pub said: Option<String>,
}

/// Bumping by shaking.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ShakeRules {
    pub title: &'static str,
    pub steps: Vec<&'static str>,
    /// An app says a shake at most this often.
    pub every_ms: u64,
}

/// What came of a shake.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Shaken {
    /// Friends close enough that shaking too would count.
    pub near: Vec<Person>,
    /// Counted at once: they'd shaken already.
    pub bumped: Vec<Person>,
    pub line: String,
}

/// Our own pin, as one friend gets it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SeenAs {
    pub aci: Aci,
    pub name: String,
    /// "How Ada sees you".
    pub title: String,
    /// "Ada sees exactly where you are."
    pub line: String,
    /// Our pin and card on their map; None: they see nothing.
    pub pin: Option<FriendView>,
    pub story: StoryView,
    /// One of our rules holds it (gates.rs), said to us.
    pub rule: Option<String>,
}

/// The livelier half's buttons and headings, said once for every app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PlayWords {
    /// Ask a friend to hang out, or for their location.
    pub hang: Word,
    pub ask_location: Word,
    /// The menu row that opens `map_ask_pick`.
    pub ask_someone: Word,
    /// Opens "How Ada sees you".
    pub seen_as: Word,
    pub your_story: Word,
    /// Heads the list of who can't ask again, and undoes it.
    pub refused: Word,
    pub allow: Word,
    pub change: Word,
    pub save: Word,
    pub send: Word,
}

pub const PLAY_WORDS: PlayWords = PlayWords {
    hang: word!("Hang out", in "a button: asks a friend whether they want to"),
    ask_location: word!("Ask where they are", in "a button: asks a friend"),
    ask_someone: word!("Ask someone where they are…"),
    seen_as: word!("How they see you", in "a friend, on their map"),
    your_story: word!("Your last 24 hours"),
    refused: word!("Can't ask where you are", in "a heading over friends who can't"),
    allow: word!("Let them ask again", in "a button: a friend, where you are"),
    change: word!("Change", in "a button: what a friend sees of where you are"),
    save: word!("Save", in "a button: the emoji and stickers in a ring"),
    send: word!("Send", in "a button: what was chosen, to a friend on the map"),
};
