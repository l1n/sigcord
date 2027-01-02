//! Signal's "Transfer message history" when linking (link-and-sync).
//!
//! The link QR code says `capabilities=backup5`, so the phone offers to
//! send this device its message history. If the person agrees, the
//! provisioning message carries an ephemeral backup key (presage keeps it
//! in the registration data). The phone then exports a backup, uploads it
//! to Signal's CDN and tells the server, which hands us `{cdn, key}` from
//! `GET /v1/devices/transfer_archive`: a long poll, its answer kept an
//! hour (transfer/run.rs has that part). We download it, check and decrypt it as libsignal's
//! message-backup does a backup without forward secrecy, and add its
//! messages: text, formatting, mentions, quotes, edits (the latest
//! version, under the original's timestamp as live edits are), stickers,
//! polls, calls, reactions (ours too), link previews, and attachments
//! (fetchable while the phone's uploads last; a tile that says it can't
//! load after that). A preview's image comes only if the phone sent it.
//! Disappearing ones keep their timers and go when they would have on the
//! phone. View-once and deleted-for-everyone messages, contact cards,
//! payments, gift badges and story replies show as they do live, pins stay
//! pinned, and our voice messages keep their "Played". Left out: chat
//! updates no person sent, but for calls (group changes, safety numbers;
//! not shown live either), and chats with people we know only by number
//! (see [`Skipped`]).
//!
//! The archive is `IV (16) ‖ AES-256-CBC(gzip(frames)) ‖ HMAC-SHA256 (32)`,
//! the MAC over everything before it. Keys: backup id = HKDF(key,
//! "20241024_SIGNAL_BACKUP_ID:" ‖ ACI), then 64 bytes of HKDF(key,
//! "20241007_SIGNAL_BACKUP_ENCRYPT_MESSAGE_BACKUP:" ‖ backup id): the MAC
//! key, then the AES key. The frames are varint-length-prefixed protobufs:
//! a BackupInfo, then Frames (Signal's backup.proto, of which we read only
//! what we use). Recipients come before the chats that name them, and
//! chats before their messages.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use aes::cipher::BlockCipherDecrypt as _;
use anyhow::{anyhow, bail, ensure, Context as _};
use flate2::read::GzDecoder;
use guild_core::lang::{Reason, Word};
use guild_core::word;
use guild_core::backend::{Attachment, BackendEvent, CallInfo, LinkPreview, Quote, Sticker, TransferStatus};
use guild_core::chat_style::FromSignal;
use guild_core::stored::{Poll, Vote};
use guild_core::history::{HistoryItem, HistoryPin, HistoryReaction};
use guild_core::ids::{dm_group, dm_peer, now_ms, Aci, GroupId, PackRef};
use guild_core::rich;
use guild_core::special::{ContactCard, PaymentKind, Special};
use hkdf::Hkdf;
use hmac::{Hmac, Mac as _};
use presage::libsignal_service::attachment_cipher::decrypt_in_place;
use presage::libsignal_service::configuration::Endpoint;
use presage::libsignal_service::libsignal_account_keys::BackupKey;
use presage::libsignal_service::prelude::Uuid;
use presage::libsignal_service::protocol::Aci as LAci;
use presage::libsignal_service::push_service::{HttpAuthOverride, PushService};
use presage::proto::attachment_pointer::{AttachmentIdentifier, Flags};
use presage::proto::AttachmentPointer;
use prost::Message as _;
use sha2::{Digest as _, Sha256};
use tokio::sync::mpsc::UnboundedSender;

use crate::{mapping, Mgr};

pub(crate) mod backup;
pub(crate) mod run;
mod style;
#[cfg(test)]
mod resume_tests;

/// How long the phone has to send it, from linking (the server keeps its
/// answer an hour).
const WAIT_MS: u64 = 60 * 60 * 1000;
/// Messages go to the client this many at a time.
const BATCH: usize = 500;
const MAX_ARCHIVE: u64 = 4 << 30;
/// Android writes them up to this.
const MAX_FRAME: u64 = 25 << 20;
/// A backup with forward secrecy starts so; a transfer's never does.
const FORWARD_SECRECY_MAGIC: &[u8; 8] = b"SBACKUP\x01";
const MAC_LEN: u64 = 32;

/// The capability that makes the phone offer the transfer, for the link
/// URL's `capabilities` (Signal's apps call it "backup5").
pub const LINK_CAPABILITIES: &str = "backup5";

/// The archive's MAC and AES keys.
#[derive(Clone)]
pub struct ArchiveKeys {
    mac: [u8; 32],
    aes: [u8; 32],
}

impl ArchiveKeys {
    /// From a backup key (for a transfer, the ephemeral one the phone sent
    /// when linking) and our ACI.
    pub fn new(backup_key: [u8; 32], aci: Uuid) -> Self {
        let key: BackupKey = BackupKey(backup_key);
        let id = key.derive_backup_id(&LAci::from(aci));
        Self::of_id(&key, &id.0)
    }

    fn of_id(key: &BackupKey, id: &[u8; 16]) -> Self {
        let mut both = [0u8; 64];
        Hkdf::<Sha256>::new(None, &key.0)
            .expand_multi_info(&[b"20241007_SIGNAL_BACKUP_ENCRYPT_MESSAGE_BACKUP:".as_slice(), id], &mut both)
            .expect("64 bytes is a valid HKDF-SHA256 length");
        let (mac, aes) = both.split_at(32);
        ArchiveKeys { mac: mac.try_into().expect("32"), aes: aes.try_into().expect("32") }
    }
}

/// A reason people read: its English for the log, their words for them.
fn no(why: Word) -> Reason {
    Reason(why.into())
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_string())
}

/// Check the archive's MAC, then read its frames.
pub fn open(path: &Path, keys: &ArchiveKeys) -> anyhow::Result<Frames<impl Read>> {
    let len = std::fs::metadata(path)?.len();
    match verify(&mut BufReader::new(File::open(path)?), len, keys, &|| false)? {
        Verdict::Good => {}
        // Not translated: a broken archive's details, as they come.
        Verdict::ForwardSecret => bail!("the archive uses forward secrecy, which a transfer never does"),
        Verdict::Bad | Verdict::Stopped => bail!(no(word!("the archive doesn't match its key (a wrong key, or it's damaged)", in "why your older messages didn't come from your phone"))),
    }
    Ok(frames(BufReader::new(File::open(path)?).take(len - MAC_LEN), len, keys)?)
}

#[derive(Debug, PartialEq)]
enum Verdict {
    Good,
    Bad,
    ForwardSecret,
    Stopped,
}

/// Whether an archive of `len` bytes is whole and under these keys.
// Not translated: a broken archive's details, as they come.
fn verify(r: &mut impl Read, len: u64, keys: &ArchiveKeys, stop: &dyn Fn() -> bool) -> io::Result<Verdict> {
    if len < 16 + 16 + MAC_LEN {
        return Err(invalid("the archive is too short"));
    }
    let mut mac = <Hmac<Sha256> as hmac::KeyInit>::new_from_slice(&keys.mac).expect("HMAC takes any key length");
    let mut head = [0u8; 8];
    r.read_exact(&mut head)?;
    if &head == FORWARD_SECRECY_MAGIC {
        return Ok(Verdict::ForwardSecret);
    }
    mac.update(&head);
    let mut left = len - MAC_LEN - 8;
    let mut buf = vec![0u8; 64 << 10];
    while left > 0 {
        if stop() {
            return Ok(Verdict::Stopped);
        }
        let n = buf.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        r.read_exact(&mut buf[..n])?;
        mac.update(&buf[..n]);
        left -= n as u64;
    }
    let mut tag = [0u8; MAC_LEN as usize];
    r.read_exact(&mut tag)?;
    Ok(if mac.verify_slice(&tag).is_ok() { Verdict::Good } else { Verdict::Bad })
}

/// The frames of a checked archive of `len` bytes, `r` being all of it but
/// the MAC.
fn frames<R: Read>(r: R, len: u64, keys: &ArchiveKeys) -> io::Result<Frames<impl Read + use<R>>> {
    let read = Arc::new(AtomicU64::new(0));
    let mut body = Counted { r, n: read.clone() };
    let mut iv = [0u8; 16];
    body.read_exact(&mut iv)?;
    let plain = CbcReader::new(body, &keys.aes, iv);
    Ok(Frames { r: BufReader::new(GzDecoder::new(BufReader::new(plain))), read, total: len - MAC_LEN })
}

/// Counts what's read through it.
struct Counted<R> {
    r: R,
    n: Arc<AtomicU64>,
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.r.read(buf)?;
        self.n.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

/// AES-256-CBC decryption as a reader; drops the PKCS#7 padding at the end.
struct CbcReader<R> {
    inner: R,
    aes: aes::Aes256,
    prev: [u8; 16],
    buf: Vec<u8>,
    out: Vec<u8>,
    pos: usize,
    /// The newest block, held back until we know whether it's the last.
    last: Option<[u8; 16]>,
    done: bool,
}

impl<R: Read> CbcReader<R> {
    fn new(inner: R, key: &[u8; 32], iv: [u8; 16]) -> Self {
        let aes = <aes::Aes256 as aes::cipher::KeyInit>::new_from_slice(key).expect("a 32-byte key");
        CbcReader { inner, aes, prev: iv, buf: vec![0u8; 64 << 10], out: vec![], pos: 0, last: None, done: false }
    }

    // Not translated: a broken archive's details, as they come.
    fn fill(&mut self) -> io::Result<()> {
        self.out.clear();
        self.pos = 0;
        let mut n = 0;
        while n < self.buf.len() {
            match self.inner.read(&mut self.buf[n..]) {
                Ok(0) => break,
                Ok(k) => n += k,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        let end = n < self.buf.len();
        if n % 16 != 0 {
            return Err(invalid("the archive isn't whole AES blocks"));
        }
        for c in self.buf[..n].chunks_exact(16) {
            let mut b = aes::Block::default();
            b.copy_from_slice(c);
            self.aes.decrypt_block(&mut b);
            let mut p = [0u8; 16];
            for (i, x) in p.iter_mut().enumerate() {
                *x = b[i] ^ self.prev[i];
            }
            self.prev.copy_from_slice(c);
            if let Some(l) = self.last.replace(p) {
                self.out.extend_from_slice(&l);
            }
        }
        if end {
            let l = self.last.take().ok_or_else(|| invalid("the archive holds nothing"))?;
            let pad = usize::from(l[15]);
            if pad == 0 || pad > 16 || l[16 - pad..].iter().any(|b| usize::from(*b) != pad) {
                return Err(invalid("the archive's padding is wrong"));
            }
            self.out.extend_from_slice(&l[..16 - pad]);
            self.done = true;
        }
        Ok(())
    }
}

impl<R: Read> Read for CbcReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.pos == self.out.len() {
            if self.done {
                return Ok(0);
            }
            self.fill()?;
        }
        let n = buf.len().min(self.out.len() - self.pos);
        buf[..n].copy_from_slice(&self.out[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

/// The archive's messages, as bytes.
pub struct Frames<R> {
    r: R,
    /// Bytes read of the file they're in, and how many there are.
    read: Arc<AtomicU64>,
    total: u64,
}

impl<R: Read> Frames<R> {
    pub fn new(r: R) -> Self {
        Frames { r, read: Default::default(), total: 0 }
    }

    /// The next message's bytes; `None` at the end.
    // Not translated: a broken archive's details, as they come.
    pub fn next_bytes(&mut self) -> io::Result<Option<Vec<u8>>> {
        let Some(len) = read_varint(&mut self.r)? else { return Ok(None) };
        if len > MAX_FRAME {
            return Err(invalid("a frame in the archive is too big"));
        }
        let mut v = vec![0u8; len as usize];
        self.r.read_exact(&mut v)?;
        Ok(Some(v))
    }
}

/// `None` at a clean end.
// Not translated: a broken archive's details, as they come.
fn read_varint(r: &mut impl Read) -> io::Result<Option<u64>> {
    let mut v = 0u64;
    for i in 0..10 {
        let mut b = [0u8];
        loop {
            match r.read(&mut b) {
                Ok(0) if i == 0 => return Ok(None),
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(_) => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        v |= u64::from(b[0] & 0x7f) << (7 * i);
        if b[0] & 0x80 == 0 {
            return Ok(Some(v));
        }
    }
    Err(invalid("a length in the archive is too long"))
}

/// The parts of Signal's backup.proto we read (libsignal v0.108.2,
/// `rust/message-backup/src/proto/backup.proto`). A oneof's cases are
/// separate optional fields here. Numbers and types are Signal's: the
/// tests decode frames protoc encoded from backup.proto, and a mismatch
/// would make a frame unreadable.
mod pb {
    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Frame {
        #[prost(message, optional, tag = "1")]
        pub account: Option<super::style::proto::AccountData>,
        #[prost(message, optional, tag = "2")]
        pub recipient: Option<Recipient>,
        #[prost(message, optional, tag = "3")]
        pub chat: Option<Chat>,
        #[prost(message, optional, tag = "4")]
        pub chat_item: Option<ChatItem>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Recipient {
        #[prost(uint64, tag = "1")]
        pub id: u64,
        #[prost(message, optional, tag = "2")]
        pub contact: Option<Contact>,
        #[prost(message, optional, tag = "3")]
        pub group: Option<Group>,
        #[prost(message, optional, tag = "5")]
        pub myself: Option<Empty>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Contact {
        #[prost(bytes = "vec", optional, tag = "1")]
        pub aci: Option<Vec<u8>>,
        #[prost(bool, tag = "5")]
        pub blocked: bool,
        #[prost(bool, tag = "10")]
        pub profile_sharing: bool,
        #[prost(bytes = "vec", optional, tag = "9")]
        pub profile_key: Option<Vec<u8>>,
        #[prost(string, optional, tag = "11")]
        pub profile_given_name: Option<String>,
        #[prost(string, optional, tag = "12")]
        pub profile_family_name: Option<String>,
        #[prost(message, optional, tag = "16")]
        pub nickname: Option<Name>,
        #[prost(string, tag = "18")]
        pub system_given_name: String,
        #[prost(string, tag = "19")]
        pub system_family_name: String,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Name {
        #[prost(string, tag = "1")]
        pub given: String,
        #[prost(string, tag = "2")]
        pub family: String,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Group {
        #[prost(bytes = "vec", tag = "1")]
        pub master_key: Vec<u8>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Empty {}

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Chat {
        #[prost(uint64, tag = "1")]
        pub id: u64,
        #[prost(uint64, tag = "2")]
        pub recipient_id: u64,
        #[prost(uint32, optional, tag = "4")]
        pub pinned_order: Option<u32>,
        #[prost(uint64, optional, tag = "5")]
        pub expiration_timer_ms: Option<u64>,
        #[prost(message, optional, tag = "9")]
        pub style: Option<super::style::proto::ChatStyle>,
        #[prost(uint32, tag = "10")]
        pub expire_timer_version: u32,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct ChatItem {
        #[prost(uint64, tag = "1")]
        pub chat_id: u64,
        #[prost(uint64, tag = "2")]
        pub author_id: u64,
        #[prost(uint64, tag = "3")]
        pub date_sent: u64,
        #[prost(uint64, optional, tag = "4")]
        pub expire_start_date: Option<u64>,
        #[prost(uint64, optional, tag = "5")]
        pub expires_in_ms: Option<u64>,
        /// Earlier versions of an edited message, oldest first.
        #[prost(message, repeated, tag = "6")]
        pub revisions: Vec<ChatItem>,
        #[prost(message, optional, tag = "8")]
        pub incoming: Option<Incoming>,
        #[prost(message, optional, tag = "9")]
        pub outgoing: Option<Outgoing>,
        #[prost(message, optional, tag = "10")]
        pub directionless: Option<Empty>,
        #[prost(message, optional, tag = "11")]
        pub standard_message: Option<StandardMessage>,
        #[prost(message, optional, tag = "12")]
        pub contact_message: Option<ContactMessage>,
        #[prost(message, optional, tag = "13")]
        pub sticker_message: Option<StickerMessage>,
        #[prost(message, optional, tag = "14")]
        pub remote_deleted_message: Option<Empty>,
        #[prost(message, optional, tag = "15")]
        pub update_message: Option<ChatUpdateMessage>,
        #[prost(message, optional, tag = "16")]
        pub payment_notification: Option<PaymentNotification>,
        #[prost(message, optional, tag = "17")]
        pub gift_badge: Option<Empty>,
        #[prost(message, optional, tag = "18")]
        pub view_once_message: Option<ViewOnceMessage>,
        #[prost(message, optional, tag = "19")]
        pub direct_story_reply_message: Option<DirectStoryReplyMessage>,
        #[prost(message, optional, tag = "20")]
        pub poll: Option<Poll>,
        #[prost(message, optional, tag = "21")]
        pub pin_details: Option<PinDetails>,
        #[prost(message, optional, tag = "22")]
        pub admin_deleted_message: Option<Empty>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Outgoing {
        #[prost(message, repeated, tag = "1")]
        pub send_status: Vec<SendStatus>,
    }

    /// Of how it went, only whether they viewed (or played) it: we show no
    /// other mark on a message, live either.
    #[derive(Clone, PartialEq, prost::Message)]
    pub struct SendStatus {
        #[prost(uint64, tag = "1")]
        pub recipient_id: u64,
        #[prost(message, optional, tag = "7")]
        pub viewed: Option<Empty>,
    }

    /// Set only while it's pinned.
    #[derive(Clone, PartialEq, prost::Message)]
    pub struct PinDetails {
        #[prost(uint64, tag = "1")]
        pub pinned_at_timestamp: u64,
        /// Unset (or 0): until unpinned.
        #[prost(uint64, optional, tag = "2")]
        pub pin_expires_at_timestamp: Option<u64>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct StandardMessage {
        #[prost(message, optional, tag = "1")]
        pub quote: Option<Quote>,
        #[prost(message, optional, tag = "2")]
        pub text: Option<Text>,
        #[prost(message, repeated, tag = "3")]
        pub attachments: Vec<MessageAttachment>,
        #[prost(message, repeated, tag = "4")]
        pub link_preview: Vec<LinkPreview>,
        /// The whole text of a long message (`text` holds its start).
        #[prost(message, optional, tag = "5")]
        pub long_text: Option<FilePointer>,
        #[prost(message, repeated, tag = "6")]
        pub reactions: Vec<Reaction>,
    }

    /// Its `date` (5) we don't read: our previews have none, live either.
    #[derive(Clone, PartialEq, prost::Message)]
    pub struct LinkPreview {
        #[prost(string, tag = "1")]
        pub url: String,
        #[prost(string, optional, tag = "2")]
        pub title: Option<String>,
        #[prost(message, optional, tag = "3")]
        pub image: Option<FilePointer>,
        #[prost(string, optional, tag = "4")]
        pub description: Option<String>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Reaction {
        #[prost(string, tag = "1")]
        pub emoji: String,
        #[prost(uint64, tag = "2")]
        pub author_id: u64,
        #[prost(uint64, tag = "3")]
        pub sent_timestamp: u64,
        /// Higher is newer (a counter or a time, by client).
        #[prost(uint64, tag = "4")]
        pub sort_order: u64,
    }

    /// Its attachment (1) we never keep, as live.
    #[derive(Clone, PartialEq, prost::Message)]
    pub struct ViewOnceMessage {
        #[prost(message, repeated, tag = "2")]
        pub reactions: Vec<Reaction>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Text {
        #[prost(string, tag = "1")]
        pub body: String,
        #[prost(message, repeated, tag = "2")]
        pub body_ranges: Vec<BodyRange>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct BodyRange {
        #[prost(uint32, tag = "1")]
        pub start: u32,
        #[prost(uint32, tag = "2")]
        pub length: u32,
        #[prost(bytes = "vec", optional, tag = "3")]
        pub mention_aci: Option<Vec<u8>>,
        /// NONE 0, BOLD 1, ITALIC 2, SPOILER 3, STRIKETHROUGH 4, MONOSPACE 5.
        #[prost(int32, optional, tag = "4")]
        pub style: Option<i32>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Quote {
        #[prost(uint64, optional, tag = "1")]
        pub target_sent_timestamp: Option<u64>,
        #[prost(uint64, tag = "2")]
        pub author_id: u64,
        #[prost(message, optional, tag = "3")]
        pub text: Option<Text>,
        /// A private reply's: the group the original is in, if the phone
        /// still has it.
        #[prost(uint64, optional, tag = "7")]
        pub private_reply_group: Option<u64>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct ContactMessage {
        #[prost(message, optional, tag = "1")]
        pub contact: Option<ContactAttachment>,
        #[prost(message, repeated, tag = "2")]
        pub reactions: Vec<Reaction>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct ContactAttachment {
        #[prost(message, optional, tag = "1")]
        pub name: Option<ContactName>,
        #[prost(message, repeated, tag = "3")]
        pub number: Vec<ContactField>,
        #[prost(message, repeated, tag = "4")]
        pub email: Vec<ContactField>,
        #[prost(message, repeated, tag = "5")]
        pub address: Vec<ContactAddress>,
        #[prost(message, optional, tag = "6")]
        pub avatar: Option<FilePointer>,
        #[prost(string, tag = "7")]
        pub organization: String,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct ContactName {
        #[prost(string, tag = "1")]
        pub given_name: String,
        #[prost(string, tag = "2")]
        pub family_name: String,
        #[prost(string, tag = "3")]
        pub prefix: String,
        #[prost(string, tag = "4")]
        pub suffix: String,
        #[prost(string, tag = "5")]
        pub middle_name: String,
        #[prost(string, tag = "6")]
        pub nickname: String,
    }

    /// A phone number or an email: both have these.
    #[derive(Clone, PartialEq, prost::Message)]
    pub struct ContactField {
        #[prost(string, tag = "1")]
        pub value: String,
        /// UNKNOWN 0 (home), HOME 1, MOBILE 2, WORK 3, CUSTOM 4: from 1 on,
        /// as in a live message.
        #[prost(int32, tag = "2")]
        pub kind: i32,
        #[prost(string, tag = "3")]
        pub label: String,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct ContactAddress {
        /// UNKNOWN 0 (home), HOME 1, WORK 2, CUSTOM 3.
        #[prost(int32, tag = "1")]
        pub kind: i32,
        #[prost(string, tag = "2")]
        pub label: String,
        #[prost(string, tag = "3")]
        pub street: String,
        #[prost(string, tag = "4")]
        pub pobox: String,
        #[prost(string, tag = "5")]
        pub neighborhood: String,
        #[prost(string, tag = "6")]
        pub city: String,
        #[prost(string, tag = "7")]
        pub region: String,
        #[prost(string, tag = "8")]
        pub postcode: String,
        #[prost(string, tag = "9")]
        pub country: String,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct StickerMessage {
        #[prost(message, optional, tag = "1")]
        pub sticker: Option<Sticker>,
        #[prost(message, repeated, tag = "2")]
        pub reactions: Vec<Reaction>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Sticker {
        #[prost(bytes = "vec", tag = "1")]
        pub pack_id: Vec<u8>,
        #[prost(bytes = "vec", tag = "2")]
        pub pack_key: Vec<u8>,
        #[prost(uint32, tag = "3")]
        pub sticker_id: u32,
        #[prost(string, optional, tag = "4")]
        pub emoji: Option<String>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct ChatUpdateMessage {
        #[prost(message, optional, tag = "1")]
        pub simple_update: Option<SimpleUpdate>,
        #[prost(message, optional, tag = "7")]
        pub individual_call: Option<IndividualCall>,
        #[prost(message, optional, tag = "8")]
        pub group_call: Option<GroupCall>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct SimpleUpdate {
        #[prost(int32, tag = "1")]
        pub kind: i32,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct IndividualCall {
        #[prost(uint64, optional, tag = "1")]
        pub call_id: Option<u64>,
        /// UNKNOWN 0 (audio), AUDIO 1, VIDEO 2.
        #[prost(int32, tag = "2")]
        pub kind: i32,
        /// UNKNOWN 0 (incoming), INCOMING 1, OUTGOING 2.
        #[prost(int32, tag = "3")]
        pub direction: i32,
        /// UNKNOWN 0 (accepted), ACCEPTED 1, NOT_ACCEPTED 2, MISSED 3,
        /// MISSED_NOTIFICATION_PROFILE 4.
        #[prost(int32, tag = "4")]
        pub state: i32,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct GroupCall {
        #[prost(uint64, optional, tag = "1")]
        pub call_id: Option<u64>,
        #[prost(uint64, optional, tag = "3")]
        pub ringer_recipient_id: Option<u64>,
        #[prost(uint64, optional, tag = "4")]
        pub started_call_recipient_id: Option<u64>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct PaymentNotification {
        #[prost(string, optional, tag = "1")]
        pub amount_mob: Option<String>,
        #[prost(string, optional, tag = "3")]
        pub note: Option<String>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct DirectStoryReplyMessage {
        #[prost(message, optional, tag = "1")]
        pub text_reply: Option<TextReply>,
        #[prost(string, optional, tag = "2")]
        pub emoji: Option<String>,
        #[prost(message, repeated, tag = "3")]
        pub reactions: Vec<Reaction>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct TextReply {
        #[prost(message, optional, tag = "1")]
        pub text: Option<Text>,
        #[prost(message, optional, tag = "2")]
        pub long_text: Option<FilePointer>,
    }

    /// IncomingMessageDetails.
    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Incoming {
        #[prost(bool, tag = "3")]
        pub read: bool,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Poll {
        #[prost(string, tag = "1")]
        pub question: String,
        #[prost(bool, tag = "2")]
        pub allow_multiple: bool,
        #[prost(message, repeated, tag = "3")]
        pub options: Vec<PollOption>,
        #[prost(bool, tag = "4")]
        pub has_ended: bool,
        #[prost(message, repeated, tag = "5")]
        pub reactions: Vec<Reaction>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct PollOption {
        #[prost(string, tag = "1")]
        pub option: String,
        #[prost(message, repeated, tag = "2")]
        pub votes: Vec<PollVote>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct PollVote {
        #[prost(uint64, tag = "1")]
        pub voter_id: u64,
        #[prost(uint32, tag = "2")]
        pub vote_count: u32,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct MessageAttachment {
        #[prost(message, optional, tag = "1")]
        pub pointer: Option<FilePointer>,
        /// NONE 0, VOICE_MESSAGE 1, BORDERLESS 2, GIF 3.
        #[prost(int32, tag = "2")]
        pub flag: i32,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct FilePointer {
        #[prost(string, optional, tag = "4")]
        pub content_type: Option<String>,
        #[prost(string, optional, tag = "7")]
        pub file_name: Option<String>,
        #[prost(uint32, optional, tag = "8")]
        pub width: Option<u32>,
        #[prost(uint32, optional, tag = "9")]
        pub height: Option<u32>,
        #[prost(string, optional, tag = "10")]
        pub caption: Option<String>,
        #[prost(message, optional, tag = "13")]
        pub locator_info: Option<LocatorInfo>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct LocatorInfo {
        #[prost(bytes = "vec", tag = "1")]
        pub key: Vec<u8>,
        #[prost(uint32, tag = "3")]
        pub size: u32,
        #[prost(string, optional, tag = "4")]
        pub transit_cdn_key: Option<String>,
        #[prost(uint32, optional, tag = "5")]
        pub transit_cdn_number: Option<u32>,
        /// In an on-device backup (transfer/backup.rs): opens its file there.
        #[prost(bytes = "vec", optional, tag = "9")]
        pub local_key: Option<Vec<u8>>,
        /// Set when the phone had downloaded the file (the usual case);
        /// else `encrypted_digest`, the sender's.
        #[prost(bytes = "vec", optional, tag = "10")]
        pub plaintext_hash: Option<Vec<u8>>,
        #[prost(bytes = "vec", optional, tag = "11")]
        pub encrypted_digest: Option<Vec<u8>>,
    }
}

enum Who {
    Me,
    Person(Aci),
    Group(GroupId),
    /// Someone we know only by number (see [`Skipped::number_only`]).
    NumberOnly,
    /// A story list, a call link, the release notes…
    Other,
}

/// Messages (and reactions) left out, by why. Logged (as counts only) and
/// checked by the tests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Skipped {
    /// In chats with someone the phone knows only by number (no ACI in
    /// their recipient frame, perhaps a PNI): SMS from before Signal
    /// dropped it, or messages to someone who never answered. Our 1:1
    /// chats are their peer's ACI, so there's no chat to put them in.
    /// Anyone the frame gives an ACI is a chat like any other, whatever
    /// else it has (a number, a PNI, unregistered since).
    pub number_only: u64,
    /// In chats that are neither 1:1s nor groups (Signal's release notes).
    pub other_chats: u64,
    /// Disappearing messages whose time was up.
    pub expired: u64,
    /// Chat updates other than calls and what someone sent (group changes,
    /// safety numbers, timer changes…): not shown live either.
    pub updates: u64,
    /// With nothing in them we know, or by an author we don't.
    pub unknown: u64,
    /// Frames that didn't decode.
    pub unreadable: u64,
    /// Reactions on messages we keep, by someone we don't know by ACI, or
    /// not one emoji (the live path ignores those too).
    pub reactions: u64,
}

#[derive(Clone, Copy)]
enum Skip {
    NumberOnly,
    OtherChat,
    Expired,
    Update,
    Unknown,
}

/// What an import added, and what it left out.
#[derive(Debug, Default)]
pub struct Imported {
    pub messages: u64,
    /// 1:1 chats listed (Note to Self included), with messages or without.
    pub dms: u64,
    /// See [`Importer::timers`].
    pub timers: Vec<(Aci, u32, u32)>,
    /// See [`Importer::people`].
    pub people: Vec<Person>,
    pub skipped: Skipped,
    /// An on-device backup's.
    pub(crate) files: Vec<backup::LocalFile>,
}

/// What the phone knew of someone: their profile key (for their name,
/// photo and sealed sender) and the name it showed for them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub aci: Aci,
    pub profile_key: Option<[u8; 32]>,
    pub name: Option<String>,
}

/// A 1:1 chat in the archive: whether the phone pinned it, and how many
/// messages it had (kept by us or not).
struct DmChat {
    group: GroupId,
    pinned: bool,
    items: u64,
}

/// The name Signal's apps show for a contact: the nickname we gave them,
/// then the phone's address book, then their profile.
fn name_of(c: &pb::Contact) -> Option<String> {
    let join = |given: &str, family: &str| {
        let n = format!("{} {}", given.trim(), family.trim());
        let n = n.trim();
        (!n.is_empty()).then(|| n.to_string())
    };
    c.nickname
        .as_ref()
        .and_then(|n| join(&n.given, &n.family))
        .or_else(|| join(&c.system_given_name, &c.system_family_name))
        .or_else(|| join(c.profile_given_name.as_deref().unwrap_or(""), c.profile_family_name.as_deref().unwrap_or("")))
}

/// Turns frames into messages, remembering who and which chat ids mean.
pub struct Importer {
    me: Aci,
    /// Disappearing messages whose time is up by then are left out.
    now: u64,
    recipients: HashMap<u64, Who>,
    chats: HashMap<u64, GroupId>,
    number_only_chats: HashSet<u64>,
    /// People we'd accepted (shared our profile with) and not blocked.
    pub accepted: Vec<Aci>,
    /// Each 1:1 chat's disappearing timer (seconds, 0 for off) and its
    /// version, as the phone has them.
    pub timers: Vec<(Aci, u32, u32)>,
    /// People with a known profile key or name.
    pub people: Vec<Person>,
    /// 1:1 chats by the archive's chat id.
    dms: HashMap<u64, DmChat>,
    pub skipped: Skipped,
    /// Its chat colours and wallpapers.
    pub styles: FromSignal,
    /// An on-device backup's files.
    locals: Option<backup::Locals>,
}

impl Importer {
    pub fn new(me: Aci, now: u64) -> Self {
        Importer {
            me,
            now,
            recipients: HashMap::new(),
            chats: HashMap::new(),
            number_only_chats: HashSet::new(),
            accepted: vec![],
            timers: vec![],
            people: vec![],
            dms: HashMap::new(),
            skipped: Skipped::default(),
            styles: FromSignal::default(),
            locals: None,
        }
    }

    /// The 1:1 chats to list: every one the phone had messages in (even if
    /// we keep none of them: all disappeared, or only chat updates), and
    /// pinned ones. As Signal Desktop lists a transfer's chats.
    pub fn listed_dms(&self) -> Vec<GroupId> {
        let mut out: Vec<GroupId> = self.dms.values().filter(|d| d.items > 0 || d.pinned).map(|d| d.group).collect();
        out.sort();
        out.dedup();
        out
    }

    /// One frame: a message to add, if it's one we keep.
    pub fn frame(&mut self, bytes: &[u8]) -> Result<Option<(GroupId, HistoryItem)>, prost::DecodeError> {
        let f = pb::Frame::decode(bytes)?;
        if let Some(a) = f.account {
            style::of_account(&a, &mut self.styles);
            return Ok(None);
        }
        if let Some(r) = f.recipient {
            let who = if r.myself.is_some() {
                Who::Me
            } else if let Some(c) = r.contact {
                match c.aci.as_ref().and_then(|b| mapping::aci_from(None, Some(b))) {
                    Some(a) => {
                        if c.profile_sharing && !c.blocked {
                            self.accepted.push(a.clone());
                        }
                        let profile_key = c.profile_key.as_deref().and_then(|k| <[u8; 32]>::try_from(k).ok()).filter(|k| *k != [0; 32]);
                        let name = name_of(&c);
                        if profile_key.is_some() || name.is_some() {
                            self.people.push(Person { aci: a.clone(), profile_key, name });
                        }
                        Who::Person(a)
                    }
                    None => Who::NumberOnly,
                }
            } else if let Some(g) = r.group {
                match <[u8; 32]>::try_from(g.master_key.as_slice()) {
                    Ok(mk) => Who::Group(mapping::group_id_of(&mk)),
                    Err(_) => Who::Other,
                }
            } else {
                Who::Other
            };
            self.recipients.insert(r.id, who);
            return Ok(None);
        }
        if let Some(c) = f.chat {
            let g = match self.recipients.get(&c.recipient_id) {
                Some(Who::Me) => dm_group(&self.me),
                Some(Who::Person(a)) => dm_group(a),
                Some(Who::Group(g)) => Some(*g),
                Some(Who::NumberOnly) => {
                    self.number_only_chats.insert(c.id);
                    None
                }
                Some(Who::Other) | None => None,
            };
            if let Some(g) = g {
                self.chats.insert(c.id, g);
                if let Some(s) = &c.style {
                    style::of_chat(g, s, &mut self.styles);
                }
                if dm_peer(&g).is_some() {
                    self.dms.insert(c.id, DmChat { group: g, pinned: c.pinned_order.is_some(), items: 0 });
                }
            }
            if let Some(Who::Person(a)) = self.recipients.get(&c.recipient_id) {
                if c.expire_timer_version > 0 {
                    let secs = (c.expiration_timer_ms.unwrap_or(0) / 1000).min(u32::MAX as u64) as u32;
                    self.timers.push((a.clone(), secs, c.expire_timer_version));
                }
            }
            return Ok(None);
        }
        let Some(it) = f.chat_item else { return Ok(None) };
        if let Some(d) = self.dms.get_mut(&it.chat_id) {
            d.items += 1;
        }
        match self.item(it) {
            Ok((g, m)) => {
                if let Some(l) = &mut self.locals {
                    l.kept(g, &m);
                }
                Ok(Some((g, m)))
            }
            Err(why) => {
                if let Some(l) = &mut self.locals {
                    l.skipped();
                }
                let s = &mut self.skipped;
                *match why {
                    Skip::NumberOnly => &mut s.number_only,
                    Skip::OtherChat => &mut s.other_chats,
                    Skip::Expired => &mut s.expired,
                    Skip::Update => &mut s.updates,
                    Skip::Unknown => &mut s.unknown,
                } += 1;
                Ok(None)
            }
        }
    }

    fn attachment(&mut self, p: Option<&pb::FilePointer>, flag: i32, n: usize) -> Attachment {
        let mut a = attachment(p, flag, n);
        if let Some(l) = &mut self.locals {
            l.note(p, n, &mut a);
        }
        a
    }

    fn person(&self, id: u64) -> Option<Aci> {
        match self.recipients.get(&id)? {
            Who::Me => Some(self.me.clone()),
            Who::Person(a) => Some(a.clone()),
            _ => None,
        }
    }

    fn item(&mut self, it: pb::ChatItem) -> Result<(GroupId, HistoryItem), Skip> {
        let group = match self.chats.get(&it.chat_id) {
            Some(g) => *g,
            None if self.number_only_chats.contains(&it.chat_id) => return Err(Skip::NumberOnly),
            None => return Err(Skip::OtherChat),
        };
        // backup.proto: one with no direction is skipped.
        if it.incoming.is_none() && it.outgoing.is_none() && it.directionless.is_none() {
            return Err(Skip::Unknown);
        }
        // Live edits, quotes and reactions name a message by its first
        // version's time; the phone may give the latest edit's.
        let sent_at = it.revisions.iter().map(|r| r.date_sent).chain([it.date_sent]).filter(|t| *t > 0).min().unwrap_or(it.date_sent);
        let mut author = self.person(it.author_id);
        let mut item = HistoryItem { sent_at, edited: !it.revisions.is_empty(), ..Default::default() };
        // Each kind that can have reactions carries its own list.
        let mut reactions = vec![];
        if let Some(m) = it.standard_message {
            let text = m.text.unwrap_or_default();
            item.attachments = m.attachments.iter().enumerate().map(|(n, a)| self.attachment(a.pointer.as_ref(), a.flag, n)).collect();
            // A long message's whole text is a file, as on a live one.
            if let Some(p) = &m.long_text {
                let n = item.attachments.len();
                item.attachments.push(self.attachment(Some(p), 0, n));
            }
            item.quote = m.quote.and_then(|q| self.quote(q));
            if text.body.is_empty() && item.attachments.is_empty() && item.quote.is_none() {
                return Err(Skip::Unknown);
            }
            item.ranges = ranges(&text.body_ranges);
            item.body = text.body;
            item.previews = m.link_preview.iter().filter_map(|p| self.preview(p)).collect();
            reactions = m.reactions;
        } else if let Some(m) = it.sticker_message {
            let s = m.sticker.ok_or(Skip::Unknown)?;
            item.sticker = Some(Sticker {
                pack: PackRef { pack_id: hex::encode(&s.pack_id), pack_key: hex::encode(&s.pack_key) },
                sticker_id: s.sticker_id,
                emoji: s.emoji.unwrap_or_default(),
            });
            reactions = m.reactions;
        } else if it.remote_deleted_message.is_some() || it.admin_deleted_message.is_some() {
            item.deleted = true;
        } else if let Some(v) = it.view_once_message {
            item.view_once = true;
            reactions = v.reactions;
        } else if let Some(mut p) = it.poll {
            reactions = std::mem::take(&mut p.reactions);
            item.poll = Some(self.poll(p));
        } else if let Some(c) = it.contact_message {
            item.special = Some(Special::Contact { cards: vec![self.contact_card(c.contact.unwrap_or_default())] });
            reactions = c.reactions;
        } else if let Some(p) = it.payment_notification {
            item.special = Some(Special::Payment { what: PaymentKind::Payment, amount: p.amount_mob.unwrap_or_default(), note: p.note.unwrap_or_default() });
        } else if it.gift_badge.is_some() {
            item.special = Some(Special::GiftBadge);
        } else if let Some(r) = it.direct_story_reply_message {
            reactions = r.reactions;
            // Only 1:1s have these, so it's ours or theirs; which story it
            // was the archive doesn't say.
            let story = dm_peer(&group).map(|peer| if author.as_ref() == Some(&self.me) { peer } else { self.me.clone() });
            if let Some(t) = r.text_reply {
                let text = t.text.unwrap_or_default();
                item.ranges = ranges(&text.body_ranges);
                item.body = text.body;
                item.attachments = t.long_text.iter().map(|p| self.attachment(Some(p), 0, 0)).collect();
                item.special = Some(Special::StoryReply { author: story, sent_at: None });
            } else {
                let emoji = r.emoji.filter(|e| !e.is_empty()).ok_or(Skip::Unknown)?;
                item.special = Some(Special::StoryReaction { author: story, emoji, sent_at: None });
            }
        } else if let Some(s) = it.update_message.as_ref().and_then(sent_update) {
            item.special = Some(s);
        } else if let Some(u) = it.update_message {
            let (by, call) = self.call(group, u, author.as_ref()).ok_or(Skip::Update)?;
            author = Some(by);
            item.call = Some(call);
        } else {
            return Err(Skip::Unknown);
        }
        item.author = author.ok_or(Skip::Unknown)?;
        if !item.deleted {
            item.pin = it.pin_details.map(|p| HistoryPin { at: p.pinned_at_timestamp, until: p.pin_expires_at_timestamp.filter(|t| *t > 0) });
        }
        item.unread = it.incoming.is_some_and(|i| !i.read) && item.author != self.me;
        // Core keeps these for what can be viewed or played, and is ours.
        let status = it.outgoing.map(|o| o.send_status).unwrap_or_default();
        item.viewed_by = status.iter().filter(|x| x.viewed.is_some()).filter_map(|x| self.person(x.recipient_id)).collect();
        // A disappearing message keeps its timer. Ours started when sent
        // (Signal's rule); someone else's when first read, so one unread
        // on the phone starts when we first show it.
        if let Some(ms) = it.expires_in_ms.filter(|t| *t > 0) {
            let start = it.expire_start_date.filter(|t| *t > 0).or((item.author == self.me).then_some(sent_at));
            if start.is_some_and(|s| s.saturating_add(ms) <= self.now) {
                return Err(Skip::Expired);
            }
            item.expires_in = Some(ms.div_ceil(1000).min(u64::from(u32::MAX)) as u32);
            item.expire_start = start;
        }
        // Last, so only a kept message's reactions count.
        item.reactions = self.reactions(reactions, sent_at);
        Ok((group, item))
    }

    /// The reactions we can show, as live: each by someone we know by ACI
    /// (us included), and one emoji. The rest are counted. Signal keeps
    /// one per person; should an archive have more, their latest decides.
    fn reactions(&mut self, mut rs: Vec<pb::Reaction>, sent_at: u64) -> Vec<HistoryReaction> {
        rs.sort_by_key(|r| std::cmp::Reverse(r.sort_order));
        let mut seen = HashSet::new();
        let mut out = vec![];
        for r in rs.into_iter().filter(|r| seen.insert(r.author_id)) {
            match self.person(r.author_id).filter(|_| guild_core::emoji::is_signal_reaction_emoji(&r.emoji)) {
                Some(author) => out.push(HistoryReaction { author, emoji: r.emoji, at: if r.sent_timestamp > 0 { r.sent_timestamp } else { sent_at } }),
                None => self.skipped.reactions += 1,
            }
        }
        out.reverse();
        out
    }

    fn quote(&self, q: pb::Quote) -> Option<Quote> {
        let text = q.text.unwrap_or_default();
        let group = q.private_reply_group.and_then(|id| match self.recipients.get(&id)? {
            Who::Group(g) => Some(*g),
            _ => None,
        });
        // One whose message the phone couldn't find still shows its text.
        Some(Quote { author: self.person(q.author_id)?, sent_at: q.target_sent_timestamp.unwrap_or(0), ranges: ranges(&text.body_ranges), text: text.body, group })
    }

    /// Signal lists each option's voters; we keep each voter's choices.
    fn poll(&self, p: pb::Poll) -> Poll {
        let mut votes: BTreeMap<Aci, Vote> = BTreeMap::new();
        for (i, o) in p.options.iter().enumerate() {
            for v in &o.votes {
                let Some(voter) = self.person(v.voter_id) else { continue };
                let vote = votes.entry(voter.clone()).or_insert_with(|| Vote { voter, count: 0, options: vec![] });
                vote.count = vote.count.max(v.vote_count);
                vote.options.push(i as u32);
            }
        }
        Poll {
            question: p.question,
            options: p.options.into_iter().map(|o| o.option).collect(),
            allow_multiple: p.allow_multiple,
            ended: p.has_ended,
            votes: votes.into_values().collect(),
        }
    }

    /// A call's line, as the live path makes one: whose it is, and how it
    /// went. `None` for other chat updates.
    fn call(&self, group: GroupId, u: pb::ChatUpdateMessage, author: Option<&Aci>) -> Option<(Aci, CallInfo)> {
        if let Some(c) = u.individual_call {
            let peer = dm_peer(&group)?;
            let outgoing = c.direction == 2;
            let accepted = matches!(c.state, 0 | 1);
            let state = match (outgoing, accepted) {
                (_, true) => "answered",
                (true, false) => "unanswered",
                (false, false) => "missed",
            };
            let by = if outgoing { self.me.clone() } else { peer };
            return Some((by, CallInfo { id: c.call_id.unwrap_or_default(), video: c.kind == 2, outgoing, state: state.into(), ..Default::default() }));
        }
        let c = u.group_call?;
        let by = c.started_call_recipient_id.or(c.ringer_recipient_id).and_then(|id| self.person(id)).or_else(|| author.cloned())?;
        Some((by, CallInfo { id: c.call_id.unwrap_or_default(), group: true, state: "started".into(), ..Default::default() }))
    }

    /// A link preview, as the live path keeps one. Its image comes only if the
    /// phone sent it: one it didn't could only fail to load.
    fn preview(&mut self, p: &pb::LinkPreview) -> Option<LinkPreview> {
        let image = p.image.as_ref().map(|f| self.attachment(Some(f), 0, 0)).filter(|a| !a.id.starts_with(GONE));
        Some(LinkPreview {
            url: Some(p.url.clone()).filter(|u| !u.is_empty())?,
            title: p.title.clone().unwrap_or_default(),
            description: p.description.clone().unwrap_or_default(),
            image,
        })
    }

    /// A shared contact, by way of the live message's form: the two differ
    /// only in numbering. Its photo comes only if the phone sent it.
    fn contact_card(&mut self, c: pb::ContactAttachment) -> ContactCard {
        use presage::proto::data_message::{contact, Contact};
        let kind = |k: i32| Some(k).filter(|k| *k > 0);
        let avatar = c.avatar.as_ref().map(|f| self.attachment(Some(f), 0, 0)).filter(|a| !a.id.starts_with(GONE));
        let live = Contact {
            name: c.name.map(|n| contact::Name {
                given_name: Some(n.given_name),
                family_name: Some(n.family_name),
                prefix: Some(n.prefix),
                suffix: Some(n.suffix),
                middle_name: Some(n.middle_name),
                nickname: Some(n.nickname),
            }),
            number: c.number.into_iter().map(|p| contact::Phone { value: Some(p.value), r#type: kind(p.kind), label: Some(p.label) }).collect(),
            email: c.email.into_iter().map(|p| contact::Email { value: Some(p.value), r#type: kind(p.kind), label: Some(p.label) }).collect(),
            address: c
                .address
                .into_iter()
                .map(|a| contact::PostalAddress {
                    r#type: kind(a.kind),
                    label: Some(a.label),
                    street: Some(a.street),
                    pobox: Some(a.pobox),
                    neighborhood: Some(a.neighborhood),
                    city: Some(a.city),
                    region: Some(a.region),
                    postcode: Some(a.postcode),
                    country: Some(a.country),
                })
                .collect(),
            avatar: None,
            organization: Some(c.organization),
            ..Default::default()
        };
        ContactCard { avatar, ..mapping::contact_card(&live) }
    }
}

/// Chat updates that are messages someone sent, which the live path shows.
fn sent_update(u: &pb::ChatUpdateMessage) -> Option<Special> {
    let payment = |what| Some(Special::Payment { what, amount: String::new(), note: String::new() });
    match u.simple_update.as_ref()?.kind {
        10 => payment(PaymentKind::Activated),
        11 => payment(PaymentKind::ActivationRequest),
        12 => Some(Special::Unsupported),
        _ => None,
    }
}

fn ranges(rs: &[pb::BodyRange]) -> Vec<rich::BodyRange> {
    rs.iter()
        .filter_map(|r| {
            let kind = match &r.mention_aci {
                Some(a) => rich::RangeKind::Mention { aci: mapping::aci_from(None, Some(a))? },
                None => match r.style? {
                    1 => rich::RangeKind::Bold,
                    2 => rich::RangeKind::Italic,
                    3 => rich::RangeKind::Spoiler,
                    4 => rich::RangeKind::Strikethrough,
                    5 => rich::RangeKind::Monospace,
                    _ => return None,
                },
            };
            Some(rich::BodyRange { start: r.start, length: r.length, kind })
        })
        .collect()
}

/// Attachment ids of ours (presage's own are [`mapping::attachment_id`]).
/// A file on the transit tier that the phone had downloaded comes with
/// its plaintext's hash, not the digest presage checks:
/// `TRANSIT` ‖ hex hash ‖ ":" ‖ pointer id.
const TRANSIT: &str = "transfer-file:";
/// A file the phone didn't send (gone from the transit tier, or never
/// uploaded): `GONE` ‖ its place in the message ‖ ":" ‖ pointer id,
/// without a key.
const GONE: &str = guild_core::backup_import::NEVER_CAME;

/// An attachment, as a pointer like a live message's. It downloads while
/// the phone's transit-tier upload lasts (Signal keeps those for weeks);
/// otherwise it's a tile that can't load, as a live one past that time,
/// so the message isn't lost. `n`: its place in the message.
fn attachment(p: Option<&pb::FilePointer>, flag: i32, n: usize) -> Attachment {
    let flags = match flag {
        1 => Flags::VoiceMessage as u32,
        2 => Flags::Borderless as u32,
        3 => Flags::Gif as u32,
        _ => 0,
    };
    let p = p.cloned().unwrap_or_default();
    let ptr = AttachmentPointer {
        content_type: p.content_type,
        file_name: p.file_name,
        width: p.width,
        height: p.height,
        caption: p.caption,
        flags: Some(flags),
        size: p.locator_info.as_ref().map(|l| l.size),
        ..Default::default()
    };
    if let Some(l) = p.locator_info.filter(|l| l.key.len() == 64) {
        if let Some(cdn_key) = l.transit_cdn_key.filter(|k| !k.is_empty()) {
            let ptr = AttachmentPointer {
                attachment_identifier: Some(AttachmentIdentifier::CdnKey(cdn_key)),
                cdn_number: l.transit_cdn_number,
                key: Some(l.key),
                ..ptr.clone()
            };
            if let Some(d) = l.encrypted_digest.filter(|d| !d.is_empty()) {
                return mapping::attachment_of(&AttachmentPointer { digest: Some(d), ..ptr });
            }
            if let Some(h) = l.plaintext_hash.filter(|h| h.len() == 32) {
                let mut a = mapping::attachment_of(&ptr);
                a.id = format!("{TRANSIT}{}:{}", hex::encode(h), a.id);
                return a;
            }
        }
    }
    let mut a = mapping::attachment_of(&ptr);
    a.id = format!("{GONE}{n}:{}", a.id);
    a
}

/// Fetch a file the transfer added, if `id` is one of ours (`None`: it's
/// presage's).
pub(crate) async fn attachment_file(m: &Mgr, id: &str) -> Option<anyhow::Result<Vec<u8>>> {
    if id.starts_with(GONE) {
        return Some(Err(no(word!("Your phone didn't send this file with your history (it's still on your phone).")).into()));
    }
    // Core gives those it copied; this one it couldn't.
    if backup::is_local(id) {
        return Some(Err(no(word!("This file wasn't in your Signal backup.")).into()));
    }
    let rest = id.strip_prefix(TRANSIT)?;
    Some(
        async {
            // Not translated: a broken file's details, as they come.
            let (hash, ptr) = rest.split_once(':').context("a damaged attachment id")?;
            let hash = hex::decode(hash)?;
            let ptr = mapping::pointer_from_id(ptr)?;
            // Not translated: a broken file's details, as they come.
            let key: [u8; 64] = ptr.key().try_into().map_err(|_| anyhow!("a damaged attachment key"))?;
            let mut push = PushService::new(m.registration_data().signal_servers, None, crate::admin::USER_AGENT);
            let dl = push.get_attachment(&ptr).await?;
            // Not futures' read_to_end: it holds the thread (download.rs).
            let data = crate::download::read_all(dl.stream, ptr.size() as usize).await?;
            open_file(data, key, ptr.size(), &hash)
        }
        .await,
    )
}

/// Check and decrypt a transit-tier file: its MAC (under its key), then
/// that it's the file the phone had.
fn open_file(mut data: Vec<u8>, key: [u8; 64], size: u32, hash: &[u8]) -> anyhow::Result<Vec<u8>> {
    decrypt_in_place(key, &mut data)?;
    data.truncate(size as usize); // Signal pads files
    ensure!(Sha256::digest(&data).as_slice() == hash, no(word!("The file isn't the one your phone had.")));
    Ok(data)
}

/// Read a checked archive's frames, sending what we keep to `ev` in
/// batches, with how far it is among them. `now`: disappearing messages whose time is up by then are
/// left out.
// Not translated: for the log.
pub fn import(frames: Frames<impl Read>, me: Aci, now: u64, ev: &UnboundedSender<BackendEvent>) -> anyhow::Result<Imported> {
    import_as("history transfer", frames, me, now, ev, &|| false, false)
}

/// The same for what the log calls `what`, until `stop`; with `files`, those
/// an on-device backup has too.
// Not translated: a broken archive's details, as they come.
fn import_as(what: &str, mut frames: Frames<impl Read>, me: Aci, now: u64, ev: &UnboundedSender<BackendEvent>, stop: &dyn Fn() -> bool, files: bool) -> anyhow::Result<Imported> {
    frames.next_bytes()?.context("the archive is empty")?; // BackupInfo
    let mut imp = Importer::new(me, now);
    imp.locals = files.then(Default::default);
    let mut batch: HashMap<GroupId, Vec<HistoryItem>> = HashMap::new();
    let mut kept_in: HashSet<GroupId> = HashSet::new();
    let (mut held, mut total) = (0, 0u64);
    let send = |batch: &mut HashMap<GroupId, Vec<HistoryItem>>| {
        for (group, items) in batch.drain() {
            let _ = ev.send(BackendEvent::History { group, items });
        }
    };
    let mut told = None;
    while let Some(b) = frames.next_bytes()? {
        let at = frames.read.load(Ordering::Relaxed);
        if told.replace(at * 100 / frames.total.max(1)) != told {
            // After what was read so far: core has those by then.
            send(&mut batch);
            held = 0;
            let _ = ev.send(BackendEvent::HistoryTransfer { status: TransferStatus::Adding { done: at, total: frames.total } });
        }
        // Nobody to take them: the account was closed.
        ensure!(!ev.is_closed() && !stop(), "stopped part way");
        match imp.frame(&b) {
            Ok(Some((g, item))) => {
                kept_in.insert(g);
                batch.entry(g).or_default().push(item);
                held += 1;
                total += 1;
                if held >= BATCH {
                    send(&mut batch);
                    held = 0;
                }
            }
            Ok(None) => {}
            Err(_) => imp.skipped.unreadable += 1,
        }
    }
    send(&mut batch);
    // 1:1 chats none of whose messages we keep still show, as on the
    // phone: an empty batch lists one.
    let dms = imp.listed_dms();
    let empty: Vec<GroupId> = dms.iter().filter(|g| !kept_in.contains(*g)).copied().collect();
    for group in &empty {
        let _ = ev.send(BackendEvent::History { group: *group, items: vec![] });
    }
    for peer in std::mem::take(&mut imp.accepted) {
        let _ = ev.send(BackendEvent::AcceptedBefore { peer });
    }
    let styles = std::mem::take(&mut imp.styles);
    if !styles.is_empty() {
        let _ = ev.send(BackendEvent::ChatStyles { styles });
    }
    // Counts only, never what's in them.
    let skipped = std::mem::take(&mut imp.skipped);
    if skipped.unreadable > 0 {
        tracing::warn!("{what}: skipped {} frames we couldn't read", skipped.unreadable);
    }
    tracing::info!(
        messages = total,
        chats = kept_in.len(),
        dms = dms.len(),
        dms_without_messages = empty.len(),
        people = imp.people.len(),
        "{what}: read; left out: {skipped:?}"
    );
    Ok(Imported { messages: total, dms: dms.len() as u64, timers: std::mem::take(&mut imp.timers), people: std::mem::take(&mut imp.people), skipped, files: imp.locals.map(|mut l| l.take()).unwrap_or_default() })
}

/// What the phone knew of the people in our chats, where presage knows
/// less: a profile key it lacks (their name and photo, and sealed sender
/// to them), and a name for someone it has none for, kept as a contact so
/// their chat shows who it is. Contacts the phone synced are left alone.
pub(crate) async fn learn_people<S: presage::store::ContentsStore>(store: &mut S, people: Vec<Person>) -> (Vec<guild_core::backend::Contact>, usize) {
    use presage::libsignal_service::prelude::ProfileKey;
    use presage::libsignal_service::protocol::ServiceId;
    let (mut named, mut keys) = (vec![], 0);
    for p in people {
        let Some(uuid) = mapping::uuid_of(&p.aci) else { continue };
        let id = ServiceId::Aci(uuid.into());
        if let Some(k) = p.profile_key {
            if matches!(store.profile_key(&id).await, Ok(None)) && store.upsert_profile_key(&uuid, ProfileKey::create(k)).await.is_ok() {
                keys += 1;
            }
        }
        let Some(name) = p.name else { continue };
        let existing = match store.contact_by_id(&id).await {
            Ok(c) => c,
            Err(e) => {
                tracing::debug!("history transfer: could not read a contact: {e}");
                continue;
            }
        };
        let contact = match existing {
            Some(c) if !c.name.trim().is_empty() => continue,
            Some(c) => presage::model::contacts::Contact { name, ..c },
            // Version 0: below any real timer (see timers.rs).
            None => presage::model::contacts::Contact {
                uuid,
                phone_number: None,
                name,
                verified: Default::default(),
                profile_key: p.profile_key.map(|k| k.to_vec()).unwrap_or_default(),
                expire_timer: 0,
                expire_timer_version: 0,
                inbox_position: 0,
                avatar: None,
            },
        };
        match store.save_contact(&contact).await {
            Ok(()) => named.push(mapping::contact_of(&contact)),
            Err(e) => tracing::debug!("history transfer: could not keep a contact: {e}"),
        }
    }
    tracing::info!(profile_keys = keys, names = named.len(), "history transfer: learned about people in our chats");
    (named, keys)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use guild_core::special::ContactField;
    use aes::cipher::BlockCipherEncrypt as _;
    use flate2::write::GzEncoder;
    use presage::libsignal_service::libsignal_account_keys::AccountEntropyPool;

    fn temp(name: &str, bytes: &[u8]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("guild-transfer-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("archive");
        std::fs::write(&p, bytes).unwrap();
        p
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("guild-transfer-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn all_frames(mut f: Frames<impl Read>) -> Vec<Vec<u8>> {
        std::iter::from_fn(|| f.next_bytes().unwrap()).collect()
    }

    /// libsignal's own encrypted test backup (a backup key from an entropy
    /// pool of 64 "m"s, ACI 11111111-…, no forward secrecy): our checking,
    /// decryption and framing read it as libsignal does.
    #[test]
    fn reads_libsignals_encrypted_test_backup() {
        let pool: AccountEntropyPool = "m".repeat(64).parse().unwrap();
        let key = BackupKey::derive_from_account_entropy_pool(&pool);
        let keys = ArchiveKeys::new(key.0, Uuid::from_bytes([0x11; 16]));
        let bytes = include_bytes!("../tests/res/legacy-account.binproto.encrypted");
        let frames = all_frames(open(&temp("libsignal", bytes), &keys).unwrap());
        // Its source: a BackupInfo, then account, recipient and chat frames.
        assert_eq!(frames.len(), 4);
        #[derive(Clone, PartialEq, prost::Message)]
        struct BackupInfo {
            #[prost(uint64, tag = "1")]
            version: u64,
            #[prost(uint64, tag = "2")]
            backup_time_ms: u64,
        }
        let info = BackupInfo::decode(frames[0].as_slice()).unwrap();
        assert_eq!((info.version, info.backup_time_ms), (1, 1705692409729));
        let f = pb::Frame::decode(frames[2].as_slice()).unwrap();
        assert!(f.recipient.is_some_and(|r| r.myself.is_some()), "the self recipient");

        // Another ACI's keys, or a changed byte: refused before decrypting.
        let other = ArchiveKeys::new(key.0, Uuid::from_bytes([0x12; 16]));
        assert!(open(&temp("libsignal-other", bytes), &other).is_err());
        let mut bad = bytes.to_vec();
        bad[100] ^= 1;
        assert!(open(&temp("libsignal-bad", &bad), &keys).is_err());
    }

    /// Gzip, AES-256-CBC with PKCS#7 padding, IV first, HMAC-SHA256 last:
    /// as the phone does.
    pub(super) fn seal(frames: &[u8], keys: &ArchiveKeys, iv: [u8; 16]) -> Vec<u8> {
        let mut gz = GzEncoder::new(vec![], flate2::Compression::default());
        gz.write_all(frames).unwrap();
        let mut plain = gz.finish().unwrap();
        let pad = 16 - plain.len() % 16;
        plain.extend(std::iter::repeat_n(pad as u8, pad));
        let aes = <aes::Aes256 as aes::cipher::KeyInit>::new_from_slice(&keys.aes).unwrap();
        let mut out = iv.to_vec();
        let mut prev = iv;
        for c in plain.chunks_exact(16) {
            let mut b = aes::Block::default();
            for i in 0..16 {
                b[i] = c[i] ^ prev[i];
            }
            aes.encrypt_block(&mut b);
            prev.copy_from_slice(&b);
            out.extend_from_slice(&b);
        }
        let mut mac = <Hmac<Sha256> as hmac::KeyInit>::new_from_slice(&keys.mac).unwrap();
        mac.update(&out);
        out.extend_from_slice(&mac.finalize().into_bytes());
        out
    }

    fn aci(n: u8) -> Aci {
        Aci(format!("00000000-0000-4000-8000-00000000000{n}"))
    }

    /// When the tests import: after every short timer in the fixture, before
    /// the long one.
    const NOW: u64 = 1_800_000_000_000;

    fn imported() -> (Imported, HashMap<GroupId, Vec<HistoryItem>>, Vec<Aci>) {
        let me = Uuid::parse_str(&aci(0).0).unwrap();
        let keys = ArchiveKeys::new([7; 32], me);
        let sealed = seal(include_bytes!("../tests/res/transfer-frames.bin"), &keys, [3; 16]);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let done = import(open(&temp("ours", &sealed), &keys).unwrap(), aci(0), NOW, &tx).unwrap();
        drop(tx);
        let mut items: HashMap<GroupId, Vec<HistoryItem>> = HashMap::new();
        let mut accepted = vec![];
        let mut last = 0;
        while let Ok(ev) = rx.try_recv() {
            match ev {
                BackendEvent::History { group, items: list } => items.entry(group).or_default().extend(list),
                BackendEvent::AcceptedBefore { peer } => accepted.push(peer),
                BackendEvent::HistoryTransfer { status: TransferStatus::Adding { done, total } } => {
                    assert!(done > last && done <= total, "{done} of {total}");
                    last = done;
                }
                // transfer/style.rs's test.
                BackendEvent::ChatStyles { .. } => {}
                other => panic!("{other:?}"),
            }
        }
        (done, items, accepted)
    }

    /// `tests/res/transfer-frames.txtpb`, encoded by protoc against Signal's
    /// backup.proto: what we keep of each kind of message, and how.
    #[test]
    fn imports_a_transfer() {
        let (done, items, accepted) = imported();
        // Ada's chat: a week, at version 3 (what goes into presage's store).
        assert_eq!(done.timers, [(aci(1), 604_800, 3)]);
        assert_eq!(done.messages, 32);
        // Every frame decodes with our structs: their numbers and types are
        // backup.proto's. Left out: the SMS and the unanswered request (no
        // ACI either), and three reactions on kept messages (by a number,
        // by no one in the archive, and not an emoji).
        let skipped = Skipped { number_only: 2, other_chats: 1, expired: 2, updates: 3, unknown: 1, unreadable: 0, reactions: 3 };
        assert_eq!(done.skipped, skipped);
        assert_eq!(accepted, [aci(1), aci(3)], "Ada and Cy, accepted; not Bo, blocked");
        assert_eq!(items.len(), 6, "{:?}", items.keys().collect::<Vec<_>>());
        // Cy's chat, pinned without messages, and Di's, whose only item was
        // a chat update: listed (an empty batch), as on the phone.
        for who in [3, 4] {
            assert!(items[&dm_group(&aci(who)).unwrap()].is_empty(), "{who}");
        }
        assert_eq!(done.dms, 5, "Ada, Note to Self, Cy, Di, Ed");
        // Known by an ACI as well as a number: a Signal chat like any other.
        let ed = &items[&dm_group(&aci(5)).unwrap()];
        assert_eq!(ed.iter().map(|i| (i.author.clone(), i.body.as_str())).collect::<Vec<_>>(), [(aci(5), "still here?")]);
        // What the phone knew of them: a key and the name it showed
        // (nickname, then address book, then profile).
        let person = |n: u8, key: Option<[u8; 32]>, name: &str| Person { aci: aci(n), profile_key: key, name: Some(name.into()) };
        assert_eq!(done.people, [person(1, None, "Ada"), person(3, Some([b'P'; 32]), "Cy"), person(4, None, "Di Smith")]);

        let ada = &items[&dm_group(&aci(1)).unwrap()];
        let times: Vec<u64> = ada.iter().map(|i| i.sent_at).collect();
        assert_eq!(times, [1000, 2000, 7500, 9500, 9600, 10000, 10100, 10700, 10900, 11000, 11100, 11200, 11300, 11600, 12000, 12100, 13000, 13100, 13200, 13300, 13400]);
        let ada_at = |t: u64| ada.iter().find(|i| i.sent_at == t).unwrap();
        assert_eq!((ada[0].author.clone(), ada[0].body.as_str()), (aci(1), "hi there"));
        assert_eq!(ada[0].ranges, [rich::BodyRange { start: 0, length: 2, kind: rich::RangeKind::Bold }]);
        // Reactions: Ada's and ours, oldest first, each with when. (Two
        // from her, which libsignal would refuse: her latest wins.)
        let react = |who: u8, emoji: &str, at: u64| HistoryReaction { author: aci(who), emoji: emoji.into(), at };
        assert_eq!(ada[0].reactions, [react(1, "👍", 1500), react(0, "❤️", 1600)]);
        assert_eq!((ada[1].author.clone(), ada[1].body.as_str()), (aci(0), "hey Ada"));
        assert!(ada[1].reactions.is_empty() && ada[1].previews.is_empty());
        assert_eq!(ada[1].quote, Some(Quote { author: aci(1), sent_at: 1000, text: "hi there".into(), ranges: vec![], group: None }));
        assert!(!ada[0].unread && !ada[1].unread, "read there, and ours");
        assert!(ada_at(7500).unread, "not read there");
        // An edit: the latest text, under the first version's time (what
        // live edits and quotes name).
        assert_eq!((ada_at(7500).body.as_str(), ada_at(7500).edited), ("first", true));
        // View-once and deleted for everyone: as the live path keeps them.
        assert!(ada_at(9500).view_once && ada_at(9500).attachments.is_empty() && ada_at(9500).body.is_empty());
        assert_eq!(ada_at(9500).reactions, [react(0, "😮", 9550)]);
        assert!(ada_at(9600).deleted);
        // Disappearing: the timer comes along; one unread on the phone
        // starts when we show it. Already gone (5000, and our own 10200,
        // which started when sent): left out.
        assert_eq!((ada_at(10000).expires_in, ada_at(10000).expire_start), (Some(4_000_000_000), Some(10001)));
        assert_eq!((ada_at(10100).expires_in, ada_at(10100).expire_start), (Some(60), None));
        assert!(ada.iter().filter(|i| ![10000, 10100].contains(&i.sent_at)).all(|i| i.expires_in.is_none()));
        // Our unanswered video call.
        let call = CallInfo { id: 77, video: true, outgoing: true, state: "unanswered".into(), group: false, held: false };
        assert_eq!((ada_at(10700).author.clone(), ada_at(10700).call.clone()), (aci(0), Some(call)));
        // A contact card, with all it had, as a live one.
        let field = |label: &str, value: &str| ContactField { value: value.into(), label: label.into() };
        let Some(Special::Contact { cards }) = &ada_at(10900).special else { panic!("{:?}", ada_at(10900).special) };
        let [card] = cards.as_slice() else { panic!("{cards:?}") };
        assert_eq!((card.name.as_str(), card.organization.as_str(), ada_at(10900).body.as_str()), ("Grace Hopper", "Navy", ""));
        assert_eq!(card.numbers, [field("Mobile", "+15550100"), field("Ship", "15550103"), field("Home", "15550104")]);
        assert_eq!((card.emails.clone(), card.addresses.clone()), (vec![field("Work", "grace@example.org")], vec![field("Lab", "1 Main St, Arlington")]));
        assert!(card.avatar.as_ref().is_some_and(|a| a.id.starts_with(TRANSIT)), "{:?}", card.avatar);
        // Payments, a gift badge, and what a newer Signal sent.
        let payment = |what, amount: &str, note: &str| Some(Special::Payment { what, amount: amount.into(), note: note.into() });
        assert_eq!(ada_at(11000).special, payment(PaymentKind::Payment, "1.5", "lunch"));
        assert_eq!(ada_at(11100).special, Some(Special::GiftBadge));
        assert_eq!((ada_at(13000).author.clone(), ada_at(13000).special.clone()), (aci(1), payment(PaymentKind::ActivationRequest, "", "")));
        assert_eq!((ada_at(13100).author.clone(), ada_at(13100).special.clone()), (aci(0), payment(PaymentKind::Activated, "", "")));
        assert_eq!(ada_at(13200).special, Some(Special::Unsupported));
        // Pins, one that ends.
        assert_eq!(ada_at(13300).pin, Some(HistoryPin { at: 13350, until: None }));
        assert_eq!(ada_at(13400).pin, Some(HistoryPin { at: 13340, until: Some(4_000_000_000_000) }));
        assert_eq!(items.values().flatten().filter(|i| i.pin.is_some()).count(), 2);
        // A reaction without its own time takes its message's.
        assert_eq!(ada_at(10900).reactions, [react(0, "👍", 10900)]);
        // Story replies and reactions say whose story it was, and a long
        // reply keeps its whole text.
        let reply = ada_at(11200);
        assert_eq!((reply.body.as_str(), reply.special.clone(), reply.quote.clone()), ("nice story", Some(Special::StoryReply { author: Some(aci(0)), sent_at: None }), None));
        assert_eq!(reply.attachments.iter().map(|a| a.content_type.as_str()).collect::<Vec<_>>(), ["text/x-signal-plain"]);
        assert_eq!(reply.reactions, [react(0, "😂", 11250)]);
        let fire = Special::StoryReaction { author: Some(aci(1)), emoji: "🔥".into(), sent_at: None };
        assert_eq!((ada_at(11300).author.clone(), ada_at(11300).body.as_str(), ada_at(11300).special.clone()), (aci(0), "", Some(fire)));
        // A quote whose message the phone lost keeps its text.
        assert_eq!(ada_at(11600).quote, Some(Quote { author: aci(1), sent_at: 0, text: "lost".into(), ranges: vec![], group: None }));
        // Link previews: the URL, title and description; the image when the
        // phone sent it, fetched as its attachments are.
        let [a] = ada_at(12000).previews.as_slice() else { panic!("{:?}", ada_at(12000).previews) };
        assert_eq!((a.url.as_str(), a.title.as_str(), a.description.as_str()), ("https://example.org/a", "A page", "About it"));
        let image = a.image.as_ref().expect("sent with the history");
        assert_eq!((image.content_type.as_str(), image.width, image.height), ("image/jpeg", 300, 200));
        let (_, ptr) = image.id.strip_prefix(TRANSIT).unwrap().split_once(':').unwrap();
        assert_eq!(mapping::pointer_from_id(ptr).unwrap().attachment_identifier, Some(AttachmentIdentifier::CdnKey("prevKey".into())));
        // One whose image stayed on the phone keeps the rest; one without a
        // URL isn't one.
        let b = LinkPreview { url: "https://example.org/b".into(), title: "B".into(), ..Default::default() };
        assert_eq!(ada_at(12100).previews, [b]);

        let group = &items[&mapping::group_id_of(&[1; 32])];
        let times: Vec<u64> = group.iter().map(|i| i.sent_at).collect();
        assert_eq!(times, [3000, 4000, 10300, 10400, 10500, 10600, 10800, 11400, 13500]);
        assert_eq!(group[0].ranges, [rich::BodyRange { start: 0, length: 1, kind: rich::RangeKind::Mention { aci: aci(0) } }]);
        // The photo still on the transit tier downloads as a live one; the
        // voice note only in the phone's own media backup stays, as a tile
        // that can't load.
        let [photo, voice] = group[0].attachments.as_slice() else { panic!("{:?}", group[0].attachments) };
        assert_eq!((photo.content_type.as_str(), photo.width, photo.height, photo.size), ("image/jpeg", 640, 480, 1234));
        let ptr = mapping::pointer_from_id(&photo.id).unwrap();
        assert_eq!((ptr.attachment_identifier, ptr.cdn_number), (Some(AttachmentIdentifier::CdnKey("abcKey".into())), Some(3)));
        assert_eq!((ptr.key.unwrap().len(), ptr.digest.unwrap()), (64, b"dddddddddddddddddddddddddddddddd".to_vec()));
        assert!(voice.id.starts_with(GONE) && voice.voice && voice.content_type == "audio/aac", "{voice:?}");
        let sticker = group[1].sticker.as_ref().unwrap();
        assert_eq!((sticker.pack.pack_id.as_str(), sticker.sticker_id, sticker.emoji.as_str()), (hex::encode(b"pppppppppppppppp").as_str(), 7, "🙂"));
        assert_eq!(group[1].reactions, [react(0, "🔥", 4100)]);
        // A photo the phone had downloaded: its plaintext hash rides in our id.
        let [photo] = group[2].attachments.as_slice() else { panic!() };
        let (hash, ptr) = photo.id.strip_prefix(TRANSIT).unwrap().split_once(':').unwrap();
        assert_eq!(hex::decode(hash).unwrap(), b"hhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhh");
        let ptr = mapping::pointer_from_id(ptr).unwrap();
        assert_eq!((ptr.attachment_identifier, ptr.digest, ptr.size, ptr.caption.as_deref()), (Some(AttachmentIdentifier::CdnKey("plainKey".into())), None, Some(77), Some("sunset")));
        assert_eq!((photo.file_name.as_deref(), photo.width, photo.height), (Some("IMG_1.jpg"), 10, 20));
        // Media alone, not sent: the message stays, with a tile.
        assert_eq!(group[3].body, "");
        let [video] = group[3].attachments.as_slice() else { panic!() };
        assert!(video.id.starts_with(GONE) && video.content_type == "video/mp4", "{video:?}");
        // A long message: its start, and the whole as a file (as live).
        assert_eq!(group[4].body, "the start of a long one");
        let [long] = group[4].attachments.as_slice() else { panic!() };
        assert_eq!((long.content_type.as_str(), mapping::pointer_from_id(&long.id).unwrap().size), ("text/x-signal-plain", Some(5000)));
        let poll = Poll {
            question: "Lunch?".into(),
            options: vec!["pizza".into(), "soup".into()],
            allow_multiple: true,
            ended: false,
            votes: vec![Vote { voter: aci(0), count: 1, options: vec![0] }, Vote { voter: aci(1), count: 2, options: vec![0, 1] }],
        };
        assert_eq!(group[5].poll, Some(poll));
        assert_eq!(group[5].reactions, [react(1, "🍕", 10650)]);
        let call = CallInfo { id: 78, group: true, state: "started".into(), ..Default::default() };
        assert_eq!((group[6].author.clone(), group[6].call.clone()), (aci(1), Some(call)));
        assert!(group[7].deleted, "an admin's delete");
        // Our voice message: Ada played it; Cy only got it.
        assert_eq!((group[8].attachments[0].voice, group[8].viewed_by.as_slice()), (true, [aci(1)].as_slice()));

        let notes = &items[&dm_group(&aci(0)).unwrap()];
        assert_eq!(notes.iter().map(|i| i.body.as_str()).collect::<Vec<_>>(), ["note to self"]);

        // Reactions on messages left out (one gone, the SMS, one with no
        // direction) went with them: none landed anywhere else.
        let mut ats: Vec<u64> = items.values().flatten().flat_map(|i| i.reactions.iter().map(|r| r.at)).collect();
        ats.sort();
        assert_eq!(ats, [1500, 1600, 4100, 9550, 10650, 10900, 11250]);
        // Nor did their previews.
        let urls: Vec<&str> = items.values().flatten().flat_map(|i| i.previews.iter().map(|p| p.url.as_str())).collect();
        assert_eq!(urls, ["https://example.org/a", "https://example.org/b"]);
    }

    /// presage learns the keys it lacks, and a name for people it has
    /// none for; a contact the phone synced keeps its name.
    #[tokio::test]
    async fn learns_keys_and_names_it_lacks() {
        use presage::libsignal_service::prelude::ProfileKey;
        use presage::libsignal_service::protocol::ServiceId;
        use presage::store::ContentsStore as _;
        use presage_store_sqlite::{OnNewIdentity, SqliteStore};
        let dir = temp_dir("learn");
        let mut s = SqliteStore::open(&format!("sqlite://{}", dir.join("store.db").display()), OnNewIdentity::Trust).await.unwrap();
        let uuid = |n: u8| Uuid::parse_str(&aci(n).0).unwrap();
        // Ada is a synced contact with a name and her own key.
        let ada = presage::model::contacts::Contact {
            uuid: uuid(1),
            phone_number: None,
            name: "Ada L".into(),
            verified: Default::default(),
            profile_key: vec![],
            expire_timer: 0,
            expire_timer_version: 2,
            inbox_position: 0,
            avatar: None,
        };
        s.save_contact(&ada).await.unwrap();
        s.upsert_profile_key(&uuid(1), ProfileKey::create([1; 32])).await.unwrap();
        let people = vec![
            Person { aci: aci(1), profile_key: Some([9; 32]), name: Some("Ada".into()) },
            Person { aci: aci(3), profile_key: Some([3; 32]), name: Some("Cy".into()) },
            Person { aci: aci(4), profile_key: None, name: Some("Di Smith".into()) },
        ];
        let (named, keys) = learn_people(&mut s, people).await;
        assert_eq!(keys, 1, "only Cy's: Ada's own stays");
        let names: Vec<&str> = named.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Cy", "Di Smith"]);
        assert!(named.iter().all(|c| c.number.is_none()));
        let key = |n: u8| {
            let s = s.clone();
            async move { s.profile_key(&ServiceId::Aci(uuid(n).into())).await.unwrap().map(|k| k.get_bytes()) }
        };
        assert_eq!((key(1).await, key(3).await, key(4).await), (Some([1; 32]), Some([3; 32]), None));
        let contact = |n: u8| {
            let s = s.clone();
            async move { s.contact_by_id(&ServiceId::Aci(uuid(n).into())).await.unwrap().map(|c| (c.name, c.expire_timer_version)) }
        };
        assert_eq!(contact(1).await, Some(("Ada L".into(), 2)), "a synced contact is left alone");
        assert_eq!(contact(3).await, Some(("Cy".into(), 0)), "version 0: any timer the phone sends wins");
    }

    /// A private reply's quote names the group it's from, where the phone
    /// still has that.
    #[test]
    fn a_private_replys_quote_says_which_group() {
        let recipient = |r| pb::Frame { recipient: Some(r), ..Default::default() };
        let bytes = |n| Uuid::parse_str(&aci(n).0).unwrap().as_bytes().to_vec();
        // `privateReplyGroupRecipientId` is field 7 in Signal's backup.proto
        // (libsignal v0.110.0): written by hand, as a number in the one way
        // protobuf has.
        let quote = |group: u8| {
            let q = pb::Quote { author_id: 2, target_sent_timestamp: Some(3000), ..Default::default() };
            pb::Quote::decode(&[q.encode_to_vec(), vec![7 << 3, group]].concat()[..]).unwrap()
        };
        let item = |at, group| pb::ChatItem {
            chat_id: 1,
            author_id: 1,
            date_sent: at,
            outgoing: Some(Default::default()),
            standard_message: Some(pb::StandardMessage { text: Some(pb::Text { body: "just us".into(), ..Default::default() }), quote: Some(quote(group)), ..Default::default() }),
            ..Default::default()
        };
        let frames = [
            pb::Frame::default(),
            recipient(pb::Recipient { id: 1, myself: Some(pb::Empty {}), ..Default::default() }),
            recipient(pb::Recipient { id: 2, contact: Some(pb::Contact { aci: Some(bytes(1)), profile_sharing: true, ..Default::default() }), ..Default::default() }),
            recipient(pb::Recipient { id: 3, group: Some(pb::Group { master_key: vec![1; 32], ..Default::default() }), ..Default::default() }),
            pb::Frame { chat: Some(pb::Chat { id: 1, recipient_id: 2, ..Default::default() }), ..Default::default() },
            pb::Frame { chat_item: Some(item(4000, 3)), ..Default::default() },
            pb::Frame { chat_item: Some(item(5000, 9)), ..Default::default() },
        ];
        let raw: Vec<u8> = frames.iter().flat_map(|f| f.encode_length_delimited_to_vec()).collect();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        import(Frames::new(&raw[..]), aci(0), NOW, &tx).unwrap();
        let mut from = vec![];
        while let Ok(ev) = rx.try_recv() {
            if let BackendEvent::History { items, .. } = ev {
                from.extend(items.into_iter().map(|i| i.quote.map(|q| (q.author, q.sent_at, q.group))));
            }
        }
        assert_eq!(from, [Some((aci(1), 3000, Some(mapping::group_id_of(&[1; 32])))), Some((aci(1), 3000, None))]);
    }

    /// A transit-tier file the phone had downloaded: its MAC and its
    /// plaintext's hash must both hold.
    #[test]
    fn checks_files_by_their_plaintext_hash() {
        use presage::libsignal_service::attachment_cipher::encrypt_in_place;
        let key = [9u8; 64];
        let file = b"a picture".to_vec();
        let hash = Sha256::digest(&file).to_vec();
        let mut padded = file.clone();
        padded.extend([0u8; 7]); // Signal pads files before encrypting
        encrypt_in_place([1; 16], key, &mut padded);
        assert_eq!(open_file(padded.clone(), key, file.len() as u32, &hash).unwrap(), file);
        assert!(open_file(padded.clone(), key, file.len() as u32, &[0; 32]).is_err(), "another file");
        assert!(open_file(padded.clone(), [8; 64], file.len() as u32, &hash).is_err(), "another key");
        let mut bad = padded;
        bad[20] ^= 1;
        assert!(open_file(bad, key, file.len() as u32, &hash).is_err(), "altered");
    }

    #[test]
    fn refuses_damaged_and_truncated_archives() {
        let keys = ArchiveKeys::new([7; 32], Uuid::nil());
        let sealed = seal(include_bytes!("../tests/res/transfer-frames.bin"), &keys, [3; 16]);
        for cut in [0, 10, 47, sealed.len() - 33, sealed.len() - 1] {
            assert!(open(&temp(&format!("cut{cut}"), &sealed[..cut]), &keys).is_err(), "cut at {cut}");
        }
        let mut fs = FORWARD_SECRECY_MAGIC.to_vec();
        fs.extend_from_slice(&sealed);
        assert!(open(&temp("fs", &fs), &keys).is_err());
    }

    #[test]
    fn encodes_cdn_keys_as_signal_does() {
        assert_eq!(run::encode_component("a/b+c=d_e-f.g~h"), "a%2Fb%2Bc%3Dd_e-f.g~h");
    }
}
