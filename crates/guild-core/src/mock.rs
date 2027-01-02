//! An in-memory Signal network for tests and demo mode.
//!
//! It mimics the Signal behaviour the design depends on: only group members
//! get group messages, only admins change membership, announcement groups
//! only accept messages from admins, every device of an account (including
//! the sender's other devices) receives messages, sticker packs are
//! immutable uploads, and reactions that aren't real emoji are dropped the way
//! Signal-Android drops them. Group changes are a fetch and a write, and a
//! write built on a revision someone else's change took first is refused,
//! as Signal's group server refuses it (409); tests can make such a change
//! land in between (`interpose`, `race_group_changes`).

use crate::backend::*;
use crate::emoji::is_signal_reaction_emoji;
use crate::ids::*;
use async_trait::async_trait;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

mod again;
mod backup;
pub use backup::MadeUpBackup;

struct Device {
    queue: Mutex<VecDeque<BackendEvent>>,
    notify: Notify,
    closed: Mutex<bool>,
    /// [`MockNetwork::set_connected`]: it can't be reached.
    cut_off: std::sync::atomic::AtomicBool,
    /// [`MockNetwork::go_quiet`]: what waits at Signal until it connects anew.
    waiting: Mutex<Option<Vec<BackendEvent>>>,
}

struct Account {
    name: String,
    devices: Vec<Arc<Device>>,
}

#[derive(Default)]
struct Net {
    /// How many accounts and groups had each name, in a network whose ids
    /// are the same each run ([`id_for`]).
    same_ids: Option<HashMap<String, u32>>,
    accounts: HashMap<Aci, Account>,
    groups: HashMap<GroupId, GroupInfo>,
    /// Group photos by their key ([`GroupInfo::avatar`]).
    group_photos: HashMap<String, Vec<u8>>,
    /// The invite links of groups whose link is off: Signal keeps its
    /// password, so turned on again it's the same one.
    links_off: HashMap<GroupId, String>,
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
    /// (who, whom) → what the first calls the second.
    nicknames: HashMap<(Aci, Aci), String>,
    /// Accounts nobody has a profile key of yet (see `stranger`).
    strangers: BTreeSet<Aci>,
    /// Canned web answers by URL prefix (longest wins), and what was asked.
    http: Vec<(String, Vec<u8>)>,
    http_log: Vec<String>,
    /// What `call_link_auth` gives as the endorsement key (a real one, if
    /// a test sets it, gets a call link call started).
    endorsement_key: Vec<u8>,
    attachments: HashMap<String, Vec<u8>>,
    /// Files uploaded again (mock/again.rs).
    again: again::Again,
    /// How long a message with files takes to send (uploading them).
    upload_delay: std::time::Duration,
    /// Set: messages with files hang once they can't be stopped, till
    /// they're let through (`hang_files_sent`).
    hanging: Option<Arc<tokio::sync::Semaphore>>,
    /// How long a group call token takes (Signal's group server can be
    /// slower than its call server; see `set_call_auth_delay`).
    call_auth_delay: std::time::Duration,
    /// Whose app payloads fail (see `set_payloads_fail`).
    failing_payloads: BTreeSet<Aci>,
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
    /// The same payloads, and what each might wake.
    carries: Vec<(Vec<u8>, Carry)>,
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
    /// Each group's revision, as Signal's group server counts its states.
    revisions: HashMap<GroupId, u32>,
    /// Others' changes to land between the next fetch of a group and that
    /// change's write (`interpose`): (by whom, the change).
    interposed: HashMap<GroupId, VecDeque<(Aci, GroupChange)>>,
    /// The next group writes, held after their fetch until all have
    /// fetched (`race_group_changes`): how many more, and their barrier.
    race: Option<(usize, Arc<tokio::sync::Barrier>)>,
    /// Group writes refused because the group had moved on (Signal's 409).
    conflicts: u32,
    /// Accounts whose group changes and leaves fail (`trouble_groups`).
    group_trouble: HashMap<Aci, GroupTrouble>,
    /// Accounts whose control messages fail to send (`lose_control`).
    mute_control: BTreeSet<Aci>,
    /// People Signal only lets others invite (`invite_only`).
    invite_only: BTreeSet<Aci>,
    /// How many plain groups to make and then say nothing of
    /// (`lose_new_groups`).
    lost_new_groups: u32,
    /// People no one can add to a group (`refuse_adding`).
    unaddable: BTreeSet<Aci>,
    /// Out-of-date copies of groups: whose, and what they hold
    /// (`hold_group_copy`).
    held_copies: HashMap<(Aci, GroupId), GroupInfo>,
    /// Who isn't told of their own group changes, and how long each takes
    /// them (`own_changes_unheard`).
    own_unheard: HashMap<Aci, std::time::Duration>,
    /// Every group change and leave as it ended, retries and all: (whose,
    /// which of their devices, the group, the error's words).
    group_change_log: Vec<(Aci, usize, GroupId, Result<(), String>)>,
    /// Every time an account asked to put something in a chat (a message,
    /// a reaction, a delete, a vote, a pin), refused or not: (who, the
    /// chat, what). For tests that something core refused never got here.
    chat_attempts: Vec<(Aci, GroupId, &'static str)>,
    /// Each account's own Signal backup (mock/backup.rs).
    signal_backups: HashMap<Aci, MadeUpBackup>,
}

/// The longest a write held by `race_group_changes` waits for the others.
const RACE_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// How an account's group changes fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupTrouble {
    /// Signal's group server can't be reached.
    Down,
    /// It wants fewer requests (429), for this long if it says.
    Limited(Option<std::time::Duration>),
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

/// Whether the networks made from now on give the same ids each run
/// ([`crate::demo::same_each_run`]).
pub(crate) static SAME_IDS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 32 bytes for an account's or a group's id: random, or in a network
/// that's the same each run (`named`), worked out from its name and how
/// many had that name before. Colours and orders go by ids.
fn id_for(named: &mut Option<HashMap<String, u32>>, what: &str) -> [u8; 32] {
    use std::hash::{Hash, Hasher};
    let Some(named) = named else { return rand32() };
    let nth = named.entry(what.to_string()).or_default();
    *nth += 1;
    let mut out = [0u8; 32];
    for (i, eight) in out.chunks_exact_mut(8).enumerate() {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (what, *nth, i).hash(&mut h);
        eight.copy_from_slice(&h.finish().to_be_bytes());
    }
    out
}

/// Shaped like Signal's: a GroupInviteLink protobuf (field 1, 32 bytes
/// here), base64url without padding.
fn fresh_link(named: &mut Option<HashMap<String, u32>>, group: &GroupId) -> String {
    use base64::Engine as _;
    let mut proto = vec![0x0a, 0x20];
    proto.extend_from_slice(&id_for(named, &format!("link {}", hex::encode(group.0))));
    format!("https://signal.group/#{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(proto))
}

impl Net {
    fn aci_for(&mut self, name: &str) -> Aci {
        let id = id_for(&mut self.same_ids, &format!("account {name}"));
        Aci(uuid::Builder::from_random_bytes(id[..16].try_into().expect("16 bytes")).into_uuid().to_string())
    }
}

impl MockNetwork {
    pub fn new() -> Self {
        let net = Self::default();
        if SAME_IDS.load(std::sync::atomic::Ordering::Relaxed) {
            net.net.lock().unwrap().same_ids = Some(HashMap::new());
        }
        net
    }

    /// Register an account and return its first device.
    pub fn account(&self, name: &str) -> MockBackend {
        let aci = self.net.lock().unwrap().aci_for(name);
        self.account_with_aci(name, aci)
    }

    /// An account nobody knows: no contact, and no profile to be had until
    /// [`MockNetwork::introduce`], as on Signal before their first message
    /// brings their profile key.
    pub fn stranger(&self, name: &str) -> MockBackend {
        let aci = self.net.lock().unwrap().aci_for(name);
        self.net.lock().unwrap().strangers.insert(aci.clone());
        self.account_with_aci(name, aci)
    }

    /// A stranger's profile was found: everyone's devices hear what
    /// guild-presage says then (its names.rs).
    pub fn introduce(&self, who: &MockBackend) {
        let mut n = self.net.lock().unwrap();
        n.strangers.remove(&who.me);
        let name = n.accounts.get(&who.me).map(|a| a.name.clone()).unwrap_or_default();
        let others: BTreeSet<Aci> = n.accounts.keys().filter(|a| **a != who.me).cloned().collect();
        n.deliver(&others, None, &BackendEvent::Contact { contact: Contact { aci: who.me.clone(), name, number: None } });
        n.deliver(&others, None, &BackendEvent::ProfileChanged { who: who.me.clone() });
    }

    pub fn account_with_aci(&self, name: &str, aci: Aci) -> MockBackend {
        let dev = Arc::new(Device { queue: Mutex::new(VecDeque::new()), notify: Notify::new(), closed: Mutex::new(false), cut_off: Default::default(), waiting: Default::default() });
        {
            let mut n = self.net.lock().unwrap();
            n.accounts.insert(aci.clone(), Account { name: name.into(), devices: vec![dev.clone()] });
            let contact = Contact { aci: aci.clone(), name: name.into(), number: None };
            for (other, acc) in n.accounts.iter() {
                if other != &aci && !n.strangers.contains(&aci) {
                    for d in &acc.devices {
                        push(d, BackendEvent::Contact { contact: contact.clone() });
                    }
                }
            }
        }
        MockBackend { net: self.clone(), me: aci, device: dev, caps: Capabilities { group_admin: true, sticker_upload: true, member_labels: true }, pni: None, relinks: false, unclean: false, tells: false, cardless: false }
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

    /// `ev` (a message, typing, a reaction…) from `from` into `group`, from
    /// a client that doesn't hold to announcement-only: Signal's servers
    /// can't refuse it there (sealed sender), so it reaches everyone else,
    /// whatever the group's rule (see DESIGN.md, Announcement-only groups).
    pub fn unchecked(&self, from: &MockBackend, group: &GroupId, ev: BackendEvent) {
        let n = self.net.lock().unwrap();
        let _ = n.fan_out(group, &from.me, &from.device, true, &ev);
    }

    /// A file on the mock's file servers, for a message made up by hand
    /// (a shared contact's photo).
    pub fn put_attachment(&self, bytes: Vec<u8>, content_type: &str) -> Attachment {
        let id = uuid::Uuid::new_v4().to_string();
        let a = Attachment { id: id.clone(), content_type: content_type.into(), size: bytes.len() as u64, ..Default::default() };
        self.net.lock().unwrap().put_file(id, bytes);
        a
    }

    /// Signal's servers have let a file go, as they do after a while.
    pub fn forget_attachment(&self, id: &str) {
        self.net.lock().unwrap().attachments.remove(id);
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

    /// What `by` calls `of`, on their own devices: a nickname, or their
    /// address book's name. The profile keeps its own.
    pub fn set_nickname(&self, by: &MockBackend, of: &MockBackend, name: &str) {
        self.net.lock().unwrap().nicknames.insert((by.me.clone(), of.me.clone()), name.into());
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
        let dev = Arc::new(Device { queue: Mutex::new(VecDeque::new()), notify: Notify::new(), closed: Mutex::new(false), cut_off: Default::default(), waiting: Default::default() });
        self.net.lock().unwrap().accounts.get_mut(&of.me).expect("account").devices.push(dev.clone());
        MockBackend { net: self.clone(), me: of.me.clone(), device: dev, caps: of.caps.clone(), pni: of.pni.clone(), relinks: of.relinks, unclean: of.unclean, tells: of.tells, cardless: of.cardless }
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
        MockBackend::group_changed(&mut n, g, &BTreeSet::new());
    }

    /// Invite `who` to `group` without letting them in, as Signal does
    /// when the inviter hasn't their profile key: they're pending until
    /// they accept, which they never do here.
    pub fn invite_pending(&self, group: &GroupId, who: &Aci) {
        let mut n = self.net.lock().unwrap();
        if let Some(g) = n.groups.get_mut(group) {
            g.pending.insert(who.clone());
        }
        MockBackend::group_changed(&mut n, group, &BTreeSet::new());
    }

    /// Make `change`, by `by`, land on `group` between the next fetch of
    /// it and that change's write, as another admin's (or our other
    /// device's) would on Signal. That write then names a revision already
    /// taken, is refused (409) and is tried again. Queued: one per write.
    pub fn interpose(&self, group: &GroupId, by: &Aci, change: GroupChange) {
        self.net.lock().unwrap().interposed.entry(*group).or_default().push_back((by.clone(), change));
    }

    /// Hold the next `n` group writes, by anyone, after their fetch until
    /// all `n` have fetched: `n` devices changing groups at the same moment,
    /// each building on the same revision, so all but one are refused.
    pub fn race_group_changes(&self, n: usize) {
        self.net.lock().unwrap().race = (n > 1).then(|| (n, Arc::new(tokio::sync::Barrier::new(n))));
    }

    /// Make every group change and leave by `who` fail, or (None) work again.
    pub fn trouble_groups(&self, who: &Aci, trouble: Option<GroupTrouble>) {
        let mut n = self.net.lock().unwrap();
        match trouble {
            Some(t) => n.group_trouble.insert(who.clone(), t),
            None => n.group_trouble.remove(who),
        };
    }

    /// Make `who`'s control messages fail to send, or go again.
    pub fn lose_control(&self, who: &Aci, on: bool) {
        let mut n = self.net.lock().unwrap();
        if on {
            n.mute_control.insert(who.clone());
        } else {
            n.mute_control.remove(who);
        }
    }

    /// `who` can't reach Signal to change anything: neither control
    /// messages nor group changes go, until they can again. (Their client
    /// isn't told: see `set_connected`.)
    pub fn set_offline(&self, who: &Aci, off: bool) {
        self.lose_control(who, off);
        self.trouble_groups(who, off.then_some(GroupTrouble::Down));
    }

    /// A new plain group with `who` in it, or a change adding them, only
    /// invites them (pending), as Signal does for someone whose profile
    /// key whoever adds them doesn't have.
    pub fn invite_only(&self, who: &Aci) {
        self.net.lock().unwrap().invite_only.insert(who.clone());
    }

    /// Make the next `n` plain groups, but have their maker told it failed:
    /// the server's answer got lost on the way.
    pub fn lose_new_groups(&self, n: u32) {
        self.net.lock().unwrap().lost_new_groups = n;
    }

    /// Nobody can add `who` to a group (or, with false, they can again): no
    /// profile key is known for them. As on Signal, a change that adds
    /// them fails whole.
    pub fn refuse_adding(&self, who: &Aci, refuse: bool) {
        let mut n = self.net.lock().unwrap();
        if refuse {
            n.unaddable.insert(who.clone());
        } else {
            n.unaddable.remove(who);
        }
    }

    /// From now on `who`'s devices hear of no change to `group`, and keep
    /// the copy they have: a backend reads groups from its own store, which
    /// lags when a message naming the new revision hasn't come. Their next
    /// change to the group fetches it, which brings the copy up to date.
    pub fn hold_group_copy(&self, who: &Aci, group: &GroupId) {
        let mut n = self.net.lock().unwrap();
        if let Some(info) = n.groups.get(group).cloned() {
            n.held_copies.insert((who.clone(), *group), info);
        }
    }

    /// From now on each of `who`'s group changes takes them this long, and
    /// they aren't told of it: they see it when they read the groups again,
    /// as with signal-cli.
    pub fn own_changes_unheard(&self, who: &Aci, each: std::time::Duration) {
        self.net.lock().unwrap().own_unheard.insert(who.clone(), each);
    }

    /// Make `change` to `group` by `by` now, as their other device would.
    pub fn change_group_as(&self, group: &GroupId, by: &Aci, change: GroupChange) {
        self.net.lock().unwrap().apply_group_change(group, by, change).expect("a change the group takes");
    }

    /// How many group writes met a newer revision (Signal's 409).
    pub fn group_conflicts(&self) -> u32 {
        self.net.lock().unwrap().conflicts
    }

    /// Every group change and leave as it ended, after any retries:
    /// (whose, which of their devices from 0, the group, the error).
    pub fn group_change_log(&self) -> Vec<(Aci, usize, GroupId, Result<(), String>)> {
        self.net.lock().unwrap().group_change_log.clone()
    }

    /// A group's revision: how many changes it has had.
    pub fn group_revision(&self, g: &GroupId) -> u32 {
        self.net.lock().unwrap().revisions.get(g).copied().unwrap_or(0)
    }

    /// What runs between a group change's fetch and its write: a held
    /// race, then any interposed change.
    async fn between_fetch_and_write(&self, group: &GroupId) {
        let race = {
            let mut n = self.net.lock().unwrap();
            match n.race.take() {
                Some((left, b)) => {
                    if left > 1 {
                        n.race = Some((left - 1, b.clone()));
                    }
                    Some(b)
                }
                None => None,
            }
        };
        if let Some(b) = race {
            if tokio::time::timeout(RACE_WAIT, b.wait()).await.is_err() {
                tracing::warn!("mock: a held group change waited for the others in vain");
            }
        }
        let mut n = self.net.lock().unwrap();
        if let Some((by, change)) = n.interposed.get_mut(group).and_then(|q| q.pop_front()) {
            if let Err(e) = n.apply_group_change(group, &by, change) {
                tracing::warn!("mock: an interposed group change failed: {e}");
            }
        }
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
        of.device.cut_off.store(!connected, std::sync::atomic::Ordering::SeqCst);
        push(&of.device, BackendEvent::Connection { connected });
    }

    /// One device's connection hangs with nobody the wiser: what comes from
    /// now on waits at Signal until it's made anew (`Backend::catch_up`).
    pub fn go_quiet(&self, of: &MockBackend) {
        of.device.waiting.lock().unwrap().get_or_insert_default();
    }

    /// Make messages with files take this long to send, as uploads do.
    /// What it was.
    pub fn set_upload_delay(&self, d: std::time::Duration) -> std::time::Duration {
        std::mem::replace(&mut self.net.lock().unwrap().upload_delay, d)
    }

    /// Make messages with files hang once they're up and too late to stop.
    pub fn hang_files_sent(&self) {
        self.net.lock().unwrap().hanging = Some(Arc::new(tokio::sync::Semaphore::new(0)));
    }

    /// Let the one that has hung longest go on.
    pub fn let_one_through(&self) {
        if let Some(h) = &self.net.lock().unwrap().hanging {
            h.add_permits(1);
        }
    }

    /// Make each group call token take `d`, so a call can end before a
    /// token it asked for comes back.
    pub fn set_call_auth_delay(&self, d: std::time::Duration) {
        self.net.lock().unwrap().call_auth_delay = d;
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

    /// Whether `who`'s app payloads (the friend map's) fail to send, as with
    /// no connection.
    pub fn set_payloads_fail(&self, who: &Aci, on: bool) {
        let mut n = self.net.lock().unwrap();
        if on {
            n.failing_payloads.insert(who.clone());
        } else {
            n.failing_payloads.remove(who);
        }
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

    /// What `who` asked to put in `group` (messages, reactions, deletes,
    /// votes, pins), refused or not, oldest first.
    pub fn chat_attempts(&self, who: &Aci, group: &GroupId) -> Vec<&'static str> {
        self.net.lock().unwrap().chat_attempts.iter().filter(|(a, g, _)| a == who && g == group).map(|(_, _, what)| *what).collect()
    }

    /// An admin ends the group in an official app, for good. Its members
    /// hear of it with [`Self::tell_ended`]. When, by the network's clock.
    pub fn end_group_unheard(&self, g: &GroupId) -> u64 {
        let mut n = self.net.lock().unwrap();
        if let Some(info) = n.groups.get_mut(g) {
            info.ended = true;
        }
        n.tick()
    }

    /// The message that it ended, sent at `at`, reaches `who`.
    pub fn tell_ended(&self, g: &GroupId, at: u64, who: &[&Aci]) {
        let n = self.net.lock().unwrap();
        let Some(info) = n.groups.get(g).cloned() else { return };
        let to: BTreeSet<Aci> = who.iter().map(|a| (*a).clone()).collect();
        n.deliver(&to, None, &BackendEvent::GroupUpdated { info });
        n.deliver(&to, None, &BackendEvent::GroupEnded { group: *g, at });
    }

    /// Both at once, for everyone in it.
    pub fn end_group(&self, g: &GroupId) {
        let at = self.end_group_unheard(g);
        let all: Vec<Aci> = self.net.lock().unwrap().groups.get(g).into_iter().flat_map(|i| i.members.clone()).collect();
        self.tell_ended(g, at, &all.iter().collect::<Vec<_>>());
    }

    /// Make a group announcement-only (or not) without telling anyone, as
    /// when the change hasn't reached us yet: a send then meets the
    /// network's refusal rather than core's.
    pub fn set_announcement_only_unheard(&self, g: &GroupId, on: bool) {
        if let Some(info) = self.net.lock().unwrap().groups.get_mut(g) {
            info.announcement_only = on;
        }
    }

    /// Take `who`'s admin away in Signal's copy of the group without
    /// telling anyone, so their client still thinks it's an admin's and
    /// Signal refuses what only admins may do.
    pub fn revoke_admin_unheard(&self, g: &GroupId, who: &Aci) {
        if let Some(info) = self.net.lock().unwrap().groups.get_mut(g) {
            info.admins.retain(|a| a != who);
        }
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

    /// Every app payload sent, and what it might wake.
    pub fn app_carries(&self) -> Vec<(Vec<u8>, Carry)> {
        self.net.lock().unwrap().carries.clone()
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

    /// `of`'s phone read these (author, sent_at): Signal's read sync to
    /// every device of theirs here.
    pub fn read_sync(&self, of: &Aci, read: &[(Aci, u64)]) {
        let n = self.net.lock().unwrap();
        n.deliver(&[of.clone()].into(), None, &BackendEvent::ReadSync { reads: read.to_vec() });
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

    /// The account's phone changes its username or its link, and nothing
    /// else in storage.
    pub fn set_own_username(&self, who: &Aci, username: crate::own_username::OwnUsername) {
        let mut n = self.net.lock().unwrap();
        n.chat_orgs.entry(who.clone()).or_default().username = Some(username);
        n.deliver(&[who.clone()].into(), None, &BackendEvent::StorageChanged);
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
    if let (Some(w), false) = (d.waiting.lock().unwrap().as_mut(), matches!(ev, BackendEvent::Connection { .. })) {
        return w.push(ev);
    }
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

    /// Make `change` to `group`, by `by`, and tell its members: a write
    /// that the group server took.
    fn apply_group_change(&mut self, group: &GroupId, by: &Aci, change: GroupChange) -> BResult<()> {
        let n = self;
        let info = n.groups.get(group).cloned().ok_or_else(|| BackendError::NotFound("group".into()))?;
        for a in change.add_members.iter() {
            if !n.accounts.contains_key(a) {
                return Err(BackendError::NotFound(format!("account {a}")));
            }
        }
        for a in change.add_members.iter().filter(|a| !info.members.contains(*a)) {
            n.added_by.insert((*group, a.clone()), by.clone());
        }
        let before = info.members.clone();
        let photo = change.avatar.map(|bytes| {
            if bytes.is_empty() {
                return String::new();
            }
            let key = format!("mock-photo-{}", hex::encode(&rand32()[..8]));
            n.group_photos.insert(key.clone(), bytes);
            key
        });
        let g = n.groups.get_mut(group).expect("group");
        if let Some(key) = photo {
            g.avatar = key;
        }
        if let Some(w) = change.details_access {
            g.access.details = w;
        }
        if let Some(w) = change.members_access {
            g.access.members = w;
        }
        for a in change.add_members {
            // Adding someone who asked through the link approves them.
            let asked = g.requesting.remove(&a);
            if n.invite_only.contains(&a) && !asked && !g.members.contains(&a) {
                g.pending.insert(a);
            } else {
                g.members.insert(a);
            }
        }
        for a in change.remove_members {
            g.members.remove(&a);
            g.admins.remove(&a);
            g.requesting.remove(&a);
            // Signal takes back an invitation the same way.
            g.pending.remove(&a);
        }
        match change.invite_link {
            Some(true) => {
                let url = g.invite_link.take().map(|l| l.url).or_else(|| n.links_off.remove(group)).unwrap_or_else(|| fresh_link(&mut n.same_ids, group));
                g.invite_link = Some(GroupLink { url, approval: change.link_approval.unwrap_or(true) });
            }
            Some(false) => {
                if let Some(l) = g.invite_link.take() {
                    n.links_off.insert(*group, l.url);
                }
            }
            None => {
                if let (Some(approval), Some(l)) = (change.link_approval, g.invite_link.as_mut()) {
                    l.approval = approval;
                }
            }
        }
        if change.reset_invite_link {
            n.links_off.remove(group);
            if let Some(l) = &mut g.invite_link {
                l.url = fresh_link(&mut n.same_ids, group);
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
        MockBackend::group_changed(n, group, &before);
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
    /// What `own_pni` says: none, unless a test gives one.
    pni: Option<Aci>,
    /// What `may_change_account` says.
    relinks: bool,
    /// An app that sends files as they are ([`MockBackend::sending_as_is`]).
    unclean: bool,
    /// What `tells_connected` says ([`MockBackend::telling`]).
    tells: bool,
    /// An app that makes no cards itself ([`MockBackend::without_cards`]).
    cardless: bool,
}

impl MockBackend {
    /// Note that we asked to put `what` in `group` (`MockNetwork::chat_attempts`).
    fn attempt(&self, group: &GroupId, what: &'static str) {
        self.net.net.lock().unwrap().chat_attempts.push((self.me.clone(), *group, what));
    }

    /// Pretend to be a backend without group admin powers (like presage).
    pub fn without_admin(mut self) -> Self {
        self.caps = Capabilities { group_admin: false, sticker_upload: false, member_labels: false };
        self
    }

    /// Send only the links' cards we're given, as signal-cli does.
    pub fn without_cards(mut self) -> Self {
        self.cardless = true;
        self
    }

    /// Say `pni` is our PNI, as signal-cli's backend does (see DESIGN.md,
    /// Deleting a server, Made under our PNI). Only a name: the network
    /// still knows us by our ACI alone.
    pub fn with_pni(mut self, pni: Aci) -> Self {
        self.pni = Some(pni);
        self
    }

    /// Be a backend that links by a code, as the apps' is: its folder may
    /// come to hold another account.
    pub fn relinking(mut self) -> Self {
        self.relinks = true;
        self
    }

    /// Say when we're connected and caught up, as the apps' backend does:
    /// with [`MockNetwork::set_connected`], never by itself.
    pub fn telling(mut self) -> Self {
        self.tells = true;
        self
    }

    /// Be an app that leaves what a camera wrote in the files it sends, as
    /// ours did before `crate::clean_media`.
    pub fn sending_as_is(mut self) -> Self {
        self.unclean = true;
        self
    }

    /// The last look every backend takes at a file: one that still says
    /// where or with what it was made is refused, so a way out that forgets
    /// to take that out fails its tests here.
    fn last_look(&self, bytes: &[u8]) -> BResult<()> {
        match crate::clean_media::is_clean(bytes) {
            Ok(false) | Err(_) if !self.unclean => Err(BackendError::Other("a file was about to go with its location and camera details".into())),
            _ => Ok(()),
        }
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
            let bytes = crate::at_rest::read(path).map_err(|e| BackendError::Other(e.to_string()))?;
            self.last_look(&bytes)?;
            let id = uuid::Uuid::new_v4().to_string();
            let kind = crate::file_types::sent_type(path);
            attachments.push(Attachment {
                id: id.clone(),
                content_type: kind.into(),
                file_name: crate::file_types::sent_name(path, &bytes, kind),
                size: bytes.len() as u64,
                voice: msg.voice,
                gif: msg.gif,
                ..Default::default()
            });
            n.put_file(id, bytes);
        }
        msg.pictures.iter().try_for_each(|p| self.last_look(&p.bytes))?;
        n.log.push((*group, self.me.clone(), msg.body.clone()));
        // Pictures passed on go up as new files (crate::forward).
        let mut up = |a: &mut Option<Attachment>| {
            let Some(p) = a.as_ref().and_then(|a| msg.picture(a)) else { return };
            let id = uuid::Uuid::new_v4().to_string();
            n.put_file(id.clone(), p.bytes.clone());
            *a = Some(Attachment { id, content_type: p.content_type.clone(), size: p.bytes.len() as u64, width: p.width, height: p.height, ..Default::default() });
        };
        let mut cards = msg.previews.clone();
        cards.iter_mut().for_each(|p| up(&mut p.image));
        let mut contacts = msg.contacts.clone();
        contacts.iter_mut().for_each(|c| up(&mut c.avatar));
        // Like a real app with link previews on: one for the first link,
        // titled after its host (nothing is fetched).
        let previews: Vec<LinkPreview> = msg
            .body
            .split_whitespace()
            .find(|w| w.starts_with("https://"))
            // An edit that keeps its link keeps its card, as guild-presage's.
            .and_then(|url| cards.iter().find(|p| p.url == url).cloned().or_else(|| (!self.cardless).then(|| LinkPreview {
                url: url.to_string(),
                title: url.trim_start_matches("https://").split('/').next().unwrap_or_default().to_string(),
                description: "A page on the web".into(),
                image: None,
            })))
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
                special: msg.story.as_ref().map(|s| s.special()).or_else(|| (!contacts.is_empty()).then(|| crate::special::Special::Contact { cards: contacts.clone() })),
                ..Default::default()
            },
        };
        n.fan_out(group, &self.me, &self.device, false, &ev)?;
        Ok(Sent { sent_at: msg.edit_of.unwrap_or(at), attachments, previews, contacts })
    }

    fn log_group_change(&self, group: &GroupId, r: &BResult<()>) {
        let mut n = self.net.net.lock().unwrap();
        let device = n.accounts.get(&self.me).and_then(|a| a.devices.iter().position(|d| Arc::ptr_eq(d, &self.device))).unwrap_or(0);
        n.group_change_log.push((self.me.clone(), device, *group, r.as_ref().map(|_| ()).map_err(|e| e.to_string())));
    }

    /// One try at a group change, as Signal's apps make it: fetch the
    /// group, build what's left of the change against it, write that.
    async fn update_once(&self, group: &GroupId, change: &GroupChange) -> BResult<()> {
        self.group_gate()?;
        change.avatar.iter().try_for_each(|b| self.last_look(b))?;
        let (rev, left) = {
            let mut n = self.net.net.lock().unwrap();
            let info = n.member_group(group, &self.me)?.clone();
            // Fetched: our copy is up to date now.
            if n.held_copies.remove(&(self.me.clone(), *group)).is_some() {
                n.deliver(&[self.me.clone()].into(), None, &BackendEvent::GroupUpdated { info: info.clone() });
            }
            let left = change.left_to_do(&info);
            if left.add_members.iter().any(|a| n.unaddable.contains(a)) {
                return Err(BackendError::Other("cannot add someone: no profile key is known for them yet".into()));
            }
            // Signal's group server checks each action against the group's
            // access control: admins for some, everyone for others.
            if let Some(why) = crate::plain_group::refusal(&info, &self.me, &left).filter(|_| !left.is_empty()) {
                return Err(BackendError::Forbidden(why.into()));
            }
            (n.revisions.get(group).copied().unwrap_or(0), left)
        };
        if left.is_empty() {
            return Ok(());
        }
        self.net.between_fetch_and_write(group).await;
        let unheard = self.net.net.lock().unwrap().own_unheard.get(&self.me).copied();
        if let Some(each) = unheard {
            tokio::time::sleep(each).await;
        }
        // Refused if the group moved on meanwhile.
        let mut n = self.net.net.lock().unwrap();
        if n.revisions.get(group).copied().unwrap_or(0) != rev {
            n.conflicts += 1;
            return Err(BackendError::Conflict);
        }
        if unheard.is_some() {
            let info = n.member_group(group, &self.me)?.clone();
            n.held_copies.insert((self.me.clone(), *group), info);
        }
        let r = n.apply_group_change(group, &self.me, left);
        if unheard.is_some() {
            n.held_copies.remove(&(self.me.clone(), *group));
        }
        r
    }

    /// Fails as `trouble_groups` says.
    fn group_gate(&self) -> BResult<()> {
        match self.net.net.lock().unwrap().group_trouble.get(&self.me) {
            None => Ok(()),
            Some(GroupTrouble::Down) => Err(BackendError::Other("HTTP reqwest error: error sending request".into())),
            Some(GroupTrouble::Limited(retry_after)) => Err(BackendError::RateLimited { retry_after: *retry_after }),
        }
    }

    /// One try at leaving a group: a change like any other.
    async fn leave_once(&self, group: &GroupId) -> BResult<()> {
        self.group_gate()?;
        let rev = {
            let n = self.net.net.lock().unwrap();
            n.member_group(group, &self.me)?;
            n.revisions.get(group).copied().unwrap_or(0)
        };
        self.net.between_fetch_and_write(group).await;
        let mut n = self.net.net.lock().unwrap();
        if n.revisions.get(group).copied().unwrap_or(0) != rev {
            n.conflicts += 1;
            return Err(BackendError::Conflict);
        }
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
        MockBackend::group_changed(&mut n, group, &before);
        Ok(())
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

    fn group_changed(n: &mut Net, g: &GroupId, also: &BTreeSet<Aci>) {
        *n.revisions.entry(*g).or_default() += 1;
        let info = n.groups.get(g).cloned().expect("group");
        let mut to: BTreeSet<Aci> = info.members.clone();
        to.extend(info.pending.iter().cloned());
        let gone: BTreeSet<Aci> = also.difference(&to).cloned().collect();
        to.retain(|a| !n.held_copies.contains_key(&(a.clone(), *g)));
        n.deliver(&to, None, &BackendEvent::GroupUpdated { info: info.clone() });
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

    async fn own_pni(&self) -> Option<Aci> {
        self.pni.clone()
    }

    fn may_change_account(&self) -> bool {
        self.relinks
    }

    fn tells_connected(&self) -> bool {
        self.tells
    }

    fn catch_up(&self) {
        if !self.tells {
            return;
        }
        push(&self.device, BackendEvent::Connection { connected: false });
        if !self.device.cut_off.load(std::sync::atomic::Ordering::SeqCst) {
            let waited = self.device.waiting.lock().unwrap().take().unwrap_or_default();
            for ev in waited {
                push(&self.device, ev);
            }
            push(&self.device, BackendEvent::Connection { connected: true });
        }
    }

    fn made_up(&self) -> bool {
        true
    }

    fn keeps_sent_at(&self) -> bool {
        true
    }

    async fn open_backup(&self, folder: Arc<dyn crate::backup_import::Folder>, key: Option<crate::backup_import::RecoveryKey>, stop: crate::backup_import::Stop) -> Result<Arc<dyn crate::backup_import::OpenBackup>, crate::backup_import::Refusal> {
        backup::open(self, folder, key, stop).await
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
        Ok(n.groups.values().map(|g| n.held_copies.get(&(self.me.clone(), g.group.id)).unwrap_or(g)).filter(|g| g.members.contains(&self.me) || g.pending.contains(&self.me)).cloned().collect())
    }

    async fn contacts(&self) -> BResult<Vec<Contact>> {
        let n = self.net.net.lock().unwrap();
        Ok(n.accounts.iter().filter(|(a, _)| !n.strangers.contains(a)).map(|(a, acc)| Contact { aci: a.clone(), name: n.nicknames.get(&(self.me.clone(), a.clone())).unwrap_or(&acc.name).clone(), number: n.numbers.get(a).cloned() }).collect())
    }

    async fn send(&self, group: &GroupId, msg: OutgoingMessage) -> BResult<u64> {
        Ok(self.send_full(group, msg).await?.sent_at)
    }

    async fn send_full(&self, group: &GroupId, msg: OutgoingMessage) -> BResult<Sent> {
        self.attempt(group, "message");
        if crate::control::is_control_body(&msg.body) && self.net.net.lock().unwrap().mute_control.contains(&self.me) {
            return Err(BackendError::Other("HTTP reqwest error: error sending request".into()));
        }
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
        self.attempt(group, "message");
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
        let hanging = self.net.net.lock().unwrap().hanging.clone().filter(|_| !msg.attachments.is_empty());
        if let Some(h) = hanging {
            h.acquire().await.map_err(|e| BackendError::Other(e.to_string()))?.forget();
        }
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
        self.attempt(group, "reaction");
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
        self.attempt(group, "delete");
        let n = self.net.net.lock().unwrap();
        n.fan_out(group, &self.me, &self.device, false, &BackendEvent::Delete { group: *group, author: self.me.clone(), target_sent_at })
    }

    async fn vote(&self, group: &GroupId, poll: &MessageRef, options: &[u32], count: u32) -> BResult<()> {
        self.attempt(group, "vote");
        let n = self.net.net.lock().unwrap();
        let ev = BackendEvent::PollVote { group: *group, author: self.me.clone(), target: poll.clone(), options: options.to_vec(), count };
        n.fan_out(group, &self.me, &self.device, false, &ev)
    }

    async fn end_poll(&self, group: &GroupId, sent_at: u64) -> BResult<()> {
        self.attempt(group, "end_poll");
        let n = self.net.net.lock().unwrap();
        n.fan_out(group, &self.me, &self.device, false, &BackendEvent::PollEnd { group: *group, author: self.me.clone(), target_sent_at: sent_at })
    }

    async fn pin(&self, group: &GroupId, target: &MessageRef, pinned: bool, duration: Option<u32>) -> BResult<()> {
        self.attempt(group, "pin");
        let n = self.net.net.lock().unwrap();
        let until = duration.map(|d| crate::ids::now_ms() + u64::from(d) * 1000);
        let ev = BackendEvent::Pin { group: *group, author: self.me.clone(), target: target.clone(), pinned, until };
        n.fan_out(group, &self.me, &self.device, false, &ev)
    }

    async fn admin_delete(&self, group: &GroupId, target: &MessageRef) -> BResult<()> {
        self.attempt(group, "admin_delete");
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

    async fn call_link_updated(&self, root_key: &[u8], passkey: &[u8]) -> BResult<()> {
        // To our other devices only.
        let link = SyncedLink { root_key: root_key.to_vec(), passkey: passkey.to_vec(), deleted_at: 0 };
        self.net.net.lock().unwrap().deliver(&[self.me.clone()].into(), Some(&self.device), &BackendEvent::CallLinkSynced { link });
        Ok(())
    }

    async fn send_story(&self, story: &crate::stories::OutgoingStory) -> BResult<Option<Attachment>> {
        use crate::stories::*;
        let (body, file) = match &story.body {
            OutgoingBody::Text(t) => (StoryBody::Text(t.clone()), None),
            OutgoingBody::File { path, caption, content_type } => {
                self.files_gate().await?;
                let bytes = crate::at_rest::read(path).map_err(|e| BackendError::Other(e.to_string()))?;
                self.last_look(&bytes)?;
                let id = uuid::Uuid::new_v4().to_string();
                let (width, height) = crate::outbox::image_size(path).unwrap_or((0, 0));
                let a = Attachment { id: id.clone(), content_type: content_type.clone(), size: bytes.len() as u64, width, height, ..Default::default() };
                self.net.net.lock().unwrap().put_file(id, bytes);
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
        let acc = n.accounts.get(who).filter(|_| !n.strangers.contains(who)).ok_or_else(|| BackendError::NotFound(format!("account {who}")))?;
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
        let delay = self.net.net.lock().unwrap().call_auth_delay;
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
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
        self.send_app_payload_as(to, bytes, Carry::Urgent).await
    }

    async fn send_app_payload_as(&self, to: &Aci, bytes: Vec<u8>, carry: Carry) -> BResult<()> {
        if !is_app_payload(&bytes) {
            return Err(BackendError::Other("not an app payload".into()));
        }
        let mut n = self.net.net.lock().unwrap();
        if n.failing_payloads.contains(&self.me) {
            return Err(BackendError::Other("connection reset".into()));
        }
        if !n.accounts.contains_key(to) {
            return Err(BackendError::NotFound("no such account".into()));
        }
        let device = n.accounts.get(&self.me).and_then(|acc| acc.devices.iter().position(|d| Arc::ptr_eq(d, &self.device))).map_or(1, |i| i as u32 + 1);
        n.app_log.push((self.me.clone(), to.clone(), bytes.len()));
        n.carries.push((bytes.clone(), carry));
        // Two in one millisecond of a clock that's held (the pictures') would
        // be equally new. Elsewhere not: a burst of them would run the
        // network's clock ahead of ours, and the next message we send would
        // sort before one that came first.
        let at = if n.same_ids.is_some() { n.tick() } else { now_ms() };
        let ev = BackendEvent::AppPayload { from: self.me.clone(), device, at, bytes };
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

    async fn http_file(&self, url: &str, max: usize) -> BResult<Option<Vec<u8>>> {
        match self.http_get(url, usize::MAX).await {
            Ok(b) => Ok(Some(b).filter(|b| b.len() <= max)),
            Err(e) => Err(e),
        }
    }

    async fn group_avatar(&self, group: &GroupId) -> BResult<Option<Vec<u8>>> {
        let n = self.net.net.lock().unwrap();
        let info = n.member_group(group, &self.me)?;
        Ok(n.group_photos.get(&info.avatar).cloned())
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
        MockBackend::group_changed(&mut n, &p.group.id, &before);
        Ok(p)
    }

    async fn create_group(&self, title: &str, description: &str, members: &[Aci]) -> BResult<GroupRef> {
        if !self.caps.group_admin {
            return Err(BackendError::Unsupported("group creation"));
        }
        let mut n = self.net.net.lock().unwrap();
        let g = GroupRef { id: GroupId(id_for(&mut n.same_ids, &format!("group {title}"))), master_key: Some(MasterKey(id_for(&mut n.same_ids, &format!("key {title}")))) };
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
                access: Default::default(),
                avatar: String::new(),
                ended: false,
            },
        );
        MockBackend::group_changed(&mut n, &g.id, &BTreeSet::new());
        Ok(g)
    }

    async fn create_plain_group(&self, new: NewPlainGroup) -> BResult<GroupRef> {
        if !self.caps.group_admin {
            return Err(BackendError::Unsupported("group creation"));
        }
        self.group_gate()?;
        // A round trip, so two at once really overlap.
        tokio::task::yield_now().await;
        let mut n = self.net.net.lock().unwrap();
        if let Some(g) = n.groups.values().find(|g| g.group.master_key == Some(new.key)) {
            return Ok(g.group.clone());
        }
        let group = GroupRef { id: GroupId(id_for(&mut n.same_ids, &format!("group {}", new.title))), master_key: Some(new.key) };
        let (pending, mut members): (BTreeSet<Aci>, BTreeSet<Aci>) = new.members.into_iter().partition(|a| n.invite_only.contains(a));
        for a in &members {
            n.added_by.insert((group.id, a.clone()), self.me.clone());
        }
        members.insert(self.me.clone());
        let avatar = new.photo.map(|p| {
            let key = hex::encode(&rand32()[..8]);
            n.group_photos.insert(key.clone(), p);
            key
        });
        let info = GroupInfo {
            group: group.clone(),
            title: new.title,
            description: String::new(),
            members,
            admins: [self.me.clone()].into(),
            announcement_only: false,
            pending,
            requesting: BTreeSet::new(),
            invite_link: None,
            disappearing_timer: new.timer,
            access: GroupAccess { details: WhoMay::Members, members: WhoMay::Members },
            avatar: avatar.unwrap_or_default(),
            ended: false,
        };
        n.groups.insert(group.id, info);
        MockBackend::group_changed(&mut n, &group.id, &BTreeSet::new());
        if n.lost_new_groups > 0 {
            n.lost_new_groups -= 1;
            return Err(BackendError::Unreachable);
        }
        Ok(group)
    }

    async fn update_group(&self, group: &GroupId, change: GroupChange) -> BResult<()> {
        if !self.caps.group_admin {
            return Err(BackendError::Unsupported("group admin"));
        }
        let r = crate::group_retry::retry_conflicts(|| self.update_once(group, &change)).await;
        self.log_group_change(group, &r);
        r
    }

    async fn group_revision(&self, group: &GroupId) -> Option<u32> {
        Some(self.net.group_revision(group))
    }

    async fn leave_group(&self, group: &GroupId) -> BResult<()> {
        let r = crate::group_retry::retry_conflicts(|| self.leave_once(group)).await;
        self.log_group_change(group, &r);
        r
    }

    async fn upload_sticker_pack(&self, upload: StickerUpload) -> BResult<PackRef> {
        if !self.caps.sticker_upload {
            return Err(BackendError::Unsupported("sticker upload"));
        }
        // Signal's server hands out upload forms for 1–200 stickers and a cover.
        if upload.stickers.is_empty() || upload.stickers.len() > 200 {
            return Err(BackendError::Other(format!("a sticker pack holds 1–200 stickers, not {}", upload.stickers.len())));
        }
        upload.stickers.iter().try_for_each(|(b, _)| self.last_look(b))?;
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
        Ok(self.attachment_sealed(id).await?.0)
    }

    async fn attachment_sealed(&self, id: &str) -> BResult<(Vec<u8>, Option<crate::files_again::Seal>)> {
        self.again_begun(id);
        self.files_gate().await?;
        self.again_attachment(id)
    }

    fn file_mark(&self, id: &str) -> Option<[u8; 32]> {
        self.again_mark(id)
    }

    fn file_uploaded_at(&self, id: &str) -> Option<u64> {
        self.again_at(id)
    }

    fn file_place(&self, id: &str) -> Option<String> {
        self.again_place(id)
    }

    fn file_at(&self, id: &str, place: &str) -> Option<String> {
        self.again_file_at(id, place)
    }

    async fn find_seal(&self, id: &str, bytes: Vec<u8>) -> BResult<Option<crate::files_again::Seal>> {
        self.files_gate().await?;
        self.again_seal(id, &bytes)
    }

    async fn put_again(&self, id: &str, bytes: Vec<u8>, seal: crate::files_again::Seal) -> BResult<String> {
        self.files_gate().await?;
        self.again_put(id, bytes, seal).await
    }

    async fn ask_phone(&self, message: &MessageRef) -> BResult<()> {
        self.again_phone(message);
        Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn ids_are_the_same_each_run_when_asked() {
        async fn ids(same: bool) -> Vec<String> {
            let net = MockNetwork::new();
            net.net.lock().unwrap().same_ids = same.then(HashMap::new);
            let (ada, other, grace) = (net.account("Ada"), net.account("Ada"), net.stranger("Grace"));
            let mut ids = vec![ada.me.0.clone(), other.me.0.clone(), grace.me.0.clone()];
            for title in ["general", "general", "memes"] {
                ids.push(hex(&ada.create_group(title, "", &[]).await.expect("a group").id.0));
            }
            ids
        }
        fn hex(b: &[u8]) -> String {
            b.iter().map(|b| format!("{b:02x}")).collect()
        }
        let one = ids(true).await;
        assert_eq!(one, ids(true).await);
        let mut apart = one.clone();
        apart.sort();
        apart.dedup();
        assert_eq!(apart.len(), one.len(), "two of one name are still two");
        assert_ne!(ids(false).await, ids(false).await, "and random unless asked");
    }

    /// Many places at once, as a demo sends: what's said after them still
    /// has about the time it was said at.
    #[tokio::test]
    async fn payloads_dont_run_the_clock_ahead() {
        let net = MockNetwork::new();
        let (ada, grace) = (net.account("Ada"), net.account("Grace"));
        let group = ada.create_group("general", "", &[grace.me.clone()]).await.expect("a group").id;
        for _ in 0..5000 {
            ada.send_app_payload(&grace.me, crate::backend::APP_PAYLOAD_MAGICS[0].to_vec()).await.expect("sent");
        }
        let at = ada.send(&group, OutgoingMessage { body: "hi".into(), ..Default::default() }).await.expect("sent");
        assert!(at < now_ms() + 100, "{} ms ahead", at - now_ms());
    }
}
