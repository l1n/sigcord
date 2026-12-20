//! What we sent in the last day, kept to send again when one of the
//! recipient's devices couldn't decrypt it (see DESIGN.md, Broken sessions
//! and retry receipts).
//!
//! Signal's apps keep the same "message send log". An entry is the Content
//! exactly as it went out, its timestamp, who it went to with their
//! devices, and whether it went as a story. The file sits beside presage's
//! database (as readable as that is), holds a day at most, and nothing from
//! it is ever logged. NullMessages aren't kept: they're only ever a
//! session's first message, and ours may carry a friend-map location
//! (app_payload.rs).
//!
//! Our other devices' copies are kept too, as Signal Desktop keeps them
//! (its send log saves sent transcripts and syncs): what we send them
//! ourselves, and the sent transcript libsignal-service sends them of each
//! message to someone else, which presage doesn't hand back. That one is
//! made again here as libsignal-service makes it.

use crate::Mgr;
use base64::Engine as _;
use guild_core::ids::now_ms;
use presage::libsignal_service::content::{Content, ContentBody};
use presage::libsignal_service::prelude::{ProtobufMessage, SessionStoreExt, Uuid};
use presage::libsignal_service::protocol::ServiceId;
use presage::proto::sync_message::{self, sent::UnidentifiedDeliveryStatus};
use presage::proto::SyncMessage;
use presage::store::{ContentsStore, Store};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// How long an entry is kept (Signal's apps keep a day too).
pub(crate) const KEEP_MS: u64 = 24 * 3600 * 1000;
/// At most this many entries; the oldest go first.
const MAX_ENTRIES: usize = 5000;
/// The server takes no bigger message.
const MAX_CONTENT: usize = 256 * 1024;
/// presage's long-text limit (`MAX_INLINE_BODY_SIZE_BYTES`).
const INLINE_BODY: usize = 2048;
const LONG_TEXT: &str = "text/x-signal-plain";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    /// When it went (ms), for pruning.
    pub at: u64,
    /// Its sent timestamp, which a retry request names.
    pub ts: u64,
    /// Who it went to, with the devices each had then.
    pub to: Vec<(Uuid, Vec<u32>)>,
    /// The Content, encoded, as sent.
    pub content: Vec<u8>,
    pub urgent: bool,
    /// It went by the story endpoint (a story, or a story's delete for
    /// everyone), and goes again only that way.
    pub story: bool,
}

#[derive(Default)]
pub(crate) struct Log {
    entries: Vec<Entry>,
    file: Option<PathBuf>,
    /// Lines appended since the file was last written whole.
    appended: usize,
}

fn to_json(e: &Entry) -> Value {
    let b64 = base64::engine::general_purpose::STANDARD;
    let to: Vec<Value> = e.to.iter().map(|(u, d)| json!([u.to_string(), d])).collect();
    let mut v = json!({ "at": e.at, "ts": e.ts, "to": to, "c": b64.encode(&e.content), "u": e.urgent });
    if e.story {
        v["s"] = json!(true);
    }
    v
}

fn from_json(v: &Value) -> Option<Entry> {
    let b64 = base64::engine::general_purpose::STANDARD;
    let to = v
        .get("to")?
        .as_array()?
        .iter()
        .map(|p| {
            let u = Uuid::parse_str(p.get(0)?.as_str()?).ok()?;
            let d = p.get(1)?.as_array()?.iter().filter_map(|d| d.as_u64().and_then(|d| u32::try_from(d).ok())).collect();
            Some((u, d))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Entry {
        at: v.get("at")?.as_u64()?,
        ts: v.get("ts")?.as_u64()?,
        to,
        content: b64.decode(v.get("c")?.as_str()?).ok()?,
        urgent: v.get("u").and_then(Value::as_bool).unwrap_or(true),
        story: v.get("s").and_then(Value::as_bool).unwrap_or(false),
    })
}

/// Create (or open) the file readable by us alone.
pub(crate) fn open_private(file: &Path, append: bool) -> std::io::Result<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.create(true);
    if append {
        o.append(true);
    } else {
        o.write(true).truncate(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        o.mode(0o600);
    }
    o.open(file)
}

impl Log {
    /// The log kept in `file`, without what's too old.
    pub fn open(file: PathBuf, now: u64) -> Self {
        let entries = std::fs::read_to_string(&file)
            .map(|s| s.lines().filter_map(|l| serde_json::from_str(l).ok()).filter_map(|v| from_json(&v)).collect())
            .unwrap_or_default();
        let mut log = Log { entries, file: Some(file), appended: 0 };
        log.prune(now);
        log.rewrite();
        log
    }

    pub fn add(&mut self, e: Entry, now: u64) {
        if e.content.len() > MAX_CONTENT || e.to.is_empty() {
            return;
        }
        if let Some(file) = &self.file {
            let line = to_json(&e).to_string() + "\n";
            if let Err(err) = open_private(file, true).and_then(|mut f| f.write_all(line.as_bytes())) {
                tracing::debug!("send log: could not write: {err}");
            }
        }
        self.entries.push(e);
        self.appended += 1;
        let before = self.entries.len();
        self.prune(now);
        // Rewrite now and then, so the file doesn't keep what's gone.
        if self.entries.len() != before && self.appended > MAX_ENTRIES / 10 {
            self.rewrite();
        }
    }

    /// What went to `who` at `ts`; with a device, only if it went to that device.
    pub fn find(&self, ts: u64, who: Uuid, device: Option<u32>) -> Option<&Entry> {
        self.entries.iter().rev().find(|e| {
            e.ts == ts && e.to.iter().any(|(u, devices)| *u == who && device.is_none_or(|d| devices.is_empty() || devices.contains(&d)))
        })
    }

    fn prune(&mut self, now: u64) {
        self.entries.retain(|e| e.at + KEEP_MS > now && e.at <= now + KEEP_MS);
        if self.entries.len() > MAX_ENTRIES {
            let extra = self.entries.len() - MAX_ENTRIES;
            self.entries.drain(..extra);
        }
    }

    fn rewrite(&mut self) {
        self.appended = 0;
        let Some(file) = &self.file else { return };
        let tmp = file.with_extension("jsonl.new");
        let mut out = String::new();
        for e in &self.entries {
            out.push_str(&to_json(e).to_string());
            out.push('\n');
        }
        let written = open_private(&tmp, false).and_then(|mut f| f.write_all(out.as_bytes())).and_then(|_| std::fs::rename(&tmp, file));
        if let Err(err) = written {
            tracing::debug!("send log: could not rewrite: {err}");
        }
    }
}

thread_local! {
    /// One presage thread per linked account, so this is that account's.
    static LOG: RefCell<Log> = RefCell::new(Log::default());
}

/// Keep the log in a file beside presage's database.
pub(crate) fn keep_beside(db: &Path) {
    let log = Log::open(db.with_file_name("send-log.jsonl"), now_ms());
    LOG.with(|l| *l.borrow_mut() = log);
}

pub(crate) fn find(ts: u64, who: Uuid, device: Option<u32>) -> Option<Entry> {
    LOG.with(|l| l.borrow().find(ts, who, device).cloned())
}

/// Keep what just went.
pub(crate) fn record(e: Entry) {
    LOG.with(|l| l.borrow_mut().add(e, now_ms()));
}

fn encode(body: ContentBody) -> Vec<u8> {
    body.into_proto().encode_to_vec()
}

/// The body as it went out. presage hands back the message with its whole
/// text, but a text too long to send inline went cut, with the rest in a
/// long-text attachment; cut it again the same way.
fn cut(body: &ContentBody) -> Option<ContentBody> {
    let mut body = body.clone();
    match &mut body {
        ContentBody::NullMessage(_) => return None,
        ContentBody::SynchronizeMessage(s) if guild_core::backend::is_app_payload(s.padding.as_deref().unwrap_or_default()) => return None,
        ContentBody::DataMessage(d) => cut_long_text(d),
        ContentBody::EditMessage(e) => {
            if let Some(d) = e.data_message.as_mut() {
                cut_long_text(d)
            }
        }
        _ => {}
    }
    Some(body)
}

/// Whether our other devices get a sent transcript of it.
fn has_transcript(body: &ContentBody) -> bool {
    matches!(body, ContentBody::DataMessage(_) | ContentBody::EditMessage(_))
}

/// The sent transcript our other devices get of a message we sent (as
/// libsignal-service's `create_multi_device_sent_transcript_content` makes
/// it): to `dest`, or to a group (none), with each person it reached and
/// whether sealed. Only a DataMessage or an EditMessage has one.
pub(crate) fn transcript(body: &ContentBody, dest: Option<Uuid>, ts: u64, reached: &[(Uuid, bool)]) -> Option<Vec<u8>> {
    let (message, edit_message) = match body {
        ContentBody::DataMessage(d) => (Some(d.clone()), None),
        ContentBody::EditMessage(e) => (None, Some(e.clone())),
        _ => return None,
    };
    let id = |u: Uuid| ServiceId::Aci(u.into());
    let unidentified_status = reached
        .iter()
        .map(|(u, sealed)| UnidentifiedDeliveryStatus {
            destination_service_id: Some(id(*u).service_id_string()),
            destination_service_id_binary: Some(id(*u).service_id_binary()),
            unidentified: Some(*sealed),
            // Read only for a PNI (Signal-Android's handlePniIdentityKeys);
            // we send to ACIs.
            destination_pni_identity_key: None,
        })
        .collect();
    let sent = sync_message::Sent {
        destination_service_id: dest.map(|u| id(u).service_id_string()),
        destination_service_id_binary: dest.map(|u| id(u).service_id_binary()),
        expiration_start_timestamp: message.as_ref().and_then(|m| m.expire_timer).map(|_| ts),
        message,
        edit_message,
        timestamp: Some(ts),
        unidentified_status,
        ..Default::default()
    };
    let sync = SyncMessage { content: Some(sync_message::Content::Sent(sent)), ..SyncMessage::with_padding(&mut rand::rng()) };
    Some(encode(ContentBody::SynchronizeMessage(sync)))
}

fn cut_long_text(d: &mut presage::proto::DataMessage) {
    let long = d.attachments.iter().any(|a| a.content_type.as_deref() == Some(LONG_TEXT));
    if let Some(text) = d.body.as_mut().filter(|t| long && t.len() > INLINE_BODY) {
        let mut at = INLINE_BODY;
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        text.truncate(at);
    }
}

/// The devices of `who` we'd have sent to: device 1 and every other we
/// have a session with (as libsignal-service sends), less our own.
async fn devices(m: &Mgr, who: Uuid, me: Uuid, my_device: u32) -> Vec<u32> {
    let store = m.store().aci_protocol_store();
    let mut d: Vec<u32> = store.get_sub_device_sessions(&ServiceId::Aci(who.into())).await.unwrap_or_default().into_iter().map(u32::from).collect();
    d.push(1);
    if who == me {
        d.retain(|x| *x != my_device);
    }
    d.sort_unstable();
    d.dedup();
    d
}

fn urgent(body: &ContentBody) -> bool {
    !matches!(body, ContentBody::TypingMessage(_) | ContentBody::ReceiptMessage(_))
}

/// Whether presage sealed what it sent them (it does when it has their
/// profile key), for a transcript.
async fn sealed(m: &Mgr, who: Uuid) -> bool {
    matches!(m.store().profile_key(&ServiceId::Aci(who.into())).await, Ok(Some(_)))
}

/// What one send leaves in the log: what went to `to` (each with their
/// devices, and whether it was sealed to them) and the transcript our
/// other devices (`ours`) got of it; `dest` is the one person it went to,
/// or none for a group.
fn kept(me: Uuid, ours: Vec<u32>, dest: Option<Uuid>, to: Vec<(Uuid, Vec<u32>, bool)>, body: ContentBody, ts: u64, now: u64) -> Vec<Entry> {
    let urgent = urgent(&body);
    let entry = |to, content, urgent| Entry { at: now, ts, to, content, urgent, story: false };
    if dest == Some(me) {
        // To ourselves: our other devices get a message as its transcript
        // (Note to Self), a sync as it is; nothing if we have none.
        if ours.is_empty() {
            return vec![];
        }
        let content = transcript(&body, Some(me), ts, &[]).unwrap_or_else(|| encode(body));
        return vec![entry(vec![(me, ours)], content, urgent)];
    }
    let reached: Vec<(Uuid, bool)> = to.iter().map(|(u, _, sealed)| (*u, *sealed)).collect();
    let sync = transcript(&body, dest, ts, &reached).filter(|_| !ours.is_empty());
    let mut out = vec![entry(to.into_iter().map(|(u, d, _)| (u, d)).collect(), encode(body), urgent)];
    // Not urgent, as Signal's apps send it.
    out.extend(sync.map(|sync| entry(vec![(me, ours)], sync, false)));
    out
}

/// Note what presage just sent to one person (or our other devices), and
/// the transcript our other devices got of it.
pub(crate) async fn sent(m: &Mgr, to: &ServiceId, c: &Content, ts: u64) {
    let ServiceId::Aci(aci) = to else { return };
    let Some(body) = cut(&c.body) else { return };
    let reg = m.registration_data();
    let (me, my_device) = (reg.service_ids.aci, reg.device_id.unwrap_or(1));
    let who = Uuid::from(*aci);
    let ours = if who == me || has_transcript(&body) { devices(m, me, me, my_device).await } else { vec![] };
    let to = if who == me { vec![] } else { vec![(who, devices(m, who, me, my_device).await, has_transcript(&body) && sealed(m, who).await)] };
    for e in kept(me, ours, Some(who), to, body, ts, now_ms()) {
        record(e);
    }
}

/// Note what presage just sent to a group's members, and our other
/// devices' transcript of it. The members' devices aren't noted (a
/// database read per member, for every typing indicator), so a request
/// from any of their devices finds it.
pub(crate) async fn sent_to_group(m: &Mgr, mk: &[u8; 32], c: &Content, ts: u64) {
    let Some(body) = cut(&c.body) else { return };
    let reg = m.registration_data();
    let (me, my_device) = (reg.service_ids.aci, reg.device_id.unwrap_or(1));
    let Ok(Some(g)) = m.store().group(*mk).await else { return };
    let message = has_transcript(&body);
    let mut to = vec![];
    for who in g.members.iter().map(|member| Uuid::from(member.aci)).filter(|who| *who != me) {
        to.push((who, vec![], message && sealed(m, who).await));
    }
    let ours = if message { devices(m, me, me, my_device).await } else { vec![] };
    for e in kept(me, ours, None, to, body, ts, now_ms()) {
        record(e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use presage::proto::{AttachmentPointer, DataMessage, NullMessage};

    fn entry(at: u64, ts: u64, who: Uuid, devices: Vec<u32>) -> Entry {
        Entry { at, ts, to: vec![(who, devices)], content: vec![1, 2, 3], urgent: true, story: false }
    }

    const A: Uuid = Uuid::from_u128(0xa1);
    const B: Uuid = Uuid::from_u128(0xb2);

    #[test]
    fn finds_by_timestamp_person_and_device() {
        let mut log = Log::default();
        log.add(entry(1000, 5, A, vec![1, 2]), 1000);
        assert!(log.find(5, A, None).is_some());
        assert!(log.find(5, A, Some(2)).is_some());
        assert!(log.find(5, A, Some(3)).is_none(), "it never went to device 3");
        assert!(log.find(5, B, None).is_none());
        assert!(log.find(6, A, None).is_none());
    }

    #[test]
    fn keeps_a_day_and_a_bounded_number() {
        let mut log = Log::default();
        log.add(entry(1000, 1, A, vec![1]), 1000);
        log.add(entry(1000 + KEEP_MS / 2, 2, A, vec![1]), 1000 + KEEP_MS / 2);
        log.add(entry(1000 + KEEP_MS, 3, A, vec![1]), 1000 + KEEP_MS);
        assert!(log.find(1, A, None).is_none(), "a day old");
        assert!(log.find(2, A, None).is_some() && log.find(3, A, None).is_some());
        for i in 0..MAX_ENTRIES as u64 + 10 {
            log.add(entry(2000 + KEEP_MS, 100 + i, A, vec![1]), 2000 + KEEP_MS);
        }
        assert_eq!(log.entries.len(), MAX_ENTRIES);
        assert!(log.find(100, A, None).is_none() && log.find(100 + MAX_ENTRIES as u64 + 9, A, None).is_some());
    }

    #[test]
    fn survives_a_restart_without_what_is_too_old() {
        let dir = std::env::temp_dir().join(format!("sg-send-log-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("send-log.jsonl");
        let mut log = Log::open(file.clone(), 1000);
        log.add(entry(1000, 1, A, vec![1, 3]), 1000);
        log.add(entry(5000, 2, B, vec![1]), 5000);
        drop(log);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let log = Log::open(file.clone(), 1000 + KEEP_MS);
        assert!(log.find(1, A, Some(3)).is_none(), "pruned on opening");
        assert_eq!(log.find(2, B, Some(1)).map(|e| e.content.clone()), Some(vec![1, 2, 3]));
        assert_eq!(std::fs::read_to_string(&file).unwrap().lines().count(), 1, "the file was rewritten without it");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn as_sent(body: &ContentBody) -> Option<Vec<u8>> {
        cut(body).map(encode)
    }

    #[test]
    fn keeps_the_content_as_it_went() {
        let long = "é".repeat(2000);
        let pointer = AttachmentPointer { content_type: Some(LONG_TEXT.into()), ..Default::default() };
        let d = DataMessage { body: Some(long.clone()), attachments: vec![pointer], timestamp: Some(7), ..Default::default() };
        let sent = as_sent(&ContentBody::DataMessage(d)).unwrap();
        let back = presage::proto::Content::decode(&sent[..]).unwrap();
        let Some(presage::proto::content::Content::DataMessage(d)) = back.content else { panic!("not a data message") };
        let body = d.body.unwrap();
        assert!(body.len() <= INLINE_BODY && long.starts_with(&body) && body.len() > INLINE_BODY - 2);
        let short = DataMessage { body: Some("hi".into()), ..Default::default() };
        assert!(as_sent(&ContentBody::DataMessage(short)).is_some());
        assert_eq!(as_sent(&ContentBody::NullMessage(NullMessage::default())), None);
    }

    const ME: Uuid = Uuid::from_u128(0xc3);
    const C: Uuid = Uuid::from_u128(0xd4);

    fn sent_of(content: &[u8]) -> sync_message::Sent {
        let c = presage::proto::Content::decode(content).unwrap();
        match c.content {
            Some(presage::proto::content::Content::SyncMessage(SyncMessage { content: Some(sync_message::Content::Sent(s)), .. })) => s,
            other => panic!("not a sent transcript: {other:?}"),
        }
    }

    fn data(text: &str) -> ContentBody {
        ContentBody::DataMessage(DataMessage { body: Some(text.into()), timestamp: Some(9), expire_timer: Some(60), ..Default::default() })
    }

    /// A message to someone: it, and the transcript our other devices got,
    /// made as libsignal-service makes it.
    #[test]
    fn a_message_is_kept_with_our_devices_transcript() {
        let kept = kept(ME, vec![1, 4], Some(B), vec![(B, vec![1, 2], true)], data("hi"), 9, 1000);
        assert_eq!(kept.len(), 2);
        assert_eq!((kept[0].to.clone(), kept[0].urgent, kept[0].story), (vec![(B, vec![1, 2])], true, false));
        assert_eq!(kept[0].content, encode(data("hi")));
        assert_eq!((kept[1].to.clone(), kept[1].ts, kept[1].urgent), (vec![(ME, vec![1, 4])], 9, false));
        let sent = sent_of(&kept[1].content);
        let ContentBody::DataMessage(d) = data("hi") else { unreachable!() };
        assert_eq!(sent.message, Some(d));
        assert_eq!((sent.timestamp, sent.expiration_start_timestamp), (Some(9), Some(9)));
        let b = ServiceId::Aci(B.into());
        assert_eq!(sent.destination_service_id_binary, Some(b.service_id_binary()));
        assert_eq!(sent.destination_service_id, Some(b.service_id_string()));
        assert_eq!(sent.unidentified_status.len(), 1);
        assert_eq!((sent.unidentified_status[0].destination_service_id_binary.clone(), sent.unidentified_status[0].unidentified), (Some(b.service_id_binary()), Some(true)));
        // An edit's transcript carries the edit.
        let edit = ContentBody::EditMessage(presage::proto::EditMessage { target_sent_timestamp: Some(3), data_message: None });
        let kept_edit = super::kept(ME, vec![1], Some(B), vec![(B, vec![1], false)], edit, 10, 1000);
        assert!(sent_of(&kept_edit[1].content).edit_message.is_some());
        // Typing and receipts have none, and aren't urgent.
        let typing = ContentBody::TypingMessage(presage::proto::TypingMessage::default());
        let kept_typing = super::kept(ME, vec![1], Some(B), vec![(B, vec![1], false)], typing, 11, 1000);
        assert_eq!(kept_typing.len(), 1);
        assert!(!kept_typing[0].urgent);
        // No other device of ours, no transcript.
        assert_eq!(super::kept(ME, vec![], Some(B), vec![(B, vec![1], false)], data("x"), 12, 1000).len(), 1);
    }

    /// To a group: each member (any device), and one transcript with whom
    /// it reached, no destination.
    #[test]
    fn a_group_message_is_kept_with_its_transcript() {
        let kept = kept(ME, vec![1], None, vec![(B, vec![], true), (C, vec![], false)], data("all"), 9, 1000);
        assert_eq!(kept[0].to, vec![(B, vec![]), (C, vec![])]);
        let sent = sent_of(&kept[1].content);
        assert!(sent.destination_service_id_binary.is_none() && sent.destination_service_id.is_none());
        let reached: Vec<_> = sent.unidentified_status.iter().map(|s| (s.destination_service_id_binary.clone().unwrap(), s.unidentified.unwrap())).collect();
        assert_eq!(reached, vec![(B.as_bytes().to_vec(), true), (C.as_bytes().to_vec(), false)]);
    }

    /// To ourselves: a message goes to our other devices as its transcript
    /// (Note to Self), a sync as it is.
    #[test]
    fn to_ourselves_what_our_devices_got_is_kept() {
        let kept = kept(ME, vec![1, 4], Some(ME), vec![], data("note"), 9, 1000);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].to, vec![(ME, vec![1, 4])]);
        let sent = sent_of(&kept[0].content);
        assert_eq!(sent.destination_service_id_binary, Some(ServiceId::Aci(ME.into()).service_id_binary()));
        assert!(sent.unidentified_status.is_empty());
        let read = ContentBody::SynchronizeMessage(SyncMessage { read: vec![sync_message::Read { timestamp: Some(5), ..Default::default() }], ..Default::default() });
        let kept = super::kept(ME, vec![1], Some(ME), vec![], read.clone(), 9, 1000);
        assert_eq!((kept.len(), kept[0].content.clone()), (1, encode(read.clone())));
        assert!(super::kept(ME, vec![], Some(ME), vec![], read, 9, 1000).is_empty(), "no other device: nothing went");
    }

    #[test]
    fn a_story_is_marked_and_stays_marked() {
        let dir = std::env::temp_dir().join(format!("sg-send-log-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("send-log.jsonl");
        let mut log = Log::open(file.clone(), 1000);
        log.add(Entry { story: true, ..entry(1000, 1, A, vec![1]) }, 1000);
        log.add(entry(1000, 2, A, vec![1]), 1000);
        drop(log);
        let lines = std::fs::read_to_string(&file).unwrap();
        assert_eq!(lines.lines().filter(|l| l.contains("\"s\"")).count(), 1, "only the story says so");
        let log = Log::open(file, 2000);
        assert!(log.find(1, A, Some(1)).unwrap().story);
        assert!(!log.find(2, A, Some(1)).unwrap().story, "older lines have no mark: not stories");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
