//! How a friend reads on the map: the line under their name, their battery
//! when it matters, how far and how fresh. And the map's own words.

use crate::friend_map::words::{ago, distance, Fact};
use crate::friend_map::FriendView;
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
    /// What they're doing, if we know.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doing: Option<String>,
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
    let doing = f.status.as_ref().map(|s| s.line.clone());
    let mut near = vec![];
    if let Some(d) = f.distance_m {
        near.push(format!("{} away", distance(d)));
    }
    if f.lat.is_some() {
        near.push(if f.live { "Live".into() } else { ago(f.at, now) });
    }
    let near = near.join(" · ");
    Look {
        line: doing.clone().unwrap_or_else(|| near.clone()),
        pin: f.status.as_ref().map(|s| s.short.clone().unwrap_or_else(|| s.line.clone())).or_else(|| f.stale.then(|| ago(f.at, now))),
        doing,
        near,
        battery: f.battery.filter(|b| f.charging || *b <= LOW).map(|b| Battery { text: format!("{b}%"), low: b <= LOW && !f.charging, charging: f.charging }),
        heading: f.heading.filter(|_| !f.stale && f.speed.is_some_and(|s| s > MOVING)),
    }
}

/// Their card's lines ([`FriendView::facts`]) less what stands over them
/// there already: their status, how far and how fresh, and the battery.
pub fn rest(f: &FriendView, l: &Look) -> Vec<Fact> {
    let (icon, line) = f.status.as_ref().map_or(("", String::new()), |s| (s.icon, s.line.to_lowercase()));
    let said = |x: &Fact| match x.icon {
        "distance" => f.distance_m.is_some(),
        "updated" => !l.near.is_empty(),
        "battery" | "charging" => l.battery.is_some(),
        "place" => line.contains(&x.text.to_lowercase()),
        "trip" => matches!(icon, "on_my_way" | "arriving"),
        // "Roughly here" says how roughly, too.
        "frozen" | "ghost" => icon == x.icon,
        _ => false,
    };
    f.facts.iter().filter(|x| !said(x)).cloned().collect()
}

/// Who's in a gathered pin: "Ada and Grace", "Ada, Grace and 3 more".
pub fn together(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [a] => a.to_string(),
        [a, b] => format!("{a} and {b}"),
        [a, b, c] => format!("{a}, {b} and {c}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} more", rest.len()),
    }
}

/// The map's own words, on every app.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Words {
    pub title: &'static str,
    pub back: &'static str,
    pub settings: &'static str,
    pub sharing: &'static str,
    pub places: &'static str,
    pub footprint: &'static str,
    pub footprint_show: &'static str,
    /// What's around the map (friend_map::extras).
    pub explored: &'static str,
    pub closest: &'static str,
    pub listening: &'static str,
    pub widgets: &'static str,
    pub stickers: &'static str,
    pub colours: &'static str,
    /// The colours that follow the app's theme.
    pub colours_auto: &'static str,
    /// Whose map it is, folded away.
    pub credits: &'static str,
    pub locate: &'static str,
    pub north: &'static str,
    pub zoom_in: &'static str,
    pub zoom_out: &'static str,
    /// The spot in the middle, for whoever can't hold one.
    pub pick_middle: &'static str,
    pub next: &'static str,
    pub previous: &'static str,
    pub close: &'static str,
    pub more: &'static str,
    pub message: &'static str,
    pub call: &'static str,
    pub buzz: &'static str,
    pub on_my_way: &'static str,
    pub sticker: &'static str,
    /// Our own pin.
    pub you: &'static str,
    /// Nobody's on the map.
    pub nobody: &'static str,
    pub invite: &'static str,
    pub search: &'static str,
    /// A search that finds nothing.
    pub none: &'static str,
    /// Over a search's finds.
    pub friends: &'static str,
    pub your_places: &'static str,
}

pub const WORDS: Words = Words {
    title: "Friend Map",
    back: "Close the map",
    settings: "Map settings",
    sharing: "Sharing",
    places: "Your places",
    footprint: "Footprint",
    footprint_show: "Show on the map",
    explored: "Explored",
    closest: "Closest friends",
    listening: "Listening",
    widgets: "Home screen widgets",
    stickers: "Stickers",
    colours: "Map colours",
    colours_auto: "Auto",
    credits: "Whose map this is",
    locate: "Where I am",
    north: "Turn north up",
    zoom_in: "Zoom in",
    zoom_out: "Zoom out",
    pick_middle: "Pick the middle of the map",
    next: "Next friend",
    previous: "Previous friend",
    close: "Close",
    more: "More",
    message: "Message",
    call: "Call",
    buzz: "Buzz",
    on_my_way: "On My Way",
    sticker: "Sticker",
    you: "You",
    nobody: "Nobody is sharing with you yet",
    invite: "Share your location with a friend, and ask them to share back.",
    search: "Search friends and places",
    none: "No friends or saved places by that name.",
    friends: "Friends",
    your_places: "Your places",
};

/// The message box on a friend's card, and what's said once it's gone to
/// their 1:1 chat.
pub fn message_hint(name: &str) -> String {
    format!("Message {name}")
}

pub fn messaged(name: &str) -> String {
    format!("Sent to {name}")
}
