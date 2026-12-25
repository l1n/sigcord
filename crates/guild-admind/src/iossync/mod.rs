//! `guild-admind ios-sync`, on the developer's Mac (`./dev ios-adhoc
//! sync`, and every few minutes from launchd): takes the iPhone sign-ups
//! waiting on the server, registers them at Apple with the team key (which
//! lives only here), rebuilds the Ad Hoc IPA if a signed-up iPhone isn't in
//! the last one, uploads its install page, and has the bot post the update
//! notice, after which each sign-up's page on the server offers the install
//! link (docs/design/ios-signup.md).
//!
//! One run does what's waiting and exits; with nothing waiting it costs one
//! ssh connection. Everything it prints shortens UDIDs.

pub mod asc;
mod real;
#[cfg(test)]
mod tests;

use crate::devbot::signup::profile::short_udid;
use asc::{AppleError, Devices, Registered};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// A build, as `./dev ios-adhoc` left it in build/out.
#[derive(Debug, Clone, PartialEq)]
pub struct Ipa {
    pub path: PathBuf,
    pub version: String,
    pub build: String,
}

/// What a sync reaches: the server, Apple, and this Mac's build.
#[async_trait]
pub trait World: Send {
    /// One request to the bot's devbot socket on the server.
    async fn ctl(&mut self, req: Value) -> Result<Value, String>;
    async fn apple_devices(&mut self) -> Result<Devices, AppleError>;
    async fn apple_register(&mut self, udid: &str, name: &str) -> Result<Registered, AppleError>;
    /// `./dev ios-adhoc`: a new IPA, and its install page in build/out/ios-ota.
    async fn build(&mut self) -> Result<Ipa, String>;
    /// The UDIDs the IPA's profile lists: where it installs.
    async fn profile_udids(&mut self, ipa: &Ipa) -> Result<BTreeSet<String>, String>;
    /// build/out/ios-ota up to the server, where nginx serves it.
    async fn upload(&mut self, ipa: &Ipa) -> Result<(), String>;
}

#[derive(Debug, Clone)]
pub struct Settings {
    /// Register no more once Apple counts this many iPhones.
    pub stop: u32,
    /// Register at most this many a UTC day.
    pub daily_cap: u32,
    /// The install page's folder URL (SG_IOS_OTA_URL).
    pub ota_url: String,
    /// After a failed build, wait this long before the next.
    pub retry_secs: u64,
    pub dry_run: bool,
    /// Build now even if the last one failed a moment ago.
    pub force: bool,
    /// A new version is out: build it for the iPhones that have the last
    /// one, whoever else waits. Without it they only got newer ones when
    /// somebody signed up.
    pub release: bool,
}

/// What this Mac remembers between runs (`state.json` in the sync's home).
#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
pub struct Local {
    /// Registrations on `day` (days since 1970, UTC).
    #[serde(default)]
    pub day: u64,
    #[serde(default)]
    pub day_count: u32,
    #[serde(default)]
    pub build_failed_at: Option<u64>,
    #[serde(default)]
    pub build_fail_told: bool,
    #[serde(default)]
    pub key_told: bool,
    /// The last build this put up, and where it installs.
    #[serde(default)]
    pub uploaded: Option<Uploaded>,
    /// Signed-up iPhones a build left out of its profile: no more builds
    /// for them until `--force` (each build posts a notice to the group).
    #[serde(default)]
    pub left_out: BTreeSet<String>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
pub struct Uploaded {
    pub version: String,
    pub build: String,
    pub udids: BTreeSet<String>,
    /// Its notice is posted in the update group.
    pub announced: bool,
}

impl Local {
    fn today(&self, now: u64) -> u32 {
        if self.day == now / 86_400 {
            self.day_count
        } else {
            0
        }
    }
    fn count(&mut self, now: u64) {
        if self.day != now / 86_400 {
            self.day = now / 86_400;
            self.day_count = 0;
        }
        self.day_count += 1;
    }
}

/// A sign-up as the server lists it.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Pending {
    pub id: u64,
    pub udid: String,
    pub product: String,
    pub stage: String,
    #[serde(default)]
    pub requester: String,
}

/// The name Apple shows: neutral (the model and who asked, as 8
/// characters of their ACI), since everyone on the team sees it.
pub fn device_name(p: &Pending) -> String {
    let r: String = p.requester.chars().filter(char::is_ascii_alphanumeric).take(8).collect();
    format!("sigcord t-{r} {}", p.product).chars().take(50).collect()
}

/// The pull, with the build that's out (once its notice is posted; not on
/// a dry run, which changes nothing) so the sign-up pages can offer it. A server from before the open link ignores
/// `out`; one after it takes the build from it, so each sign-up's page
/// offers the build however it was told (docs/design/ios-signup.md).
pub fn pull_request(s: &Settings, local: &Local) -> Value {
    match local.uploaded.as_ref().filter(|u| u.announced && !s.dry_run) {
        Some(u) => json!({"op": "signup-pull", "out": {"version": u.version, "build": u.build, "url": format!("{}/index.html", s.ota_url)}}),
        None => json!({"op": "signup-pull"}),
    }
}

/// One run. Prints what it does; `local` is saved by the caller after.
pub async fn sync(w: &mut dyn World, s: &Settings, local: &mut Local, now: u64) -> Result<(), String> {
    let pull = w.ctl(pull_request(s, local)).await?;
    let mut list: Vec<Pending> = serde_json::from_value(pull.get("entries").cloned().unwrap_or(json!([]))).map_err(|e| format!("the server's list: {e}"))?;
    let counted = !pull.get("apple_used").is_none_or(Value::is_null);
    let renew = s.release && local.uploaded.as_ref().is_some_and(|u| !u.udids.is_empty());
    if list.is_empty() && counted && !renew {
        println!("{}", if s.release { "no iPhone has a build yet, and nobody waits for one" } else { "nothing waiting" });
        return Ok(());
    }

    // Apple: when anything's new, or the server has never had the count
    // (sign-ups stay closed until it has).
    let queued: Vec<usize> = (0..list.len()).filter(|&i| list[i].stage == "queued").collect();
    if !queued.is_empty() || !counted {
        let devices = match w.apple_devices().await {
            Ok(d) => {
                local.key_told = false;
                d
            }
            Err(e) => return Err(apple_failed(w, local, e, "listing the team's devices").await),
        };
        let mut used = devices.iphones;
        println!("Apple: {used} iPhones registered (stop at {})", s.stop);
        let mut results = Vec::new();
        let mut held = Vec::new();
        let mut stopped_by: Option<AppleError> = None;
        for &i in &queued {
            let p = list[i].clone();
            let short = short_udid(&p.udid);
            let (stage, note) = if devices.udids.contains(&p.udid) {
                println!("  {short} {}: already at Apple", p.product);
                ("known", String::new())
            } else if used >= s.stop {
                println!("  {short} {}: not registered, the stop is reached ({used} of {})", p.product, s.stop);
                held.push(json!({"id": p.id, "why": format!("Apple counts the stop or more (SG_IOS_DEVICE_STOP {}); nothing more is registered this membership year", s.stop)}));
                continue;
            } else if local.today(now) >= s.daily_cap {
                println!("  {short} {}: not registered, today's cap ({}) is reached", p.product, s.daily_cap);
                held.push(json!({"id": p.id, "why": format!("the Mac's cap of {} a day (SG_IOS_DAILY_CAP) is reached; it goes on tomorrow (UTC)", s.daily_cap)}));
                continue;
            } else if s.dry_run {
                println!("  {short} {}: would register as \"{}\"", p.product, device_name(&p));
                continue;
            } else {
                match w.apple_register(&p.udid, &device_name(&p)).await {
                    Ok(Registered::New) => {
                        used += 1;
                        local.count(now);
                        println!("  {short} {}: registered", p.product);
                        ("registered", String::new())
                    }
                    Ok(Registered::AlreadyThere) => {
                        println!("  {short} {}: Apple had it already", p.product);
                        ("known", String::new())
                    }
                    Err(AppleError::Refused(why)) => {
                        println!("  {short} {}: refused: {why}", p.product);
                        ("failed", why)
                    }
                    Err(e) => {
                        stopped_by = Some(e);
                        break;
                    }
                }
            };
            list[i].stage = stage.into();
            results.push(json!({"id": p.id, "stage": stage, "note": note}));
        }
        if s.dry_run {
            println!("dry run: nothing registered or reported");
        } else {
            w.ctl(json!({"op": "signup-report", "apple_used": used, "results": results, "held": held})).await?;
        }
        if let Some(e) = stopped_by {
            return Err(apple_failed(w, local, e, "registering").await);
        }
    }

    let ready: Vec<&Pending> = list.iter().filter(|p| p.stage == "registered" || p.stage == "known").collect();
    if ready.is_empty() && !renew {
        return Ok(());
    }
    if s.dry_run {
        if renew {
            println!("would build this version, upload it and post its notice in the update group");
        }
        println!("would build (if needed) and send the link to {} tester(s)", ready.len());
        return Ok(());
    }
    let page = format!("{}/index.html", s.ota_url);
    // The last build put up has them all: just tell (and post its notice
    // if that didn't happen).
    if let Some(up) = local.uploaded.clone().filter(|_| !renew) {
        if ready.iter().all(|p| up.udids.contains(&p.udid)) {
            let ids: Vec<u64> = ready.iter().map(|p| p.id).collect();
            release(w, &up, &page, &ids).await?;
            if let Some(u) = local.uploaded.as_mut() {
                u.announced = true;
            }
            return Ok(());
        }
    }
    let missing: Vec<&&Pending> = ready.iter().filter(|p| !local.uploaded.as_ref().is_some_and(|u| u.udids.contains(&p.udid))).collect();
    if !s.force && !renew && missing.iter().all(|p| local.left_out.contains(&p.udid)) {
        println!("{} signed-up iPhone(s) were left out of the last build; check them at Apple, then --force", missing.len());
        // Those in it still get their link.
        if let Some(up) = local.uploaded.clone() {
            let ids: Vec<u64> = ready.iter().filter(|p| up.udids.contains(&p.udid)).map(|p| p.id).collect();
            if !ids.is_empty() {
                release(w, &up, &page, &ids).await?;
            }
        }
        return Ok(());
    }
    if let Some(t) = local.build_failed_at {
        if now < t + s.retry_secs && !s.force && !renew {
            println!("the last build failed; trying again after {} min (or --force)", (t + s.retry_secs - now).div_ceil(60));
            return Ok(());
        }
    }
    println!("building{} for {} signed-up iPhone(s)...", if renew { " the new version, and" } else { "" }, ready.len());
    let ipa = match w.build().await {
        Ok(i) => i,
        Err(e) => {
            local.build_failed_at = Some(now);
            if !local.build_fail_told {
                local.build_fail_told = true;
                let _ = w.ctl(json!({"op": "signup-notify", "text": format!("the iOS build for {} signed-up iPhone(s) failed: {e}. It tries again in an hour; the log is on the Mac.", ready.len())})).await;
            }
            return Err(format!("the build failed: {e}"));
        }
    };
    local.build_failed_at = None;
    local.build_fail_told = false;
    let udids = w.profile_udids(&ipa).await?;
    println!("built {} ({}); its profile has {} device(s)", ipa.version, ipa.build, udids.len());
    w.upload(&ipa).await?;
    println!("uploaded the install page");
    let up = Uploaded { version: ipa.version.clone(), build: ipa.build.clone(), udids, announced: false };
    local.uploaded = Some(up.clone());
    let (inside, outside): (Vec<&Pending>, Vec<&Pending>) = ready.iter().partition(|p| up.udids.contains(&p.udid));
    local.left_out = outside.iter().map(|p| p.udid.clone()).collect();
    if !outside.is_empty() {
        let list: Vec<String> = outside.iter().map(|p| format!("{} {}", p.product, short_udid(&p.udid))).collect();
        println!("! not in its profile: {}", list.join(", "));
        let _ = w
            .ctl(json!({"op": "signup-notify", "text": format!("build {} leaves out {} signed-up iPhone(s) ({}): automatic signing didn't add them to the profile. Check them under Devices at Apple, then run ./dev ios-adhoc sync --force.", ipa.build, outside.len(), list.join(", "))}))
            .await;
    }
    let ids: Vec<u64> = inside.iter().map(|p| p.id).collect();
    release(w, &up, &page, &ids).await?;
    if let Some(u) = local.uploaded.as_mut() {
        u.announced = true;
    }
    Ok(())
}

async fn release(w: &mut dyn World, up: &Uploaded, page: &str, ids: &[u64]) -> Result<(), String> {
    let v = w
        .ctl(json!({"op": "signup-release", "version": up.version, "build": up.build, "url": page, "ids": ids, "announce": !up.announced}))
        .await?;
    let n = |k: &str| v.get(k).and_then(Value::as_array).map_or(0, Vec::len);
    // `told`: the sign-ups whose page now offers it (or, for ones from the
    // bot's personal links, who got the link over Signal).
    println!(
        "{}{} sign-up(s) now have the install link{}",
        if up.announced { "" } else { "posted the update notice; " },
        n("told"),
        if n("unsent") > 0 { format!("; {} couldn't be reached (next time)", n("unsent")) } else { String::new() }
    );
    Ok(())
}

/// Apple said no, or isn't there: the error to return, and the developer
/// told once if it's the key.
async fn apple_failed(w: &mut dyn World, local: &mut Local, e: AppleError, doing: &str) -> String {
    if matches!(e, AppleError::Key(_)) && !local.key_told {
        local.key_told = true;
        let _ = w.ctl(json!({"op": "signup-notify", "text": format!("App Store Connect refused the key while {doing} ({e}). It needs to be a team key with the Admin role.")})).await;
    }
    format!("App Store Connect, {doing}: {e}")
}

// --- running it -------------------------------------------------------------------

fn env(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.trim().is_empty())
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/".into()))
}

/// `~/x` on this Mac.
fn local_path(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => home().join(rest),
        None => PathBuf::from(p),
    }
}

fn load_local(path: &Path) -> Result<Local, String> {
    match std::fs::read(path) {
        Ok(b) => serde_json::from_slice(&b).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Local::default()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn save_local(path: &Path, l: &Local) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let tmp = path.with_extension("json.tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    f.write_all(&serde_json::to_vec_pretty(l).map_err(std::io::Error::other)?)?;
    f.sync_all()?;
    std::fs::rename(&tmp, path)
}

/// `guild-admind ios-sync check`: the key against Apple, read-only (one
/// GET of the team's iOS devices); prints counts, never UDIDs or the key.
async fn check() -> i32 {
    let (Some(k), Some(id), Some(iss)) = (env("SG_IOS_ASC_KEY"), env("SG_IOS_ASC_KEY_ID"), env("SG_IOS_ASC_ISSUER")) else {
        eprintln!("✗ ios-sync check: set SG_IOS_ASC_KEY, SG_IOS_ASC_KEY_ID and SG_IOS_ASC_ISSUER (.dev.local)");
        return 2;
    };
    let api = env("SG_IOS_ASC_API").unwrap_or_else(|| asc::API.into());
    let pem = match std::fs::read_to_string(local_path(&k)) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("✗ ios-sync check: SG_IOS_ASC_KEY: {e}");
            return 2;
        }
    };
    let a = match asc::Asc::new(&api, &pem, &id, &iss) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("✗ ios-sync check: {e}");
            return 2;
        }
    };
    drop(pem);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    match a.devices(now).await {
        Ok(d) => {
            println!("✓ App Store Connect: the key works; {} iOS device(s), {} counting toward the year's 100 iPhones", d.udids.len(), d.iphones);
            0
        }
        Err(e) => {
            eprintln!("✗ App Store Connect: {e}");
            1
        }
    }
}

/// `guild-admind ios-sync [--dry-run] [--force] [--release]`, or `ios-sync
/// check`; its settings from the environment (scripts/ios-adhoc.sh passes .dev.local's).
/// Exit 0 when done (or nothing to do), 1 when something failed, 2 for a
/// usage or settings problem, 3 when another sync is running.
pub async fn cli(args: &[String]) -> i32 {
    if args.first().map(String::as_str) == Some("check") && args.len() == 1 {
        return check().await;
    }
    let (mut dry_run, mut force, mut release) = (false, false, false);
    for a in args {
        match a.as_str() {
            "--dry-run" => dry_run = true,
            "--force" => force = true,
            "--release" => release = true,
            _ => {
                eprintln!("usage: guild-admind ios-sync [--dry-run] [--force] [--release] | ios-sync check");
                return 2;
            }
        }
    }
    let world = match real::Real::from_env() {
        Ok(w) => w,
        Err(e) => {
            eprintln!("✗ ios-sync: {e}");
            return 2;
        }
    };
    let n = |k: &str, d: u32| env(k).and_then(|v| v.parse().ok()).unwrap_or(d);
    let s = Settings {
        stop: n("SG_IOS_DEVICE_STOP", 95).min(100),
        daily_cap: n("SG_IOS_DAILY_CAP", 5),
        ota_url: env("SG_IOS_OTA_URL").unwrap_or_default().trim_end_matches('/').to_string(),
        retry_secs: 3600,
        dry_run,
        force,
        release,
    };
    if !crate::devbot::signup::https_url(&s.ota_url) {
        eprintln!("✗ ios-sync: SG_IOS_OTA_URL: the install page's https address (.dev.local)");
        return 2;
    }
    let dir = env("SG_IOS_SYNC_HOME").map(|p| local_path(&p)).unwrap_or_else(|| home().join(".config/sigcord/ios-sync"));
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        if let Err(e) = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).and_then(|_| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))) {
            eprintln!("✗ ios-sync: {}: {e}", dir.display());
            return 2;
        }
    }
    // One at a time: launchd's and a hand-run one.
    let lock = match std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("lock")) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("✗ ios-sync: {e}");
            return 2;
        }
    };
    // A release waits its turn: launchd's run is mostly seconds long.
    let busy = if s.release { lock.lock().is_err() } else { lock.try_lock().is_err() };
    if busy {
        println!("another ios-sync is running; not starting a second");
        return 3;
    }
    let path = dir.join("state.json");
    let mut local = match load_local(&path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("✗ ios-sync: {e}");
            return 2;
        }
    };
    let mut w = world;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let r = sync(&mut w, &s, &mut local, now).await;
    if !dry_run {
        if let Err(e) = save_local(&path, &local) {
            eprintln!("✗ ios-sync: couldn't save {}: {e}", path.display());
        }
    }
    match r {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("✗ ios-sync: {e}");
            1
        }
    }
}
