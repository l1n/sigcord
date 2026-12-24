//! The sync's world for real: the server over ssh (the same master socket
//! and settings as ./dev bot, scripts/bot-remote.sh), Apple's API with the
//! key from .dev.local, `./dev ios-adhoc` for the build, and scp for the
//! install page.

use super::asc::{self, AppleError, Asc, Devices, Registered};
use super::{env, home, local_path, Ipa, World};
use crate::devbot::signup::profile::{parse_plist, udid, Plist};
use async_trait::async_trait;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// TEXT in single quotes, for a shell.
pub fn sq(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// A path on the server, quoted for its shell; a leading ~ is its home.
pub fn rq(p: &str) -> String {
    if p == "~" {
        "\"$HOME\"".into()
    } else if let Some(rest) = p.strip_prefix("~/") {
        format!("\"$HOME\"/{}", sq(rest))
    } else {
        sq(p)
    }
}

/// A ~ that this Mac's shell expanded was meant as the server's (as
/// bot-remote.sh reads its settings).
fn server_path(p: &str) -> String {
    let h = home();
    let h = h.to_string_lossy();
    if p == h {
        "~".into()
    } else if let Some(rest) = p.strip_prefix(&format!("{h}/")) {
        format!("~/{rest}")
    } else {
        p.to_string()
    }
}

pub struct Real {
    root: PathBuf,
    remote: String,
    radmind: String,
    rdata: String,
    ota_remote: String,
    ssh: String,
    scp: String,
    ssh_opts: Vec<String>,
    key: Option<(PathBuf, String, String)>,
    api: String,
    asc: Option<Asc>,
}

impl Real {
    pub fn from_env() -> Result<Real, String> {
        let root = PathBuf::from(env("SG_ROOT").ok_or("SG_ROOT isn't set: run it as ./dev ios-adhoc sync")?);
        let remote = env("SG_BOT_REMOTE").ok_or("SG_BOT_REMOTE isn't set (.dev.local): the bot's server")?;
        if remote.starts_with('-') || remote.contains(char::is_whitespace) {
            return Err("SG_BOT_REMOTE: user@host".into());
        }
        let rdir = server_path(&env("SG_BOT_REMOTE_DIR").unwrap_or_else(|| "~/sigcord".into()));
        let radmind = server_path(&env("SG_BOT_REMOTE_ADMIND").unwrap_or_else(|| format!("{rdir}/bin/guild-admind")));
        let rdata = server_path(&env("SG_BOT_REMOTE_ADMIND_DATA").unwrap_or_else(|| format!("{rdir}/data")));
        let ota_remote = server_path(&env("SG_IOS_OTA_REMOTE").ok_or("SG_IOS_OTA_REMOTE isn't set (.dev.local): the folder on the server nginx serves SG_IOS_OTA_URL from")?);
        if !(ota_remote.starts_with('/') || ota_remote.starts_with("~/")) || ota_remote.contains('\n') || ota_remote.trim_end_matches('/').ends_with("..") {
            return Err("SG_IOS_OTA_REMOTE: an absolute folder on the server (or ~/...)".into());
        }
        let bot_home = env("SG_BOT_HOME").map(|p| local_path(&p)).unwrap_or_else(|| home().join(".config/sigcord/devbot"));
        let sockets = bot_home.join("ssh");
        {
            use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&sockets).map_err(|e| e.to_string())?;
            std::fs::set_permissions(&sockets, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
        }
        // One master per run, shared with ./dev bot: the server lets few
        // new connections in (6 in 30 s). BatchMode: launchd can't answer.
        let ssh_opts = [
            "-o".into(),
            "ControlMaster=auto".into(),
            "-o".into(),
            format!("ControlPath={}/%C", sockets.display()),
            "-o".into(),
            "ControlPersist=60".into(),
            "-o".into(),
            "ServerAliveInterval=30".into(),
            "-o".into(),
            "BatchMode=yes".into(),
            "-o".into(),
            "ConnectTimeout=20".into(),
        ]
        .to_vec();
        let key = match (env("SG_IOS_ASC_KEY"), env("SG_IOS_ASC_KEY_ID"), env("SG_IOS_ASC_ISSUER")) {
            (Some(k), Some(id), Some(iss)) => Some((local_path(&k), id, iss)),
            (None, None, None) => None,
            _ => return Err("SG_IOS_ASC_KEY, SG_IOS_ASC_KEY_ID and SG_IOS_ASC_ISSUER: all three (.dev.local)".into()),
        };
        let api = env("SG_IOS_ASC_API").unwrap_or_else(|| asc::API.into());
        if !asc::base_ok(&api) {
            return Err("SG_IOS_ASC_API: only for tests, http://127.0.0.1:PORT".into());
        }
        Ok(Real {
            root,
            remote,
            radmind,
            rdata,
            ota_remote: ota_remote.trim_end_matches('/').to_string(),
            ssh: env("SG_BOT_SSH").unwrap_or_else(|| "ssh".into()),
            scp: env("SG_BOT_SCP").unwrap_or_else(|| "scp".into()),
            ssh_opts,
            key,
            api,
            asc: None,
        })
    }

    /// CMD on the server; stdin from `input`. Its stdout, or why not.
    fn rsh(&self, cmd: &str, input: Option<&[u8]>) -> Result<Vec<u8>, String> {
        let mut c = Command::new(&self.ssh);
        c.args(&self.ssh_opts).arg("--").arg(&self.remote).arg(cmd);
        run(c, input).map_err(|e| format!("on the server: {e}"))
    }

    fn asc(&mut self) -> Result<&Asc, AppleError> {
        if self.asc.is_none() {
            let (path, id, iss) = self.key.clone().ok_or_else(|| AppleError::Key("no App Store Connect key: set SG_IOS_ASC_KEY, SG_IOS_ASC_KEY_ID and SG_IOS_ASC_ISSUER in .dev.local".into()))?;
            let pem = std::fs::read_to_string(&path).map_err(|e| AppleError::Key(format!("SG_IOS_ASC_KEY: {e}")))?;
            self.asc = Some(Asc::new(&self.api, &pem, &id, &iss).map_err(AppleError::Key)?);
        }
        Ok(self.asc.as_ref().unwrap())
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// A command's stdout; a failure with the end of its stderr.
fn run(mut c: Command, input: Option<&[u8]>) -> Result<Vec<u8>, String> {
    use std::io::Write;
    c.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    if let Some(i) = input {
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(i).map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let tail: Vec<&str> = err.lines().filter(|l| !l.trim().is_empty()).collect();
    Err(format!("{} (exit {})", tail[tail.len().saturating_sub(3)..].join(" / "), out.status.code().unwrap_or(-1)))
}

fn sha256(path: &Path) -> Result<String, String> {
    let b = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(ring::digest::digest(&ring::digest::SHA256, &b).as_ref().iter().map(|x| format!("{x:02x}")).collect())
}

/// `sigcord-<version>-<build>.ipa`.
pub fn ipa_name(name: &str) -> Option<(String, String)> {
    let stem = name.strip_prefix("sigcord-")?.strip_suffix(".ipa")?;
    let (v, b) = stem.rsplit_once('-')?;
    (!v.is_empty() && !b.is_empty() && b.bytes().all(|c| c.is_ascii_digit())).then(|| (v.to_string(), b.to_string()))
}

/// The UDIDs a provisioning profile (its plist) lists.
pub fn provisioned(xml: &str) -> Result<BTreeSet<String>, String> {
    let v = parse_plist(xml)?;
    match v.get("ProvisionedDevices") {
        Some(Plist::Array(a)) => Ok(a.iter().filter_map(Plist::str).filter_map(udid).collect()),
        _ => Err("the profile lists no devices (not an Ad Hoc profile?)".into()),
    }
}

#[async_trait]
impl World for Real {
    async fn ctl(&mut self, req: Value) -> Result<Value, String> {
        let cmd = format!("exec {} ctl --data {}", rq(&self.radmind), rq(&self.rdata));
        let out = self.rsh(&cmd, Some(format!("{req}\n").as_bytes()))?;
        serde_json::from_slice(&out).map_err(|_| "guild-admind ctl answered something that isn't JSON".into())
    }

    async fn apple_devices(&mut self) -> Result<Devices, AppleError> {
        self.asc()?.devices(now()).await
    }

    async fn apple_register(&mut self, udid: &str, name: &str) -> Result<Registered, AppleError> {
        self.asc()?.register(udid, name, now()).await
    }

    async fn build(&mut self) -> Result<Ipa, String> {
        let out = self.root.join("build/out");
        let logs = self.root.join("build/logs");
        std::fs::create_dir_all(&logs).map_err(|e| e.to_string())?;
        let log = logs.join("ios-sync-build.log");
        let f = std::fs::File::create(&log).map_err(|e| e.to_string())?;
        let started = std::time::SystemTime::now();
        let status = tokio::process::Command::new(self.root.join("dev"))
            .arg("ios-adhoc")
            .current_dir(&self.root)
            .stdin(Stdio::null())
            .stdout(f.try_clone().map_err(|e| e.to_string())?)
            .stderr(f)
            .status()
            .await
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("./dev ios-adhoc exited {} (log: {})", status.code().unwrap_or(-1), log.display()));
        }
        // The IPA it just made.
        let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
        for e in std::fs::read_dir(&out).map_err(|e| e.to_string())?.flatten() {
            let p = e.path();
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else { continue };
            if ipa_name(name).is_none() {
                continue;
            }
            let Ok(m) = e.metadata().and_then(|m| m.modified()) else { continue };
            if m >= started && best.as_ref().is_none_or(|(t, _)| m > *t) {
                best = Some((m, p));
            }
        }
        let (_, path) = best.ok_or("./dev ios-adhoc made no new IPA in build/out")?;
        let (version, build) = ipa_name(path.file_name().unwrap().to_str().unwrap()).unwrap();
        if !self.root.join("build/out/ios-ota/index.html").is_file() {
            return Err("no install page in build/out/ios-ota (is SG_IOS_OTA_URL set in .dev.local?)".into());
        }
        Ok(Ipa { path, version, build })
    }

    async fn profile_udids(&mut self, ipa: &Ipa) -> Result<BTreeSet<String>, String> {
        let work = self.root.join("build/ios-adhoc");
        std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
        let prof = work.join("sync-profile.mobileprovision");
        let mut c = Command::new("/usr/bin/unzip");
        c.arg("-p").arg(&ipa.path).arg("Payload/Runner.app/embedded.mobileprovision");
        let bytes = run(c, None).map_err(|e| format!("the IPA's profile: {e}"))?;
        std::fs::write(&prof, bytes).map_err(|e| e.to_string())?;
        let mut c = Command::new("/usr/bin/security");
        c.args(["cms", "-D", "-i"]).arg(&prof);
        let xml = run(c, None).map_err(|e| format!("reading the IPA's profile: {e}"));
        let _ = std::fs::remove_file(&prof);
        provisioned(&String::from_utf8_lossy(&xml?))
    }

    async fn upload(&mut self, ipa: &Ipa) -> Result<(), String> {
        let ota = self.root.join("build/out/ios-ota");
        let ipa_file = format!("sigcord-{}-{}.ipa", ipa.version, ipa.build);
        let files = [ipa_file.as_str(), "icon-57.png", "icon-512.png", "manifest.plist", "index.html"];
        let mut sums = Vec::new();
        for f in files {
            sums.push((f, sha256(&ota.join(f))?));
        }
        let dir = rq(&self.ota_remote);
        let incoming = format!("{}/.incoming", self.ota_remote);
        self.rsh(&format!("umask 022 && mkdir -p {dir} && rm -rf {inc} && mkdir {inc}", inc = rq(&incoming)), None)?;
        let target = match incoming.strip_prefix("~/") {
            Some(rest) => rest.to_string(),
            None => incoming.clone(),
        };
        let mut c = Command::new(&self.scp);
        c.arg("-q").args(&self.ssh_opts);
        for f in files {
            c.arg(ota.join(f));
        }
        c.arg(format!("{}:{}/", self.remote, target));
        run(c, None).map_err(|e| format!("copying the install page up: {e}"))?;
        // Checked there, then moved in with the page last, so the page
        // never names a file that isn't there yet. Two IPAs are kept: an
        // install that started a moment ago still finds the last one.
        let check: String = sums.iter().map(|(f, s)| format!("{s}  {f}\n")).collect();
        let script = format!(
            "set -e; cd {inc}; sha256sum -c --quiet; chmod 644 *; mv {ipa} ../; mv icon-57.png icon-512.png ../; mv manifest.plist ../; mv index.html ../; cd ..; rmdir .incoming; \
             ls -t sigcord-*.ipa | tail -n +3 | while read -r f; do rm -f -- \"$f\"; done",
            inc = rq(&incoming),
            ipa = sq(&ipa_file)
        );
        self.rsh(&script, Some(check.as_bytes())).map_err(|e| format!("putting the install page in place: {e}"))?;
        Ok(())
    }
}
