//! Notification profiles, as Signal has them (see DESIGN.md, Notification
//! profiles): while one is on, only the people and groups in it notify.
//! Pure: which one is on and what it lets through, and ours, which our own
//! devices share. `engine/notify_profiles.rs` keeps and asks them,
//! `client/notify_profiles.rs` sends ours round, and what the apps draw is
//! `notify_profiles/page.rs`.
//!
//! Two sources, one list: Signal's, read from its storage and never written
//! ([`SignalProfiles`]), and ours ([`Shared`]).

use crate::ids::GroupId;
use crate::lang::Word;
use crate::local_clock::{moment, Zone};
use crate::server_folders::{Said, Stamp};
use crate::word;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};


/// Someone or somewhere a profile lets through: a 1:1 chat, a group or a
/// channel, or every channel of a server.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub enum Target {
    Chat(GroupId),
    Server(String),
}

impl From<Target> for String {
    fn from(t: Target) -> String {
        match t {
            Target::Chat(g) => format!("chat:{}", g.to_base64()),
            Target::Server(s) => format!("server:{s}"),
        }
    }
}

// Not translated: a broken file's, for the log.
impl TryFrom<String> for Target {
    type Error = &'static str;
    fn try_from(s: String) -> Result<Target, &'static str> {
        match s.split_once(':') {
            Some(("chat", g)) => GroupId::from_base64(g).map(Target::Chat).map_err(|_| "not a chat"),
            Some(("server", s)) if !s.is_empty() => Ok(Target::Server(s.into())),
            _ => Err("not a chat or a server"),
        }
    }
}

/// When one turns itself on, on the wall clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Schedule {
    pub on: bool,
    /// Minutes into the day. An end at or before the start is the next
    /// day's; the same is a whole day.
    pub start: u32,
    pub end: u32,
    /// The days it starts on: bit 0 is Sunday, bit 6 Saturday.
    pub days: u8,
}

/// Signal's, for a new one: weekdays, 9 to 5.
impl Default for Schedule {
    fn default() -> Schedule {
        Schedule { on: false, start: 9 * 60, end: 17 * 60, days: WEEKDAYS }
    }
}

pub const WEEKDAYS: u8 = 0b011_1110;
pub const WEEKENDS: u8 = 0b100_0001;
pub const EVERY_DAY: u8 = 0b111_1111;
const DAY: u32 = 24 * 60;

impl Schedule {
    /// The run that covers `now`: from when until when (ms).
    pub fn running(&self, zone: &Zone, now: u64) -> Option<(u64, u64)> {
        if !self.on || !self.sane() {
            return None;
        }
        let today = zone.at(now).day();
        // Yesterday's may go past midnight; runs never overlap, but where
        // clocks change at midnight "today" can be a day off.
        [today + 1, today, today - 1].into_iter().find_map(|day| {
            // 1970-01-01 was a Thursday.
            let starts = self.days & (1 << (day + 4).rem_euclid(7)) != 0;
            let run = || (moment(zone, day, self.start), moment(zone, day + i64::from(self.end <= self.start), self.end));
            starts.then(run).filter(|(from, to)| (*from..*to).contains(&now))
        })
    }

    fn sane(&self) -> bool {
        self.start < DAY && self.end < DAY && self.days <= EVERY_DAY
    }
}

/// One, whoever made it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// Signal's start with [`FROM_SIGNAL`].
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub emoji: String,
    /// 0xRRGGBB.
    pub color: u32,
    /// Of two whose schedules cover now, the one made last is on.
    pub created: u64,
    /// "Allow all calls".
    pub calls: bool,
    /// "Notify for all mentions".
    pub mentions: bool,
    #[serde(default)]
    pub allowed: BTreeSet<Target>,
    #[serde(default)]
    pub schedule: Schedule,
}

/// How a Signal profile's id begins here, so none of ours is ever taken for
/// one.
pub const FROM_SIGNAL: &str = "signal:";

/// What would make a sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Message,
    /// A message that mentions or answers us, in a group.
    Mention,
    /// A call or a ring, and its line in the chat.
    Call,
    Reaction,
    /// An event starting.
    Event,
    /// The friend map's.
    Map,
}

impl Profile {
    pub fn from_signal(&self) -> bool {
        self.id.starts_with(FROM_SIGNAL)
    }

    /// Whether `kind` from a chat gets through, `places` being the chat and,
    /// for a server's, its server.
    pub fn lets(&self, places: &[Target], kind: Kind) -> bool {
        match kind {
            Kind::Mention if self.mentions => true,
            Kind::Call if self.calls => true,
            _ => places.iter().any(|p| self.allowed.contains(p)),
        }
    }
}

// ----------------------------------------------------------- Signal's own

/// Notification profiles as Signal's storage has them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalProfiles {
    /// The storage's version when it was read: which of two readings is the
    /// later.
    #[serde(default)]
    pub version: u64,
    /// "Sync across devices" is off: they're the phone's alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub list: Vec<Profile>,
    #[serde(default)]
    pub hand: Hand,
}

impl SignalProfiles {
    /// Those we may use.
    pub fn usable(&self) -> &[Profile] {
        if self.off { &[] } else { &self.list }
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty() && !self.off && self.hand == Hand::Nothing
    }

    pub fn hand(&self) -> Hand {
        if self.off { Hand::Nothing } else { self.hand.clone() }
    }
}

/// What was turned on or off by hand in Signal
/// (`notificationProfileManualOverride`).
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hand {
    /// Nothing, or its apps cleared it.
    #[default]
    Nothing,
    Off { at: u64 },
    On { id: String, #[serde(default, skip_serializing_if = "Option::is_none")] until: Option<u64> },
}

// ------------------------------------------------------------------- ours

/// What it looks like.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Look {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub emoji: String,
    pub color: u32,
}

/// One of ours, as facts (see `server_folders.rs`: the last word on each
/// wins).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ours {
    #[serde(default)]
    pub created: u64,
    #[serde(default)]
    look: Said<Look>,
    #[serde(default)]
    pub calls: Said<bool>,
    #[serde(default)]
    pub mentions: Said<bool>,
    #[serde(default)]
    pub schedule: Said<Schedule>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub allowed: BTreeMap<Target, Said<bool>>,
    /// Deleted, for good: that wins over whatever else was said, and
    /// nothing of it is kept.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
}

impl Ours {
    fn merge(&mut self, o: &Ours) {
        if self.gone || o.gone {
            *self = Ours { gone: true, ..Default::default() };
            return;
        }
        self.created = self.created.max(o.created);
        self.look.merge(&o.look);
        self.calls.merge(&o.calls);
        self.mentions.merge(&o.mentions);
        self.schedule.merge(&o.schedule);
        for (t, on) in &o.allowed {
            self.allowed.entry(t.clone()).or_default().merge(on);
        }
    }

    fn stamps(&self) -> impl Iterator<Item = &Stamp> {
        [&self.look.stamp, &self.calls.stamp, &self.mentions.stamp, &self.schedule.stamp].into_iter().chain(self.allowed.values().map(|s| &s.stamp))
    }
}

/// What was turned on or off by hand here.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pick {
    Off,
    On { id: String, #[serde(default, skip_serializing_if = "Option::is_none")] until: Option<u64> },
    /// Nothing, or Signal has had a later word: its choice counts. The
    /// greatest, so that it wins where two devices settle one choice at
    /// once ([`Shared::settle`]).
    #[default]
    Signals,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Choice {
    pub pick: Pick,
    /// When, by the clock of the device it was made on.
    #[serde(default)]
    pub at: u64,
    /// The storage's version we knew then, and what it said: a later one
    /// saying something else is a later word.
    #[serde(default)]
    pub over: (u64, Hand),
}

/// Our own, as our devices tell each other of them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shared {
    #[serde(default)]
    profiles: BTreeMap<String, Ours>,
    #[serde(default)]
    choice: Said<Choice>,
}

/// How long to turn one on for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    /// Till it's turned off; during its own schedule, till that ends.
    Open,
    Hour,
    Until { at: u64 },
}

/// Something done to them. What the apps draw carries these, so they give
/// back what they were given.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "op")]
pub enum Op {
    /// A new one (no `id`), or another look for one.
    Look { #[serde(default)] id: Option<String>, name: String, #[serde(default)] emoji: String, #[serde(default)] color: Option<u32> },
    Calls { id: String, on: bool },
    Mentions { id: String, on: bool },
    Schedule { id: String, schedule: Schedule },
    Allow { id: String, who: Vec<Target>, on: bool },
    Delete { id: String },
    On { id: String, how: How },
    /// Whichever is on.
    Off,
}

/// The longest name, as Signal-Android's.
pub const MAX_NAME: usize = 32;
pub const MAX_PROFILES: usize = 20;

pub const NO_NAME: Word = word!("Must have a name", in "what's wrong with a notification profile: it");
pub const NAME_TAKEN: Word = word!("A profile with this name already exists");
pub const NO_DAYS: Word = word!("Schedule must have at least one day", in "what's wrong with a notification profile's times");
pub const GONE: Word = word!("That profile isn't there any more.", in "a notification profile");
pub const SIGNALS: Word = word!("That profile is from Signal: change it in Signal on your phone.", in "a notification profile");
pub const TOO_MANY: Word = word!("That's as many profiles as sigcord keeps. Delete one first.", in "notification profiles");
pub const TOO_MUCH: Word = word!("That's more chats than your profiles can hold. Add a server instead of its channels, or take some out.", in "notification profiles");

impl Shared {
    /// Take in what another of our devices has: in any order, any number of
    /// times, all end the same. Whether that changed anything.
    pub fn merge(&mut self, other: &Shared) -> bool {
        let before = self.clone();
        for (id, p) in &other.profiles {
            self.profiles.entry(id.clone()).or_default().merge(p);
        }
        self.choice.merge(&other.choice);
        *self != before
    }

    pub fn is_empty(&self) -> bool {
        *self == Shared::default()
    }

    /// Ours that aren't deleted.
    pub fn list(&self) -> Vec<Profile> {
        let live = self.profiles.iter().filter(|(_, p)| !p.gone);
        live.map(|(id, p)| Profile {
            id: id.clone(),
            name: p.look.is.name.clone(),
            emoji: p.look.is.emoji.clone(),
            color: p.look.is.color,
            created: p.created,
            calls: p.calls.is,
            mentions: p.mentions.is,
            allowed: p.allowed.iter().filter(|(_, on)| on.is).map(|(t, _)| t.clone()).collect(),
            schedule: p.schedule.is,
        })
        .collect()
    }

    pub fn choice(&self) -> &Choice {
        &self.choice.is
    }

    /// Later than anything we know, whatever the clock says.
    fn stamp(&self, now: u64, by: &str) -> Stamp {
        let last = self.profiles.values().flat_map(Ours::stamps).chain([&self.choice.stamp]).map(|s| s.at).max().unwrap_or(0);
        Stamp { at: now.max(last.saturating_add(1)), by: by.into() }
    }

    /// Do `op`: the profile it made, if it did. Nothing changes if it can't
    /// be done. `now` is this device's clock and `by` the device.
    pub fn apply(&mut self, op: &Op, signal: &SignalProfiles, zone: &Zone, now: u64, by: &str) -> Result<Option<String>, &'static str> {
        let stamp = self.stamp(now, by);
        let said = |on: bool| Said { stamp: stamp.clone(), is: on };
        let mut made = None;
        match op {
            Op::Look { id, name, emoji, color } => {
                let name: String = name.trim().chars().take(MAX_NAME).collect();
                if name.is_empty() {
                    return Err(NO_NAME.text());
                }
                let list = self.list();
                if signal.usable().iter().chain(&list).any(|p| p.name == name && Some(&p.id) != id.as_ref()) {
                    return Err(NAME_TAKEN.text());
                }
                let id = match id {
                    Some(id) => id.clone(),
                    None if list.len() >= MAX_PROFILES => return Err(TOO_MANY.text()),
                    None => {
                        let id = uuid::Uuid::new_v4().simple().to_string();
                        let schedule = Said { stamp: stamp.clone(), is: Schedule::default() };
                        self.profiles.insert(id.clone(), Ours { created: now, calls: said(true), mentions: said(false), schedule, ..Default::default() });
                        made = Some(id.clone());
                        id
                    }
                };
                let p = self.own(&id)?;
                let color = color.map_or(if made.is_some() { crate::manifest::ROLE_COLORS[0] } else { p.look.is.color }, |c| c & 0xFF_FFFF);
                p.look = Said { stamp, is: Look { name, emoji: emoji.chars().take(32).collect(), color } };
            }
            Op::Calls { id, on } => self.own(id)?.calls = said(*on),
            Op::Mentions { id, on } => self.own(id)?.mentions = said(*on),
            Op::Schedule { id, schedule } => {
                let p = self.own(id)?;
                if schedule.days == 0 && schedule.on {
                    return Err(NO_DAYS.text());
                }
                if !schedule.sane() {
                    // Not translated: no app offers one that isn't.
                    return Err("that isn't a time");
                }
                p.schedule = Said { stamp, is: *schedule };
            }
            Op::Allow { id, who, on } => {
                let before = self.clone();
                let p = self.own(id)?;
                for t in who {
                    p.allowed.insert(t.clone(), said(*on));
                }
                if *on && packed(self).len() > ROOM {
                    *self = before;
                    return Err(TOO_MUCH.text());
                }
            }
            Op::Delete { id } => *self.own(id)? = Ours { gone: true, ..Default::default() },
            Op::On { id, how } => {
                let list = self.list();
                let p = signal.usable().iter().chain(&list).find(|p| p.id == *id).ok_or(GONE.text())?;
                let until = match how {
                    How::Open => p.schedule.running(zone, now).map(|(_, end)| end),
                    How::Hour => Some(now + 3_600_000),
                    How::Until { at } => Some(*at),
                };
                self.choice = Said { stamp, is: Choice { pick: Pick::On { id: id.clone(), until }, at: now, over: (signal.version, signal.hand()) } };
            }
            Op::Off => self.choice = Said { stamp, is: Choice { pick: Pick::Off, at: now, over: (signal.version, signal.hand()) } },
        }
        Ok(made)
    }

    fn own(&mut self, id: &str) -> Result<&mut Ours, &'static str> {
        if id.starts_with(FROM_SIGNAL) {
            return Err(SIGNALS.text());
        }
        self.profiles.get_mut(id).filter(|p| !p.gone).ok_or(GONE.text())
    }

    /// Signal's storage says something new: whether that's a later word than
    /// ours. Written down as a fact any of our devices would write, so it
    /// doesn't matter which of them reads the storage first, or whether one
    /// misses what it said in between. Whether anything changed.
    pub fn settle(&mut self, signal: &SignalProfiles) -> bool {
        let c = &self.choice.is;
        let said = signal.hand();
        if c.pick == Pick::Signals || signal.off || signal.version <= c.over.0 || said == c.over.1 {
            return false;
        }
        let later = match &said {
            // Its apps clear it by themselves, as one runs out.
            Hand::Nothing => false,
            // From before ours, only read after it.
            Hand::Off { at } => *at > c.at,
            Hand::On { until, .. } => until.is_none_or(|u| u > c.at),
        };
        let is = if later { Choice::default() } else { Choice { over: (signal.version, said), ..c.clone() } };
        self.choice = Said { stamp: Stamp { at: self.choice.stamp.at.saturating_add(1), by: String::new() }, is };
        true
    }

    fn sane(&self) -> bool {
        let text = |s: &str, most: usize| s.len() <= most;
        self.profiles.iter().all(|(id, p)| {
            !id.starts_with(FROM_SIGNAL) && text(id, 64) && text(&p.look.is.name, 4 * MAX_NAME) && text(&p.look.is.emoji, 128) && p.look.is.color <= 0xFF_FFFF && p.schedule.is.sane()
        }) && match &self.choice.is.pick {
            Pick::On { id, .. } => text(id, 128),
            _ => true,
        }
    }
}

// ---------------------------------------------------------- which one is on

/// The one that's on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Active {
    pub profile: Profile,
    /// When it goes off by itself (ms).
    pub until: Option<u64>,
}

/// Which one is on: at most one, by Signal-Android's rule
/// (`NotificationProfiles.getActiveProfile`). What was turned on by hand,
/// until its time; else the one made last of those whose schedule covers
/// now and began since anything was last turned on or off by hand.
pub fn active(ours: &Shared, signal: &SignalProfiles, zone: &Zone, now: u64) -> Option<Active> {
    let (on, at) = match &ours.choice.is {
        Choice { pick: Pick::On { id, until }, at, .. } => (Some((id.clone(), *until)), *at),
        Choice { pick: Pick::Off, at, .. } => (None, *at),
        Choice { pick: Pick::Signals, .. } => match signal.hand() {
            Hand::Nothing => (None, 0),
            Hand::Off { at } => (None, at),
            // Signal doesn't say when.
            Hand::On { id, until } => (Some((id, until)), 0),
        },
    };
    let mut all = ours.list();
    all.extend(signal.usable().iter().cloned());
    if let Some((id, until)) = on.filter(|(_, until)| until.is_none_or(|u| now < u)) {
        if let Some(profile) = all.iter().find(|p| p.id == id) {
            return Some(Active { profile: profile.clone(), until });
        }
    }
    // Made after now: the clock has been put back since.
    let held = if at > now { 0 } else { at };
    let scheduled = all.into_iter().filter_map(|p| {
        let (from, to) = p.schedule.running(zone, now)?;
        (from > held).then_some((p, to))
    });
    scheduled.max_by(|(a, _), (b, _)| (a.created, &a.id).cmp(&(b.created, &b.id))).map(|(profile, to)| Active { profile, until: Some(to) })
}

// ------------------------------------------------------ between our devices

/// How this payload begins (`backend::APP_PAYLOAD_MAGICS`).
pub const MAGIC: &[u8; 6] = b"sgnpr1";

/// What fits: Signal's text messages carry this much (`MAX_APP_PAYLOAD`),
/// less the magic and the length.
const ROOM: usize = crate::backend::MAX_APP_PAYLOAD - 10;

fn packed(s: &Shared) -> Vec<u8> {
    let mut packed = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::default());
    let _ = serde_json::to_writer(&mut packed, s);
    packed.finish().unwrap_or_default()
}

/// All we know each time, packed and padded, as the folders are
/// (`server_folders::encode`).
pub fn encode(s: &Shared) -> Vec<u8> {
    let packed = packed(s);
    let mut out = [&MAGIC[..], &(packed.len() as u32).to_be_bytes(), &packed].concat();
    match crate::backend::PAYLOAD_SIZES.iter().find(|b| **b >= out.len()) {
        Some(b) => out.resize(*b, 0),
        None => tracing::warn!("notification profiles: too much to tell our other devices ({} bytes)", out.len()),
    }
    out
}

pub fn is_profiles(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

/// None if it isn't one, or holds what we'd never have made.
pub fn decode(bytes: &[u8]) -> Option<Shared> {
    use std::io::Read;
    let (len, rest) = bytes.strip_prefix(MAGIC.as_slice())?.split_first_chunk::<4>()?;
    let packed = rest.get(..u32::from_be_bytes(*len) as usize)?;
    let mut json = vec![];
    flate2::read::DeflateDecoder::new(packed).take(4 << 20).read_to_end(&mut json).ok()?;
    serde_json::from_slice::<Shared>(&json).ok().filter(Shared::sane)
}

#[cfg(test)]
mod tests;
