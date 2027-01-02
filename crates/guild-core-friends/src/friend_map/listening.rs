//! What friends are listening to. Off until a friend is picked, one at a
//! time. What a phone's music app says is playing (Android's media
//! session) goes to them: a title, an artist and when. Never the
//! app, the album, a picture, a link or a position. iPhones only show it:
//! iOS tells an app nothing about another's music, but for Apple's own
//! player while ours is open.

use super::{words, Aci, FriendMap, Out, Payload, ShareMode};
use crate::lang::{self, Word};
use crate::{tr, word};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The most of a title or an artist that's sent.
pub const MAX_TEXT: usize = 80;
/// One skipped before this isn't listened to.
pub const SETTLE_MS: u64 = 20_000;
/// A change goes to a friend at most this often: a track is four minutes,
/// and each payload wakes their phone...
pub const GAP_MS: u64 = 10 * 60_000;
/// ...or this often while they look at our pin.
pub const GAP_WATCHED_MS: u64 = 30_000;
/// The same one still playing (a set, a podcast) is said again.
pub const RENEW_MS: u64 = 25 * 60_000;
/// Quiet this long is over.
pub const QUIET_MS: u64 = 2 * 60_000;
/// How long one shows without another word.
pub const SHOWN_MS: u64 = 30 * 60_000;
const RETRY_MS: u64 = 60_000;

/// Music apps that don't say they are one (Android's CATEGORY_AUDIO).
/// Only music apps count: a browser or a video app plays all sorts, and a
/// title from one could say what nobody meant to share.
const MUSIC: &[&str] = &[
    "com.spotify.music",
    "com.google.android.apps.youtube.music",
    "com.apple.android.music",
    "com.amazon.mp3",
    "com.aspiro.tidal",
    "deezer.android.app",
    "com.soundcloud.android",
    "com.bandcamp.android",
    "com.qobuz.music",
    "com.pandora.android",
    "com.maxmpz.audioplayer",
    "org.videolan.vlc.music",
];

/// What the phone's music app says.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Playing {
    /// Its package.
    pub app: String,
    /// It says it's an audio app.
    #[serde(default)]
    pub audio: bool,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
}

impl Playing {
    pub fn is_music(&self) -> bool {
        (self.audio || MUSIC.contains(&self.app.as_str())) && !self.title.trim().is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    pub t: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub a: String,
    /// When it was last on (ms). Not since when: that's theirs to know.
    /// While it's ours to send, since when.
    pub at: u64,
}

impl Track {
    fn same(&self, o: &Track) -> bool {
        (&self.t, &self.a) == (&o.t, &o.a)
    }
    /// As it may be shown: short, and one line.
    pub fn checked(mut self) -> Option<Track> {
        self.t = tidy(&self.t);
        self.a = tidy(&self.a);
        (!self.t.is_empty()).then_some(self)
    }
}

fn tidy(s: &str) -> String {
    let one: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).filter(|c| !unseen(*c)).collect();
    one.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_TEXT).collect()
}

/// Marks that turn text round, which would garble the line after.
fn unseen(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// Kept on disk.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Listening {
    /// Friends who see ours.
    #[serde(default)]
    pub with: BTreeSet<Aci>,
    /// Friends showing something of ours, to take back even after a restart.
    #[serde(default)]
    pub showing: BTreeMap<Aci, u64>,
}

/// Not kept: a song is over by the next start.
#[derive(Default)]
pub struct Memory {
    now: Option<Track>,
    /// Quiet since.
    quiet: Option<u64>,
    sent: HashMap<Aci, (u64, Track)>,
    wait: HashMap<Aci, u64>,
    heard: HashMap<Aci, Track>,
}

impl FriendMap {
    /// Why a friend we picked gets none of it for now. A song says what
    /// we're doing, so it goes only where our exact place does by our own
    /// choice: a trip shown to them doesn't count.
    fn listening_held(&self, who: &Aci, now: u64) -> Option<&'static str> {
        if self.state.muted.contains(who) {
            return Some(tr!("Not while they're muted", in "why a friend doesn't see what you listen to"));
        }
        let s = self.state.shares.get(who).filter(|s| s.until.is_none_or(|u| now < u));
        match s.and_then(|s| s.mode) {
            // A rule may hold it (gates.rs), on the device that sends.
            Some(ShareMode::Precise) if !self.is_source() || self.given_mode(who, now) == Some(ShareMode::Precise) => None,
            _ => Some(tr!("Only while they see exactly where you are", in "why a friend doesn't see what you listen to")),
        }
    }

    /// Let a friend see what we listen to, or stop.
    pub fn listen_with(&mut self, who: &Aci, on: bool, now: u64) -> Vec<Out> {
        let mut out = vec![];
        let l = &mut self.state.extras.listening;
        if on {
            l.with.insert(who.clone());
        } else {
            l.with.remove(who);
        }
        self.changed(&mut out);
        self.run(now, &mut out);
        out
    }

    /// Whether the phone should look at what's playing at all.
    pub fn listening_wanted(&self) -> bool {
        self.state.enabled && !self.state.extras.listening.with.is_empty()
    }

    /// What the phone's music app says now (None: nothing, or it's paused).
    pub fn playing(&mut self, p: Option<Playing>, now: u64) -> Vec<Out> {
        let track = p.filter(|p| p.is_music() && self.listening_wanted()).and_then(|p| Track { t: p.title, a: p.artist, at: now }.checked());
        let m = &mut self.extras.listening;
        match (track, &m.now) {
            (Some(t), Some(was)) if t.same(was) => m.quiet = None,
            (Some(t), _) => (m.now, m.quiet) = (Some(t), None),
            (None, Some(_)) => {
                m.quiet.get_or_insert(now);
            }
            (None, None) => {}
        }
        let mut out = vec![];
        self.run(now, &mut out);
        out
    }

    /// The demo's: on for a while already.
    pub fn playing_since(&mut self, p: &Playing, at: u64) {
        self.extras.listening.now = Track { t: p.title.clone(), a: p.artist.clone(), at }.checked();
    }

    pub(super) fn listening_due(&mut self, now: u64, out: &mut Vec<Out>) {
        let wanted = self.listening_wanted();
        let m = &mut self.extras.listening;
        if !wanted || m.quiet.is_some_and(|q| now.saturating_sub(q) >= QUIET_MS) {
            (m.now, m.quiet) = (None, None);
        }
        // One that has lapsed on their side needs no taking back.
        self.state.extras.listening.showing.retain(|_, at| now.saturating_sub(*at) < SHOWN_MS);
        let l = &self.state.extras.listening;
        let to: BTreeSet<Aci> = l.with.iter().filter(|a| self.listening_held(a, now).is_none()).cloned().collect();
        let m = &self.extras.listening;
        let free = |w: &HashMap<Aci, u64>, a: &Aci| w.get(a).is_none_or(|t| now >= *t);
        // Where a rule holds, taking it back would say when it began to: it
        // waits for the rough location, or, with nothing going out, lapses.
        let unsaid = |a: &Aci| l.with.contains(a) && (self.quiet_to(a, now) || (self.given_mode(a, now) == Some(ShareMode::Approximate) && self.sent.get(a).is_some_and(|s| s.mode == ShareMode::Precise)));
        let over: Vec<Aci> = l.showing.keys().filter(|a| (m.now.is_none() || !to.contains(*a)) && !unsaid(a) && free(&m.wait, a)).cloned().collect();
        let mut due = vec![];
        if let Some(t) = m.now.clone().filter(|t| m.quiet.is_none() && now.saturating_sub(t.at) >= SETTLE_MS) {
            for a in &to {
                let watched = self.watchers.get(a).is_some_and(|u| *u > now);
                let go = match self.extras.listening.sent.get(a) {
                    None => true,
                    Some((at, was)) => {
                        let since = now.saturating_sub(*at);
                        if was.same(&t) { since >= RENEW_MS } else { since >= if watched { GAP_WATCHED_MS } else { GAP_MS } }
                    }
                };
                if go && free(&self.extras.listening.wait, a) && self.is_friend(a, now) {
                    due.push((a.clone(), t.clone()));
                }
            }
        }
        for a in over {
            self.limiter.note(&a, now);
            self.state.extras.listening.showing.remove(&a);
            // The gap stands: pausing and playing on mustn't get round it.
            self.dirty = true;
            out.push(Out::send(a, Payload::Music { m: None }));
        }
        for (a, t) in due {
            if self.limiter.allow(&a, now, &self.timings.caps) {
                self.extras.listening.sent.insert(a.clone(), (now, t.clone()));
                self.state.extras.listening.showing.insert(a.clone(), now);
                self.dirty = true;
                out.push(Out::send(a, Payload::Music { m: Some(Track { at: now, ..t }) }));
            }
        }
    }

    pub(super) fn listening_heard(&mut self, from: &Aci, t: Option<Track>, now: u64) {
        let h = &mut self.extras.listening.heard;
        match t.and_then(Track::checked) {
            Some(t) => {
                // It may have waited for this phone to wake: it's as old as it
                // says, and an older one doesn't undo a newer.
                let at = t.at.min(now);
                if h.get(from).is_none_or(|had| had.at <= at) {
                    h.insert(from.clone(), Track { at, ..t });
                }
            }
            None => {
                h.remove(from);
            }
        }
    }

    pub(super) fn listening_failed(&mut self, to: &Aci, stop: bool, now: u64) {
        self.extras.listening.wait.insert(to.clone(), now + RETRY_MS);
        if stop {
            self.state.extras.listening.showing.insert(to.clone(), now);
        } else {
            self.extras.listening.sent.remove(to);
        }
    }

    pub(super) fn listening_forget(&mut self, who: &Aci) {
        self.extras.listening.heard.remove(who);
    }

    pub(super) fn listening_off(&mut self) {
        self.extras.listening.heard.clear();
    }

    /// "Listening to Nightswimming by The Owls", while it lasts.
    pub fn listening_line(&self, who: &Aci, now: u64) -> Option<String> {
        let t = self.extras.listening.heard.get(who)?;
        let since = now.saturating_sub(t.at);
        if since >= SHOWN_MS {
            return None;
        }
        let line = if t.a.is_empty() { tr!("Listening to {title}", in "a friend: a song", title = t.t) } else { tr!("Listening to {title} by {artist}", in "a friend: a song", title = t.t, artist = t.a) };
        // We hear of a change at most every ten minutes: say how old it is.
        Some(if since < 5 * 60_000 { line } else { lang::facts([line, words::ago(t.at, now)]) })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    pub aci: Aci,
    pub name: String,
    pub on: bool,
    /// What they're listening to, if they show us.
    pub line: Option<String>,
    /// Picked, but they get nothing for now: why.
    pub held: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ListeningView {
    pub title: &'static str,
    pub intro: &'static str,
    pub nobody: &'static str,
    pub rows: Vec<Row>,
    /// What we'd send: "Now: …".
    pub now: Option<String>,
    /// Before Android's notification access is asked for.
    pub ask: Ask,
    /// On a phone that can't.
    pub cannot: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Ask {
    pub title: Word,
    pub body: [Word; 4],
    pub go: Word,
    pub not_now: Word,
    /// Chosen, but not allowed (any more).
    pub missing: Word,
    pub settings: Word,
}

const ASK: Ask = Ask {
    title: word!("Android needs a big permission for this", in "for friends to see what you listen to"),
    body: [
        // For translators: "notification access" as Android's settings call
        // it in your language.
        word!("To say what's playing, Android asks for notification access. It would let sigcord read all your notifications, and dismiss them."),
        word!("sigcord doesn't. It asks Android to pass it no notifications at all, and only looks at which song your music app is playing. Browsers and video apps are left out.", in "after: It would let sigcord read all your notifications, and dismiss them."),
        word!("The song's title and artist go to the friends you picked, end-to-end encrypted, at most every 10 minutes. Nobody else gets them."),
        // For translators: "App info" and "Allow restricted settings" as
        // Android calls them in your language.
        word!("If the switch is grey, open sigcord's App info, tap the three dots, then Allow restricted settings. You can turn it off in Android's settings whenever you like."),
    ],
    go: word!("Open settings", in "a button: Android's"),
    not_now: word!("Not now", in "a button: don't open Android's settings"),
    missing: word!("Your friends don't see your music: notification access is off."),
    settings: word!("Open settings", in "a button: Android's"),
};

impl FriendMap {
    pub fn listening_view(&self, now: u64, name: &dyn Fn(&Aci) -> String) -> ListeningView {
        let l = &self.state.extras.listening;
        let mut friends: BTreeSet<&Aci> = self.state.heard.keys().chain(self.state.shares.keys()).filter(|a| self.is_friend(a, now)).collect();
        friends.extend(&l.with);
        let mut rows: Vec<Row> = friends.into_iter().map(|a| Row { aci: a.clone(), name: name(a), on: l.with.contains(a), line: self.listening_line(a, now), held: self.listening_held(a, now).filter(|_| l.with.contains(a)) }).collect();
        rows.sort_by_key(|r| (r.line.is_none(), r.name.to_lowercase()));
        ListeningView {
            title: tr!("Listening", in "a page of the friend map: what friends and you listen to"),
            intro: tr!("Friends you pick see the song and artist your music app is playing, while they also see exactly where you are. Each friend separately; they don't have to show you theirs."),
            nobody: tr!("Friends on your map show here."),
            rows,
            now: self.extras.listening.now.as_ref().map(|t| if t.a.is_empty() { tr!("Now: {title}", in "the song you're listening to", title = t.t) } else { tr!("Now: {title} by {artist}", in "the song you're listening to", title = t.t, artist = t.a) }),
            ask: ASK,
            cannot: tr!("sigcord can't see what this device is playing, so friends can't see your music from here. You see theirs."),
        }
    }
}
