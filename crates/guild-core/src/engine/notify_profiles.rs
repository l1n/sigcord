//! Notification profiles in the engine (see DESIGN.md, Notification
//! profiles): Signal's and ours, which is on, and what it lets through.
//! Asked as each thing comes, by this device's clock, so nothing has to
//! happen when one starts or ends.

use super::told::Told;
use super::*;
use crate::local_clock::Zone;
use crate::notify_profiles::page::{self, Allowed, List, Naming, Page, Place, Reading, Sign};
use crate::notify_profiles::{active, Active, Kind, Op, Shared, SignalProfiles, Target};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Profiles {
    #[serde(default, skip_serializing_if = "Shared::is_empty")]
    shared: Shared,
    /// Signal's, as last read.
    #[serde(default, skip_serializing_if = "SignalProfiles::is_empty")]
    signal: SignalProfiles,
    #[serde(flatten)]
    told: Told,
    /// The one on when the apps last heard, and until when: they hear when
    /// that's another.
    #[serde(skip)]
    drawn: Option<(String, Option<u64>)>,
}

impl Profiles {
    pub fn is_empty(&self) -> bool {
        self.shared.is_empty() && self.signal.is_empty() && self.told == Told::default()
    }
}

impl Engine {
    pub fn set_zone(&mut self, zone: Zone) {
        self.zone = zone;
    }

    pub(crate) fn active_profile(&self) -> Option<Active> {
        active(&self.profiles.shared, &self.profiles.signal, &self.zone, now_ms())
    }

    /// What a chat is in for a profile: itself, and its server.
    fn profile_places(&self, g: &GroupId) -> Vec<Target> {
        let server = self.server_of_group(g).map(|m| Target::Server(m.server_id.0.clone()));
        std::iter::once(Target::Chat(*g)).chain(server).collect()
    }

    /// Whether the notification profile that's on, if one is, lets this
    /// through from a chat.
    pub(crate) fn profile_lets(&self, g: &GroupId, kind: Kind) -> bool {
        self.active_profile().is_none_or(|a| a.profile.lets(&self.profile_places(g), kind))
    }

    /// The same for a message. Any mention that counts in the badge is one,
    /// a reply to us too, as in Signal.
    pub(super) fn profile_lets_message(&self, g: &GroupId, msg: &StoredMessage) -> bool {
        self.active_profile().is_none_or(|a| {
            let mentions = || self.mention_in(g, &msg.author, msg.sent_at, &msg.body, &msg.ranges, msg.quote.as_ref()).is_some();
            let kind = match () {
                _ if msg.call.is_some() => Kind::Call,
                _ if mentions() => Kind::Mention,
                _ => Kind::Message,
            };
            a.profile.lets(&self.profile_places(g), kind)
        })
    }

    /// Do `op`: the profile it made, if it did.
    pub(crate) fn change_profile(&mut self, op: &Op) -> Result<Option<String>, &'static str> {
        let by = self.device.clone().unwrap_or_default();
        let p = &mut self.profiles;
        let made = p.shared.apply(op, &p.signal, &self.zone, now_ms(), &by)?;
        p.told.untold = true;
        self.state_dirty = true;
        self.profile_drawn();
        Ok(made)
    }

    /// What the apps draw by now is what's on now.
    fn profile_drawn(&mut self) -> bool {
        let now = self.active_profile().map(|a| (a.profile.id, a.until));
        std::mem::replace(&mut self.profiles.drawn, now.clone()) != now
    }

    /// Another is on, or none is, since the apps last heard: one started or
    /// ended by the clock. Often (the save loop's).
    pub(crate) fn profile_news(&mut self) -> Option<Change> {
        self.profile_drawn().then_some(Change::NotifyProfiles)
    }

    /// A new reading of Signal's.
    pub(super) fn signals_profiles(&mut self, theirs: SignalProfiles) -> Vec<Change> {
        let p = &mut self.profiles;
        if theirs == p.signal {
            return vec![];
        }
        let news = SignalProfiles { version: p.signal.version, ..theirs.clone() } != p.signal;
        p.signal = theirs;
        p.told.untold |= p.shared.settle(&p.signal);
        self.state_dirty = true;
        self.profile_drawn();
        if news { vec![Change::NotifyProfiles] } else { vec![] }
    }

    // ------------------------------------------------------- what's drawn

    fn reading(&self, clock24: bool) -> Reading<'_> {
        Reading { zone: &self.zone, now: now_ms(), clock24 }
    }

    pub fn profile_list(&self, clock24: bool) -> List {
        page::list(&self.profiles.shared, &self.profiles.signal, self.active_profile().as_ref(), &self.reading(clock24))
    }

    pub fn profile_sign(&self, clock24: bool) -> Option<Sign> {
        self.active_profile().map(|a| page::sign(&a, &self.reading(clock24)))
    }

    fn profile_of(&self, id: &str) -> Option<crate::notify_profiles::Profile> {
        self.profiles.shared.list().into_iter().chain(self.profiles.signal.usable().iter().cloned()).find(|p| p.id == id)
    }

    pub fn profile_page(&self, id: &str, clock24: bool) -> Option<Page> {
        let p = self.profile_of(id)?;
        Some(page::page(&p, self.active_profile().as_ref(), &self.reading(clock24), |t| self.profile_place(t)))
    }

    pub fn profile_naming(&self, id: Option<&str>) -> Naming {
        page::naming(id.and_then(|id| self.profile_of(id)).as_ref())
    }

    /// What a target is called here, if we know it.
    fn profile_place(&self, t: &Target) -> Option<Place> {
        match t {
            Target::Server(id) => self.servers.get(&ServerId(id.clone())).map(|s| Place { name: s.manifest.name.clone(), kind: "server".into(), server: Some(id.clone()), ..Default::default() }),
            Target::Chat(g) => {
                let group = Some(g.to_base64());
                if let Some(peer) = dm_peer(g) {
                    return Some(Place { name: self.dm_name(&peer), kind: "dm".into(), under: crate::share::SIGNAL.into(), peer: Some(peer.0), group, ..Default::default() });
                }
                match self.locate(g) {
                    Some((s, Some(c))) => {
                        let m = &s.manifest;
                        Some(Place { name: c.name.clone(), kind: in_common::kind_name(c).into(), under: m.name.clone(), server: Some(m.server_id.0.clone()), group, ..Default::default() })
                    }
                    Some((_, None)) => None,
                    None => self.groups.get(g).map(|x| Place { name: x.title.clone(), kind: "group".into(), under: crate::share::SIGNAL.into(), group, ..Default::default() }),
                }
            }
        }
    }

    /// Whom and what can be let through, for `id`'s picker, by a search:
    /// our servers in the rail's order, Signal's chats, then people we've no
    /// chat with, then each server's channels.
    pub fn profile_places_for(&self, id: &str, query: &str) -> Vec<Allowed> {
        let Some(p) = self.profile_of(id).filter(|p| !p.from_signal()) else { return vec![] };
        let servers = self.servers_view();
        let mut all: Vec<Target> = servers.iter().filter(|s| s.id != HOME).map(|s| Target::Server(s.id.clone())).collect();
        let chats = |s: &str| -> Vec<Target> {
            let tree = self.channels_view(s);
            let mine = tree.categories.into_iter().flat_map(|c| c.channels).filter(|c| c.joined && !c.note_to_self);
            mine.filter_map(|c| GroupId::from_base64(&c.group).ok()).map(Target::Chat).collect()
        };
        all.extend(chats(HOME));
        let mut people: Vec<(String, Target)> = self
            .contacts
            .values()
            .filter(|c| !c.name.is_empty() && c.aci != self.me && !self.is_blocked(&c.aci))
            .filter_map(|c| Some((c.name.to_lowercase(), Target::Chat(crate::ids::dm_group(&c.aci)?))))
            .filter(|(_, t)| !all.contains(t))
            .collect();
        people.sort();
        all.extend(people.into_iter().map(|(_, t)| t));
        for s in servers.iter().filter(|s| s.id != HOME) {
            all.extend(chats(&s.id));
        }
        all.into_iter()
            .filter_map(|t| Some((self.profile_place(&t)?, t)))
            .filter(|(place, _)| crate::new_message::finds(query, &[&place.name, &place.under]))
            .map(|(place, t)| {
                let on = p.allowed.contains(&t);
                Allowed { place, on, op: Some(Op::Allow { id: p.id.clone(), who: vec![t], on: !on }) }
            })
            .collect()
    }

    // ------------------------------------------------- our other devices

    pub(crate) fn profiles_to_tell(&self) -> Option<Shared> {
        let p = &self.profiles;
        p.told.due(self.device.as_deref(), p.shared.is_empty(), self.wall()).then(|| p.shared.clone())
    }

    /// They've been told `told`, or can't be. What changed meanwhile waits.
    pub(crate) fn profiles_told(&mut self, told: &Shared) {
        let (all, now) = (self.profiles.shared == *told, self.wall());
        self.profiles.told.told(all, self.device.as_deref(), now);
        self.state_dirty = true;
    }

    pub(crate) fn ask_profiles(&mut self) {
        self.profiles.told.ask();
        self.state_dirty = true;
    }

    /// What another of our devices knows. It hears back whatever it didn't.
    pub(crate) fn profiles_heard(&mut self, theirs: &Shared) -> Vec<Change> {
        let p = &mut self.profiles;
        let mut changed = p.shared.merge(theirs);
        // It may not have read what we have of Signal's.
        changed |= p.shared.settle(&p.signal);
        let untold = p.shared != *theirs;
        self.state_dirty |= changed || untold || p.told.untold;
        p.told.untold = untold;
        self.profile_drawn();
        if changed { vec![Change::NotifyProfiles] } else { vec![] }
    }
}
