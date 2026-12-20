//! An in-memory Signal network for tests and demo mode.
//!
//! It mimics the Signal behaviour the design depends on: only group members
//! get group messages, only admins change membership, announcement groups
//! only accept messages from admins, every device of an account (including
//! the sender's other devices) receives messages, sticker packs are
//! immutable uploads, and reactions that aren't real emoji are dropped the way
//! Signal-Android drops them.

use crate::backend::*;
use crate::emoji::is_signal_reaction_emoji;
use crate::ids::*;
use async_trait::async_trait;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

struct Device {
    queue: Mutex<VecDeque<BackendEvent>>,
    notify: Notify,
    closed: Mutex<bool>,
}

struct Account {
    name: String,
    devices: Vec<Arc<Device>>,
}

#[derive(Default)]
struct Net {
    accounts: HashMap<Aci, Account>,
    groups: HashMap<GroupId, GroupInfo>,
    /// Pack id → (ref, title, author, stickers).
    packs: HashMap<String, (PackRef, String, String, Vec<(Vec<u8>, String)>)>,
    /// A pack's cover, when one was chosen (else its first).
    pack_covers: HashMap<String, u32>,
    /// Each account's installed sticker packs, in install order.
    installed: HashMap<Aci, Vec<PackRef>>,
    /// Each account's blocked list (kept for its devices; the network
    /// still delivers, as Signal's servers do).
    blocked: HashMap<Aci, BTreeSet<Aci>>,
    /// Each account's identity key, as a generation number.
    identity: HashMap<Aci, u32>,
    /// Profiles beyond the name (about, emoji, photo).
    profiles: HashMap<Aci, (Option<String>, Option<String>, Option<Vec<u8>>)>,
    /// The name's parts, once the account set them itself (else its name
    /// is the first name).
    name_parts: HashMap<Aci, (String, Option<String>)>,
    usernames: HashMap<String, Aci>,
    username_links: HashMap<String, Aci>,
    /// Phone numbers, as contacts carry them (see `set_number`).
    numbers: HashMap<Aci, String>,
    /// Canned web answers by URL prefix (longest wins), and what was asked.
    http: Vec<(String, Vec<u8>)>,
    http_log: Vec<String>,
    /// What `call_link_auth` gives as the endorsement key (a real one, if
    /// a test sets it, gets a call link call started).
    endorsement_key: Vec<u8>,
    attachments: HashMap<String, Vec<u8>>,
    /// How long a message with files takes to send (uploading them).
    upload_delay: std::time::Duration,
    /// How many of the next uploads fail halfway (see `fail_uploads`).
    failing_uploads: u32,
    /// How Signal's file servers behave for each account (`block_files`).
    files: HashMap<Aci, FilesMode>,
    /// Each account's next texts through the outbox: how long each takes,
    /// and whether it fails (see `trouble_sends`).
    send_trouble: HashMap<Aci, VecDeque<(std::time::Duration, bool)>>,
    /// Accounts Signal wants a spam check from (see `demand_challenge`),
    /// with the challenge's token; captchas still to refuse; and every
    /// answer taken: (who, the captcha).
    challenges: HashMap<Aci, String>,
    refused_captchas: u32,
    captchas: Vec<(Aci, String)>,
    clock: u64,
    /// Every message body sent, for assertions: (group, sender, body).
    pub log: Vec<(GroupId, Aci, String)>,
    /// Each account's chat folders, pins, archive and mutes, as its phone
    /// keeps them in Signal's storage service; and how often each was read.
    chat_orgs: HashMap<Aci, crate::chats::ChatOrganisation>,
    chat_org_reads: HashMap<Aci, u32>,
    /// Profiles written with `set_profile`, by anyone.
    profile_writes: u32,
    /// Every app payload sent: (from, to, size).
    app_log: Vec<(Aci, Aci, usize)>,
    /// Every `mark_read`: (who, chat, the messages' times, receipts).
    read_log: Vec<(Aci, GroupId, Vec<u64>, bool)>,
    /// Every view-once sync: (whose devices, the message's author, sent_at).
    once_log: Vec<(Aci, Aci, u64)>,
    /// Every viewed sync: (whose devices, the messages' (author, sent_at)).
    viewed_syncs: Vec<(Aci, Vec<(Aci, u64)>)>,
    /// Every viewed receipt: (from, to, the messages' times).
    viewed_receipts: Vec<(Aci, Aci, Vec<u64>)>,
    /// Accounts whose Signal setting sends no read receipts.
    receipts_off: BTreeSet<Aci>,
    /// Every attachment downloaded: (by whom, its id).
    fetch_log: Vec<(Aci, String)>,
    /// Every story posted: (by whom, sent_at, its group, who it went to).
    story_log: Vec<(Aci, u64, Option<GroupId>, Vec<Aci>)>,
    /// Every story deleted for everyone: (by whom, sent_at, who was told).
    story_deletes: Vec<(Aci, u64, Vec<Aci>)>,
    /// The server GUID each delivered message got, as Signal's server
    /// stamps envelopes: (to whom, its author, sent_at, guid).
    guids: Mutex<Vec<(Aci, Aci, u64, String)>>,
    /// Every spam report to "Signal": (from, about whom, the guids named).
    spam_reports: Vec<(Aci, Aci, Vec<String>)>,
    /// Every SPAM / BLOCK_AND_SPAM sync to our other devices: (from, the
    /// chat, whether it blocked).
    spam_syncs: Vec<(Aci, GroupId, bool)>,
    /// Every request answer synced to our other devices: (from, about
    /// whom, the answer).
    answers: Vec<(Aci, Aci, RequestAnswer)>,
    /// Who added whom to a group: (group, member) → by.
    added_by: HashMap<(GroupId, Aci), Aci>,
}

/// How Signal's file servers behave for an account: as a messaging-only
/// network (an airplane's) leaves them, messages still going through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FilesMode {
    #[default]
    Open,
    /// Downloads and uploads never answer.
    Hang,
    /// They fail after this long, as a timeout does.
    FailAfter(std::time::Duration),
}

#[derive(Clone, Default)]
pub struct MockNetwork {
    net: Arc<Mutex<Net>>,
}

fn rand32() -> [u8; 32] {
    let mut out = [0u8; 32];
    out[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    out[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    out
}

impl MockNetwork {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register an account and return its first device.
    pub fn account(&self, name: &str) -> MockBackend {
        let aci = Aci(uuid::Uuid::new_v4().to_string());
        self.account_with_aci(name, aci)
    }

    pub fn account_with_aci(&self, name: &str, aci: Aci) -> MockBackend {
        let dev = Arc::new(Device { queue: Mutex::new(VecDeque::new()), notify: Notify::new(), closed: Mutex::new(false) });
        {
            let mut n = self.net.lock().unwrap();
            n.accounts.insert(aci.clone(), Account { name: name.into(), devices: vec![dev.clone()] });
            let contact = Contact { aci: aci.clone(), name: name.into(), number: None };
            for (other, acc) in n.accounts.iter() {
                if other != &aci {
                    for d in &acc.devices {
                        push(d, BackendEvent::Contact { contact: contact.clone() });
                    }
                }
            }
        }
        MockBackend { net: self.clone(), me: aci, device: dev, caps: Capabilities { group_admin: true, sticker_upload: true, member_labels: true } }
    }

    /// Link another device to an existing account. New devices don't get
    /// history, just like Signal.
    /// Set the account's Signal profile: about, its emoji and a photo.
    /// Give an account a Signal username (`name.42`).
    pub fn set_username(&self, of: &MockBackend, username: &str) {
        self.net.lock().unwrap().usernames.insert(username.to_lowercase(), of.me.clone());
    }

    /// A call event from `from` into `group` (as `from` names it: for a
    /// 1:1 call, `dm_group` of whom they call), to everyone else there.
    pub fn call(&self, from: &MockBackend, group: &GroupId, at: u64, id: u64, update: crate::backend::CallUpdate) {
        let ev = BackendEvent::Call { group: *group, peer: from.me.clone(), at, id, update };
        let n = self.net.lock().unwrap();
        let _ = n.fan_out(group, &from.me, &from.device, true, &ev);
    }

    /// A message carrying what only official Signal sends (a shared
    /// contact, a payment, a gift badge, a story reply…; see
    /// crate::special), from `from` into `group`: to everyone there and
    /// `from`'s other devices, as a sync transcript reaches them.
    pub fn signal_only(&self, from: &MockBackend, group: &GroupId, at: u64, body: &str, special: crate::special::Special) {
        let meta = MessageMeta { special: Some(special), ..Default::default() };
        let ev = BackendEvent::Message { group: *group, author: from.me.clone(), sent_at: at, body: body.into(), quote: None, sticker: None, attachments: vec![], edit_of: None, meta };
        let n = self.net.lock().unwrap();
        let _ = n.fan_out(group, &from.me, &from.device, false, &ev);
    }

    /// A file on the mock's file servers, for a message made up by hand
    /// (a shared contact's photo).
    pub fn put_attachment(&self, bytes: Vec<u8>, content_type: &str) -> Attachment {
        let id = uuid::Uuid::new_v4().to_string();
        let a = Attachment { id: id.clone(), content_type: content_type.into(), size: bytes.len() as u64, ..Default::default() };
        self.net.lock().unwrap().attachments.insert(id, bytes);
        a
    }

    /// The account's phone number, which contacts then carry (made-up
    /// 555-01xx ones in tests and the demo), as a contact sync tells
    /// everyone's devices.
    pub fn set_number(&self, of: &MockBackend, number: &str) {
        let mut n = self.net.lock().unwrap();
        n.numbers.insert(of.me.clone(), number.into());
        let name = n.accounts.get(&of.me).map(|a| a.name.clone()).unwrap_or_default();
        let others: BTreeSet<Aci> = n.accounts.keys().filter(|a| **a != of.me).cloned().collect();
        n.deliver(&others, None, &BackendEvent::Contact { contact: Contact { aci: of.me.clone(), name, number: Some(number.into()) } });
    }

    /// Our phone's call log entry for a 1:1 call with `peer`, synced to
    /// every device of `to`.
    pub fn sync_call(&self, to: &MockBackend, peer: &Aci, at: u64, id: u64, update: crate::backend::CallUpdate) {
        let Some(group) = crate::ids::dm_group(peer) else { return };
        let ev = BackendEvent::Call { group, peer: peer.clone(), at, id, update };
        self.net.lock().unwrap().deliver(&[to.me.clone()].into(), None, &ev);
    }

    /// Answer web requests starting with `prefix` with `body`.
    /// The endorsement key call links come with (see `Net::endorsement_key`).
    pub fn set_endorsement_key(&self, key: Vec<u8>) {
        self.net.lock().unwrap().endorsement_key = key;
    }

    pub fn set_http(&self, prefix: &str, body: Vec<u8>) {
        let mut n = self.net.lock().unwrap();
        n.http.retain(|(p, _)| p != prefix);
        n.http.push((prefix.to_string(), body));
    }

    /// The web requests made so far.
    pub fn http_log(&self) -> Vec<String> {
        self.net.lock().unwrap().http_log.clone()
    }

    /// Give `of` a username link (a full `https://signal.me/#eu/…` URL).
    pub fn set_username_link(&self, of: &MockBackend, link: &str) {
        self.net.lock().unwrap().username_links.insert(link.to_string(), of.me.clone());
    }

    pub fn set_profile(&self, of: &MockBackend, about: Option<&str>, emoji: Option<&str>, avatar: Option<Vec<u8>>) {
        let mut n = self.net.lock().unwrap();
        n.profiles.insert(of.me.clone(), (about.map(String::from), emoji.map(String::from), avatar));
    }

    /// The account got a new identity key (reinstalled Signal, a new
    /// phone): everyone hears of it, as they would on their next message.
    pub fn new_identity(&self, of: &MockBackend) {
        let mut n = self.net.lock().unwrap();
        let v = n.identity.entry(of.me.clone()).or_default();
        *v += 1;
        let ev = BackendEvent::Identity { peer: of.me.clone(), key: format!("key{v}") };
        let everyone: BTreeSet<Aci> = n.accounts.keys().filter(|a| **a != of.me).cloned().collect();
        n.deliver(&everyone, None, &ev);
    }

    pub fn link_device(&self, of: &MockBackend) -> MockBackend {
        let dev = Arc::new(Device { queue: Mutex::new(VecDeque::new()), notify: Notify::new(), closed: Mutex::new(false) });
        self.net.lock().unwrap().accounts.get_mut(&of.me).expect("account").devices.push(dev.clone());
        MockBackend { net: self.clone(), me: of.me.clone(), device: dev, caps: of.caps.clone() }
    }

    pub fn group(&self, g: &GroupId) -> Option<GroupInfo> {
        self.net.lock().unwrap().groups.get(g).cloned()
    }

    /// How many sticker packs have been uploaded, by anyone.
    pub fn sticker_packs_uploaded(&self) -> usize {
        self.net.lock().unwrap().packs.len()
    }

    /// Turn a group's disappearing messages on (seconds) or off, as any
    /// member of a Signal group may.
    pub fn set_disappearing_timer(&self, g: &GroupId, secs: Option<u32>) {
        let mut n = self.net.lock().unwrap();
        if let Some(info) = n.groups.get_mut(g) {
            info.disappearing_timer = secs.filter(|s| *s > 0);
        }
        MockBackend::group_changed(&n, g, &BTreeSet::new());
    }

    pub fn all_groups(&self) -> Vec<GroupInfo> {
        self.net.lock().unwrap().groups.values().cloned().collect()
    }

    /// Make Signal's file servers hang or fail for `who` (attachments,
    /// stickers, profile photos, and uploads), or work again.
    pub fn block_files(&self, who: &Aci, mode: FilesMode) {
        self.net.lock().unwrap().files.insert(who.clone(), mode);
    }

    /// Tell one device its connection to Signal dropped or came back.
    pub fn set_connected(&self, of: &MockBackend, connected: bool) {
        push(&of.device, BackendEvent::Connection { connected });
    }

    /// Make messages with files take this long to send, as uploads do.
    pub fn set_upload_delay(&self, d: std::time::Duration) {
        self.net.lock().unwrap().upload_delay = d;
    }

    /// Make the next `n` messages with files fail halfway through their
    /// upload, as a dropped connection would.
    pub fn fail_uploads(&self, n: u32) {
        self.net.lock().unwrap().failing_uploads = n;
    }

    /// Make `who`'s next texts sent through the outbox (`start_text`) each
    /// take a while, or fail, in the order they reach the network: (how
    /// long, whether it fails), as a slow or dropped connection would.
    /// Only those: `who`'s other sends (control messages, `send_text`)
    /// would otherwise use up the plan at whatever moment they happen.
    pub fn trouble_sends(&self, who: &Aci, plan: &[(std::time::Duration, bool)]) {
        self.net.lock().unwrap().send_trouble.entry(who.clone()).or_default().extend(plan.iter().copied());
    }

    /// Make `who`'s next `n` texts through the outbox fail.
    pub fn fail_sends(&self, who: &Aci, n: u32) {
        self.trouble_sends(who, &vec![(std::time::Duration::ZERO, true); n as usize]);
    }

    /// Have Signal want a spam check from `who`: their messages through
    /// the outbox (texts and files) fail with a challenge until it's
    /// answered. Only those: a control message failing would stall the
    /// demo's server in ways the real check, which comes on a chat's
    /// messages, doesn't. Returns the challenge's token.
    pub fn demand_challenge(&self, who: &Aci) -> String {
        let token = format!("mock-challenge-{}", uuid::Uuid::new_v4());
        self.net.lock().unwrap().challenges.insert(who.clone(), token.clone());
        token
    }

    /// Signal still wants a check from `who`.
    pub fn challenged(&self, who: &Aci) -> bool {
        self.net.lock().unwrap().challenges.contains_key(who)
    }

    /// Turn down the next `n` captchas, as Signal does an expired or wrong one.
    pub fn refuse_captchas(&self, n: u32) {
        self.net.lock().unwrap().refused_captchas = n;
    }

    /// Every captcha answer Signal took: (who, the answer).
    pub fn captchas(&self) -> Vec<(Aci, String)> {
        self.net.lock().unwrap().captchas.clone()
    }

    pub fn log(&self) -> Vec<(GroupId, Aci, String)> {
        self.net.lock().unwrap().log.clone()
    }

    /// The server GUIDs `to`'s devices got on `author`'s messages:
    /// (sent_at, guid), in delivery order.
    pub fn guids(&self, to: &Aci, author: &Aci) -> Vec<(u64, String)> {
        let n = self.net.lock().unwrap();
        let g = n.guids.lock().unwrap();
        g.iter().filter(|(t, a, _, _)| t == to && a == author).map(|(_, _, at, g)| (*at, g.clone())).collect()
    }

    /// Spam reports "Signal" got: (from, about whom, the GUIDs named).
    pub fn spam_reports(&self) -> Vec<(Aci, Aci, Vec<String>)> {
        self.net.lock().unwrap().spam_reports.clone()
    }

    /// SPAM / BLOCK_AND_SPAM syncs to our other devices: (from, the chat,
    /// whether it blocked).
    pub fn spam_syncs(&self) -> Vec<(Aci, GroupId, bool)> {
        self.net.lock().unwrap().spam_syncs.clone()
    }

    /// Request answers (Block included) synced to our other devices.
    pub fn answers(&self) -> Vec<(Aci, Aci, RequestAnswer)> {
        self.net.lock().unwrap().answers.clone()
    }

    /// App payloads sent so far: (from, to, size in bytes).
    pub fn app_log(&self) -> Vec<(Aci, Aci, usize)> {
        self.net.lock().unwrap().app_log.clone()
    }

    /// What each account reported read so far: (who, chat, the messages'
    /// times, whether read receipts were asked for).
    pub fn read_log(&self) -> Vec<(Aci, GroupId, Vec<u64>, bool)> {
        self.net.lock().unwrap().read_log.clone()
    }

    /// View-once syncs sent so far: (whose devices, the message's author,
    /// its sent_at).
    pub fn once_log(&self) -> Vec<(Aci, Aci, u64)> {
        self.net.lock().unwrap().once_log.clone()
    }

    /// Viewed syncs sent so far: (whose devices, the messages' (author,
    /// sent_at)).
    pub fn viewed_syncs(&self) -> Vec<(Aci, Vec<(Aci, u64)>)> {
        self.net.lock().unwrap().viewed_syncs.clone()
    }

    /// Stories posted so far: (by whom, sent_at, its group, who it went to).
    pub fn story_log(&self) -> Vec<(Aci, u64, Option<GroupId>, Vec<Aci>)> {
        self.net.lock().unwrap().story_log.clone()
    }

    /// Stories deleted for everyone so far: (by whom, sent_at, who was told).
    pub fn story_deletes(&self) -> Vec<(Aci, u64, Vec<Aci>)> {
        self.net.lock().unwrap().story_deletes.clone()
    }

    /// A story from `from`'s phone (not a device on this network; see
    /// DESIGN.md, Stories): to `to` (their My Story's people), or with
    /// `group` to its members, and the transcript to every device of
    /// `from`'s.
    pub fn story(&self, from: &MockBackend, to: &[Aci], group: Option<GroupId>, sent_at: u64, story: crate::stories::StoryContent) {
        let n = self.net.lock().unwrap();
        let to: BTreeSet<Aci> = match &group {
            Some(g) => n.groups.get(g).map(|i| i.members.iter().filter(|a| **a != from.me).cloned().collect()).unwrap_or_default(),
            None => to.iter().filter(|a| **a != from.me).cloned().collect(),
        };
        n.deliver(&to, None, &BackendEvent::Story { author: from.me.clone(), sent_at, group, story: story.clone() });
        let lists = if group.is_some() { vec![] } else { vec![crate::stories::MY_STORY.to_string()] };
        let recipients = to.iter().map(|a| crate::stories::StoryRecipient { aci: a.clone(), lists: lists.clone(), can_reply: story.allows_replies }).collect();
        n.deliver(&[from.me.clone()].into(), None, &BackendEvent::StorySent { sent_at, group, story, recipients });
    }

    /// `of`'s phone changed who has their story (a sent transcript's
    /// recipient update; none left: deleted for everyone).
    pub fn story_recipients(&self, of: &MockBackend, sent_at: u64, recipients: Vec<crate::stories::StoryRecipient>) {
        let n = self.net.lock().unwrap();
        n.deliver(&[of.me.clone()].into(), None, &BackendEvent::StoryRecipients { sent_at, recipients });
    }

    /// `of`'s phone viewed these (author, sent_at): Signal's viewed sync
    /// to every device of theirs here.
    pub fn viewed_sync(&self, of: &MockBackend, viewed: &[(Aci, u64)]) {
        let n = self.net.lock().unwrap();
        n.deliver(&[of.me.clone()].into(), None, &BackendEvent::ViewedSync { viewed: viewed.to_vec() });
    }

    /// Viewed receipts sent so far: (from, to, the messages' times).
    pub fn viewed_receipts(&self) -> Vec<(Aci, Aci, Vec<u64>)> {
        self.net.lock().unwrap().viewed_receipts.clone()
    }

    /// The account's Signal setting for read receipts (on unless turned
    /// off), which viewed receipts follow too.
    pub fn set_read_receipts(&self, of: &MockBackend, on: bool) {
        let mut n = self.net.lock().unwrap();
        if on {
            n.receipts_off.remove(&of.me);
        } else {
            n.receipts_off.insert(of.me.clone());
        }
    }

    /// Attachments downloaded so far: (by whom, its id).
    pub fn fetch_log(&self) -> Vec<(Aci, String)> {
        self.net.lock().unwrap().fetch_log.clone()
    }

    pub fn name_of(&self, a: &Aci) -> Option<String> {
        self.net.lock().unwrap().accounts.get(a).map(|x| x.name.clone())
    }

    /// The account's phone changes its chat folders, pins, archive or
    /// mutes: Signal's storage has the new state, and the phone tells every
    /// linked device to look.
    pub fn set_chat_organisation(&self, of: &MockBackend, org: crate::chats::ChatOrganisation) {
        let mut n = self.net.lock().unwrap();
        n.chat_orgs.insert(of.me.clone(), org);
        n.deliver(&[of.me.clone()].into(), None, &BackendEvent::StorageChanged);
    }

    /// How many times the account's devices read it.
    pub fn chat_organisation_reads(&self, of: &MockBackend) -> u32 {
        self.net.lock().unwrap().chat_org_reads.get(&of.me).copied().unwrap_or(0)
    }

    /// How many profiles were written (`Backend::set_profile`).
    pub fn profile_writes(&self) -> u32 {
        self.net.lock().unwrap().profile_writes
    }
}

fn push(d: &Device, ev: BackendEvent) {
    d.queue.lock().unwrap().push_back(ev);
    d.notify.notify_one();
}

impl Net {
    /// As Signal's server does, a fresh GUID on every envelope of
    /// someone else's message (see DESIGN.md, Reporting).
    fn stamp_guid(&self, ev: &BackendEvent, to: &Aci) -> BackendEvent {
        let mut ev = ev.clone();
        if let BackendEvent::Message { author, sent_at, meta, edit_of: None, .. } = &mut ev {
            if author != to {
                let g = uuid::Uuid::new_v4().to_string();
                self.guids.lock().unwrap().push((to.clone(), author.clone(), *sent_at, g.clone()));
                meta.server_guid = Some(g);
            }
        }
        ev
    }

    fn tick(&mut self) -> u64 {
        self.clock = self.clock.max(now_ms()) + 1;
        self.clock
    }

    /// Deliver to every device of every listed account except `skip`.
    fn deliver(&self, to: &BTreeSet<Aci>, skip: Option<&Arc<Device>>, ev: &BackendEvent) {
        for a in to {
            if let Some(acc) = self.accounts.get(a) {
                for d in &acc.devices {
                    if skip.map(|s| Arc::ptr_eq(s, d)).unwrap_or(false) {
                        continue;
                    }
                    push(d, self.stamp_guid(ev, a));
                }
            }
        }
    }

    /// Deliver an event in a chat: to a group's members, or to both sides
    /// of a 1:1 chat, each of which names it by the other person.
    /// `others_only`: not to the sender's own devices (typing).
    fn fan_out(&self, g: &GroupId, me: &Aci, from: &Arc<Device>, others_only: bool, ev: &BackendEvent) -> BResult<()> {
        if let Some(peer) = dm_peer(g) {
            if !self.accounts.contains_key(&peer) {
                return Err(BackendError::NotFound("no such account".into()));
            }
            if !others_only {
                self.deliver(&[me.clone()].into(), Some(from), ev);
            }
            if &peer != me {
                let theirs = dm_group(me).ok_or_else(|| BackendError::Other("bad account id".into()))?;
                self.deliver(&[peer].into(), None, &rebase(ev, g, &theirs));
            }
            return Ok(());
        }
        let info = self.member_group(g, me)?;
        if others_only {
            let others: BTreeSet<Aci> = info.members.iter().filter(|a| *a != me).cloned().collect();
            self.deliver(&others, None, ev);
        } else {
            self.deliver(&info.members, Some(from), ev);
        }
        Ok(())
    }

    fn member_group(&self, g: &GroupId, who: &Aci) -> BResult<&GroupInfo> {
        let info = self.groups.get(g).ok_or_else(|| BackendError::NotFound("group".into()))?;
        if !info.members.contains(who) {
            return Err(BackendError::Forbidden("not a member of the group".into()));
        }
        Ok(info)
    }
}

/// One device of one account on a [`MockNetwork`].
#[derive(Clone)]
pub struct MockBackend {
    net: MockNetwork,
    me: Aci,
    device: Arc<Device>,
    caps: Capabilities,
}

impl MockBackend {
    /// Pretend to be a backend without group admin powers (like presage).
    pub fn without_admin(mut self) -> Self {
        self.caps = Capabilities { group_admin: false, sticker_upload: false, member_labels: false };
        self
    }

    /// What `block_files` set for this account: wait, then fail, or never
    /// answer.
    async fn files_gate(&self) -> BResult<()> {
        let mode = self.net.net.lock().unwrap().files.get(&self.me).copied().unwrap_or_default();
        match mode {
            FilesMode::Open => Ok(()),
            FilesMode::Hang => std::future::pending().await,
            FilesMode::FailAfter(d) => {
                tokio::time::sleep(d).await;
                Err(BackendError::Unreachable)
            }
        }
    }

    /// Send it now: what `send_full` does once its files are "up".
    /// What `trouble_sends` planned for this outbox message, if it has no
    /// files.
    async fn text_trouble(&self, msg: &OutgoingMessage) -> BResult<()> {
        if !msg.attachments.is_empty() || msg.edit_of.is_some() {
            return Ok(());
        }
        let next = self.net.net.lock().unwrap().send_trouble.get_mut(&self.me).and_then(|q| q.pop_front());
        let Some((delay, fail)) = next else { return Ok(()) };
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        if fail {
            return Err(BackendError::Other("couldn't reach Signal: connection lost".into()));
        }
        Ok(())
    }

    fn deliver_now(&self, group: &GroupId, msg: OutgoingMessage) -> BResult<Sent> {
        let mut n = self.net.net.lock().unwrap();
        let timer = match dm_peer(group) {
            Some(_) => None,
            None => {
                let info = n.member_group(group, &self.me)?.clone();
                if info.announcement_only && !info.admins.contains(&self.me) {
                    return Err(BackendError::Forbidden("only admins can send to this group".into()));
                }
                info.disappearing_timer
            }
        };
        let at = match (msg.edit_of, msg.sent_at) {
            // Stamped when we pressed send (a message with files).
            (None, Some(t)) => {
                n.clock = n.clock.max(t);
                t
            }
            _ => n.tick(),
        };
        let mut attachments = vec![];
        for path in &msg.attachments {
            let bytes = std::fs::read(path).map_err(|e| BackendError::Other(e.to_string()))?;
            let id = uuid::Uuid::new_v4().to_string();
            attachments.push(Attachment {
                id: id.clone(),
                content_type: guess_type(path),
                file_name: std::path::Path::new(path).file_name().map(|f| f.to_string_lossy().into()),
                size: bytes.len() as u64,
                voice: msg.voice,
                gif: msg.gif,
                ..Default::default()
            });
            n.attachments.insert(id, bytes);
        }
        n.log.push((*group, self.me.clone(), msg.body.clone()));
        // Like a real app with link previews on: one for the first link,
        // titled after its host (nothing is fetched).
        let previews: Vec<LinkPreview> = msg
            .body
            .split_whitespace()
            .find(|w| w.starts_with("https://"))
            .filter(|_| msg.edit_of.is_none())
            .map(|url| LinkPreview {
                url: url.to_string(),
                title: url.trim_start_matches("https://").split('/').next().unwrap_or_default().to_string(),
                description: "A page on the web".into(),
                image: None,
            })
            .into_iter()
            .collect();
        let ev = BackendEvent::Message {
            group: *group,
            author: self.me.clone(),
            sent_at: at,
            body: msg.body,
            quote: msg.quote,
            sticker: msg.sticker,
            attachments: attachments.clone(),
            edit_of: msg.edit_of,
            meta: MessageMeta {
                expire_timer: msg.expire_timer.or(timer),
                view_once: msg.view_once,
                ranges: msg.ranges.clone(),
                poll: msg.poll.clone(),
                previews: previews.clone(),
                special: msg.story.as_ref().map(|s| s.special()),
                ..Default::default()
            },
        };
        n.fan_out(group, &self.me, &self.device, false, &ev)?;
        Ok(Sent { sent_at: msg.edit_of.unwrap_or(at), attachments, previews })
    }

    pub fn network(&self) -> &MockNetwork {
        &self.net
    }

    /// Drain queued events without a client (for "official app" users in tests).
    pub fn drain(&self) -> Vec<BackendEvent> {
        self.device.queue.lock().unwrap().drain(..).collect()
    }

    pub fn close(&self) {
        *self.device.closed.lock().unwrap() = true;
        self.device.notify.notify_waiters();
        self.device.notify.notify_one();
    }

    fn group_changed(n: &Net, g: &GroupId, also: &BTreeSet<Aci>) {
        let info = n.groups.get(g).cloned().expect("group");
        let mut to: BTreeSet<Aci> = info.members.clone();
        to.extend(info.pending.iter().cloned());
        n.deliver(&to, None, &BackendEvent::GroupUpdated { info: info.clone() });
        let gone: BTreeSet<Aci> = also.difference(&to).cloned().collect();
        n.deliver(&gone, None, &BackendEvent::GroupLeft { group: *g });
    }
}

/// The same event naming the chat `to` instead of `from` (the other side
/// of a 1:1 chat), in every field that names it.
fn rebase(ev: &BackendEvent, from: &GroupId, to: &GroupId) -> BackendEvent {
    fn walk(v: &mut serde_json::Value, from: &str, to: &str) {
        match v {
            serde_json::Value::String(s) if s == from => *s = to.to_string(),
            serde_json::Value::Array(a) => a.iter_mut().for_each(|x| walk(x, from, to)),
            serde_json::Value::Object(o) => o.values_mut().for_each(|x| walk(x, from, to)),
            _ => {}
        }
    }
    let mut v = serde_json::to_value(ev).expect("event to json");
    walk(&mut v, &from.to_base64(), &to.to_base64());
    serde_json::from_value(v).expect("event from json")
}

#[async_trait]
impl Backend for MockBackend {
    fn me(&self) -> Aci {
        self.me.clone()
    }

    fn capabilities(&self) -> Capabilities {
        self.caps.clone()
    }

    fn keeps_sent_at(&self) -> bool {
        true
    }

    async fn next_event(&self) -> Option<BackendEvent> {
        loop {
            if *self.device.closed.lock().unwrap() {
                return None;
            }
            if let Some(ev) = self.device.queue.lock().unwrap().pop_front() {
                return Some(ev);
            }
            self.device.notify.notified().await;
        }
    }

    async fn groups(&self) -> BResult<Vec<GroupInfo>> {
        let n = self.net.net.lock().unwrap();
        Ok(n.groups.values().filter(|g| g.members.contains(&self.me) || g.pending.contains(&self.me)).cloned().collect())
    }

    async fn contacts(&self) -> BResult<Vec<Contact>> {
        let n = self.net.net.lock().unwrap();
        Ok(n.accounts.iter().map(|(a, acc)| Contact { aci: a.clone(), name: acc.name.clone(), number: n.numbers.get(a).cloned() }).collect())
    }

    async fn send(&self, group: &GroupId, msg: OutgoingMessage) -> BResult<u64> {
        Ok(self.send_full(group, msg).await?.sent_at)
    }

    async fn send_full(&self, group: &GroupId, msg: OutgoingMessage) -> BResult<Sent> {
        if !msg.attachments.is_empty() {
            self.files_gate().await?;
        }
        let delay = self.net.net.lock().unwrap().upload_delay;
        if !msg.attachments.is_empty() && !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        self.deliver_now(group, msg)
    }

    /// Uploads in ten steps over the upload delay, counting bytes, so the
    /// apps' bars move; a cancel between steps stops it.
    async fn send_tracked(&self, group: &GroupId, msg: OutgoingMessage, progress: crate::outbox::SendProgress) -> BResult<Sent> {
        if !msg.attachments.is_empty() {
            progress.unless_cancelled(self.files_gate()).await?;
            let (delay, fail) = {
                let mut n = self.net.net.lock().unwrap();
                let fail = n.failing_uploads > 0;
                n.failing_uploads = n.failing_uploads.saturating_sub(1);
                (n.upload_delay, fail)
            };
            let total = crate::outbox::files_size(&msg.attachments);
            const STEPS: u64 = 10;
            progress.uploading(0, total, true);
            for i in 1..=STEPS {
                progress.unless_cancelled(async { Ok(tokio::time::sleep(delay / STEPS as u32).await) }).await?;
                if fail && i == STEPS / 2 {
                    return Err(BackendError::Other("the upload stopped: connection lost".into()));
                }
                progress.uploading(total * i / STEPS, total, true);
            }
        }
        progress.commit()?;
        // Signal's check comes on the message itself, after its files are up.
        if let Some(token) = self.net.net.lock().unwrap().challenges.get(&self.me) {
            return Err(BackendError::Challenge(crate::challenge::Challenge { token: token.clone(), options: vec!["captcha".into()] }));
        }
        self.text_trouble(&msg).await?;
        self.deliver_now(group, msg)
    }

    async fn answer_challenge(&self, token: &str, captcha: &str) -> BResult<()> {
        let mut n = self.net.net.lock().unwrap();
        if captcha.is_empty() || n.challenges.get(&self.me).is_none_or(|t| t != token) {
            return Err(BackendError::Other("Signal didn't take that check: it wasn't the one asked for".into()));
        }
        if n.refused_captchas > 0 {
            n.refused_captchas -= 1;
            return Err(BackendError::Other("Signal didn't accept the check. Try it again".into()));
        }
        n.challenges.remove(&self.me);
        n.captchas.push((self.me.clone(), captcha.into()));
        Ok(())
    }

    async fn react(&self, group: &GroupId, target: &MessageRef, emoji: &str, remove: bool) -> BResult<u64> {
        let mut n = self.net.net.lock().unwrap();
        if dm_peer(group).is_none() {
            n.member_group(group, &self.me)?;
        }
        let at = n.tick();
        if !is_signal_reaction_emoji(emoji) {
            // Signal-Android would drop it on receipt; model that by never delivering.
            return Ok(at);
        }
        let ev = BackendEvent::Reaction { group: *group, author: self.me.clone(), target: target.clone(), emoji: emoji.into(), remove, at };
        n.fan_out(group, &self.me, &self.device, false, &ev)?;
        Ok(at)
    }

    async fn delete(&self, group: &GroupId, target_sent_at: u64) -> BResult<()> {
        let n = self.net.net.lock().unwrap();
        n.fan_out(group, &self.me, &self.device, false, &BackendEvent::Delete { group: *group, author: self.me.clone(), target_sent_at })
    }

    async fn vote(&self, group: &GroupId, poll: &MessageRef, options: &[u32], count: u32) -> BResult<()> {
        let n = self.net.net.lock().unwrap();
        let ev = BackendEvent::PollVote { group: *group, author: self.me.clone(), target: poll.clone(), options: options.to_vec(), count };
        n.fan_out(group, &self.me, &self.device, false, &ev)
    }

    async fn end_poll(&self, group: &GroupId, sent_at: u64) -> BResult<()> {
        let n = self.net.net.lock().unwrap();
        n.fan_out(group, &self.me, &self.device, false, &BackendEvent::PollEnd { group: *group, author: self.me.clone(), target_sent_at: sent_at })
    }

    async fn pin(&self, group: &GroupId, target: &MessageRef, pinned: bool, duration: Option<u32>) -> BResult<()> {
        let n = self.net.net.lock().unwrap();
        let until = duration.map(|d| crate::ids::now_ms() + u64::from(d) * 1000);
        let ev = BackendEvent::Pin { group: *group, author: self.me.clone(), target: target.clone(), pinned, until };
        n.fan_out(group, &self.me, &self.device, false, &ev)
    }

    async fn admin_delete(&self, group: &GroupId, target: &MessageRef) -> BResult<()> {
        let n = self.net.net.lock().unwrap();
        let info = n.member_group(group, &self.me)?.clone();
        if !info.admins.contains(&self.me) {
            return Err(BackendError::Forbidden("only admins can delete others' messages".into()));
        }
        n.deliver(&info.members, Some(&self.device), &BackendEvent::AdminDelete { group: *group, author: self.me.clone(), target: target.clone() });
        Ok(())
    }

    async fn set_dm_timer(&self, group: &GroupId, timer: Option<u32>) -> BResult<()> {
        let n = self.net.net.lock().unwrap();
        n.fan_out(group, &self.me, &self.device, false, &BackendEvent::DmTimer { group: *group, author: self.me.clone(), timer })
    }

    /// As Signal's apps: our other devices hear one answer per person
    /// (Block, or Accept to unblock), never a whole list.
    async fn set_blocked(&self, who: &Aci, blocked: bool) -> BResult<()> {
        let answer = if blocked { RequestAnswer::Block } else { RequestAnswer::Accept };
        self.answer_request(who, answer).await
    }

    /// Not Signal's arithmetic, but like it: the same on both sides, and
    /// different once either key changes.
    async fn safety_number(&self, peer: &Aci) -> BResult<String> {
        use std::hash::{Hash, Hasher};
        let n = self.net.net.lock().unwrap();
        let key = |a: &Aci| (a.clone(), n.identity.get(a).copied().unwrap_or(0));
        let mut pair = [key(&self.me), key(peer)];
        pair.sort();
        let mut digits = String::new();
        for i in 0..6u8 {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (&pair, i).hash(&mut h);
            digits.push_str(&format!("{:010}", h.finish() % 10_000_000_000));
        }
        Ok(digits)
    }

    async fn blocked(&self) -> BResult<Vec<Aci>> {
        Ok(self.net.net.lock().unwrap().blocked.get(&self.me).map(|b| b.iter().cloned().collect()).unwrap_or_default())
    }

    async fn answer_request(&self, peer: &Aci, answer: RequestAnswer) -> BResult<()> {
        let mut n = self.net.net.lock().unwrap();
        let list = n.blocked.entry(self.me.clone()).or_default();
        match answer {
            RequestAnswer::Block | RequestAnswer::BlockAndDelete => {
                list.insert(peer.clone());
            }
            RequestAnswer::Accept => {
                list.remove(peer);
            }
            RequestAnswer::Delete => {}
        }
        n.answers.push((self.me.clone(), peer.clone(), answer));
        n.deliver(&[self.me.clone()].into(), Some(&self.device), &BackendEvent::RequestAnswered { peer: peer.clone(), answer });
        Ok(())
    }

    async fn mark_read(&self, group: &GroupId, read: &[MessageRef], receipts: bool) -> BResult<()> {
        // To our other devices only (read receipts to senders aren't shown
        // anywhere in this client), and logged.
        let mut n = self.net.net.lock().unwrap();
        n.read_log.push((self.me.clone(), *group, read.iter().map(|r| r.sent_at).collect(), receipts));
        let reads = read.iter().map(|r| (r.author.clone(), r.sent_at)).collect();
        n.deliver(&[self.me.clone()].into(), Some(&self.device), &BackendEvent::ReadSync { reads });
        Ok(())
    }

    async fn view_once_opened(&self, target: &MessageRef) -> BResult<()> {
        // To our other devices only, as Signal's sync goes.
        let mut n = self.net.net.lock().unwrap();
        n.once_log.push((self.me.clone(), target.author.clone(), target.sent_at));
        n.deliver(&[self.me.clone()].into(), Some(&self.device), &BackendEvent::ViewOnceOpened { author: target.author.clone(), sent_at: target.sent_at });
        Ok(())
    }

    async fn send_story(&self, story: &crate::stories::OutgoingStory) -> BResult<Option<Attachment>> {
        use crate::stories::*;
        let (body, file) = match &story.body {
            OutgoingBody::Text(t) => (StoryBody::Text(t.clone()), None),
            OutgoingBody::File { path, caption, content_type } => {
                self.files_gate().await?;
                let bytes = std::fs::read(path).map_err(|e| BackendError::Other(e.to_string()))?;
                let id = uuid::Uuid::new_v4().to_string();
                let (width, height) = crate::outbox::image_size(path).unwrap_or((0, 0));
                let a = Attachment { id: id.clone(), content_type: content_type.clone(), size: bytes.len() as u64, width, height, ..Default::default() };
                self.net.net.lock().unwrap().attachments.insert(id, bytes);
                (StoryBody::File { attachment: a.clone(), caption: caption.clone(), ranges: vec![] }, Some(a))
            }
        };
        let content = StoryContent { body, allows_replies: story.allows_replies };
        let mut n = self.net.net.lock().unwrap();
        let (group, to, lists): (Option<GroupId>, BTreeSet<Aci>, Vec<String>) = match &story.audience {
            Audience::Group { group } => {
                let info = n.member_group(group, &self.me)?;
                (Some(*group), info.members.iter().filter(|a| **a != self.me).cloned().collect(), vec![])
            }
            Audience::List { id, recipients } => (None, recipients.iter().filter(|a| **a != self.me && n.accounts.contains_key(*a)).cloned().collect(), vec![id.clone()]),
        };
        n.story_log.push((self.me.clone(), story.sent_at, group, to.iter().cloned().collect()));
        // To each person, flagged as a story; Signal skips no one for want
        // of an access key on a story.
        n.deliver(&to, None, &BackendEvent::Story { author: self.me.clone(), sent_at: story.sent_at, group, story: content.clone() });
        let recipients = to.iter().map(|a| StoryRecipient { aci: a.clone(), lists: lists.clone(), can_reply: story.allows_replies }).collect();
        n.deliver(&[self.me.clone()].into(), Some(&self.device), &BackendEvent::StorySent { sent_at: story.sent_at, group, story: content, recipients });
        Ok(file)
    }

    async fn delete_story(&self, sent_at: u64, group: Option<&GroupId>, to: &[Aci]) -> BResult<()> {
        let mut n = self.net.net.lock().unwrap();
        n.story_deletes.push((self.me.clone(), sent_at, to.to_vec()));
        match group {
            // A group story: a delete in the group, as for a message.
            Some(g) => {
                let ev = BackendEvent::Delete { group: *g, author: self.me.clone(), target_sent_at: sent_at };
                n.fan_out(g, &self.me, &self.device, false, &ev)?;
            }
            // A list story: a 1:1 delete to each person, and our other
            // devices a recipient update with no one left.
            None => {
                let mine = dm_group(&self.me).ok_or_else(|| BackendError::Other("bad account id".into()))?;
                let to_set: BTreeSet<Aci> = to.iter().cloned().collect();
                n.deliver(&to_set, None, &BackendEvent::Delete { group: mine, author: self.me.clone(), target_sent_at: sent_at });
                let left = to.iter().map(|a| crate::stories::StoryRecipient { aci: a.clone(), lists: vec![], can_reply: false }).collect();
                n.deliver(&[self.me.clone()].into(), Some(&self.device), &BackendEvent::StoryRecipients { sent_at, recipients: left });
            }
        }
        Ok(())
    }

    /// As Signal's apps: the sync always; the receipt with our story view
    /// receipts on, whatever our read receipts (the author's app decides
    /// whether to count it).
    async fn story_viewed(&self, author: &Aci, sent_at: u64, receipts: bool) -> BResult<()> {
        let mut n = self.net.net.lock().unwrap();
        n.viewed_syncs.push((self.me.clone(), vec![(author.clone(), sent_at)]));
        n.deliver(&[self.me.clone()].into(), Some(&self.device), &BackendEvent::ViewedSync { viewed: vec![(author.clone(), sent_at)] });
        if receipts && author != &self.me {
            n.viewed_receipts.push((self.me.clone(), author.clone(), vec![sent_at]));
            n.deliver(&[author.clone()].into(), None, &BackendEvent::Viewed { by: self.me.clone(), sent_at: vec![sent_at] });
        }
        Ok(())
    }

    async fn mark_viewed(&self, viewed: &[MessageRef], receipts: bool) -> BResult<()> {
        // As Signal's apps: the sync to our other devices always, and one
        // receipt per author if the account sends read receipts.
        let mut n = self.net.net.lock().unwrap();
        let all: Vec<(Aci, u64)> = viewed.iter().map(|r| (r.author.clone(), r.sent_at)).collect();
        n.viewed_syncs.push((self.me.clone(), all.clone()));
        n.deliver(&[self.me.clone()].into(), Some(&self.device), &BackendEvent::ViewedSync { viewed: all });
        if !receipts || n.receipts_off.contains(&self.me) {
            return Ok(());
        }
        let mut by_author: BTreeMap<Aci, Vec<u64>> = BTreeMap::new();
        for r in viewed.iter().filter(|r| r.author != self.me) {
            by_author.entry(r.author.clone()).or_default().push(r.sent_at);
        }
        for (to, sent_at) in by_author {
            n.viewed_receipts.push((self.me.clone(), to.clone(), sent_at.clone()));
            // Signal's apps drop viewed receipts with their own read
            // receipts off, as presage's receive loop does here.
            if !n.receipts_off.contains(&to) {
                n.deliver(&[to].into(), None, &BackendEvent::Viewed { by: self.me.clone(), sent_at });
            }
        }
        Ok(())
    }

    async fn typing(&self, group: &GroupId, started: bool) -> BResult<()> {
        let n = self.net.net.lock().unwrap();
        n.fan_out(group, &self.me, &self.device, true, &BackendEvent::Typing { group: *group, author: self.me.clone(), started })
    }

    async fn profile(&self, who: &Aci) -> BResult<Profile> {
        let n = self.net.net.lock().unwrap();
        let acc = n.accounts.get(who).ok_or_else(|| BackendError::NotFound(format!("account {who}")))?;
        let (about, about_emoji, avatar) = n.profiles.get(who).cloned().unwrap_or_default();
        let (given, family) = n.name_parts.get(who).cloned().unwrap_or_else(|| (acc.name.clone(), None));
        Ok(Profile { name: Some(acc.name.clone()), about, about_emoji, has_avatar: avatar.is_some(), given_name: Some(given), family_name: family })
    }

    /// As Signal's server takes it, then as Signal's apps go on: others
    /// hear the new name (as they did when the account appeared), our other
    /// devices are told to fetch our profile again.
    async fn set_profile(&self, u: &ProfileUpdate) -> BResult<()> {
        crate::my_profile::check_update(u).map_err(|e| BackendError::Other(e.to_string()))?;
        let mut n = self.net.net.lock().unwrap();
        let name = u.joined_name();
        n.accounts.get_mut(&self.me).ok_or_else(|| BackendError::NotFound("account".into()))?.name = name.clone();
        n.name_parts.insert(self.me.clone(), (u.given_name.clone(), u.family_name.clone()));
        let p = n.profiles.entry(self.me.clone()).or_default();
        (p.0, p.1) = (u.about.clone(), u.about_emoji.clone());
        match &u.avatar {
            AvatarUpdate::Keep => {}
            AvatarUpdate::Remove => p.2 = None,
            AvatarUpdate::Set(jpeg) => p.2 = Some(jpeg.clone()),
        }
        n.profile_writes += 1;
        let others: BTreeSet<Aci> = n.accounts.keys().filter(|a| **a != self.me).cloned().collect();
        let number = n.numbers.get(&self.me).cloned();
        n.deliver(&others, None, &BackendEvent::Contact { contact: Contact { aci: self.me.clone(), name, number } });
        n.deliver(&[self.me.clone()].into(), Some(&self.device), &BackendEvent::ProfileChanged { who: self.me.clone() });
        Ok(())
    }

    async fn avatar(&self, who: &Aci) -> BResult<Option<Vec<u8>>> {
        self.files_gate().await?;
        let n = self.net.net.lock().unwrap();
        Ok(n.profiles.get(who).and_then(|p| p.2.clone()))
    }

    async fn lookup_username(&self, username: &str) -> BResult<Option<Aci>> {
        Ok(self.net.net.lock().unwrap().usernames.get(&username.to_lowercase()).cloned())
    }

    async fn lookup_username_link(&self, link: &str) -> BResult<Option<Aci>> {
        Ok(self.net.net.lock().unwrap().username_links.get(link).cloned())
    }

    async fn send_call_signal(&self, peer: &Aci, to_device: Option<u32>, signal: crate::backend::CallSignal) -> BResult<()> {
        let mut n = self.net.net.lock().unwrap();
        if !n.accounts.contains_key(peer) {
            return Err(BackendError::NotFound("no such account".into()));
        }
        let at = n.tick();
        let ev = BackendEvent::CallSignal { peer: self.me.clone(), device: 1, at, to_device, signal };
        n.deliver(&[peer.clone()].into(), None, &ev);
        Ok(())
    }

    /// Stand-in keys: stable for each account.
    async fn call_keys(&self, peer: &Aci) -> BResult<crate::backend::CallKeys> {
        fn key(a: &Aci) -> Vec<u8> {
            let mut k = a.0.as_bytes().to_vec();
            k.resize(32, 7);
            k.truncate(32);
            k
        }
        if !self.net.net.lock().unwrap().accounts.contains_key(peer) {
            return Err(BackendError::NotFound("no such account".into()));
        }
        Ok(crate::backend::CallKeys { ours: key(&self.me), theirs: key(peer), device: 1 })
    }

    /// A stand-in token, and each member's id as is.
    async fn group_call_auth(&self, group: &GroupId) -> BResult<crate::backend::GroupCallAuth> {
        let n = self.net.net.lock().unwrap();
        let g = n.groups.get(group).ok_or_else(|| BackendError::NotFound("no such group".into()))?;
        if !g.members.contains(&self.me) {
            return Err(BackendError::Forbidden("not a member".into()));
        }
        let members = g.members.iter().map(|a| (a.clone(), a.0.as_bytes().to_vec())).collect();
        // Shaped like Signal's: the member's id first, then the rest.
        Ok(crate::backend::GroupCallAuth { proof: format!("{}:mock-proof", self.me.0).into_bytes(), members, device: 1 })
    }

    /// Stand-ins shaped like Signal's, naming who and which link, so tests
    /// can see them reach the call server.
    async fn call_link_auth(&self, root_key: &[u8]) -> BResult<crate::backend::CallLinkAuth> {
        Ok(crate::backend::CallLinkAuth {
            presentation: format!("{}:link-auth:{}", self.me.0, root_key.len()).into_bytes(),
            endorsement_public_key: self.net.net.lock().unwrap().endorsement_key.clone(),
        })
    }

    async fn call_link_create_auth(&self, _root_key: &[u8], room_id: &[u8]) -> BResult<crate::backend::CallLinkCreateAuth> {
        Ok(crate::backend::CallLinkCreateAuth {
            presentation: format!("{}:link-create:{}", self.me.0, room_id.len()).into_bytes(),
            public_params: b"mock-public-params".to_vec(),
        })
    }

    /// No relays: calls between mock accounts go straight over this machine.
    async fn call_relays(&self) -> BResult<Vec<crate::backend::CallRelay>> {
        Ok(vec![])
    }

    /// Like a NullMessage: to every device of `to` (to ourselves, like a
    /// sync message: our other devices), and only payloads our apps would
    /// recognise.
    async fn send_app_payload(&self, to: &Aci, bytes: Vec<u8>) -> BResult<()> {
        if !is_app_payload(&bytes) {
            return Err(BackendError::Other("not an app payload".into()));
        }
        let mut n = self.net.net.lock().unwrap();
        if !n.accounts.contains_key(to) {
            return Err(BackendError::NotFound("no such account".into()));
        }
        let device = n.accounts.get(&self.me).and_then(|acc| acc.devices.iter().position(|d| Arc::ptr_eq(d, &self.device))).map_or(1, |i| i as u32 + 1);
        n.app_log.push((self.me.clone(), to.clone(), bytes.len()));
        let ev = BackendEvent::AppPayload { from: self.me.clone(), device, bytes };
        n.deliver(&[to.clone()].into(), Some(&self.device), &ev);
        Ok(())
    }

    /// Logged, as Signal's server would take it: only GUIDs it handed out
    /// to us, on that sender's messages, three at most.
    async fn report_spam(&self, sender: &Aci, server_guids: &[String]) -> BResult<()> {
        let mut n = self.net.net.lock().unwrap();
        if server_guids.is_empty() || server_guids.len() > 3 {
            return Err(BackendError::Other("a spam report names one to three messages".into()));
        }
        let known = n.guids.lock().unwrap().iter().filter(|(t, a, _, _)| t == &self.me && a == sender).map(|(_, _, _, g)| g.clone()).collect::<BTreeSet<_>>();
        if let Some(g) = server_guids.iter().find(|g| !known.contains(*g)) {
            return Err(BackendError::NotFound(format!("no message {g} from them to you")));
        }
        n.spam_reports.push((self.me.clone(), sender.clone(), server_guids.to_vec()));
        Ok(())
    }

    async fn group_inviter(&self, group: &GroupId) -> BResult<Option<Aci>> {
        Ok(self.net.net.lock().unwrap().added_by.get(&(*group, self.me.clone())).cloned())
    }

    /// One sync naming the chat, as Signal's apps send it. Our other
    /// devices act on BLOCK_AND_SPAM alone, as a Block (SPAM only adds a
    /// chat event in Signal's apps, which ours don't show).
    async fn spam_reported(&self, chat: &GroupId, block: bool) -> BResult<()> {
        let mut n = self.net.net.lock().unwrap();
        n.spam_syncs.push((self.me.clone(), *chat, block));
        if let (true, Some(peer)) = (block, dm_peer(chat)) {
            n.blocked.entry(self.me.clone()).or_default().insert(peer.clone());
            n.deliver(&[self.me.clone()].into(), Some(&self.device), &BackendEvent::RequestAnswered { peer, answer: RequestAnswer::Block });
        }
        Ok(())
    }

    async fn http_get(&self, url: &str, max: usize) -> BResult<Vec<u8>> {
        let mut n = self.net.net.lock().unwrap();
        n.http_log.push(url.to_string());
        let body = n.http.iter().filter(|(p, _)| url.starts_with(p.as_str())).max_by_key(|(p, _)| p.len()).map(|(_, b)| b.clone());
        match body {
            Some(b) if b.len() <= max => Ok(b),
            Some(_) => Err(BackendError::Other("too big".into())),
            None => Err(BackendError::NotFound(format!("HTTP 404: {url}"))),
        }
    }

    async fn invite_preview(&self, url: &str) -> BResult<InvitePreview> {
        let n = self.net.net.lock().unwrap();
        let g = n
            .groups
            .values()
            .find(|g| g.invite_link.as_ref().is_some_and(|l| l.url == url))
            .ok_or_else(|| BackendError::NotFound("that invite link (reset or turned off?)".into()))?;
        Ok(InvitePreview {
            group: g.group.clone(),
            title: g.title.clone(),
            description: g.description.clone(),
            member_count: g.members.len() as u32,
            approval: g.invite_link.as_ref().is_some_and(|l| l.approval),
            requested: g.requesting.contains(&self.me),
            joined: g.members.contains(&self.me),
            server: false,
        })
    }

    async fn join_by_link(&self, url: &str) -> BResult<InvitePreview> {
        let mut p = self.invite_preview(url).await?;
        if p.joined || p.requested {
            return Ok(p);
        }
        let mut n = self.net.net.lock().unwrap();
        let before = n.groups[&p.group.id].members.clone();
        let g = n.groups.get_mut(&p.group.id).expect("group");
        if p.approval {
            g.requesting.insert(self.me.clone());
            p.requested = true;
        } else {
            g.members.insert(self.me.clone());
            p.joined = true;
        }
        MockBackend::group_changed(&n, &p.group.id, &before);
        Ok(p)
    }

    async fn create_group(&self, title: &str, description: &str, members: &[Aci]) -> BResult<GroupRef> {
        if !self.caps.group_admin {
            return Err(BackendError::Unsupported("group creation"));
        }
        let mut n = self.net.net.lock().unwrap();
        let g = GroupRef { id: GroupId(rand32()), master_key: Some(MasterKey(rand32())) };
        let mut m: BTreeSet<Aci> = members.iter().cloned().collect();
        m.insert(self.me.clone());
        for a in members {
            n.added_by.insert((g.id, a.clone()), self.me.clone());
        }
        n.groups.insert(
            g.id,
            GroupInfo {
                group: g.clone(),
                title: title.into(),
                description: description.into(),
                members: m,
                admins: [self.me.clone()].into(),
                announcement_only: false,
                pending: BTreeSet::new(),
                requesting: BTreeSet::new(),
                invite_link: None,
                disappearing_timer: None,
            },
        );
        MockBackend::group_changed(&n, &g.id, &BTreeSet::new());
        Ok(g)
    }

    async fn update_group(&self, group: &GroupId, change: GroupChange) -> BResult<()> {
        if !self.caps.group_admin {
            return Err(BackendError::Unsupported("group admin"));
        }
        let mut n = self.net.net.lock().unwrap();
        let info = n.member_group(group, &self.me)?.clone();
        if !info.admins.contains(&self.me) {
            return Err(BackendError::Forbidden("only admins can change this group".into()));
        }
        for a in change.add_members.iter() {
            if !n.accounts.contains_key(a) {
                return Err(BackendError::NotFound(format!("account {a}")));
            }
        }
        for a in change.add_members.iter().filter(|a| !info.members.contains(*a)) {
            n.added_by.insert((*group, a.clone()), self.me.clone());
        }
        let before = info.members.clone();
        let g = n.groups.get_mut(group).expect("group");
        for a in change.add_members {
            // Adding someone who asked through the link approves them.
            g.requesting.remove(&a);
            g.members.insert(a);
        }
        for a in change.remove_members {
            g.members.remove(&a);
            g.admins.remove(&a);
            g.requesting.remove(&a);
        }
        // Shaped like Signal's: a GroupInviteLink protobuf (field 1, 32
        // bytes here), base64url without padding.
        let fresh = || {
            use base64::Engine as _;
            let mut proto = vec![0x0a, 0x20];
            proto.extend_from_slice(&rand32());
            format!("https://signal.group/#{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(proto))
        };
        match change.invite_link {
            Some(true) => {
                let url = g.invite_link.take().map(|l| l.url).unwrap_or_else(fresh);
                g.invite_link = Some(GroupLink { url, approval: true });
            }
            Some(false) => g.invite_link = None,
            None => {}
        }
        if change.reset_invite_link {
            if let Some(l) = &mut g.invite_link {
                l.url = fresh();
            }
        }
        for a in change.make_admin {
            if g.members.contains(&a) {
                g.admins.insert(a);
            }
        }
        for a in change.revoke_admin {
            g.admins.remove(&a);
        }
        if let Some(t) = change.title {
            g.title = t;
        }
        if let Some(d) = change.description {
            g.description = d;
        }
        if let Some(a) = change.announcement_only {
            g.announcement_only = a;
        }
        MockBackend::group_changed(&n, group, &before);
        Ok(())
    }

    async fn leave_group(&self, group: &GroupId) -> BResult<()> {
        let mut n = self.net.net.lock().unwrap();
        let before = n.member_group(group, &self.me)?.members.clone();
        let g = n.groups.get_mut(group).expect("group");
        g.members.remove(&self.me);
        g.admins.remove(&self.me);
        if g.admins.is_empty() {
            // Signal promotes someone so a group never loses all admins.
            if let Some(first) = g.members.iter().next().cloned() {
                g.admins.insert(first);
            }
        }
        MockBackend::group_changed(&n, group, &before);
        Ok(())
    }

    async fn upload_sticker_pack(&self, upload: StickerUpload) -> BResult<PackRef> {
        if !self.caps.sticker_upload {
            return Err(BackendError::Unsupported("sticker upload"));
        }
        // Signal's server hands out upload forms for 1–200 stickers and a cover.
        if upload.stickers.is_empty() || upload.stickers.len() > 200 {
            return Err(BackendError::Other(format!("a sticker pack holds 1–200 stickers, not {}", upload.stickers.len())));
        }
        let pack = PackRef { pack_id: hex::encode(&rand32()[..16]), pack_key: hex::encode(rand32()) };
        let mut n = self.net.net.lock().unwrap();
        if let Some(c) = upload.cover.filter(|&c| (c as usize) < upload.stickers.len()) {
            n.pack_covers.insert(pack.pack_id.clone(), c);
        }
        n.packs.insert(pack.pack_id.clone(), (pack.clone(), upload.title, upload.author, upload.stickers));
        Ok(pack)
    }

    async fn sticker_pack(&self, pack: &PackRef) -> BResult<StickerPackInfo> {
        self.files_gate().await?;
        let n = self.net.net.lock().unwrap();
        let (p, title, author, stickers) = n.packs.get(&pack.pack_id).ok_or_else(|| BackendError::NotFound("pack".into()))?;
        if p.pack_key != pack.pack_key {
            return Err(BackendError::Forbidden("wrong pack key".into()));
        }
        Ok(StickerPackInfo {
            title: title.clone(),
            author: author.clone(),
            stickers: stickers.iter().enumerate().map(|(i, (_, e))| PackSticker { id: i as u32, emoji: e.clone() }).collect(),
            // As Signal's sticker creator does: the first, unless chosen.
            cover: n.pack_covers.get(&pack.pack_id).copied().or((!stickers.is_empty()).then_some(0)),
        })
    }

    async fn installed_sticker_packs(&self) -> BResult<Vec<(PackRef, String)>> {
        let n = self.net.net.lock().unwrap();
        let mine = n.installed.get(&self.me).cloned().unwrap_or_default();
        Ok(mine.into_iter().filter_map(|p| n.packs.get(&p.pack_id).map(|(r, title, _, _)| (r.clone(), title.clone()))).collect())
    }

    async fn install_sticker_pack(&self, pack: &PackRef, install: bool) -> BResult<()> {
        let mut n = self.net.net.lock().unwrap();
        if install && !n.packs.get(&pack.pack_id).is_some_and(|(p, ..)| p.pack_key == pack.pack_key) {
            return Err(BackendError::NotFound("pack".into()));
        }
        let mine = n.installed.entry(self.me.clone()).or_default();
        mine.retain(|p| p.pack_id != pack.pack_id);
        if install {
            mine.push(pack.clone());
        }
        Ok(())
    }

    async fn sticker_image(&self, pack: &PackRef, sticker_id: u32) -> BResult<Vec<u8>> {
        self.files_gate().await?;
        let n = self.net.net.lock().unwrap();
        let (p, _, _, stickers) = n.packs.get(&pack.pack_id).ok_or_else(|| BackendError::NotFound("pack".into()))?;
        if p.pack_key != pack.pack_key {
            return Err(BackendError::Forbidden("wrong pack key".into()));
        }
        stickers.get(sticker_id as usize).map(|(b, _)| b.clone()).ok_or_else(|| BackendError::NotFound("sticker".into()))
    }

    async fn attachment(&self, id: &str) -> BResult<Vec<u8>> {
        self.files_gate().await?;
        let mut n = self.net.net.lock().unwrap();
        n.fetch_log.push((self.me.clone(), id.to_string()));
        n.attachments.get(id).cloned().ok_or_else(|| BackendError::NotFound("attachment".into()))
    }

    async fn chat_organisation(&self) -> BResult<Option<crate::chats::ChatOrganisation>> {
        let mut n = self.net.net.lock().unwrap();
        *n.chat_org_reads.entry(self.me.clone()).or_default() += 1;
        Ok(n.chat_orgs.get(&self.me).cloned())
    }

    async fn set_member_label(&self, _group: &GroupId, _emoji: Option<&str>, _text: &str) -> BResult<()> {
        Ok(())
    }
}

fn guess_type(path: &str) -> String {
    let lower = path.to_lowercase();
    if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".mp4") {
        "video/mp4"
    } else {
        "application/octet-stream"
    }
    .into()
}
