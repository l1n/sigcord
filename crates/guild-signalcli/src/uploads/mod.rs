//! Files put on Signal's servers without a message: an encrypted upload and
//! the pointer a message names it by, in the form the apps' own backend
//! keeps (guild-presage). signal-cli can only upload what it sends, and the
//! bridge copies old messages, files and all, without sending any (see
//! docs/design/bridges.md, Copied history).
//!
//! It logs in as signal-cli does, with the login in signal-cli's own files
//! (login.rs). No login, pointer, key or file name is ever logged.
//!
//! Signal counts an account's uploads, and a live post's file counts with
//! them, so ours go one at a time, behind all of signal-cli's ([`Room`]), at
//! a speed that leaves some in hand for those ([`Pace`]).

mod login;
mod pointer;
mod received;
mod room;
pub mod seal;
mod servers;

pub use pointer::Pointer;
pub use room::{Room, EACH};
pub use seal::Seal;
pub use servers::{Servers, Trouble};

use guild_core_signal::backend::Attachment;
use guild_core_signal::files_again::Place;
use guild_core_signal::ids::Aci;
use servers::Web;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::time::Instant;

/// What a file is, for its pointer.
#[derive(Clone, Default)]
pub struct What {
    pub content_type: String,
    pub file_name: Option<String>,
    pub dimensions: Option<(u32, u32)>,
    pub voice: bool,
    /// Loops silently.
    pub gif: bool,
}

/// A file on Signal's servers: its pointer, as the apps hand it about, and
/// the seal it has besides, which shows the same file to be the same again.
#[derive(Clone)]
pub struct Uploaded {
    pub attachment: Attachment,
    pub seal: Seal,
}

/// Whose the account `number` is in the signal-cli folder `config` (its
/// default if None); None: the only account there.
pub async fn account(config: Option<&std::path::Path>, number: Option<&str>) -> Result<Aci, String> {
    login::aci_of(config, number).await.map_err(|e| e.to_string())
}

/// Whether `file` is the very one that `attachment` was made of, sealed so.
/// (Hashes it: not for an async thread.)
pub fn same_file(attachment: &str, seal: &Seal, file: Vec<u8>) -> bool {
    let of = |p: Pointer| Some((p.key?.try_into().ok()?, p.digest?));
    let Some((key, digest)) = Pointer::of(attachment).and_then(of) else { return false };
    seal::digest_again(file, &key, seal).is_some_and(|d| d[..] == digest[..])
}

/// How fast files go, and how long one that won't is tried for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pace {
    /// A file starts no sooner than this after the one before it, to begin
    /// with: then it's what [`Room`] finds out.
    pub gap: Duration,
    /// Nor before the one before it would be up at this many bytes a second.
    pub bytes: u64,
    /// The waits between tries; after the last, it's given up.
    pub waits: Vec<Duration>,
}

impl Default for Pace {
    /// Slower than the 1 MB a second of Signal's server's source
    /// (Signal-Server's RateLimiters.java, ATTACHMENT_BYTES). The waits come
    /// to some 20 minutes, so a server's bad moment costs no file.
    fn default() -> Pace {
        Pace { gap: EACH, bytes: 700_000, waits: [5, 15, 60, 300, 900].map(Duration::from_secs).to_vec() }
    }
}

pub struct Uploader {
    web: Web,
    /// signal-cli's `--config` folder (its default if None).
    config: Option<PathBuf>,
    me: Aci,
    pace: Pace,
    /// When the next may start.
    next: Mutex<Instant>,
    /// Held by the file going up.
    one: tokio::sync::Mutex<()>,
    room: Arc<Room>,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

impl Uploader {
    /// Uploads as `me`, the account signal-cli has in `config`.
    pub fn new(servers: Servers, config: Option<PathBuf>, me: Aci, pace: Pace) -> Result<Uploader, String> {
        let room = Arc::new(Room::new(pace.gap));
        Ok(Uploader { web: Web::new(servers)?, config, me, pace, next: Mutex::new(Instant::now()), one: Default::default(), room })
    }

    /// The account's messages go through signal-cli, whose files have the
    /// same `room` and go first ([`crate::SignalCliBackend::room`]).
    pub fn beside(self, room: Arc<Room>) -> Uploader {
        Uploader { room, ..self }
    }

    /// What it shares with signal-cli.
    pub fn room(&self) -> &Room {
        &self.room
    }

    /// The least time from one file to the next just now.
    pub fn gap(&self) -> Duration {
        self.room.each()
    }

    /// Whether there's a login to upload with.
    pub async fn ready(&self) -> Result<(), String> {
        login::read(self.config.as_deref(), &self.me).await.map(drop).map_err(|e| e.to_string())
    }

    pub fn pace(&self) -> &Pace {
        &self.pace
    }

    /// Put a file on Signal's servers. It takes its turn, and is tried for
    /// as long as [`Pace::waits`] has waits.
    pub async fn upload(&self, what: &What, file: Vec<u8>) -> Result<Uploaded, Trouble> {
        let size = file.len() as u64;
        if size > seal::max_len() {
            return Err(Trouble::TooBig);
        }
        let _one = self.one.lock().await;
        let sealed = tokio::task::spawn_blocking(move || seal::seal(file)).await;
        let mut sealed = sealed.map_err(|e| Trouble::Refused(e.to_string()))?.map_err(|e| Trouble::Refused(e.to_string()))?;
        let (cdn, key) = self.put_up(std::mem::take(&mut sealed.bytes)).await?;
        let attachment = Pointer::new(what, size, &sealed, cdn, &key, now_ms()).attachment();
        Ok(Uploaded { attachment, seal: sealed.seal })
    }

    /// Put an attachment's file there again, the very same: the attachment
    /// at its new place. [`Trouble::OtherFile`] if it isn't the same, and
    /// then nothing goes up.
    pub async fn again(&self, id: &str, file: Vec<u8>, seal: Seal) -> Result<String, Trouble> {
        let p = Pointer::of(id).ok_or(Trouble::OtherFile)?;
        let key: [u8; 64] = p.key.clone().and_then(|k| k.try_into().ok()).ok_or(Trouble::OtherFile)?;
        let digest = p.digest.clone().unwrap_or_default();
        let sealed = tokio::task::spawn_blocking(move || seal::again(file, &key, &seal).filter(|s| s.digest[..] == digest[..])).await;
        let sealed = sealed.map_err(|e| Trouble::Refused(e.to_string()))?.ok_or(Trouble::OtherFile)?;
        let _one = self.one.lock().await;
        let (cdn, key) = self.put_up(sealed.bytes).await?;
        Ok(p.at(Place { cdn, key, uploaded: now_ms() }).attachment().id)
    }

    /// Put an encrypted file up, as often as it takes: its file server, and
    /// its name there.
    async fn put_up(&self, sealed: Vec<u8>) -> Result<(u32, String), Trouble> {
        let bytes = bytes::Bytes::from(sealed);
        let mut waits = self.pace.waits.iter();
        loop {
            let t = match self.attempt(&bytes).await {
                Ok(there) => return Ok(there),
                Err(t) => t,
            };
            match t {
                // Signal's own wait isn't a try that failed.
                Trouble::Wait(d) => {
                    tracing::info!("uploading a file: Signal says to wait {} s", d.as_secs());
                    self.room.refused(d);
                }
                Trouble::Later(why) => match waits.next() {
                    Some(d) => {
                        tracing::info!("uploading a file, again in {} s: {why}", d.as_secs());
                        tokio::time::sleep(*d).await;
                    }
                    None => return Err(Trouble::Later(why)),
                },
                t => return Err(t),
            }
        }
    }

    /// One try, with a form of its own: the file server and the file's name
    /// on it.
    async fn attempt(&self, file: &bytes::Bytes) -> Result<(u32, String), Trouble> {
        self.turn(file.len() as u64).await;
        // Read each time: signal-cli may have registered again meanwhile.
        let login = login::read(self.config.as_deref(), &self.me).await.map_err(|e| Trouble::Later(e.to_string()))?;
        let form = self.web.form(&login, file.len() as u64).await?;
        self.room.used_by_old();
        self.web.put(&form, file).await?;
        Ok((form.cdn, form.key))
    }

    /// Wait for a file of `len` bytes' turn.
    async fn turn(&self, len: u64) {
        loop {
            self.room.for_old().await;
            let now = Instant::now();
            let at = {
                let mut next = self.next.lock().unwrap();
                if *next <= now {
                    *next = now + self.room.each().max(Duration::from_secs_f64(len as f64 / self.pace.bytes as f64));
                    return;
                }
                *next
            };
            tokio::time::sleep_until(at).await;
        }
    }

    /// Delete a file signal-cli received, by its id there: it keeps them for
    /// good.
    pub fn remove_received(&self, id: &str) {
        if let Err(e) = received::remove(self.config.as_deref(), id) {
            tracing::info!("a received file stays: {e}");
        }
    }

    /// An attachment's file, as an app gets it: downloaded through its
    /// pointer, checked and opened.
    pub async fn download(&self, id: &str) -> Result<Vec<u8>, Trouble> {
        let damaged = || Trouble::Refused("the pointer is damaged".into());
        let p = Pointer::of(id).ok_or_else(damaged)?;
        let at = p.cdn_key().map(str::to_string);
        let (Some(cdn), Some(at), Some(key), Some(digest), Some(size)) = (p.cdn_number, at, p.key, p.digest, p.size) else { return Err(damaged()) };
        let key: [u8; 64] = key.try_into().map_err(|_| damaged())?;
        let file = self.web.get(cdn, &at, seal::sealed_len(size.into())).await?;
        let opened = tokio::task::spawn_blocking(move || seal::open(file, &key, &digest, size.into())).await;
        opened.map_err(|e| Trouble::Refused(e.to_string()))?.map_err(|e| Trouble::Refused(e.into()))
    }
}
