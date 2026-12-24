//! What the sign-ups remember, and every rule about them, with the time
//! passed in so the tests can move it: the open page's challenges, the
//! caps, dedupe, each sign-up's own page, and the queue the Mac works
//! through (docs/design/ios-signup.md).
//!
//! A state.json from before the open link reads: its personal links are
//! dropped, and its sign-ups keep who asked (`aci`), so they still get
//! their install link over Signal as they were promised. One from before
//! the page's notifications reads too, and an older guild-admind reads
//! ours: it passes over `tell`, and its next save drops it.

use serde::{Deserialize, Serialize};

pub const DAY: u64 = 86_400;
/// A profile's challenge works this long after it's downloaded.
pub const CHALLENGE_SECS: u64 = 30 * 60;
/// Times one member can ask the bot for the link in a day; past it the bot
/// stays quiet.
pub const ASKS_PER_DAY: usize = 3;
/// iPhones a team can register in a membership year.
pub const PLACES: u32 = 100;
/// Answered challenges kept (until they'd have expired anyway), at most.
const MAX_USED: usize = 4096;
/// Devices told about one sign-up, at most: the iPhone, and a computer
/// its page is open on.
pub const MAX_TELL: usize = 2;

/// The caps, from the config.
#[derive(Debug, Clone, PartialEq)]
pub struct Limits {
    /// New iPhones taken in a UTC day.
    pub daily_cap: u32,
    /// Places kept unused: no new iPhone is taken if it would leave fewer
    /// of the year's 100.
    pub floor: u32,
    /// Model ids taken (by prefix): ["iPhone"].
    pub products: Vec<String>,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { daily_cap: 5, floor: 10, products: vec!["iPhone".into()] }
    }
}

impl Limits {
    /// The count of used places at which new iPhones stop.
    pub fn stop(&self) -> u32 {
        PLACES.saturating_sub(self.floor)
    }
}

/// Where a sign-up is.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    /// Sent by the iPhone; the Mac hasn't been to Apple with it yet.
    Queued,
    /// Registered at Apple by the Mac.
    Registered,
    /// Apple had it already (costs nothing).
    Known,
    /// Apple refused it.
    Failed,
    /// In a build that's out.
    Told,
}

impl Stage {
    /// Waiting for the Mac (to register, or to build and tell).
    pub fn open(self) -> bool {
        matches!(self, Stage::Queued | Stage::Registered | Stage::Known)
    }
}

/// Where a push service takes a push for one device (push.rs), as its
/// browser gave it. Whoever has it can address that device, so it never
/// prints: no log gets it by accident.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct Endpoint(pub String);

impl std::fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Endpoint(…)")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub id: u64,
    pub udid: String,
    pub product: String,
    #[serde(default)]
    pub version: String,
    /// Who asked, for sign-ups through the bot's personal links (before
    /// the open link): their ACI, and the name Signal gave. Empty for the
    /// open link's, which come from nobody in particular.
    #[serde(default)]
    pub aci: String,
    #[serde(default)]
    pub who: String,
    pub at: u64,
    /// A UDID not signed up before: it may cost one of the year's places.
    pub new: bool,
    pub stage: Stage,
    #[serde(default)]
    pub note: String,
    /// The sign-up's own page, `/s/<page>`. Empty for one from before the
    /// open link until that iPhone signs up again.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub page: String,
    /// Devices whose page asked to be told when it's done (push.rs), until
    /// each has been.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tell: Vec<Endpoint>,
}

/// The last build out, as the Mac said: what the sign-up pages offer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Release {
    pub version: String,
    pub build: String,
    /// The install page.
    pub url: String,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
pub struct State {
    /// What the challenges are made with (hex, 244 random bits), made once.
    #[serde(default)]
    pub key: String,
    /// Every sign-up taken, kept for dedupe (at most a few hundred a year).
    #[serde(default)]
    pub entries: Vec<Entry>,
    /// iPhones registered at Apple, as the Mac last counted them. Until it
    /// has, no new iPhone is taken: we can't know how many places are left.
    #[serde(default)]
    pub apple_used: Option<u32>,
    /// Who asked the bot for the link when, over the last day.
    #[serde(default)]
    pub asks: Vec<(String, u64)>,
    /// Profiles already answered (their visit), and until when their
    /// challenge would have worked: each works once.
    #[serde(default)]
    pub used: Vec<(String, u64)>,
    #[serde(default)]
    pub release: Option<Release>,
    /// The developer has been told sign-ups stopped (until they reopen).
    #[serde(default)]
    pub stop_told: bool,
    /// The day (since 1970, UTC) the developer last heard today's cap was
    /// reached: once a day is enough.
    #[serde(default)]
    pub full_told: u64,
    #[serde(default)]
    pub next_id: u64,
}

/// Why an iPhone isn't taken, or the bot doesn't answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum No {
    /// Asked the bot too often today: no answer at all.
    Quiet,
    /// The Mac hasn't counted Apple's devices yet.
    NotOpen,
    /// Taking it would leave fewer places than the floor.
    Closed,
    /// Today's cap is reached.
    Full,
    /// The challenge is wrong, used or too old.
    Expired,
    /// Not an iPhone (by its model id).
    NotIphone,
}

/// What a sign-up's page says.
#[derive(Debug, Clone, PartialEq)]
pub enum Where {
    /// Queued for the Mac; `held` if the Mac has held it back.
    Waiting { held: bool },
    /// Registered; the build with it isn't out yet.
    Building,
    /// In a build that's out.
    Ready(Release),
    /// Apple refused it.
    Refused,
}

impl Where {
    /// Nothing more will change: what those who asked are told of.
    pub fn done(&self) -> bool {
        matches!(self, Where::Ready(_) | Where::Refused)
    }

    /// For the page's worker (worker.js), which has words for the last two.
    pub fn name(&self) -> &'static str {
        match self {
            Where::Waiting { .. } => "waiting",
            Where::Building => "building",
            Where::Ready(_) => "ready",
            Where::Refused => "refused",
        }
    }
}

/// Equal, without stopping at the first difference.
pub fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// A visit as we make them: until when its challenge works, a dash, 32 hex.
pub fn visit_until(v: &str) -> Option<u64> {
    let (until, nonce) = v.split_once('-')?;
    let ok = (1..=12).contains(&until.len()) && until.bytes().all(|b| b.is_ascii_digit()) && nonce.len() == 32 && nonce.bytes().all(|b| b.is_ascii_hexdigit());
    ok.then(|| until.parse().ok()).flatten()
}

/// A sign-up page's token as we make them: 64 hex.
pub fn page_ok(t: &str) -> bool {
    t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit())
}

impl State {
    /// Year's places in use: Apple's count, plus new ones not there yet.
    pub fn used(&self) -> u32 {
        let waiting = self.entries.iter().filter(|e| e.new && e.stage == Stage::Queued).count() as u32;
        self.apple_used.unwrap_or(0) + waiting
    }

    /// Places left this membership year, once the Mac has counted.
    pub fn left(&self) -> Option<u32> {
        self.apple_used.map(|_| PLACES.saturating_sub(self.used()))
    }

    /// New iPhones taken today.
    pub fn today(&self, now: u64) -> u32 {
        self.entries.iter().filter(|e| e.new && e.stage != Stage::Failed && e.at / DAY == now / DAY).count() as u32
    }

    /// Whether a new iPhone could be taken now.
    pub fn room(&self, now: u64, lim: &Limits) -> Result<(), No> {
        if self.apple_used.is_none() {
            return Err(No::NotOpen);
        }
        if self.used() >= lim.stop() {
            return Err(No::Closed);
        }
        if self.today(now) >= lim.daily_cap {
            return Err(No::Full);
        }
        Ok(())
    }

    /// An update-group member asks the bot for the link: whether it answers
    /// (at most [`ASKS_PER_DAY`] times a day each).
    pub fn ask(&mut self, aci: &str, now: u64) -> Result<(), No> {
        self.asks.retain(|(_, at)| at + DAY > now);
        if self.asks.iter().filter(|(a, _)| a == aci).count() >= ASKS_PER_DAY {
            return Err(No::Quiet);
        }
        self.asks.push((aci.to_string(), now));
        Ok(())
    }

    /// The challenge a visit's profile carries: a MAC of the visit (so
    /// nothing is stored when the page is opened), 128 bits as hex.
    pub fn challenge(&self, visit: &str) -> String {
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, self.key.as_bytes());
        let tag = ring::hmac::sign(&key, format!("sigcord sign-up challenge\0{visit}").as_bytes());
        tag.as_ref()[..16].iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Someone downloads the profile: a new visit (its id and challenge),
    /// from `nonce` (fresh randomness). Nothing is kept.
    pub fn visit(&self, nonce: &str, now: u64) -> (String, String) {
        let v = format!("{}-{nonce}", now + CHALLENGE_SECS);
        let c = self.challenge(&v);
        (v, c)
    }

    /// Whether a visit's challenge could still be answered.
    pub fn live(&self, visit: &str, now: u64) -> bool {
        visit_until(visit).is_some_and(|until| now <= until) && !self.used.iter().any(|(v, _)| v == visit)
    }

    /// The iPhone answers its visit's profile: the sign-up it lands on (a
    /// new one queued, or the one it had: `again`), or why not. `page` is
    /// the new page's token, if one is needed. The challenge is spent
    /// either way, once it's right.
    pub fn answer(&mut self, visit: &str, a: &super::profile::Answer, page: String, now: u64, lim: &Limits) -> Result<(Entry, bool), No> {
        self.used.retain(|(_, until)| *until >= now);
        if !self.live(visit, now) || !same(&self.challenge(visit), &a.challenge) {
            return Err(No::Expired);
        }
        self.used.push((visit.to_string(), visit_until(visit).unwrap_or(now)));
        if self.used.len() > MAX_USED {
            self.used.remove(0);
        }
        if !lim.products.iter().any(|p| a.product.starts_with(p.as_str())) {
            return Err(No::NotIphone);
        }
        // The same iPhone again costs nothing: back to its own page.
        if let Some(e) = self.entries.iter_mut().rev().find(|e| e.udid == a.udid && e.stage != Stage::Failed) {
            if e.page.is_empty() {
                e.page = page;
            }
            return Ok((e.clone(), true));
        }
        self.room(now, lim)?;
        self.next_id += 1;
        let e = Entry {
            id: self.next_id,
            udid: a.udid.clone(),
            product: a.product.clone(),
            version: a.version.clone(),
            aci: String::new(),
            who: String::new(),
            at: now,
            new: true,
            stage: Stage::Queued,
            note: String::new(),
            page,
            tell: Vec::new(),
        };
        self.entries.push(e.clone());
        Ok((e, false))
    }

    /// The sign-up whose page this is.
    pub fn page(&self, token: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| !e.page.is_empty() && same(&e.page, token))
    }

    /// What a sign-up's page says now.
    pub fn where_is(&self, e: &Entry) -> Where {
        match e.stage {
            Stage::Queued => Where::Waiting { held: !e.note.is_empty() },
            Stage::Registered | Stage::Known => Where::Building,
            // Builds take in every registered iPhone, so the last one out
            // has it. Told before the server knew the build: the Mac says
            // at its next sync.
            Stage::Told => self.release.clone().map_or(Where::Building, Where::Ready),
            Stage::Failed => Where::Refused,
        }
    }

    /// The device at `to` asks, from this sign-up's page, to be told when
    /// it's done. False if it's done already: the page says so itself. Past
    /// [`MAX_TELL`], the one that asked first goes.
    pub fn tell(&mut self, token: &str, to: Endpoint) -> bool {
        let Some(e) = self.page(token) else { return false };
        if self.where_is(e).done() {
            return false;
        }
        let id = e.id;
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
            if !e.tell.contains(&to) {
                e.tell.push(to);
                let over = e.tell.len().saturating_sub(MAX_TELL);
                e.tell.drain(..over);
            }
        }
        true
    }

    /// Who is still to be told, now that their sign-up is done.
    pub fn to_tell(&self) -> Vec<(u64, Endpoint)> {
        self.entries.iter().filter(|e| !e.tell.is_empty() && self.where_is(e).done()).flat_map(|e| e.tell.iter().map(|t| (e.id, t.clone()))).collect()
    }

    /// Told (or given up on): forgotten.
    pub fn told(&mut self, id: u64, to: &Endpoint) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
            e.tell.retain(|t| t != to);
        }
    }

    /// What the Mac has still to do.
    pub fn pending(&self) -> Vec<&Entry> {
        self.entries.iter().filter(|e| e.stage.open()).collect()
    }

    /// The Mac's results from Apple, and Apple's count. Only open entries
    /// move, and only to Registered, Known or Failed. Returns the ones that
    /// failed.
    pub fn report(&mut self, apple_used: u32, results: &[(u64, Stage, String)], lim: &Limits) -> Vec<Entry> {
        let mut failed = Vec::new();
        for (id, stage, note) in results {
            if !matches!(stage, Stage::Registered | Stage::Known | Stage::Failed) {
                continue;
            }
            if let Some(e) = self.entries.iter_mut().find(|e| e.id == *id && e.stage.open()) {
                e.stage = *stage;
                e.note = note.chars().filter(|c| !c.is_control()).take(300).collect();
                if *stage == Stage::Failed {
                    failed.push(e.clone());
                }
            }
        }
        self.apple_used = Some(apple_used);
        if self.used() < lim.stop() {
            self.stop_told = false;
        }
        failed
    }

    /// The Mac held a queued sign-up back (its own cap or stop): the
    /// reason is kept, and the entry returned only when the reason is new,
    /// so the developer hears once, not at every sync.
    pub fn hold(&mut self, id: u64, why: &str) -> Option<Entry> {
        let why: String = why.chars().filter(|c| !c.is_control()).take(200).collect();
        let e = self.entries.iter_mut().find(|e| e.id == id && e.stage == Stage::Queued)?;
        if why.is_empty() || e.note == why {
            return None;
        }
        e.note = why;
        Some(e.clone())
    }

    /// These are in a build that's out. Returns those that moved.
    pub fn release(&mut self, ids: &[u64]) -> Vec<Entry> {
        let mut told = Vec::new();
        for e in self.entries.iter_mut().filter(|e| ids.contains(&e.id) && matches!(e.stage, Stage::Registered | Stage::Known)) {
            e.stage = Stage::Told;
            told.push(e.clone());
        }
        told
    }

    /// Whether the developer should hear now that sign-ups stopped (once).
    pub fn stop_news(&mut self, lim: &Limits) -> bool {
        if self.apple_used.is_some() && self.used() >= lim.stop() && !self.stop_told {
            self.stop_told = true;
            return true;
        }
        false
    }

    /// Whether the developer should hear now that today's cap is reached
    /// (once a day).
    pub fn full_news(&mut self, now: u64) -> bool {
        if self.full_told == now / DAY {
            return false;
        }
        self.full_told = now / DAY;
        true
    }
}
