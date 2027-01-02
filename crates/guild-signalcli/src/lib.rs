//! signal-cli backend: drives `signal-cli -a ACCOUNT jsonRpc` as a child
//! process. This is the desktop backend with full powers: it can create
//! groups, change membership and admins, upload sticker packs and set member
//! labels, so it's what an admin's client uses to carry out reconciliation.
//!
//! Public API:
//! * [`SignalCliOptions`]
//! * [`SignalCliBackend::start`]
//! * [`list_accounts`]
//! * [`LinkSession::start`], [`LinkSession::url`], [`LinkSession::finish`]
//! * [`SignalCliBackend::call`], [`SignalCliBackend::envelopes`]: signal-cli
//!   as is, for guild-admind's dev bot (its `devbot` module)
//! * [`uploads`]: files on Signal's servers without a message, for the
//!   bridge's copied history
//! * [`received`]: deletes the files signal-cli receives, once nobody needs
//!   them

use anyhow::{anyhow, bail, Context};
use async_trait::async_trait;
use base64::Engine as _;
use guild_core_signal::backend::*;
use guild_core_signal::card_video::video_at;
use guild_core_signal::files_again;
use guild_core_signal::ids::*;
use guild_core_signal::outbox::files_size;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{mpsc, oneshot};

pub mod parse;
pub mod received;
mod revisions;
mod unpack;
pub mod uploads;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

#[derive(Clone, Debug)]
pub struct SignalCliOptions {
    /// Path to the signal-cli executable (default: `signal-cli` on PATH, or
    /// `$SIGNAL_CLI`).
    pub binary: PathBuf,
    /// Arguments placed before signal-cli's own (lets tests run a fake).
    pub prefix_args: Vec<String>,
    /// signal-cli `--config` directory (default: signal-cli's own default).
    pub config_dir: Option<PathBuf>,
    /// Where the one that stays running unpacks its libraries; emptied first
    /// (`unpack.rs`). None: where Java puts such things.
    pub unpack: Option<PathBuf>,
    /// Deletes the files that signal-cli receives once nobody needs them, and
    /// what nothing of ours reads isn't fetched at all. None: as signal-cli
    /// does, which is for a person's own.
    pub received: Option<Arc<received::Received>>,
    /// An envelope whose files somebody reads besides those who take the
    /// events (the dev bot's debug logs), with `getAttachment`.
    pub also_read: Option<fn(&Value) -> bool>,
    /// Account number (`+15551234567`); if None and exactly one account is
    /// registered, that one is used.
    pub account: Option<String>,
    /// Per-request timeout.
    pub timeout: Duration,
    /// Give 1:1 messages too (their words), as messages of `dm_group`. Off
    /// at first: a daemon has no business keeping what people write to it.
    pub direct: bool,
    /// How long Signal is thought to take to give one file's place back, to
    /// begin with (`uploads/room.rs`).
    pub files_each: Duration,
}

impl Default for SignalCliOptions {
    fn default() -> Self {
        SignalCliOptions {
            binary: std::env::var_os("SIGNAL_CLI").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("signal-cli")),
            prefix_args: vec![],
            config_dir: None,
            unpack: None,
            received: None,
            also_read: None,
            account: None,
            timeout: Duration::from_secs(90),
            direct: false,
            files_each: uploads::EACH,
        }
    }
}

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>;

/// One running `signal-cli jsonRpc` process.
struct Rpc {
    stdin: tokio::sync::Mutex<ChildStdin>,
    pending: Pending,
    next_id: AtomicU64,
    timeout: Duration,
    _child: Mutex<Option<Child>>,
}

impl Rpc {
    fn spawn(opts: &SignalCliOptions, account: Option<&str>, notify: Option<mpsc::UnboundedSender<Value>>) -> anyhow::Result<Arc<Rpc>> {
        let mut cmd = Command::new(&opts.binary);
        cmd.args(&opts.prefix_args);
        if let (Some(dir), Some(_)) = (&opts.unpack, account) {
            unpack::into(&mut cmd, &opts.binary, dir).with_context(|| format!("emptying {}", dir.display()))?;
        }
        if let Some(c) = &opts.config_dir {
            cmd.arg("--config").arg(c);
        }
        if let Some(a) = account {
            cmd.arg("-a").arg(a);
        }
        cmd.arg("-o").arg("json").arg("jsonRpc");
        if opts.received.is_some() && account.is_some() {
            // Of files it's all or none (`--ignore-attachments`).
            cmd.args(["--ignore-stories", "--ignore-avatars", "--ignore-stickers"]);
        }
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        let mut child = cmd.spawn().with_context(|| format!("starting {}", opts.binary.display()))?;
        let stdin = child.stdin.take().expect("piped");
        let stdout = child.stdout.take().expect("piped");
        let stderr = child.stderr.take().expect("piped");
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let p2 = pending.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(v) = serde_json::from_str::<Value>(&line) else {
                    tracing::debug!("signal-cli: non-JSON line: {line}");
                    continue;
                };
                if let Some(id) = v.get("id").and_then(Value::as_u64) {
                    let tx = p2.lock().unwrap().remove(&id);
                    if let Some(tx) = tx {
                        let r = match v.get("error") {
                            Some(e) if !e.is_null() => Err(e.get("message").and_then(Value::as_str).unwrap_or("error").to_string()),
                            _ => Ok(v.get("result").cloned().unwrap_or(Value::Null)),
                        };
                        let _ = tx.send(r);
                    }
                } else if v.get("method").and_then(Value::as_str) == Some("receive") {
                    if let Some(n) = &notify {
                        let params = v.get("params").cloned().unwrap_or(Value::Null);
                        // Subscription mode wraps the envelope in "result".
                        let params = params.get("result").cloned().unwrap_or(params);
                        let _ = n.send(params);
                    }
                }
            }
            // Process gone: fail everything still waiting.
            for (_, tx) in p2.lock().unwrap().drain() {
                let _ = tx.send(Err("signal-cli exited".into()));
            }
            if let Some(n) = &notify {
                let _ = n.send(json!({"__closed": true}));
            }
        });
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                tracing::info!(target: "signal-cli", "{line}");
            }
        });
        Ok(Arc::new(Rpc {
            stdin: tokio::sync::Mutex::new(stdin),
            pending,
            next_id: AtomicU64::new(1),
            timeout: opts.timeout,
            _child: Mutex::new(Some(child)),
        }))
    }

    async fn call(&self, method: &str, params: Value) -> Result<Value, BackendError> {
        self.call_for(method, params, self.timeout).await
    }

    async fn call_for(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, BackendError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id, tx);
        let mut req = json!({"jsonrpc": "2.0", "method": method, "id": id});
        if !params.is_null() {
            req["params"] = params;
        }
        let mut line = serde_json::to_string(&req).expect("json");
        line.push('\n');
        {
            let mut w = self.stdin.lock().await;
            w.write_all(line.as_bytes()).await.map_err(|e| BackendError::Other(format!("signal-cli stdin: {e}")))?;
            w.flush().await.map_err(|e| BackendError::Other(e.to_string()))?;
        }
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(Ok(v))) => Ok(v),
            Ok(Ok(Err(e))) => Err(map_error(&e)),
            Ok(Err(_)) => Err(BackendError::Other("signal-cli dropped the request".into())),
            Err(_) => {
                self.pending.lock().unwrap().remove(&id);
                Err(BackendError::Other(format!("signal-cli timed out on {method}")))
            }
        }
    }
}

/// How long a message with so many bytes of files has to go: at 100 KB a
/// second, a slow line. One that's given up on may still arrive.
fn time_to_send(answer: Duration, files: u64) -> Duration {
    answer + Duration::from_secs(files / 100_000)
}

/// The card of a link in `msg`, in what signal-cli is asked for: its
/// picture, inline, is for the caller to add.
fn card_params(p: &mut Value, card: &LinkPreview, msg: &OutgoingMessage) -> Option<String> {
    // signal-cli refuses the message otherwise, or sends a card that no app
    // shows.
    if card.title.is_empty() || !msg.body.contains(&card.url) {
        return None;
    }
    p["previewUrl"] = json!(card.url);
    p["previewTitle"] = json!(card.title);
    if !card.description.is_empty() {
        p["previewDescription"] = json!(card.description);
    }
    let i = msg.picture(card.image.as_ref()?)?;
    Some(format!("data:{};base64,{}", i.content_type, B64.encode(&i.bytes)))
}

/// The most bytes of words in a message itself (signal-cli's
/// `ServiceConfig.MAX_MESSAGE_SIZE_BYTES`).
pub const LONGEST: usize = 2000;

fn map_error(msg: &str) -> BackendError {
    let l = msg.to_lowercase();
    // signal-cli uploads a message's files, and words too long for one,
    // before it sends any of it (AttachmentHelper.uploadAttachments: "so
    // callers know that nothing has been sent yet"). So with either of
    // these, none of it has arrived: "Failed to send message: PATH:
    // org.signal.libsignal.net.RetryLaterException: Retry after 4 seconds
    // (AttachmentInvalidException) (UnexpectedErrorException)".
    if l.contains("attachmentinvalidexception") {
        // Without the path, which has the file's name.
        tracing::info!("signal-cli couldn't upload a file: {}", msg.rsplit(": ").next().unwrap_or_default());
        let wait = l.rsplit_once("retry after ").and_then(|(_, r)| r.split(' ').next()?.parse().ok());
        return wait.map_or(BackendError::Unreachable, |s| BackendError::RateLimited { retry_after: Some(Duration::from_secs(s)) });
    }
    // signal-cli's words for the group server's 409 (another change took
    // the revision first), once its own one retry is spent: "Failed to
    // send message: [409] Conflict (ConflictException)".
    if l.contains("conflictexception") || l.contains("[409]") {
        BackendError::Conflict
    } else if l.starts_with("could not find attachment") {
        // It failed to fetch it, which isn't our network's doing (cdn.rs).
        BackendError::NotFound("attachment".into())
    } else if l.contains("not a member") || l.contains("permission") || l.contains("not allowed") || l.contains("admin") {
        BackendError::Forbidden(msg.into())
    } else if l.contains("not found") || l.contains("unknown") || l.contains("invalid group") {
        BackendError::NotFound(msg.into())
    } else {
        BackendError::Other(msg.into())
    }
}

/// Accounts registered or linked in signal-cli's config.
pub async fn list_accounts(opts: &SignalCliOptions) -> anyhow::Result<Vec<String>> {
    let rpc = Rpc::spawn(opts, None, None)?;
    let v = rpc.call("listAccounts", Value::Null).await?;
    Ok(v.as_array()
        .map(|a| a.iter().filter_map(|x| x.get("number").and_then(Value::as_str).map(String::from)).collect())
        .unwrap_or_default())
}

/// Linking this computer as a new Signal device.
pub struct LinkSession {
    rpc: Arc<Rpc>,
    url: String,
    device_name: String,
}

impl LinkSession {
    pub async fn start(opts: &SignalCliOptions, device_name: &str) -> anyhow::Result<LinkSession> {
        let mut o = opts.clone();
        // finishLink waits for the phone; give it time.
        o.timeout = Duration::from_secs(600);
        let rpc = Rpc::spawn(&o, None, None)?;
        let v = rpc.call("startLink", Value::Null).await?;
        let url = v
            .get("deviceLinkUri")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("startLink returned no deviceLinkUri"))?
            .to_string();
        Ok(LinkSession { rpc, url, device_name: device_name.into() })
    }

    /// The `sgnl://linkdevice?...` URL to show as a QR code.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Wait until the phone has scanned the code. Returns the account number.
    pub async fn finish(self) -> anyhow::Result<String> {
        let v = self
            .rpc
            .call("finishLink", json!({"deviceLinkUri": self.url, "deviceName": self.device_name}))
            .await?;
        v.get("number").and_then(Value::as_str).map(String::from).ok_or_else(|| anyhow!("finishLink returned no number"))
    }
}

pub struct SignalCliBackend {
    rpc: Arc<Rpc>,
    me: Aci,
    number: String,
    /// Our PNI, once asked for (`own_pni`).
    pni: tokio::sync::OnceCell<Option<Aci>>,
    events: tokio::sync::Mutex<mpsc::UnboundedReceiver<BackendEvent>>,
    /// Sticker packs we've asked signal-cli to install.
    installed_packs: Mutex<BTreeSet<String>>,
    /// Attachment id -> group, as getAttachment wants it.
    attachment_groups: Arc<Mutex<HashMap<String, GroupId>>>,
    received: Option<Arc<received::Received>>,
    /// Every envelope as signal-cli gave it, for whoever subscribed.
    envelopes: tokio::sync::broadcast::Sender<Value>,
    room: Arc<uploads::Room>,
    /// Puts files on Signal's servers without a message, for
    /// `put_again`.
    uploads: std::sync::OnceLock<Arc<uploads::Uploader>>,
}

impl SignalCliBackend {
    pub async fn start(opts: SignalCliOptions) -> anyhow::Result<SignalCliBackend> {
        let number = match &opts.account {
            Some(a) => a.clone(),
            None => {
                let accounts = list_accounts(&opts).await?;
                match accounts.as_slice() {
                    [one] => one.clone(),
                    [] => bail!("signal-cli has no accounts; link this computer first"),
                    many => bail!("several signal-cli accounts ({}); pick one", many.join(", ")),
                }
            }
        };
        let (raw_tx, mut raw_rx) = mpsc::unbounded_channel::<Value>();
        let rpc = Rpc::spawn(&opts, Some(&number), Some(raw_tx))?;
        let me = own_aci(&rpc, &number).await?;
        let (tx, rx) = mpsc::unbounded_channel();
        let attachment_groups = Arc::new(Mutex::new(HashMap::new()));
        // Turn raw envelopes into events. Group changes need a listGroups
        // round trip, so this task holds the rpc handle.
        let rpc2 = rpc.clone();
        let me2 = me.clone();
        let ag = attachment_groups.clone();
        let (envelopes, _) = tokio::sync::broadcast::channel(256);
        let raw_out = envelopes.clone();
        let (direct, files, also_read) = (opts.direct, opts.received.clone(), opts.also_read);
        if let Some(r) = &opts.received {
            tokio::spawn(r.clone().watch());
        }
        tokio::spawn(async move {
            let mut seen = revisions::Revisions::default();
            let _ = tx.send(BackendEvent::Connection { connected: true });
            while let Some(raw) = raw_rx.recv().await {
                if raw.get("__closed").is_some() {
                    let _ = tx.send(BackendEvent::Connection { connected: false });
                    break;
                }
                let Some(env) = raw.get("envelope") else { continue };
                let mapped = parse::envelope(env, &me2);
                let changed = seen.to_read(&mapped);
                let events: Vec<BackendEvent> = mapped.events.into_iter().chain(mapped.direct.into_iter().filter(|_| direct)).collect();
                // Before anyone hears of them.
                if let Some(r) = &files {
                    r.came(env, &events, also_read.is_some_and(|reads| reads(env)));
                }
                if raw_out.receiver_count() > 0 {
                    let _ = raw_out.send(env.clone());
                }
                // The group's new state first, so the envelope's messages
                // are taken by the group as it now is (an announcement-only
                // group's rule; see DESIGN.md, Announcement-only groups).
                for (g, marked) in changed {
                    match fetch_group(&rpc2, &g).await {
                        Ok(Some(info)) if info.members.contains(&me2) || info.pending.contains(&me2) => {
                            let _ = tx.send(BackendEvent::GroupUpdated { info });
                        }
                        // Only at a new revision, of a group signal-cli
                        // doesn't list: nothing to go on (revisions.rs).
                        Ok(None) if !marked => {}
                        Ok(info) => {
                            // Worth seeing: a group we were just added to
                            // that doesn't list us means we have our own
                            // identity wrong.
                            tracing::info!("group {g:?} changed and doesn't list us ({} members): taken as left", info.map(|i| i.members.len()).unwrap_or(0));
                            let _ = tx.send(BackendEvent::GroupLeft { group: g });
                        }
                        Err(e) => tracing::warn!("could not refresh group: {e}"),
                    }
                }
                for ev in events {
                    if let BackendEvent::Message { group, attachments, .. } = &ev {
                        let mut m = ag.lock().unwrap();
                        for a in attachments {
                            m.insert(a.id.clone(), *group);
                        }
                    }
                    let _ = tx.send(ev);
                }
            }
        });
        Ok(SignalCliBackend {
            rpc,
            me,
            number,
            pni: Default::default(),
            events: tokio::sync::Mutex::new(rx),
            installed_packs: Mutex::new(BTreeSet::new()),
            attachment_groups,
            received: opts.received,
            envelopes,
            room: Arc::new(uploads::Room::new(opts.files_each)),
            uploads: Default::default(),
        })
    }

    /// What signal-cli's uploads share with any others of the account's.
    pub fn room(&self) -> Arc<uploads::Room> {
        self.room.clone()
    }

    /// Files that Signal has deleted can go up again, with this: one that
    /// has our `room` ([`uploads::Uploader::beside`]).
    pub fn upload_with(&self, uploads: Arc<uploads::Uploader>) {
        let _ = self.uploads.set(uploads);
    }

    pub fn number(&self) -> &str {
        &self.number
    }

    /// One JSON-RPC request, answered with signal-cli's own result. The
    /// backend's events leave out what sigcord has no use for (a 1:1
    /// message's files, say), and some answers (listDevices, a send's per-recipient
    /// results) have no place in [`Backend`]; guild-admind's dev bot needs
    /// both, through the one signal-cli that holds the account.
    pub async fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, BackendError> {
        let file = params.get("id").and_then(Value::as_str).filter(|_| method == "getAttachment").map(String::from);
        let r = self.rpc.call_for(method, params, timeout).await;
        if let (Some(id), Some(files), Ok(_)) = (file, &self.received, &r) {
            files.was_read(&id);
        }
        r
    }

    /// Every envelope from here on, raw, before the backend maps it. A
    /// subscriber that falls more than 256 behind loses the oldest.
    pub fn envelopes(&self) -> tokio::sync::broadcast::Receiver<Value> {
        self.envelopes.subscribe()
    }

    async fn ensure_pack(&self, pack: &PackRef) -> BResult<()> {
        if pack.pack_key.is_empty() || self.installed_packs.lock().unwrap().contains(&pack.pack_id) {
            return Ok(());
        }
        self.rpc.call("addStickerPack", json!({"uri": pack.signal_art_url()})).await?;
        self.installed_packs.lock().unwrap().insert(pack.pack_id.clone());
        Ok(())
    }

    /// One updateGroup call. signal-cli makes each kind of change a
    /// revision of its own, leaving out what its copy of the group has.
    async fn update_group_once(&self, group: &GroupId, change: GroupChange) -> BResult<()> {
        let list = |v: &[Aci]| json!(v.iter().map(|a| a.0.clone()).collect::<Vec<_>>());
        let mut p = json!({"groupId": group.to_base64()});
        if !change.add_members.is_empty() {
            p["members"] = list(&change.add_members);
        }
        if !change.remove_members.is_empty() {
            p["removeMembers"] = list(&change.remove_members);
        }
        if !change.make_admin.is_empty() {
            p["admins"] = list(&change.make_admin);
        }
        if !change.revoke_admin.is_empty() {
            p["removeAdmins"] = list(&change.revoke_admin);
        }
        if let Some(t) = &change.title {
            p["name"] = json!(t);
        }
        if let Some(d) = &change.description {
            p["description"] = json!(d);
        }
        if let Some(a) = change.announcement_only {
            p["setPermissionSendMessages"] = json!(if a { "only-admins" } else { "every-member" });
        }
        // signal-cli approves requesting members named in `members` and
        // turns down those in `removeMembers`.
        let approval = change.link_approval.unwrap_or(true);
        match (change.invite_link, change.link_approval) {
            (Some(true), _) | (None, Some(_)) => p["link"] = json!(if approval { "enabled-with-approval" } else { "enabled" }),
            (Some(false), _) => p["link"] = json!("disabled"),
            (None, None) => {}
        }
        if change.reset_invite_link {
            p["resetLink"] = json!(true);
        }
        if !change.add_members.is_empty() || !change.make_admin.is_empty() {
            // Only admins may add people or edit details in server groups.
            p["setPermissionAddMember"] = json!("only-admins");
            p["setPermissionEditDetails"] = json!("only-admins");
        }
        // A plain group's own settings, when asked for, win.
        let who = |w: WhoMay| json!(if w == WhoMay::Members { "every-member" } else { "only-admins" });
        if let Some(w) = change.members_access {
            p["setPermissionAddMember"] = who(w);
        }
        if let Some(w) = change.details_access {
            p["setPermissionEditDetails"] = who(w);
        }
        if change.avatar.is_some() {
            return Err(BackendError::Unsupported("group photos"));
        }
        self.rpc.call("updateGroup", p).await?;
        Ok(())
    }

    async fn join_by_link_once(&self, url: &str) -> BResult<InvitePreview> {
        let r = self.rpc.call("joinGroup", json!({"uri": url})).await?;
        let id = r
            .get("groupId")
            .and_then(Value::as_str)
            .and_then(|g| GroupId::from_base64(g).ok())
            .ok_or_else(|| BackendError::Other("joinGroup gave no group id".into()))?;
        let requested = r.get("onlyRequested").and_then(Value::as_bool).unwrap_or(false);
        let info = if requested { None } else { fetch_group(&self.rpc, &id).await? };
        Ok(InvitePreview {
            group: GroupRef { id, master_key: None },
            title: info.as_ref().map(|i| i.title.clone()).unwrap_or_default(),
            description: info.as_ref().map(|i| i.description.clone()).unwrap_or_default(),
            member_count: info.as_ref().map(|i| i.members.len() as u32).unwrap_or(0),
            approval: requested,
            requested,
            joined: !requested,
            server: false,
        })
    }
}

/// Our own ACI, as signal-cli stored it when the account was linked.
///
/// Not `getUserStatus` on our own number: that asks Signal's contact
/// discovery, which names a number's ACI only to someone holding its access
/// key and otherwise its PNI (signal-cli's `RegisteredUser.getServiceId`).
/// For our own number signal-cli sends none, so the answer was our PNI, and
/// we then found ourselves in no group: nothing we created was ours to
/// manage, and no server we were added to ever loaded. `listContacts` on our
/// number reads its own store instead, and its `uuid` is only ever an ACI
/// (`RecipientAddress.uuid()`).
async fn own_aci(rpc: &Rpc, number: &str) -> anyhow::Result<Aci> {
    match rpc.call("listContacts", json!({"recipient": [number], "allRecipients": true})).await {
        Ok(v) => {
            // Asked for our number alone, so ours is the one entry.
            let list = v.as_array().cloned().unwrap_or_default();
            let ours = list.iter().find(|c| c.get("number").and_then(Value::as_str) == Some(number)).or((list.len() == 1).then(|| &list[0]));
            if let Some(aci) = ours.and_then(uuid_of) {
                return Ok(aci);
            }
            tracing::warn!("signal-cli's store has no ACI for our own number");
        }
        Err(e) => tracing::warn!("reading our own ACI from signal-cli failed: {e}"),
    }
    // What we did before: right only when discovery gives the ACI.
    let status = rpc.call("getUserStatus", json!({"recipient": [number]})).await?;
    let aci = status.as_array().and_then(|a| a.first()).and_then(uuid_of).ok_or_else(|| anyhow!("could not find our own ACI"))?;
    tracing::warn!("going by contact discovery for our own ACI ({}); if that's our PNI, we'll find ourselves in no group", aci.0);
    Ok(aci)
}

/// An answer's `uuid`, if it is one.
fn uuid_of(v: &Value) -> Option<Aci> {
    v.get("uuid").and_then(Value::as_str).filter(|u| uuid::Uuid::parse_str(u).is_ok()).map(|u| Aci(u.to_lowercase()))
}

async fn fetch_group(rpc: &Rpc, g: &GroupId) -> Result<Option<GroupInfo>, BackendError> {
    let v = rpc.call("listGroups", json!({"groupId": [g.to_base64()]})).await?;
    Ok(v.as_array().and_then(|a| a.first()).and_then(parse::group))
}

#[async_trait]
impl Backend for SignalCliBackend {
    fn me(&self) -> Aci {
        self.me.clone()
    }

    /// What contact discovery names our own number: our PNI (see
    /// `own_aci`), which is what we took for ourselves before reading our
    /// ACI from signal-cli's store, so what owns anything we made then.
    /// signal-cli has no other way to say it (neither `listAccounts` nor
    /// `listContacts` gives one). Asked the first time it's wanted (only
    /// guild-admind's `own-servers` and `delete-own-server` want it) and
    /// kept; asked again after a failure. `None` if discovery names our
    /// ACI instead.
    async fn own_pni(&self) -> Option<Aci> {
        let ask = || async {
            let v = self.rpc.call("getUserStatus", json!({"recipient": [self.number]})).await?;
            Ok::<_, BackendError>(v.as_array().and_then(|a| a.first()).and_then(uuid_of).filter(|a| a != &self.me))
        };
        match self.pni.get_or_try_init(ask).await {
            Ok(pni) => pni.clone(),
            Err(e) => {
                tracing::warn!("asking contact discovery for our own PNI failed: {e}");
                None
            }
        }
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities { group_admin: true, sticker_upload: true, member_labels: true }
    }

    async fn next_event(&self) -> Option<BackendEvent> {
        self.events.lock().await.recv().await
    }

    async fn groups(&self) -> BResult<Vec<GroupInfo>> {
        let v = self.rpc.call("listGroups", Value::Null).await?;
        Ok(v.as_array()
            .map(|a| {
                a.iter()
                    .filter(|g| g.get("isMember").and_then(Value::as_bool).unwrap_or(true))
                    .filter_map(parse::group)
                    .collect()
            })
            .unwrap_or_default())
    }

    async fn contacts(&self) -> BResult<Vec<Contact>> {
        let v = self.rpc.call("listContacts", json!({"allRecipients": true})).await?;
        Ok(v.as_array().map(|a| a.iter().filter_map(parse::contact).collect()).unwrap_or_default())
    }

    /// signal-cli's `send` takes no timestamp in 0.14.2, whose manager
    /// stamps each message with the time it goes, and one that has passed in
    /// 0.14.11. So a message's `sent_at` is dropped (but for a card's video)
    /// and Retry can't send the same one again.
    fn keeps_sent_at(&self) -> bool {
        false
    }

    async fn send(&self, group: &GroupId, msg: OutgoingMessage) -> BResult<u64> {
        // It would go as an empty message.
        if !msg.contacts.is_empty() {
            return Err(BackendError::Unsupported("shared contacts"));
        }
        let mut p = chat(group);
        if !msg.body.is_empty() || (msg.sticker.is_none() && msg.attachments.is_empty()) {
            p["message"] = json!(msg.body);
        }
        let (mentions, styles) = parse::range_args(&msg.ranges);
        if !mentions.is_empty() {
            p["mention"] = json!(mentions);
        }
        if !styles.is_empty() {
            p["textStyle"] = json!(styles);
        }
        if let Some(q) = &msg.quote {
            p["quoteTimestamp"] = json!(q.sent_at);
            p["quoteAuthor"] = json!(q.author.0);
            if !q.text.is_empty() {
                p["quoteMessage"] = json!(q.text);
            }
            let (mentions, styles) = parse::range_args(&q.ranges);
            if !mentions.is_empty() {
                p["quoteMention"] = json!(mentions);
            }
            if !styles.is_empty() {
                p["quoteTextStyle"] = json!(styles);
            }
        }
        if let Some(s) = &msg.sticker {
            p["sticker"] = json!(format!("{}:{}", s.pack.pack_id, s.sticker_id));
            self.ensure_pack(&s.pack).await?;
        }
        if !msg.attachments.is_empty() {
            // signal-cli reads them itself, as they are.
            msg.attachments.iter().try_for_each(guild_core_signal::clean_media::check_file)?;
            p["attachments"] = json!(msg.attachments);
        }
        if msg.view_once {
            p["viewOnce"] = json!(true);
        }
        if msg.voice {
            p["voiceNote"] = json!(true);
        }
        if let Some(e) = msg.edit_of {
            p["editTimestamp"] = json!(e);
        }
        // signal-cli stamps each message itself, but for the video of a card:
        // its time is right after the card's.
        if let Some(t) = msg.sent_at.filter(|t| msg.quote.as_ref().is_some_and(|q| video_at(q.sent_at) == *t)) {
            // signal-cli takes none that hasn't passed.
            tokio::time::sleep(Duration::from_millis((t + 1).saturating_sub(now_ms()).min(1000))).await;
            p["timestamp"] = json!(t);
        }
        let picture = msg.previews.first().and_then(|c| card_params(&mut p, c, &msg));
        // signal-cli uploads the files before it answers, and words that are
        // too long for a message as one more.
        let time = time_to_send(self.rpc.timeout, files_size(&msg.attachments));
        let files = msg.attachments.len() + usize::from(msg.body.len() > LONGEST);
        let v = match files {
            0 if picture.is_some() => {
                let with = |with: bool| {
                    let mut p = p.clone();
                    if let Some(i) = picture.as_ref().filter(|_| with) {
                        p["previewImage"] = json!(i);
                    }
                    self.rpc.call_for("send", p, time)
                };
                self.room.send_if_room(with).await?
            }
            0 => self.rpc.call_for("send", p, time).await?,
            n => self.room.send(msg.turn, n as u32, || self.rpc.call_for("send", p.clone(), time)).await?,
        };
        timestamp_of(&v)
    }

    async fn react(&self, group: &GroupId, target: &MessageRef, emoji: &str, remove: bool) -> BResult<u64> {
        let v = self
            .rpc
            .call(
                "sendReaction",
                in_chat(group, json!({"emoji": emoji, "targetAuthor": target.author.0, "targetTimestamp": target.sent_at, "remove": remove})),
            )
            .await?;
        timestamp_of(&v)
    }

    async fn delete(&self, group: &GroupId, target_sent_at: u64) -> BResult<()> {
        self.rpc.call("remoteDelete", in_chat(group, json!({"targetTimestamp": target_sent_at}))).await?;
        Ok(())
    }

    async fn typing(&self, group: &GroupId, started: bool) -> BResult<()> {
        self.rpc.call("sendTyping", in_chat(group, json!({"stop": !started}))).await?;
        Ok(())
    }

    async fn create_group(&self, title: &str, description: &str, members: &[Aci]) -> BResult<GroupRef> {
        let mut p = json!({"name": title, "description": description});
        if !members.is_empty() {
            p["members"] = json!(members.iter().map(|a| a.0.clone()).collect::<Vec<_>>());
        }
        let v = self.rpc.call("updateGroup", p).await?;
        let id = v
            .get("groupId")
            .and_then(Value::as_str)
            .ok_or_else(|| BackendError::Other("updateGroup returned no groupId".into()))?;
        let id = GroupId::from_base64(id).map_err(|e| BackendError::Other(e.to_string()))?;
        Ok(GroupRef { id, master_key: None })
    }

    async fn update_group(&self, group: &GroupId, change: GroupChange) -> BResult<()> {
        // signal-cli fetches the group and tries once more itself when its
        // change meets another; past that, we do as Signal's apps do: fetch
        // it again and send what's left (see DESIGN.md, Reconciliation).
        let first = &std::sync::atomic::AtomicBool::new(true);
        let change = &change;
        guild_core_signal::group_retry::retry_conflicts(move || async move {
            if first.swap(false, Ordering::Relaxed) {
                return self.update_group_once(group, change.clone()).await;
            }
            let Some(now) = fetch_group(&self.rpc, group).await? else {
                return Err(BackendError::NotFound("group".into()));
            };
            let left = change.left_to_do(&now);
            if left.is_empty() {
                return Ok(());
            }
            self.update_group_once(group, left).await
        })
        .await
    }

    async fn join_by_link(&self, url: &str) -> BResult<InvitePreview> {
        guild_core_signal::group_retry::retry_conflicts(|| self.join_by_link_once(url)).await
    }

    async fn leave_group(&self, group: &GroupId) -> BResult<()> {
        guild_core_signal::group_retry::retry_conflicts(|| async {
            self.rpc.call("quitGroup", json!({"groupId": group.to_base64()})).await?;
            Ok(())
        })
        .await
    }

    async fn upload_sticker_pack(&self, upload: StickerUpload) -> BResult<PackRef> {
        let upload = guild_core_signal::clean_media::clean_pack(upload)?;
        let dir = std::env::temp_dir().join(format!("sg-pack-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).map_err(|e| BackendError::Other(e.to_string()))?;
        let mut stickers = vec![];
        for (i, (bytes, emoji)) in upload.stickers.iter().enumerate() {
            let (ext, ct) = sniff_image(bytes);
            let name = format!("{i}.{ext}");
            std::fs::write(dir.join(&name), bytes).map_err(|e| BackendError::Other(e.to_string()))?;
            stickers.push(json!({"file": name, "emoji": emoji, "contentType": ct}));
        }
        let manifest = json!({
            "title": upload.title,
            "author": upload.author,
            "cover": stickers.get(upload.cover.unwrap_or(0) as usize).or(stickers.first()).cloned().unwrap_or(Value::Null),
            "stickers": stickers,
        });
        let mpath = dir.join("manifest.json");
        std::fs::write(&mpath, serde_json::to_vec_pretty(&manifest).expect("json")).map_err(|e| BackendError::Other(e.to_string()))?;
        // One picture goes up after the other.
        let size = upload.stickers.iter().map(|(b, _)| b.len() as u64).sum();
        let time = time_to_send(self.rpc.timeout, size) + Duration::from_secs(upload.stickers.len() as u64);
        let r = self.rpc.call_for("uploadStickerPack", json!({"path": mpath.to_string_lossy()}), time).await;
        let _ = std::fs::remove_dir_all(&dir);
        let v = r?;
        let url = v.get("url").and_then(Value::as_str).unwrap_or_default();
        let pack = parse::pack_from_url(url).ok_or_else(|| BackendError::Other(format!("unexpected sticker URL {url}")))?;
        self.installed_packs.lock().unwrap().insert(pack.pack_id.clone());
        Ok(pack)
    }

    async fn sticker_image(&self, pack: &PackRef, sticker_id: u32) -> BResult<Vec<u8>> {
        self.ensure_pack(pack).await?;
        let v = self.rpc.call("getSticker", json!({"packId": pack.pack_id, "stickerId": sticker_id})).await?;
        let data = v.get("data").and_then(Value::as_str).ok_or_else(|| BackendError::NotFound("sticker".into()))?;
        B64.decode(data).map_err(|e| BackendError::Other(e.to_string()))
    }

    async fn attachment(&self, id: &str) -> BResult<Vec<u8>> {
        let group = self.attachment_groups.lock().unwrap().get(id).copied();
        let mut p = json!({"id": id});
        if let Some(g) = group {
            p["groupId"] = json!(g.to_base64());
        }
        let v = self.call("getAttachment", p, self.rpc.timeout).await?;
        let data = v.get("data").and_then(Value::as_str).ok_or_else(|| BackendError::NotFound("attachment".into()))?;
        B64.decode(data).map_err(|e| BackendError::Other(e.to_string()))
    }

    // Of files with a pointer of Signal's own, which the bridge's copied
    // messages have. signal-cli's ids, of what it receives, say none of it.
    fn file_mark(&self, id: &str) -> Option<[u8; 32]> {
        uploads::Pointer::of(id)?.digest?.try_into().ok()
    }

    fn file_uploaded_at(&self, id: &str) -> Option<u64> {
        uploads::Pointer::of(id)?.upload_timestamp.filter(|t| *t > 0)
    }

    fn file_place(&self, id: &str) -> Option<String> {
        uploads::Pointer::of(id)?.told().map(|p| p.to_string())
    }

    fn file_at(&self, id: &str, place: &str) -> Option<String> {
        Some(uploads::Pointer::of(id)?.at(files_again::Place::read(place)?).attachment().id)
    }

    async fn put_again(&self, id: &str, bytes: Vec<u8>, seal: files_again::Seal) -> BResult<String> {
        let up = self.uploads.get().ok_or(BackendError::Unsupported("uploading a file again"))?;
        up.again(id, bytes, seal.to_bytes()).await.map_err(|t| match t {
            uploads::Trouble::OtherFile => BackendError::WrongFile,
            t => BackendError::Other(t.to_string()),
        })
    }

    async fn set_member_label(&self, group: &GroupId, emoji: Option<&str>, text: &str) -> BResult<()> {
        let mut p = json!({"groupId": group.to_base64(), "memberLabel": text});
        if let Some(e) = emoji {
            p["memberLabelEmoji"] = json!(e);
        }
        guild_core_signal::group_retry::retry_conflicts(|| async {
            self.rpc.call("updateGroup", p.clone()).await?;
            Ok(())
        })
        .await
    }
}

fn timestamp_of(v: &Value) -> BResult<u64> {
    v.get("timestamp").and_then(Value::as_u64).ok_or_else(|| BackendError::Other(format!("no timestamp in {v}")))
}

fn sniff_image(b: &[u8]) -> (&'static str, &'static str) {
    if b.starts_with(&[0x89, b'P', b'N', b'G']) {
        ("png", "image/png")
    } else if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        ("webp", "image/webp")
    } else {
        ("png", "image/png")
    }
}

/// Where a call goes, as signal-cli takes it: a group by its id, a 1:1
/// chat (`dm_group`) by the person.
fn chat(group: &GroupId) -> Value {
    match dm_peer(group) {
        Some(peer) => json!({"recipient": [peer.0]}),
        None => json!({"groupId": group.to_base64()}),
    }
}

/// `p`, in that chat.
fn in_chat(group: &GroupId, mut p: Value) -> Value {
    if let (Value::Object(p), Value::Object(to)) = (&mut p, chat(group)) {
        p.extend(to);
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The biggest file Signal takes gets a quarter of an hour; words get
    /// what anything does.
    #[test]
    fn big_files_get_time_to_go() {
        let answer = Duration::from_secs(90);
        assert_eq!(time_to_send(answer, 0), answer);
        assert!(time_to_send(answer, uploads::seal::max_len()) > Duration::from_secs(900));
    }

    #[test]
    fn a_direct_chat_is_named_by_its_person() {
        let ann = Aci("00000000-0000-4000-8000-00000000000a".into());
        assert_eq!(in_chat(&dm_group(&ann).unwrap(), json!({"stop": true})), json!({"recipient": [ann.0], "stop": true}));
        let g = GroupId([7; 32]);
        assert_eq!(in_chat(&g, json!({"stop": true})), json!({"groupId": g.to_base64(), "stop": true}));
    }

    #[test]
    fn signal_clis_409_is_a_conflict() {
        // What signal-cli 0.14.11's updateGroup and quitGroup say when the
        // group server's 409 outlasts its own retry.
        assert!(matches!(map_error("Failed to send message: [409] Conflict (ConflictException)"), BackendError::Conflict));
        assert!(matches!(map_error("User is not a member in group"), BackendError::Forbidden(_)));
        assert!(matches!(map_error("Could not find attachment with ID: admin.png"), BackendError::NotFound(_)));
        // None of these was sent, in the words of two versions of it.
        for why in ["org.signal.libsignal.net.RetryLaterException: Retry after 4 seconds (AttachmentInvalidException) (UnexpectedErrorException)", "Retry after 4 seconds (AttachmentInvalidException)"] {
            let e = map_error(&format!("Failed to send message: /x/retry after 9 s not found.png: {why}"));
            assert!(matches!(e, BackendError::RateLimited { retry_after: Some(d) } if d.as_secs() == 4), "{e:?}");
        }
        assert!(matches!(map_error("Failed to send message: /x/a.png: Connection reset (AttachmentInvalidException)"), BackendError::Unreachable));
        assert!(matches!(map_error("Failed to send message: [500] (NonSuccessfulResponseCodeException)"), BackendError::Other(_)));
    }
}
