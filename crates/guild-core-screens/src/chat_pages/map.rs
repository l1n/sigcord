//! The friend map's pages on both apps (guild-core-friends has the words
//! over the map itself, and what's said of a friend and of a trip).
//!
//! Where the apps said one thing in two ways, one is left: the computer's
//! casing for buttons (Turn On the Friend Map, Clear Visits), "this device"
//! for the phone's "this phone", the phone's shorter End for a trip, and
//! one line for how long and how far it still is.

use crate::lang::{self, Word};
use crate::{tr, tr_n, word};

words! {
    // Before it's on: what it is.
    see: Word = word!("See where your friends are", in "a title: what the friend map is for"),
    see_about: Word = word!("A map of the friends who choose to share with you, and you with them. It's off until you turn it on, and even then nobody sees anything until you pick them, one at a time."),
    pick: Word = word!("Only the friends you pick", in "what the friend map is, before it's turned on: who sees you"),
    pick_about: Word = word!("Share with each friend separately: precisely, roughly (a few kilometres), frozen in one place, or as a ghost who's on the map but nowhere. For an hour, until tomorrow, or until you stop."),
    sealed: Word = word!("End-to-end encrypted through Signal", in "what the friend map is, before it's turned on"),
    sealed_about: Word = word!("Locations travel inside Signal messages only your friend's devices can open. Signal's own apps receive them silently and show nothing; no other server is involved."),
    sees: Word = word!("What a friend sees", in "what the friend map is, before it's turned on"),
    sees_about: Word = word!("Where you are (as you chose), how accurate, when, your battery, speed and heading; the weather and your place's name only if you turn those on for them. Frozen, only the spot and since when; as a ghost, only that you're on the map."),
    stays: Word = word!("What stays on this device", in "what the friend map is, before it's turned on"),
    stays_about: Word = word!("Your places, the visits worked out from them, and your footprint (the streets you've explored) are never sent."),
    tiles: Word = word!("Map tiles and weather", in "what the friend map is, before it's turned on: where its pictures come from"),
    tiles_about: Word = word!("Once it's on, map tiles come from OpenFreeMap, which sees your IP address and the area you look at, as with any web map. Weather, if you share it, comes from Open-Meteo for a spot rounded to about 10 km."),
    turn_on: Word = word!("Turn On the Friend Map", in "a button"),
    go_on: Word = word!("Continue", in "a button: from what the friend map is to the map"),

    // Over the map.
    live: Word = word!("Live: sharing every few seconds", in "over the map, while a friend looks at where you are"),
    end_trip: Word = word!("End", in "a button beside: On my way to Ada; friends no longer see it"),
    /// A screen reader, of our own pin.
    here: Word = word!("Your location", in "a screen reader: your own photo on the map"),
    /// And of the ring round a friend's.
    story: Word = word!("Story", in "a screen reader: the ring round a friend's photo on the map, which opens their last 24 hours"),

    // A spot that was picked.
    way_here: Word = word!("On My Way Here", in "a button: a spot picked on the map"),
    /// What such a spot goes by (`friend_map::places::said`).
    a_spot: Word = word!("a spot on the map", in "where somebody is going: On the way to a spot on the map"),
    name_place: Word = word!("Name this place", in "in an empty box: a spot picked on the map, to be saved"),
    needs_name: Word = word!("Give the place a name first."),
    save: Word = word!("Save", in "a button: a spot picked on the map, by the name that was typed"),
    /// Both as `friend_map::places::said` has them.
    home: Word = word!("Home", in "a place on the friend map: where somebody lives"),
    work: Word = word!("Work", in "a place on the friend map: where somebody works"),

    // Setting out.
    who_knows: Word = word!("Who should know? They'll see you precisely until you arrive or stop.", in "before a trip: friends are picked below"),
    start: Word = word!("Start", in "a button: a trip, which the friends picked can follow"),

    // Sharing.
    each: Word = word!("Each friend separately.", in "over whom you share your location with"),
    turn_off: Word = word!("Turn Off the Friend Map", in "a button"),
    off_note: Word = word!("Turning the map off stops all sharing and tells your friends' maps."),
    elsewhere: Word = word!("Shared from another of your devices", in "your location"),
    /// The phone's; the computer knows that it's a phone.
    elsewhere_about: Word = word!("Another device of yours sends your location, and who sees it is chosen there. This phone sends nothing and doesn't look up where it is."),
    share_phone: Word = word!("Share My Location from This Phone", in "a button"),
    share_mac: Word = word!("Share My Location from This Mac", in "a button"),
    share_computer: Word = word!("Share My Location from This Computer", in "a button"),
    from_mac: Word = word!("Sent from this Mac (your phone doesn't send it).", in "your location"),
    from_computer: Word = word!("Sent from this computer (your phone doesn't send it).", in "your location"),
    stop: Word = word!("Stop", in "a button beside: Sent from this Mac"),
    /// The phone's, under the list.
    stop_phone: Word = word!("Stop sending my location from this phone", in "a button"),

    // Your places.
    places_click: Word = word!("Right-click the map to save a place. Friends see a place's name only if you allow it for them."),
    places_press: Word = word!("Long-press the map to save a place. Friends see a place's name only if you allow it for them."),
    on_my_way: Word = word!("On my way", in "a button beside a place of yours: shows friends that you're going there"),
    remove: Word = word!("Remove", in "a button beside a place of yours on the map"),
    visits: Word = word!("Recent visits", in "a heading over when you were at your places"),
    visits_about: Word = word!("Worked out on this device from where you stay ten minutes or more. Never sent.", in "under: Recent visits"),
    no_visits: Word = word!("None yet.", in "under: Recent visits"),
    unnamed: Word = word!("Unnamed spot", in "where you were, and it's none of your places"),
    clear_visits: Word = word!("Clear Visits", in "a button"),

    // The footprint, and what's explored.
    footprint_about: Word = word!("The streets you've been to, kept on this device only. Never sent."),
    clear_footprint: Word = word!("Clear Footprint", in "a button: the streets you've been to"),
    countries: Word = word!("Countries", in "a heading over those you've been to"),
    regions: Word = word!("Regions", in "a heading over those you've been to: states, provinces"),
    cities: Word = word!("Cities", in "a heading over those you've been to"),
    forget: Word = word!("Forget", in "a button: deletes what you've explored, after a question"),
    not_shared: Word = word!("Couldn't share the picture", in "a month of the map, as a card"),

    // Somebody's last 24 hours on the computer, which plays by itself.
    play: Word = word!("Play", in "a button: a friend's last 24 hours on the map, as a film"),
    pause: Word = word!("Pause", in "a button: a friend's last 24 hours on the map, as a film"),
    previous: Word = word!("Previous", in "a button: the moment before this one in a friend's last 24 hours"),
    next: Word = word!("Next", in "a button: the moment after this one in a friend's last 24 hours"),

    /// An empty place in the ring of emoji and stickers to send.
    add: Word = word!("Add", in "a button: an emoji or a sticker, to those at hand on the map"),
}

pub fn saved(name: &str) -> String {
    tr!("Saved {name}.", in "a place on the map")
}

/// When a visit was, and how long; none while it lasts.
pub fn visit(when: &str, minutes: Option<u64>) -> String {
    match minutes {
        Some(n) => lang::facts([when.to_string(), tr_n!(n, "{n} min", in "how long a visit was")]),
        None => tr!("Since {when}", in "you've been somewhere: Since 2 h ago"),
    }
}

/// A heading that opens, and how many are under it.
pub fn counted(heading: &str, n: usize) -> String {
    tr!("{heading} ({n})", in "a heading that opens, and how many are under it: Countries (4)")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::all_whole::all_whole;
    use serde_json::json;

    #[test]
    fn its_lines() {
        assert_eq!((visit("2 h ago", Some(95)), visit("2 h ago", None)), ("2 h ago · 95 min".into(), "Since 2 h ago".into()));
        assert_eq!((counted("Cities", 2), saved("Cinema")), ("Cities (2)".into(), "Saved Cinema.".into()));
    }

    #[test]
    fn made_up() {
        assert_eq!(all_whole(|| json!([saved("x"), visit("x", None)])), 2);
        assert_eq!(all_whole(|| visit("[x]", Some(5)).split(" · ").collect()), 2);
    }
}
