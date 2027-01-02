//! How a friend reads on the map: the line under their name, their battery
//! when it matters, how far and how fresh. And the map's own words.

use crate::friend_map::words::{ago, distance, percent, Fact, JUST_NOW_MS};
use crate::friend_map::FriendView;
use crate::lang::Word;
use crate::{lang, tr, word};
use serde::Serialize;

/// At or under this, a battery is worth a mention.
const LOW: u8 = 20;
/// Slower than this (m/s) is standing about.
const MOVING: f32 = 0.7;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Battery {
    pub text: String,
    pub low: bool,
    pub charging: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Look {
    /// What they're doing, if we know, and how long, unless `near` says "just
    /// now" too: for their card.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doing: Option<lang::Line>,
    /// How far and how fresh: "1.4 km away · 5 min ago" (how long is the
    /// status's to say).
    pub near: String,
    /// The one line there's room for in a list: the first of the two.
    pub line: String,
    /// Under their name on the map: what they're doing in brief, or how old their
    /// place is once that matters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pin: Option<String>,
    /// Only when it's low or charging.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub battery: Option<Battery>,
    /// Which way they're going (degrees from north), while they are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heading: Option<u16>,
}

pub fn friend(f: &FriendView, now: u64) -> Look {
    // What they're doing is their status's to say (friend_map::shape).
    let (seen, fresh) = (f.lat.is_some() && !f.live, now.saturating_sub(f.at) < JUST_NOW_MS);
    let doing = f.status.as_ref().map(|s| if s.just && seen && fresh { lang::Line::marked(&lang::bold(&s.line)) } else { s.full.clone() });
    let mut near = vec![];
    if let Some(d) = f.distance_m {
        near.push(tr!("{distance} away", in "how far off a friend is: 300 m away", distance = distance(d)));
    }
    if f.lat.is_some() {
        near.push(if f.live { tr!("Live", in "a friend on the map: where they are is known as they go").into() } else { ago(f.at, now) });
    }
    let near = lang::facts(near);
    Look {
        line: f.status.as_ref().map_or_else(|| near.clone(), |s| s.line.clone()),
        pin: f.status.as_ref().map(|s| s.short.clone().unwrap_or_else(|| s.line.clone())).or_else(|| f.stale.then(|| ago(f.at, now))),
        doing,
        near,
        battery: f.battery.filter(|b| f.charging || *b <= LOW).map(|b| Battery { text: percent(b), low: b <= LOW && !f.charging, charging: f.charging }),
        heading: f.heading.filter(|_| !f.stale && f.speed.is_some_and(|s| s > MOVING)),
    }
}

/// Their card's lines ([`FriendView::facts`]) less what stands over them
/// there already: their status, how far and how fresh, and the battery.
pub fn rest(f: &FriendView, l: &Look) -> Vec<Fact> {
    let (icon, place) = f.status.as_ref().map_or(("", None), |s| (s.icon, s.place.as_ref()));
    let said = |x: &Fact| match x.icon {
        "distance" => f.distance_m.is_some(),
        "updated" => !l.near.is_empty(),
        "battery" | "charging" => l.battery.is_some(),
        "place" => place.is_some() && place == f.place.as_ref(),
        "trip" => matches!(icon, "on_my_way" | "arriving"),
        // "Roughly here" says how roughly, too.
        "frozen" | "ghost" => icon == x.icon,
        _ => false,
    };
    f.facts.iter().filter(|x| !said(x)).cloned().collect()
}

/// Who's in a gathered pin: "Ada and Grace", "Ada, Grace and 3 more".
pub fn together(names: &[&str]) -> String {
    lang::list_some(names, 3, 2)
}

/// What a screen reader says of a pin: who's there (`names`, "You" among
/// them if we are), then what each friend is doing. Only the phone said
/// more than the names when several were.
pub fn spot(names: &[&str], friends: &[(&str, &str)]) -> String {
    let (who, doing) = (together(names), friends.iter().filter(|(_, line)| !line.is_empty()));
    match friends {
        [(_, line)] => lang::said([who, line.to_string()]),
        _ => {
            let each: Vec<String> = doing.map(|(name, line)| lang::ended(&lang::said([name.to_string(), line.to_string()]))).collect();
            if each.is_empty() { who } else { lang::sentences(std::iter::once(lang::ended(&who)).chain(each)) }
        }
    }
}

/// The map's own words, on every app.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Words {
    pub title: Word,
    pub back: Word,
    pub settings: Word,
    pub sharing: Word,
    pub places: Word,
    pub footprint: Word,
    pub footprint_show: Word,
    /// What's around the map (friend_map::extras).
    pub explored: Word,
    pub closest: Word,
    pub listening: Word,
    pub widgets: Word,
    pub stickers: Word,
    pub colours: Word,
    /// The colours that follow the app's theme.
    pub colours_auto: Word,
    /// Whose map it is, folded away.
    pub credits: Word,
    pub locate: Word,
    pub north: Word,
    pub zoom_in: Word,
    pub zoom_out: Word,
    /// The spot in the middle, for whoever can't hold one.
    pub pick_middle: Word,
    pub next: Word,
    pub previous: Word,
    pub close: Word,
    pub more: Word,
    pub message: Word,
    pub call: Word,
    pub buzz: Word,
    pub on_my_way: Word,
    pub sticker: Word,
    /// Our own pin.
    pub you: Word,
    /// Nobody's on the map.
    pub nobody: Word,
    pub invite: Word,
    pub search: Word,
    /// A search that finds nothing.
    pub none: Word,
    /// Over a search's finds.
    pub friends: Word,
    pub your_places: Word,
}

pub const WORDS: Words = Words {
    title: word!("Friend Map", in "its title: where your friends are"),
    back: word!("Close the map", in "a button"),
    settings: word!("Map settings", in "a button"),
    sharing: word!("Sharing", in "who sees where you are: a page of the friend map, and a row that opens it"),
    places: word!("Your places", in "a page of the friend map, and a row that opens it"),
    footprint: word!("Footprint", in "where you've been, on the friend map"),
    footprint_show: word!("Show on the map", in "a switch: where you've been"),
    explored: word!("Explored", in "a page of the friend map: where you've been"),
    closest: word!("Closest friends", in "friends you meet, write to and call most: a page of the friend map"),
    listening: word!("Listening", in "a page of the friend map: what friends and you listen to"),
    widgets: word!("Home screen widgets"),
    stickers: word!("Stickers", in "a heading over those on the map"),
    colours: word!("Map colors", in "a heading over the looks a map can have"),
    colours_auto: word!("Auto", in "the map's colours: they follow the app's theme"),
    credits: word!("Whose map this is", in "a button: shows who made the map's data"),
    locate: word!("Where I am", in "a button: moves the map there"),
    north: word!("Turn north up", in "a button: turns the map"),
    zoom_in: word!("Zoom in", in "a button: of the map"),
    zoom_out: word!("Zoom out", in "a button: of the map"),
    pick_middle: word!("Pick the middle of the map", in "a button: chooses the spot there"),
    next: word!("Next friend", in "a button: on the friend map"),
    previous: word!("Previous friend", in "a button: on the friend map"),
    close: word!("Close", in "a button: a friend's card on the map"),
    more: word!("More", in "a button: more to do with a friend on the map"),
    message: word!("Message", in "a button: writes to a friend from the map"),
    call: word!("Call", in "a button: calls a friend from the map"),
    buzz: crate::app_words::BUZZ,
    on_my_way: word!("On My Way", in "a button: shows a friend that you're coming, and where you are until you're there"),
    sticker: word!("Sticker", in "a button: puts one by a friend's pin on the map"),
    you: word!("You", in "under your own face on the map"),
    nobody: word!("Nobody is sharing with you yet", in "on an empty friend map"),
    invite: word!("Share your location with a friend, and ask them to share back.", in "under: Nobody is sharing with you yet"),
    search: word!("Search friends and places", in "in an empty search field"),
    none: word!("No friends or saved places by that name."),
    friends: word!("Friends", in "a heading over those a search of the map found"),
    your_places: word!("Your places", in "a heading over those a search of the map found"),
};

/// The message box on a friend's card, and what's said once it's gone to
/// their 1:1 chat.
pub fn message_hint(name: &str) -> String {
    tr!("Message {name}", in "in the empty box to write to a friend in, on the map")
}

pub fn messaged(name: &str) -> String {
    tr!("Sent to {name}", in "said once a message has gone")
}
