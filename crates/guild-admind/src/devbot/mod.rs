//! `guild-admind --devbot`: the developer bot's actions, done through the
//! one signal-cli that holds the account (see docs/design/updates.md, The
//! developer bot).
//!
//! The bot account is a linked device that lives on the server, and only
//! one process may ever use its data. While this daemon runs, it's this
//! one, so `./dev bot` on the Mac asks it over SSH instead:
//!
//! * a Unix socket, `<data>/devbot.sock` (mode 600), speaking JSON lines:
//!   each request `{"op": …, …}` is answered `{"ok": <signal-cli's
//!   result>}` or `{"err": "…"}`. Only these ops, nothing else:
//!   - `ping` → `{"devbot": true}`
//!   - `devices` → listDevices
//!   - `group {group}` → listGroups of that group (join requests, link…)
//!   - `send {group, message, attachment?}`: `attachment` is a path on
//!     this machine
//!   - `approve {group, members}`, `refuse {group, members}`: join
//!     requests, by ACI
//!   - `create-group {name, description}`: the update group's shape, fixed
//!     here: link on with approval; only admins add, edit or post
//!   - `expire-off {group}`: disappearing messages off
//!   - with `--bridge` too, the servers the bridge's account owns
//!     (bridge/own.rs): `own-servers` → `{servers: [{server, name,
//!     members (but itself), pni, channels, guilds, made, live,
//!     refusal}]}`, and `delete-own-server {server, force?}` →
//!     `{deleted, name, finished, forgot}`: only one the bridge made, with
//!     nothing bridged into it and (without `force`) nobody else in it.
//!     `pni`: owned by the account's PNI, made while the bridge took that
//!     for itself; deleted only with nobody else in it, force or not
//! * `guild-admind ctl --data DIR [REQUEST]` sends one request (or stdin's)
//!   and prints the `ok` part, so the Mac needs nothing but ssh.
//! * Debug logs testers send the bot (`logs.rs`) land in
//!   `<data>/debug-logs/`, for `./dev bot receive` to copy.
//! * With `<data>/ios-signup.json`, iPhone sign-ups (`signup/`): the open
//!   sign-up page (the web half), the "iphone" ask that answers with its
//!   link, and the `signup-*` ops the Mac's `./dev ios-adhoc sync` uses
//!   (signup/mod.rs).

pub mod logs;
pub mod signup;
#[cfg(test)]
mod tests;

use async_trait::async_trait;
use guild_core::ids::GroupId;
use serde_json::{json, Value};
use std::io::{BufRead, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;

pub const SOCKET: &str = "devbot.sock";
/// The ops the socket does; everything else is refused.
pub const OPS: &[&str] = &["ping", "devices", "group", "send", "approve", "refuse", "create-group", "expire-off"];
/// The bridge's ops on its own servers (see [`Own`]).
pub const OWN_OPS: &[&str] = &["own-servers", "delete-own-server"];
/// A request line, at most (a send's text rides in it).
const MAX_LINE: u64 = 256 << 10;
/// Most requests; a send waits for its upload (an APK, tens of MB).
const SHORT: Duration = Duration::from_secs(90);
const LONG: Duration = Duration::from_secs(900);

/// signal-cli, as the socket needs it: one request, its result.
#[async_trait]
pub trait Rpc: Send + Sync {
    async fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, String>;
}

#[async_trait]
impl Rpc for guild_signalcli::SignalCliBackend {
    async fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        guild_signalcli::SignalCliBackend::call(self, method, params, timeout).await.map_err(|e| e.to_string())
    }
}

/// The servers the bridge's account owns: the bridge answers for them
/// (bridge/own.rs), once it's up.
#[async_trait]
pub trait Own: Send + Sync {
    async fn own_servers(&self) -> Result<Value, String>;
    async fn delete_own_server(&self, server: &str, force: bool) -> Result<Value, String>;
}

/// Set when the bridge starts; empty without `--bridge`. The socket is up
/// before it (as soon as signal-cli is).
pub type Late = Arc<std::sync::OnceLock<Arc<dyn Own>>>;

fn text<'a>(req: &'a Value, k: &str, max: usize) -> Result<&'a str, String> {
    let s = req.get(k).and_then(Value::as_str).ok_or_else(|| format!("no {k}"))?;
    if s.len() > max {
        return Err(format!("{k} is over {max} bytes"));
    }
    Ok(s)
}

fn group(req: &Value) -> Result<String, String> {
    let g = text(req, "group", 64)?;
    GroupId::from_base64(g).map(|g| g.to_base64()).map_err(|_| "group isn't a group id".into())
}

fn members(req: &Value) -> Result<Vec<String>, String> {
    let list = req.get("members").and_then(Value::as_array).ok_or("no members")?;
    if list.is_empty() || list.len() > 100 {
        return Err("members: 1 to 100 ACIs".into());
    }
    list.iter()
        .map(|m| {
            m.as_str()
                .and_then(|s| uuid::Uuid::parse_str(s).ok())
                .map(|u| u.hyphenated().to_string())
                .ok_or_else(|| "members: each an ACI".to_string())
        })
        .collect()
}

/// One request: checked, turned into its one signal-cli call, answered.
pub async fn handle(rpc: &dyn Rpc, req: &Value) -> Result<Value, String> {
    let op = req.get("op").and_then(Value::as_str).ok_or("no op")?;
    let (method, params, timeout) = match op {
        "ping" => return Ok(json!({"devbot": true})),
        "devices" => ("listDevices", json!({}), SHORT),
        "group" => ("listGroups", json!({"groupId": [group(req)?], "detailed": true}), SHORT),
        "send" => {
            let mut p = json!({"groupId": group(req)?});
            let message = req.get("message").and_then(Value::as_str).unwrap_or("");
            if message.len() > 64 << 10 {
                return Err("message is over 64 KB".into());
            }
            match req.get("attachment").and_then(Value::as_str).filter(|a| !a.is_empty()) {
                Some(a) => {
                    let path = Path::new(a);
                    if !path.is_absolute() || !std::fs::metadata(path).map(|m| m.is_file()).unwrap_or(false) {
                        return Err("attachment: not a file here (an absolute path on this machine)".into());
                    }
                    p["attachments"] = json!([a]);
                }
                None if message.is_empty() => return Err("nothing to send".into()),
                None => {}
            }
            if !message.is_empty() {
                p["message"] = json!(message);
            }
            ("send", p, LONG)
        }
        // signal-cli lets in those asking whom `members` names, and turns
        // down those in `removeMembers`.
        "approve" => ("updateGroup", json!({"groupId": group(req)?, "members": members(req)?}), SHORT),
        "refuse" => ("updateGroup", json!({"groupId": group(req)?, "removeMembers": members(req)?}), SHORT),
        "create-group" => (
            "updateGroup",
            json!({
                "name": text(req, "name", 200)?,
                "description": text(req, "description", 2000)?,
                "link": "enabled-with-approval",
                "setPermissionAddMember": "only-admins",
                "setPermissionEditDetails": "only-admins",
                "setPermissionSendMessages": "only-admins",
            }),
            SHORT,
        ),
        "expire-off" => ("updateGroup", json!({"groupId": group(req)?, "expiration": 0}), SHORT),
        other => return Err(format!("{other:.40}: not an op here (only {}, {}, {})", OPS.join(", "), OWN_OPS.join(", "), signup::OPS.join(", "))),
    };
    tracing::info!("devbot: {op}");
    rpc.call(method, params, timeout).await
}

/// The socket at `<data>/devbot.sock`, mode 600 from the start: bound in a
/// private folder, then moved into place (a bound socket keeps working
/// under its new name).
pub fn bind(data: &Path) -> std::io::Result<UnixListener> {
    // Short: a socket's path has to fit in about 100 bytes.
    let tmp = data.join(format!(".devbot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::DirBuilder::new().mode(0o700).create(&tmp)?;
    let r = (|| {
        let at = tmp.join("s");
        let l = std::os::unix::net::UnixListener::bind(&at)?;
        std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o600))?;
        std::fs::rename(&at, data.join(SOCKET))?;
        l.set_nonblocking(true)?;
        UnixListener::from_std(l)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    r
}

/// One request, a sign-up op or one of [`handle`]'s (the bridge's own
/// servers' are refused: see [`answer_with`]).
pub async fn answer(rpc: &dyn Rpc, signups: Option<&signup::Signup>, req: &Value) -> Result<Value, String> {
    answer_with(rpc, signups, None, req).await
}

/// [`answer`], with the bridge for its own servers' ops.
pub async fn answer_with(rpc: &dyn Rpc, signups: Option<&signup::Signup>, own: Option<&dyn Own>, req: &Value) -> Result<Value, String> {
    let op = req.get("op").and_then(Value::as_str).unwrap_or("");
    if OWN_OPS.contains(&op) {
        return own_op(own, op, req).await;
    }
    if !signup::OPS.contains(&op) {
        return handle(rpc, req).await;
    }
    tracing::info!("devbot: {op}");
    match signups {
        Some(s) => s.op(op, req).await,
        None => Err(format!("iPhone sign-ups aren't on here (no {} in guild-admind's data folder, or it didn't read: see its log)", signup::CONFIG)),
    }
}

async fn own_op(own: Option<&dyn Own>, op: &str, req: &Value) -> Result<Value, String> {
    let force = match req.get("force") {
        None => false,
        Some(v) => v.as_bool().ok_or("force: true or false")?,
    };
    // Checked before the bridge is asked, so a bad request says so either way.
    let server = if op == "delete-own-server" { Some(text(req, "server", 200)?) } else { None };
    let own = own.ok_or("the bridge isn't running in this guild-admind (no --bridge), or isn't up yet")?;
    tracing::info!("devbot: {op}");
    match server {
        Some(s) => own.delete_own_server(s, force).await,
        None => own.own_servers().await,
    }
}

/// Answers whoever connects, as long as they're `owner` (the socket's
/// owner, so this user; mode 600 says the same, this makes sure).
pub async fn serve(listener: UnixListener, rpc: Arc<dyn Rpc>, owner: u32, signups: Option<Arc<signup::Signup>>, own: Late) {
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            // Out of file handles, say: wait rather than spin.
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        };
        match stream.peer_cred() {
            Ok(c) if c.uid() == owner => {}
            Ok(c) => {
                tracing::warn!("devbot: refused a connection from uid {}", c.uid());
                continue;
            }
            Err(e) => {
                tracing::warn!("devbot: refused a connection: no credentials ({e})");
                continue;
            }
        }
        let rpc = rpc.clone();
        let signups = signups.clone();
        let own = own.clone();
        tokio::spawn(async move {
            let (r, mut w) = stream.into_split();
            let mut r = BufReader::new(r);
            let mut line = String::new();
            loop {
                line.clear();
                match (&mut r).take(MAX_LINE).read_line(&mut line).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                if !line.ends_with('\n') && line.len() as u64 >= MAX_LINE {
                    let _ = w.write_all(b"{\"err\":\"request too long\"}\n").await;
                    break;
                }
                let answer = match serde_json::from_str::<Value>(&line) {
                    Ok(req) => answer_with(rpc.as_ref(), signups.as_deref(), own.get().map(|o| o.as_ref()), &req).await,
                    Err(e) => Err(format!("not JSON: {e}")),
                };
                let out = match answer {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"err": e}),
                };
                if w.write_all(format!("{out}\n").as_bytes()).await.is_err() {
                    break;
                }
            }
        });
    }
}

/// Starts the socket, the debug-log keeper and, if set up, sign-ups. The
/// socket goes when the daemon does (`Started` drops), unless another has
/// taken its place. `own` is the bridge, once it's up.
pub fn start(backend: Arc<guild_signalcli::SignalCliBackend>, data: &Path, own: Late) -> std::io::Result<Started> {
    use guild_core::Backend as _;
    let listener = bind(data)?;
    let socket = data.join(SOCKET);
    let meta = std::fs::metadata(&socket)?;
    tokio::spawn(logs::keep(backend.clone(), backend.envelopes(), data.join(logs::DIR)));
    let signups = signup::start(backend.clone(), backend.envelopes(), data, &backend.me().0);
    tokio::spawn(serve(listener, backend, meta.uid(), signups, own));
    tracing::info!("devbot: listening on {}", socket.display());
    Ok(Started { socket, ino: meta.ino() })
}

pub struct Started {
    socket: PathBuf,
    ino: u64,
}

impl Drop for Started {
    fn drop(&mut self) {
        if std::fs::metadata(&self.socket).map(|m| m.ino() == self.ino).unwrap_or(false) {
            let _ = std::fs::remove_file(&self.socket);
        }
    }
}

/// Why a request got no `ok`.
#[derive(Debug)]
pub enum CtlError {
    /// Nothing listening: no daemon, or one without --devbot.
    NoDaemon(String),
    /// The daemon (or signal-cli) said no.
    Refused(String),
}

/// One request to the socket in `data`, answered.
pub fn request(data: &Path, req: &Value) -> Result<Value, CtlError> {
    let sock = data.join(SOCKET);
    let mut s = std::os::unix::net::UnixStream::connect(&sock)
        .map_err(|e| CtlError::NoDaemon(format!("no guild-admind --devbot at {} ({e})", sock.display())))?;
    let io = |e: std::io::Error| CtlError::Refused(e.to_string());
    // A send waits for its upload; a release sends a message to each tester.
    // Deleting a server empties and leaves each of its Signal groups.
    let wait = if matches!(req.get("op").and_then(Value::as_str), Some("send" | "signup-release" | "signup-report" | "delete-own-server")) { LONG } else { SHORT };
    s.set_read_timeout(Some(wait + Duration::from_secs(30))).map_err(io)?;
    s.write_all(format!("{req}\n").as_bytes()).map_err(io)?;
    let mut line = String::new();
    std::io::BufReader::new(s).read_line(&mut line).map_err(io)?;
    let v: Value = serde_json::from_str(&line).map_err(|_| CtlError::Refused("guild-admind closed without an answer".into()))?;
    match (v.get("ok"), v.get("err")) {
        (Some(ok), _) => Ok(ok.clone()),
        (_, Some(e)) => Err(CtlError::Refused(e.as_str().unwrap_or("error").to_string())),
        _ => Err(CtlError::Refused("an answer with neither ok nor err".into())),
    }
}

/// `guild-admind ctl --data DIR [REQUEST]`: one request (the argument, or
/// stdin), its `ok` printed as one line of JSON. Exit 1 when refused, 2
/// when there's no daemon to ask.
pub fn ctl(args: &[String]) -> i32 {
    let mut data = None;
    let mut req = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--data" => data = it.next().cloned(),
            s if req.is_none() && !s.starts_with("--") => req = Some(s.to_string()),
            _ => {
                eprintln!("usage: guild-admind ctl --data DIR ['{{\"op\": …}}'] (or the request on stdin)");
                return 2;
            }
        }
    }
    let Some(data) = data else {
        eprintln!("usage: guild-admind ctl --data DIR ['{{\"op\": …}}'] (or the request on stdin)");
        return 2;
    };
    let req = match req {
        Some(r) => r,
        None => {
            let mut s = String::new();
            if std::io::stdin().take(MAX_LINE).read_to_string(&mut s).is_err() {
                eprintln!("guild-admind ctl: couldn't read the request");
                return 2;
            }
            s
        }
    };
    let req: Value = match serde_json::from_str(&req) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("guild-admind ctl: the request isn't JSON ({e})");
            return 2;
        }
    };
    match request(Path::new(&data), &req) {
        Ok(v) => {
            println!("{v}");
            0
        }
        Err(CtlError::NoDaemon(e)) => {
            eprintln!("guild-admind ctl: {e}");
            2
        }
        Err(CtlError::Refused(e)) => {
            eprintln!("guild-admind ctl: {e}");
            1
        }
    }
}
