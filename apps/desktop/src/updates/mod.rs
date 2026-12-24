//! Mac updates through the same Signal group as Android's (DESIGN.md,
//! "Mac updates through the same group"). The publisher posts a zip of
//! sigcord.app from their own Signal app, with the lines
//!
//! ```text
//! sigcord update mac 0.1.1 (20261216.0900)
//! sig=<base64 Ed25519 signature of the zip's bytes>
//! ```
//!
//! (`apps/desktop/publish-update.sh` prints them; it never sends
//! anything). With a linked account, running from sigcord.app, core's
//! watcher (guild_core::updates, the same as the phone's) joins the group
//! through its link, keeps it quiet and out of every list, and downloads
//! the best offer: a post from a publisher naming a newer build, with a
//! zip. Here, its zip must be signed by the key baked into this build
//! (`update-key.pub`), unpack safely, and be our app at the version named.
//! Then "Restart to update" swaps the bundle and opens the new one; with
//! "Install updates automatically" on, it also installs as the app quits,
//! or restarts into it by itself when nobody's using it (`auto.rs`), and
//! the new build's first minute decides whether it stays (`guard.rs`).
//!
//! The group and publishers are Android's (`mobile/app/assets/update.json`,
//! baked in too). Empty, or with no update key, it's all off and invisible.
//!
//! Linux and Windows update the same way, from their own posts
//! (`sigcord update linux …`, `sigcord update windows …`): a zip of the
//! app's folder, signed with the same key, checked and swapped in by the
//! same code, the folder standing for the bundle (`folder.rs`), and a
//! helper of ours standing for the Mac's `open` (`relaunch.rs`).

pub mod auto;
pub mod banner;
pub mod bundle;
#[cfg(feature = "screenshot")]
pub mod demo;
pub mod folder;
pub mod guard;
pub mod idle;
pub mod key;
pub mod listing;
#[cfg(test)]
pub mod pack;
pub mod relaunch;
pub mod settings;
pub mod unzip;

use guild_core::desktop_os::DesktopOs;
use guild_core::updates::{self as shared, OfferView, Phase, Platform, Timing, Watch};
use guild_core::Client;
use std::path::{Path, PathBuf};

pub use auto::Saving;
pub use banner::{place_window, put_back, start, Banner};
pub use guild_core::updates::{Build, Config};

const EMBEDDED_CONFIG: &str = include_str!("../../../../mobile/app/assets/update.json");

/// The update group and publishers baked into this build: Android's file,
/// read by core as the phone reads it.
pub fn embedded_config() -> Config {
    Config::parse(EMBEDDED_CONFIG)
}

/// This build's platform: the posts it reads.
pub fn platform() -> Platform {
    Platform::desktop(DesktopOs::current())
}

/// An update downloaded, verified, unpacked and checked: one click from
/// being installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ready {
    pub name: String,
    pub build: Build,
    pub build_text: String,
    /// The unpacked app (a .app bundle, or Linux's and Windows' folder).
    pub staged: PathBuf,
    /// The verified zip, to show in Finder (or Files, or Explorer) when we
    /// can't install it.
    pub zip: PathBuf,
    /// The folder the running app is in can't be written (or macOS runs
    /// a translocated copy of it).
    pub blocked: Option<PathBuf>,
}

/// The running app, as an update sees it.
#[derive(Clone, Debug)]
pub struct Installed {
    /// sigcord.app, or Linux's and Windows' folder.
    pub bundle: PathBuf,
    pub info: bundle::BundleInfo,
}

impl Installed {
    pub fn running() -> Option<Installed> {
        if !cfg!(target_os = "macos") {
            let dir = folder::running()?;
            return match folder::read_info(&dir) {
                Ok(info) => Some(Installed { bundle: dir, info }),
                Err(e) => {
                    tracing::warn!("updates: {}: {e}", dir.display());
                    None
                }
            };
        }
        let bundle = bundle::running_bundle()?;
        match bundle::read_info(&bundle) {
            Ok(info) => Some(Installed { bundle, info }),
            Err(e) => {
                tracing::warn!("updates: {}: {e}", bundle.display());
                None
            }
        }
    }
}

/// Open the app again once this one has quit (linking again). An error to
/// show if it can't be done.
pub fn reopen() -> Result<(), String> {
    let by_hand = |why: &str| {
        tracing::warn!("couldn't reopen: {why}");
        "Quit sigcord and open it again to link.".to_string()
    };
    let me = Installed::running().ok_or_else(|| by_hand("not running from an installed app"))?;
    bundle::relaunch_after_exit(&me.bundle, &["-n"]).map_err(|e| by_hand(&e.to_string()))
}

/// Where downloads and unpacked updates go.
pub fn cache_dir() -> PathBuf {
    if !cfg!(target_os = "macos") {
        return crate::places::cache_root().join("updates");
    }
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Library/Caches/signal-guilds/updates")
}

/// Gets each offer core's watcher downloads ready (guild_core::updates
/// joins and watches the group, chooses the offer, downloads it, and
/// tries again after a stall or failure): the checks below, then to the
/// banner. One the checks refuse is never offered again this run; core
/// offers the next best instead.
pub struct Watcher {
    pub client: Client,
    pub cfg: Config,
    pub key: ed25519_dalek::VerifyingKey,
    pub me: Installed,
    pub cache: PathBuf,
}

impl Watcher {
    /// Until the app quits: each offer made ready goes to `tx`.
    pub async fn run(self, tx: tokio::sync::mpsc::UnboundedSender<Ready>) {
        let (cache, installed) = (self.cache.clone(), self.me.info.build);
        let _ = tokio::task::spawn_blocking(move || clean_cache(&cache, installed)).await;
        let watch = Watch { config: self.cfg.clone(), platform: platform(), installed, dir: Some(self.cache.clone()), fetch: true };
        let w = shared::Watcher::start(&self.client, watch, Timing::default());
        let mut rx = w.subscribe();
        // The download last checked: checked once, unless it's downloaded again.
        let mut checked: Option<String> = None;
        loop {
            let v = rx.borrow_and_update().clone();
            if v.phase != Phase::Downloaded {
                checked = None;
            }
            if let (Phase::Downloaded, Some(o), Some(path)) = (v.phase, v.offer, v.path) {
                if checked.as_deref() != Some(o.key.as_str()) {
                    checked = Some(o.key.clone());
                    match self.check(&o, PathBuf::from(path)).await {
                        Ok(r) => {
                            tracing::info!("updates: sigcord {} ({}) is ready", r.name, r.build);
                            if tx.send(r).is_err() {
                                return;
                            }
                        }
                        Err(Prep::Later(e)) => w.later(&o.key, &e),
                        Err(Prep::Bad(e)) => w.refuse(&o.key, &e),
                    }
                }
            }
            if rx.changed().await.is_err() {
                return;
            }
        }
    }

    async fn check(&self, o: &OfferView, zip_path: PathBuf) -> Result<Ready, Prep> {
        let (key, me, cache, o) = (self.key, self.me.clone(), self.cache.clone(), o.clone());
        tokio::task::spawn_blocking(move || {
            let bytes = std::fs::read(&zip_path).map_err(|e| Prep::Later(format!("{}: {e}", zip_path.display())))?;
            let r = prepare_bytes(&bytes, &o, &key, &me, &cache, &zip_path);
            if matches!(r, Err(Prep::Bad(_))) {
                let _ = std::fs::remove_file(&zip_path);
            }
            r
        })
        .await
        .map_err(|e| Prep::Later(e.to_string()))?
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Prep {
    /// Try again later (no network, say).
    Later(String),
    /// This post will never do.
    Bad(String),
}

/// The checks, in order: the signature over the exact bytes, then a safe
/// unpack into a new folder, then the app inside (the Mac's bundle, or
/// Linux's or Windows' folder, by the offer's platform). Only verified
/// bytes are kept.
pub fn prepare_bytes(bytes: &[u8], o: &OfferView, key: &ed25519_dalek::VerifyingKey, me: &Installed, cache: &Path, zip_path: &Path) -> Result<Ready, Prep> {
    let bad = |e: String| Prep::Bad(e);
    let sig = o.sig.as_deref().and_then(key::decode_sig).ok_or_else(|| bad("the post has no signature".into()))?;
    key::verify(key, bytes, &sig).map_err(bad)?;
    std::fs::create_dir_all(cache).map_err(|e| Prep::Later(format!("{}: {e}", cache.display())))?;
    if std::fs::read(zip_path).ok().as_deref() != Some(bytes) {
        let part = zip_path.with_extension("part");
        std::fs::write(&part, bytes).and_then(|_| std::fs::rename(&part, zip_path)).map_err(|e| Prep::Later(format!("{}: {e}", zip_path.display())))?;
    }
    let dest = cache.join(format!("staged-{}-{}", o.build, o.sent_at));
    let _ = std::fs::remove_dir_all(&dest);
    let unpacked = match o.platform {
        Platform::Mac => unzip::extract(bytes, &dest).and_then(|app| {
            bundle::unquarantine(zip_path, &app)?;
            bundle::check(&app, &me.info, &o.name, &o.build)?;
            Ok(app)
        }),
        p => unzip::extract_folder(bytes, &dest).and_then(|app| {
            folder::check(&app, &me.info, &o.name, &o.build, p)?;
            Ok(app)
        }),
    };
    let staged = match unpacked {
        Ok(app) => app,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&dest);
            return Err(bad(e));
        }
    };
    let dir = me.bundle.parent().map(Path::to_path_buf).unwrap_or_default();
    let translocated = o.platform == Platform::Mac && bundle::translocated(&me.bundle);
    let blocked = (translocated || !bundle::writable(&dir)).then_some(dir);
    Ok(Ready { name: o.name.clone(), build: o.build, build_text: o.build_text.clone(), staged, zip: zip_path.to_path_buf(), blocked })
}

/// Every unpacked folder (each run unpacks again; an old one may be half
/// done), and as core clears them, downloads of builds we've reached and
/// anything half written.
pub fn clean_cache(cache: &Path, installed: Build) {
    let Ok(rd) = std::fs::read_dir(cache) else { return };
    for e in rd.flatten() {
        if e.file_name().to_string_lossy().starts_with("staged-") {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
    shared::clean(cache, platform(), installed);
}

#[cfg(test)]
mod tests;
