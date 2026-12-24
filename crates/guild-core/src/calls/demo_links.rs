//! The demo's call links: a call server of its own, made up, so the list,
//! every state a link can be in, and a call people ask to join can be seen
//! without Signal's.

use super::links::{LinkChange, LinkFail, LinkKey, NOT_A_LINK};
use super::*;

/// What the made-up call server has.
#[derive(Default)]
pub(super) struct DemoLinks {
    links: std::collections::HashMap<GroupId, (CallLinkInfo, Vec<u8>)>,
    /// Who's at the door of the call we're in, on our own link.
    pub(super) asking: Vec<Aci>,
    /// Who asks to join a call on our link once we're in it.
    regulars: Vec<Aci>,
    /// The next request fails so.
    fail: Option<LinkFail>,
}

const DAY: u64 = 24 * 60 * 60 * 1000;

/// A link that isn't ours, whose admin lets us in after a moment.
pub fn their_demo_link() -> String {
    demo_key(200).link()
}

fn demo_key(seed: u8) -> LinkKey {
    LinkKey::from_bytes(&(0..16).map(|i| seed.wrapping_add(i * 7)).collect::<Vec<u8>>()).expect("a good key")
}

impl DemoCalls {
    /// Links made before this run, one in each state, and people who'll ask
    /// to join a call on one of ours.
    pub fn seed_links(&self) {
        let now = ids::now_ms();
        let me = self.client.me();
        let mut people: Vec<Aci> = self.client.servers().iter().filter_map(|s| self.client.manifest(&crate::ids::ServerId(s.id.clone()))).flat_map(|m| m.members.keys().cloned().collect::<Vec<_>>()).filter(|a| *a != me).collect();
        people.sort();
        people.dedup();
        people.truncate(2);
        let info = |seed: u8, name: &str, approval: bool| {
            let key = demo_key(seed);
            CallLinkInfo { link: key.link(), room: key.room(), name: name.into(), approval, revoked: false, expires_at: now + 90 * DAY }
        };
        let passkey = |i: &CallLinkInfo| i.room.0[..16].to_vec();
        let (board, open) = (info(3, "Board meeting", true), info(40, "Open house", false));
        let expired = CallLinkInfo { expires_at: now - DAY, ..info(80, "Summer party", true) };
        let (gone, lost) = (info(120, "Old planning call", true), info(160, "Reading group", true));
        let theirs = info(200, "Guild council", true);
        // Oldest first: the list shows the newest at the top.
        for (i, made) in [&lost, &gone, &expired, &open, &board].into_iter().enumerate() {
            if made.room != lost.room {
                let _ = self.client.keep_link_passkey(&made.room, &passkey(made));
            }
            let _ = self.client.link_seeded(made, now - DAY * (5 - i as u64));
        }
        let mut l = self.links.lock().unwrap();
        for i in [board, open, expired, lost, theirs] {
            let key = passkey(&i);
            l.links.insert(i.room, (i, key));
        }
        l.regulars = people;
    }

    /// The next request about a link fails so (tests).
    pub fn fail_next_link(&self, fail: LinkFail) {
        self.links.lock().unwrap().fail = Some(fail);
    }

    /// Someone asks to join the call we're in on our own link.
    pub fn ask_to_join(&self, who: &Aci) {
        let mut l = self.links.lock().unwrap();
        if !l.asking.contains(who) {
            l.asking.push(who.clone());
        }
        let asking = l.asking.clone();
        drop(l);
        self.say_asking(asking);
    }

    fn say_asking(&self, who: Vec<Aci>) {
        if let Some((group, _)) = self.group.lock().unwrap().as_ref() {
            let _ = self.events.send(CallEvent::JoinRequests { group: *group, who });
        }
    }

    pub(super) fn answer_asking(&self, who: &Aci, let_in: bool) {
        let asking = {
            let mut l = self.links.lock().unwrap();
            let Some(i) = l.asking.iter().position(|a| a == who) else { return };
            l.asking.remove(i);
            l.asking.clone()
        };
        if let_in {
            self.group_join_by(who, false);
        }
        self.say_asking(asking);
    }

    pub(super) fn put_out(&self, who: &Aci) {
        let mut g = self.group.lock().unwrap();
        let Some((group, people)) = g.as_mut() else { return };
        people.retain(|p| p.who != *who);
        let _ = self.events.send(CallEvent::GroupPeople { group: *group, people: people.clone() });
    }

    pub(super) fn make_link(&self, name: &str) -> Result<CallLinkInfo, String> {
        if let Some(f) = self.links.lock().unwrap().fail.take() {
            return Err(f.words());
        }
        // RingRTC takes no key with four letters the same in a row.
        let key = std::iter::repeat_with(|| LinkKey::from_bytes(uuid::Uuid::new_v4().as_bytes())).flatten().next().expect("one in a few");
        let info = CallLinkInfo { link: key.link(), name: links::clean_name(name), approval: true, revoked: false, expires_at: ids::now_ms() + 90 * DAY, room: key.room() };
        let passkey = uuid::Uuid::new_v4().as_bytes().to_vec();
        self.client.keep_link_passkey(&info.room, &passkey).map_err(|_| words::LINK_NOT_KEPT.to_string())?;
        self.links.lock().unwrap().links.insert(info.room, (info.clone(), passkey));
        self.client.link_made(&info).map_err(|e| e.to_string())?;
        Ok(info)
    }

    pub(super) fn read_link(&self, link: &str) -> Result<CallLinkInfo, LinkFail> {
        let room = LinkKey::parse(link).ok_or_else(|| LinkFail::Other(NOT_A_LINK.into()))?.room();
        let mut l = self.links.lock().unwrap();
        match l.fail.take() {
            Some(f) => Err(f),
            None => l.links.get(&room).map(|(i, _)| i.clone()).ok_or(LinkFail::Status(404)),
        }
    }

    pub(super) fn change_link(&self, link: &str, passkey: &[u8], change: &LinkChange) -> Result<Option<CallLinkInfo>, LinkFail> {
        let room = LinkKey::parse(link).ok_or_else(|| LinkFail::Other(NOT_A_LINK.into()))?.room();
        let on = self.group.lock().unwrap().as_ref().is_some_and(|(g, _)| *g == room);
        let mut l = self.links.lock().unwrap();
        if let Some(f) = l.fail.take() {
            return Err(f);
        }
        let (info, key) = l.links.get_mut(&room).ok_or(LinkFail::Status(404))?;
        if key != passkey {
            return Err(LinkFail::Status(403));
        }
        match change {
            LinkChange::Rename { name } => info.name = name.clone(),
            // As Signal's: not while the link's call is on.
            _ if on => return Err(LinkFail::Status(409)),
            LinkChange::Approval { on } => info.approval = *on,
            LinkChange::Delete => {
                l.links.remove(&room);
                return Ok(None);
            }
        }
        Ok(Some(info.clone()))
    }

    pub(super) fn join_link(&self, link: &str) -> Result<GroupId, String> {
        let room = LinkKey::parse(link).ok_or(NOT_A_LINK)?.room();
        if self.now.lock().unwrap().is_some() || self.group.lock().unwrap().is_some() {
            return Err(words::ALREADY_IN_CALL.into());
        }
        let ours = self.client.link_passkey(&room).ok().flatten().is_some();
        let (waits, regulars) = {
            let l = self.links.lock().unwrap();
            let approval = l.links.get(&room).is_some_and(|(i, _)| i.approval);
            (approval && !ours, if approval && ours { l.regulars.clone() } else { vec![] })
        };
        self.enter(&room, false, waits);
        if ours {
            self.say_asking(vec![]);
        }
        let (group, events, links, wait) = (self.group.clone(), self.events.clone(), self.links.clone(), self.answer_after);
        self.rt.spawn(async move {
            // Into the call, or out of it meanwhile.
            let still = |group: &Mutex<Option<(GroupId, Vec<CallPerson>)>>| group.lock().unwrap().as_ref().is_some_and(|(g, _)| *g == room);
            if waits {
                tokio::time::sleep(wait).await;
                if still(&group) {
                    let _ = events.send(CallEvent::Group { group: room, phase: GroupCallPhase::Joined });
                    let _ = events.send(CallEvent::GroupPeople { group: room, people: vec![] });
                }
            }
            for who in regulars {
                tokio::time::sleep(Duration::from_millis(900)).await;
                if !still(&group) {
                    return;
                }
                let asking = {
                    let mut l = links.lock().unwrap();
                    l.asking.push(who);
                    l.asking.clone()
                };
                let _ = events.send(CallEvent::JoinRequests { group: room, who: asking });
            }
        });
        Ok(room)
    }
}
