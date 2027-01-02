//! The update demo: the desktop's updater tried for real with no real
//! account, as Android's on the emulator (guild-ffi's `update_demo.rs`). A
//! demo tool, in `screenshot` builds only: published builds have none of
//! it. `./dev linux update` and `./dev windows update`
//! (`scripts/desktop-update-test.sh`) drive it.
//!
//! With `SIGCORD_UPDATE_DEMO=DIR` and `--demo`, the demo's world gets an
//! update group we're already in, its publisher "sigcord bot", and the
//! publisher's posts: each `DIR/posts/NAME.txt`, in name order, with
//! `NAME.zip` beside it as the file if there is one. The updater watches
//! that group and trusts `DIR/key.pub` (one base64 line, as
//! `update-key.pub`) in place of the build's key. Everything else is the
//! real path: the app's folder and its manifest, the cache, the checks,
//! the swap, the relaunch and the first minute.
//!
//! - `DIR/away`, if there: nobody's at the computer (the idle time reads
//!   as ten minutes), so a ready update restarts the app by itself at once
//!   rather than after ten minutes of Xvfb's stillness.
//! - `DIR/crash`, a build: a start of that build stops dead (exits, no
//!   clean quit) once its first-minute record counts it, standing for a
//!   build that crashes on its first start.
//!
//! Not translated: the demo's own group, and what's wrong with it.

use super::{guard, key, Config, Installed};
use guild_core::backend::{Backend as _, GroupChange, OutgoingMessage};
use guild_core::Client;
use std::path::PathBuf;
use std::sync::OnceLock;

/// The demo update group's config and the key it trusts.
struct Demo {
    config: Config,
    key: ed25519_dalek::VerifyingKey,
    away: bool,
}

static DEMO: OnceLock<Demo> = OnceLock::new();

fn dir() -> Option<PathBuf> {
    std::env::var_os("SIGCORD_UPDATE_DEMO").map(PathBuf::from).filter(|d| d.is_dir())
}

/// On the demo, before its window: the update group and its posts, and the
/// first-minute record acted on, as a real account's start does.
pub fn setup(rt: &tokio::runtime::Runtime, network: &guild_core::mock::MockNetwork, you: &Client) {
    let Some(dir) = dir() else { return };
    let key = match std::fs::read_to_string(dir.join("key.pub")).map_err(|e| e.to_string()).and_then(|t| key::public_key(&t)) {
        Ok(Some(k)) => k,
        other => {
            tracing::warn!("updates: the update demo's key.pub: {other:?}; no update demo");
            return;
        }
    };
    // As a real account's start: before anything that could crash.
    guard::start();
    if let (Some(me), Some(crash)) = (Installed::running(), std::fs::read_to_string(dir.join("crash")).ok().and_then(|s| super::Build::parse(s.trim()))) {
        if me.info.build == crash {
            // Gone at once, no clean quit: all a crash is to the first
            // minute's check (and no crash dialog under Wine).
            tracing::warn!("updates: the update demo stops build {crash} dead, as a crash on its first start");
            std::process::exit(70);
        }
    }
    let made = rt.block_on(async {
        let publisher = network.account("sigcord bot");
        // We're in already, as after the publisher let us in; the
        // watcher's join by link then answers from what's stored.
        let g = publisher.create_group("sigcord updates", "", &[you.me()]).await?.id;
        publisher.update_group(&g, GroupChange { invite_link: Some(true), ..Default::default() }).await?;
        let link = network.group(&g).and_then(|i| i.invite_link).map(|l| l.url).ok_or_else(|| anyhow::anyhow!("the update group has no link"))?;
        let mut posts: Vec<PathBuf> = std::fs::read_dir(dir.join("posts")).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "txt")).collect()).unwrap_or_default();
        posts.sort();
        for p in &posts {
            let body = std::fs::read_to_string(p)?;
            let zip = p.with_extension("zip");
            let attachments = if zip.is_file() { vec![zip.to_string_lossy().into_owned()] } else { vec![] };
            publisher.send(&g, OutgoingMessage { body, attachments, ..Default::default() }).await?;
        }
        tracing::info!("updates: the update demo posted {} in its update group", posts.len());
        anyhow::Ok(Config { link, publishers: [publisher.me().0.to_lowercase()].into() })
    });
    match made {
        Ok(config) => {
            let _ = DEMO.set(Demo { config, key, away: dir.join("away").exists() });
        }
        Err(e) => tracing::warn!("updates: the update demo's group: {e:#}"),
    }
}

/// The update demo is on: the demo updates as a linked account would.
pub fn active() -> bool {
    DEMO.get().is_some()
}

/// Its config and key, in place of the build's.
pub fn get() -> Option<(Config, ed25519_dalek::VerifyingKey)> {
    DEMO.get().map(|d| (d.config.clone(), d.key))
}

/// Nobody's at the computer (`DIR/away`).
pub fn away() -> bool {
    DEMO.get().is_some_and(|d| d.away)
}
