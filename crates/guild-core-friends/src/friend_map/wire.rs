//! What friend-map payloads look like inside a Signal NullMessage's padding.
//!
//! ```text
//! "sgloc1" | length (u16, big-endian) | JSON | zero bytes up to a bucket
//! ```
//!
//! Every payload to a friend is padded to 512 bytes (1024 for a rare long
//! one), so its size doesn't say whether it's a location, a buzz or a
//! "watching". A handover between our own devices can be bigger.

use crate::tr;
use serde::{Deserialize, Serialize};

pub use crate::backend::{MAP_MAGIC as MAGIC, PAYLOAD_SIZES as BUCKETS};
/// The most a friend's payload may be (the rest are for our own devices).
pub const FRIEND_MAX: usize = 1024;
/// Longest place or destination name sent.
pub const MAX_NAME: usize = 40;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum Payload {
    /// Where we are, as the mode we share with this friend allows.
    #[serde(rename = "l")]
    Loc(Loc),
    /// We're on the map, and not saying where. Nothing else, so nothing to
    /// tell a phone in use by (older builds send their battery: ignored).
    #[serde(rename = "g")]
    Ghost,
    /// We stopped sharing with you (or it expired): forget our location.
    #[serde(rename = "s")]
    Stop,
    /// We're looking at your pin (or stopped). Lapses unrenewed.
    #[serde(rename = "w")]
    Watch { on: bool },
    /// Make the friend's phone buzz.
    #[serde(rename = "b")]
    Buzz,
    /// To our own other devices: this one sends our location from now on
    /// (the newest claim wins).
    #[serde(rename = "c")]
    Claim {
        at: u64,
        /// It keeps the rules about places and close friends (gates.rs);
        /// older builds don't, and don't say so.
        #[serde(default, rename = "r", skip_serializing_if = "std::ops::Not::not")]
        rules: bool,
    },
    /// To our own other devices, answering a claim: what the old source
    /// shared, so the new one carries on.
    #[serde(rename = "h")]
    Handoff {
        at: u64,
        #[serde(default)]
        shares: std::collections::BTreeMap<crate::ids::Aci, super::Share>,
        #[serde(default)]
        trip: Option<super::trip::Trip>,
        /// Since when each frozen spot is.
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        frozen_at: std::collections::BTreeMap<crate::ids::Aci, u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rules: Option<super::gates::Rules>,
    },
    /// To our own other devices: our rules about places and close friends.
    #[serde(rename = "ru")]
    Rules { r: super::gates::Rules },
    /// The device that sends our location keeps them, as of `at`.
    #[serde(rename = "rk")]
    Kept { at: u64 },
    /// To our own other devices, from the one that sends our location: whom
    /// it goes to, in any way (own_devices.rs).
    #[serde(rename = "sw")]
    Sharing { to: std::collections::BTreeSet<crate::ids::Aci> },
    /// To our own other devices: whom do we share with?
    #[serde(rename = "wh")]
    Whom,
    /// A sticker for you, new or changed.
    #[serde(rename = "st")]
    Sticker(super::stickers::Wire),
    /// A sticker of ours is down.
    #[serde(rename = "sx")]
    Unstick { id: u32 },
    /// A burst's count so far.
    #[serde(rename = "bu")]
    Burst(super::burst::Wire),
    /// Would you share your location, or hang out?
    #[serde(rename = "ak")]
    Ask { k: super::shape::AskKind, id: u32 },
    /// Yes, or maybe later.
    #[serde(rename = "an")]
    Answer { k: super::shape::AskKind, id: u32, y: bool },
    /// "I've just shaken my phone."
    #[serde(rename = "sk")]
    Shake,
    /// To our own other devices: a sticker of ours as it is now.
    #[serde(rename = "so")]
    OwnSticker(super::stickers::Mine),
    /// What we're listening to (None: nothing any more).
    #[serde(rename = "mu")]
    Music {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        m: Option<super::listening::Track>,
    },
    /// We compare how much we've explored with you (or no longer), and,
    /// once you do with us, our totals.
    #[serde(rename = "xt")]
    Explored {
        on: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        n: Option<super::explored::Totals>,
    },
}

impl Payload {
    /// Only our own devices send these.
    pub fn is_own(&self) -> bool {
        matches!(self, Payload::Claim { .. } | Payload::Handoff { .. } | Payload::OwnSticker(_) | Payload::Rules { .. } | Payload::Kept { .. } | Payload::Sharing { .. } | Payload::Whom)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WireMode {
    #[serde(rename = "p")]
    Precise,
    #[serde(rename = "a")]
    Approximate,
    #[serde(rename = "f")]
    Frozen,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Loc {
    pub m: WireMode,
    pub la: f64,
    pub lo: f64,
    /// Accuracy (metres).
    #[serde(default)]
    pub ac: u32,
    /// When the fix was taken (ms).
    pub at: u64,
    /// Battery (percent) and charging.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bt: Option<u8>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ch: bool,
    /// Speed (m/s) and heading (degrees), precise only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sp: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hd: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wx: Option<Weather>,
    /// The name of a place of ours we're at (only if we named it and share
    /// place names with this friend).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pl: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tr: Option<TripWire>,
    /// Sent because the friend is watching (every few seconds).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lv: bool,
}

/// Current weather where the sharer is (coarsely).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Weather {
    /// °C.
    pub t: f32,
    /// WMO weather code (as Open-Meteo gives it).
    pub c: u16,
}

impl Weather {
    /// The WMO code in words.
    pub fn sky(&self) -> &'static str {
        match self.c {
            0 => tr!("Clear", in "the weather"),
            1 => tr!("Mostly clear", in "the weather"),
            2 => tr!("Partly cloudy", in "the weather"),
            3 => tr!("Cloudy", in "the weather"),
            45 | 48 => tr!("Fog", in "the weather"),
            51..=57 => tr!("Drizzle", in "the weather"),
            61..=67 => tr!("Rain", in "the weather"),
            71..=77 => tr!("Snow", in "the weather"),
            80..=82 => tr!("Showers", in "the weather"),
            85 | 86 => tr!("Snow showers", in "the weather"),
            95..=99 => tr!("Thunderstorms", in "the weather"),
            _ => "",
        }
    }

    /// With its temperature: "13°C, cloudy".
    pub fn line(&self) -> String {
        let degrees = super::words::temperature(self.t);
        match self.c {
            0 => tr!("{degrees}, clear", in "the weather: 13°C, clear"),
            1 => tr!("{degrees}, mostly clear", in "the weather: 13°C, mostly clear"),
            2 => tr!("{degrees}, partly cloudy", in "the weather: 13°C, partly cloudy"),
            3 => tr!("{degrees}, cloudy", in "the weather: 13°C, cloudy"),
            45 | 48 => tr!("{degrees}, fog", in "the weather: 13°C, fog"),
            51..=57 => tr!("{degrees}, drizzle", in "the weather: 13°C, drizzle"),
            61..=67 => tr!("{degrees}, rain", in "the weather: 13°C, rain"),
            71..=77 => tr!("{degrees}, snow", in "the weather: 13°C, snow"),
            80..=82 => tr!("{degrees}, showers", in "the weather: 13°C, showers"),
            85 | 86 => tr!("{degrees}, snow showers", in "the weather: 13°C, snow showers"),
            95..=99 => tr!("{degrees}, thunderstorms", in "the weather: 13°C, thunderstorms"),
            // One we don't know, of a newer app.
            _ => degrees,
        }
    }
}

/// "On my way": a trip the sharer is on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TripWire {
    pub id: u32,
    /// Where to.
    pub n: String,
    /// Its coordinates (a place), if not the friend themselves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub d: Option<(f64, f64)>,
    /// On the way to you.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub you: bool,
    /// Straight-line distance (m) and time (s) left, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dm: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eta: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub end: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub arr: bool,
}

/// Cut a name to what's sent.
pub fn clip(s: &str) -> String {
    s.chars().take(MAX_NAME).collect()
}

// Not translated: for the log.
pub fn encode(p: &Payload) -> Result<Vec<u8>, String> {
    let json = serde_json::to_vec(p).map_err(|e| e.to_string())?;
    let need = MAGIC.len() + 2 + json.len();
    let size = BUCKETS.iter().copied().find(|b| *b >= need).ok_or("payload too big")?;
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(json.len() as u16).to_be_bytes());
    out.extend_from_slice(&json);
    out.resize(size, 0);
    Ok(out)
}

/// A payload of ours, or None for anything else (an ordinary NullMessage's
/// random padding, garbage, a newer version).
pub fn decode(bytes: &[u8]) -> Option<Payload> {
    let rest = bytes.strip_prefix(MAGIC.as_slice())?;
    if rest.len() < 2 || bytes.len() > *BUCKETS.last().unwrap() {
        return None;
    }
    let len = u16::from_be_bytes([rest[0], rest[1]]) as usize;
    let json = rest.get(2..2 + len)?;
    let p: Payload = serde_json::from_slice(json).ok()?;
    match p {
        Payload::Loc(ref l) if !super::geo::valid(l.la, l.lo) => None,
        Payload::Sticker(s) => s.checked().map(Payload::Sticker),
        Payload::Burst(b) => b.checked().map(Payload::Burst),
        p => Some(p),
    }
}

#[cfg(test)]
mod tests {
    use super::super::shape::AskKind;
    use super::*;

    fn loc() -> Loc {
        Loc {
            m: WireMode::Precise,
            la: 37.76712,
            lo: -122.45123,
            ac: 12,
            at: 1_765_000_000_000,
            bt: Some(81),
            ch: true,
            sp: Some(1.4),
            hd: Some(270),
            wx: Some(Weather { t: 14.5, c: 3 }),
            pl: Some(clip("The very long name of somewhere we go a lot, longer than forty")),
            tr: Some(TripWire { id: 7, n: clip("Bea's flat with the green door and the cat"), d: Some((37.77, -122.44)), you: false, dm: Some(1234), eta: Some(900), end: false, arr: false }),
            lv: true,
        }
    }

    /// As long as one gets: a pack's, at a spot.
    fn sticker() -> super::super::stickers::Wire {
        super::super::stickers::Wire { id: u32::MAX, v: u32::MAX, at: 1_765_000_000_000, p: Some((-37.7671, -122.4512)), z: 160, e: "👩🏽‍❤️‍💋‍👨🏽".into(), k: Some(("ab".repeat(16), "cd".repeat(32), u32::MAX)) }
    }

    fn burst() -> super::super::burst::Wire {
        super::super::burst::Wire { id: u32::MAX, n: 200, e: "👩🏽‍❤️‍💋‍👨🏽".into(), k: Some(("ab".repeat(16), "cd".repeat(32), u32::MAX)), x: true }
    }

    #[test]
    fn round_trips_and_sizes_hide_the_kind() {
        let all = [Payload::Loc(loc()), Payload::Ghost, Payload::Stop, Payload::Watch { on: true }, Payload::Buzz, Payload::Sticker(sticker()), Payload::Unstick { id: u32::MAX },
            Payload::Burst(burst()), Payload::Ask { k: AskKind::Location, id: u32::MAX }, Payload::Answer { k: AskKind::Hang, id: u32::MAX, y: false }, Payload::Shake];
        for p in &all {
            let b = encode(p).unwrap();
            assert_eq!(b.len(), 512, "{p:?} fits the common bucket");
            assert_eq!(decode(&b).as_ref(), Some(p));
            assert!(!p.is_own());
        }
    }

    #[test]
    fn a_handover_of_many_shares_fits() {
        let shares = (0..300)
            .map(|i| (crate::ids::Aci::new(&format!("00000000-0000-4000-8000-{i:012}")), super::super::Share { mode: Some(super::super::ShareMode::Precise), ..Default::default() }))
            .collect();
        let p = Payload::Handoff { at: 5, shares, trip: None, frozen_at: Default::default(), rules: None };
        let b = encode(&p).unwrap();
        assert!(b.len() > FRIEND_MAX && BUCKETS.contains(&b.len()), "{}", b.len());
        assert_eq!(decode(&b), Some(p.clone()));
        assert!(p.is_own());
    }

    /// The payloads as builds before stickers know them (a copy, on
    /// purpose): they read a sticker, a burst, an ask or a shake as nothing
    /// at all, and the rest as ever.
    #[test]
    fn older_builds_ignore_what_came_later() {
        #[derive(Deserialize)]
        #[serde(tag = "t")]
        #[allow(dead_code)]
        enum Old {
            #[serde(rename = "l")]
            Loc(Loc),
            #[serde(rename = "g")]
            Ghost {
                #[serde(default)]
                bt: Option<u8>,
            },
            #[serde(rename = "s")]
            Stop,
            #[serde(rename = "w")]
            Watch { on: bool },
            #[serde(rename = "b")]
            Buzz,
            #[serde(rename = "c")]
            Claim { at: u64 },
            #[serde(rename = "h")]
            Handoff { at: u64 },
        }
        let old = |p: &Payload| {
            let b = encode(p).unwrap();
            let len = u16::from_be_bytes([b[6], b[7]]) as usize;
            serde_json::from_slice::<Old>(&b[8..8 + len]).ok()
        };
        assert!(matches!(old(&Payload::Buzz), Some(Old::Buzz)));
        let mine = super::super::stickers::Mine { s: sticker(), to: Default::default(), by: None, gone: false, owed: Default::default(), owed_own: false, sent: 0 };
        let track = super::super::listening::Track { t: "Night".into(), a: "Owls".into(), at: 1 };
        let extras = [Payload::Music { m: Some(track) }, Payload::Music { m: None }, Payload::Explored { on: true, n: Some(Default::default()) }, Payload::Explored { on: false, n: None }];
        for p in [Payload::Sticker(sticker()), Payload::Unstick { id: 1 }, Payload::OwnSticker(mine.clone()), Payload::Burst(burst()), Payload::Ask { k: AskKind::Location, id: 1 }, Payload::Answer { k: AskKind::Hang, id: 1, y: true }, Payload::Shake].into_iter().chain(extras) {
            assert!(old(&p).is_none(), "{p:?}");
        }
        assert!(Payload::OwnSticker(mine).is_own());
        for p in [Payload::Sharing { to: [crate::ids::Aci::new("bea")].into() }, Payload::Whom] {
            assert!(old(&p).is_none() && p.is_own() && decode(&encode(&p).unwrap()) == Some(p.clone()), "{p:?}");
        }
        // And we ignore a kind newer than us the same way.
        let json = br#"{"t":"zz","x":1}"#;
        let mut b = MAGIC.to_vec();
        b.extend((json.len() as u16).to_be_bytes());
        b.extend(json);
        assert_eq!(decode(&b), None);
    }

    #[test]
    fn ignores_what_isnt_ours() {
        assert_eq!(decode(&[]), None);
        assert_eq!(decode(b"sgloc1"), None);
        assert_eq!(decode(b"random padding from an ordinary null message"), None);
        let mut b = encode(&Payload::Buzz).unwrap();
        b[3] = b'X';
        assert_eq!(decode(&b), None);
        let mut b = encode(&Payload::Buzz).unwrap();
        b[6] = 0xFF; // length past the end
        assert_eq!(decode(&b), None);
        let mut bad = loc();
        bad.la = 123.0;
        assert_eq!(decode(&encode(&Payload::Loc(bad)).unwrap()), None, "impossible places are dropped");
        assert_eq!(decode(&vec![b's'; 5000]), None);
        assert_eq!(decode(&vec![b's'; 70000]), None);
    }
}
