//! Debug logs testers send the bot (Debug log › Send to developer, see
//! docs/design/debug-log.md): a 1:1 message whose text starts with
//! "sigcord debug log", the log attached. Each attachment of such a
//! message is kept in `<data>/debug-logs/` as
//! `<UTC date>-<sender's first 8>-<name>.txt`, the names `./dev bot
//! receive` gave them on the Mac, and that's all: nothing else from 1:1
//! messages is kept or logged.
//!
//! Untrusted: anyone can send this account something that looks like a
//! log. They're kept as inert files (mode 600 in a 700 folder, always .txt,
//! names rebuilt from safe characters), capped in size, never opened here.

use super::Rpc;
use base64::Engine as _;
use serde_json::{json, Value};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast;

pub const DIR: &str = "debug-logs";
const CAPTION: &str = "sigcord debug log";
/// A log is two 5 MB files at most (guild_log::MAX_BYTES, FILES).
const MAX_FILE: u64 = 16 << 20;
/// All of them; past this, new ones wait until someone tidies up.
const MAX_DIR: u64 = 256 << 20;

/// A debug log in an envelope: who sent it, when, and its attachments'
/// ids, names and sizes.
#[derive(Debug, PartialEq)]
pub struct Found {
    pub sender: String,
    pub sent_at: u64,
    pub files: Vec<(String, Option<String>, u64)>,
}

/// Whether this envelope (signal-cli's JSON) is a debug log sent to us: a
/// message from someone, not in a group, its text starting with the
/// caption, something attached.
pub fn debug_log(env: &Value) -> Option<Found> {
    let sender = env.get("sourceUuid")?.as_str().filter(|s| !s.is_empty())?;
    let d = env.get("dataMessage")?;
    if d.get("groupInfo").is_some_and(|g| !g.is_null()) {
        return None;
    }
    if !d.get("message")?.as_str()?.starts_with(CAPTION) {
        return None;
    }
    let files: Vec<_> = d
        .get("attachments")?
        .as_array()?
        .iter()
        .filter_map(|a| {
            let id = a.get("id")?.as_str().filter(|s| !s.is_empty())?;
            let name = a.get("filename").and_then(Value::as_str).filter(|s| !s.is_empty());
            Some((id.to_string(), name.map(String::from), a.get("size").and_then(Value::as_u64).unwrap_or(0)))
        })
        .collect();
    if files.is_empty() {
        return None;
    }
    let sent_at = env.get("timestamp").or_else(|| d.get("timestamp")).and_then(Value::as_u64).unwrap_or(0);
    Some(Found { sender: sender.into(), sent_at, files })
}

/// The sender as names show it: their ACI's first 8 letters and digits.
pub fn short(sender: &str) -> String {
    let s: String = sender.chars().take(8).filter(char::is_ascii_alphanumeric).collect();
    if s.is_empty() {
        "unknown".into()
    } else {
        s
    }
}

/// `YYYYMMDD-HHMMSS`, UTC, from milliseconds since 1970.
pub fn stamp(ms: u64) -> String {
    let secs = ms / 1000;
    let (days, rem) = ((secs / 86400) as i64, secs % 86400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}{m:02}{d:02}-{:02}{:02}{:02}", rem / 3600, rem / 60 % 60, rem % 60)
}

/// The name part: what the sender called it, from safe characters only,
/// any extension but .txt or .log kept in the name (it's always .txt).
pub fn base_name(filename: Option<&str>) -> String {
    let mut base = filename.unwrap_or("log").to_string();
    if let Some(i) = base.rfind('.') {
        let ext = base[i + 1..].to_ascii_lowercase();
        base.truncate(i);
        if !matches!(ext.as_str(), "txt" | "log" | "") {
            base = format!("{base}_{ext}");
        }
    }
    let mut out = String::new();
    for c in base.chars() {
        let c = if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' };
        if !(c == '_' && out.ends_with('_')) {
            out.push(c);
        }
    }
    let out: String = out.trim_start_matches(['.', '_', '-']).chars().take(40).collect();
    if out.is_empty() {
        "log".into()
    } else {
        out
    }
}

/// Keeps every debug log in `envs` in `dir`, until they stop.
pub async fn keep(rpc: Arc<dyn Rpc>, mut envs: broadcast::Receiver<Value>, dir: PathBuf) {
    loop {
        let env = match envs.recv().await {
            Ok(e) => e,
            Err(broadcast::error::RecvError::Lagged(n)) => {
                tracing::warn!("devbot: {n} messages went by unread (a debug log among them would be lost)");
                continue;
            }
            Err(broadcast::error::RecvError::Closed) => break,
        };
        let Some(found) = debug_log(&env) else { continue };
        let who = short(&found.sender);
        for (id, name, size) in &found.files {
            match save(rpc.as_ref(), &dir, &found, id, name.as_deref(), *size).await {
                Ok((path, len)) => tracing::info!(
                    "devbot: kept a debug log from {who}…: {} ({} KB)",
                    path.file_name().unwrap_or_default().to_string_lossy(),
                    len.div_ceil(1024)
                ),
                Err(e) => tracing::warn!("devbot: a debug log from {who}… wasn't kept: {e}"),
            }
        }
    }
}

fn dir_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .map(|r| r.filter_map(|e| e.ok()?.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum())
        .unwrap_or(0)
}

/// One attachment, fetched from signal-cli and written under a free name.
pub async fn save(rpc: &dyn Rpc, dir: &Path, found: &Found, id: &str, name: Option<&str>, size: u64) -> Result<(PathBuf, u64), String> {
    if size > MAX_FILE {
        return Err(format!("{} KB is over the limit", size / 1024));
    }
    if dir_size(dir) + size > MAX_DIR {
        return Err(format!("{} is full ({} MB): move the logs out", dir.display(), MAX_DIR >> 20));
    }
    let v = rpc.call("getAttachment", json!({"id": id, "recipient": found.sender}), Duration::from_secs(90)).await?;
    let data = v.get("data").and_then(Value::as_str).ok_or("signal-cli had no data for it")?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(format!("{} KB is over the limit", bytes.len() / 1024));
    }
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(|e| e.to_string())?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    // Written under a dot name first, which `./dev bot receive` skips, so
    // it never copies half a file.
    let part = dir.join(format!(".part-{}", uuid::Uuid::new_v4().simple()));
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&part).map_err(|e| e.to_string())?;
    if let Err(e) = f.write_all(&bytes).and_then(|_| f.sync_all()) {
        let _ = std::fs::remove_file(&part);
        return Err(e.to_string());
    }
    let head = format!("{}-{}-{}", stamp(found.sent_at), short(&found.sender), base_name(name));
    let mut dest = dir.join(format!("{head}.txt"));
    let mut i = 1;
    // This task is the folder's only writer, so a free name stays free.
    while dest.exists() {
        i += 1;
        dest = dir.join(format!("{head}-{i}.txt"));
    }
    std::fs::rename(&part, &dest).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        e.to_string()
    })?;
    Ok((dest, bytes.len() as u64))
}
