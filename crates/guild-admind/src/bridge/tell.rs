//! Telling members' apps that a channel's copy is there, until they have it
//! (see docs/design/bridges.md, Copied history). An app asks for it once it's
//! told. If the answer gets lost, it doesn't ask again by itself for a while,
//! and in an empty channel perhaps never: so it's told again.

use super::{e2s, Bridge};
use guild_core::ids::{GroupId, ServerId};
use guild_core::now_ms;
use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::time::Duration;

/// How often we look.
const LOOK: Duration = if cfg!(test) { Duration::from_millis(50) } else { Duration::from_secs(60) };
/// A channel is told of no more often than this, as an app asks: and an
/// answer that's still on its way then is given up
/// (guild-signalcli's `uploads/room.rs`).
const AGAIN: u64 = if cfg!(test) { 2_000 } else { 600_000 };

/// With no room on Signal's servers for longer than this, we don't say it.
const FULL: Duration = Duration::from_secs(60);

impl Bridge {
    /// Say that these channels' copies are there.
    pub(super) async fn tell(&self, server: &ServerId, groups: Vec<GroupId>) -> Result<(), String> {
        self.client.announce_history(server, groups.clone()).await.map_err(e2s)?;
        let mut st = self.state();
        for c in st.guilds.values_mut().flat_map(|g| g.channels.values_mut()).filter(|c| groups.contains(&c.group)) {
            (c.told, c.told_at) = (false, now_ms());
        }
        self.told.lock().unwrap().extend(groups);
        self.save(st)
    }

    /// Say so again of those whose answers were lost; and of those from
    /// before we looked after that, or that we said so of shortly before we
    /// stopped: some of theirs may have been.
    pub(super) async fn tell_again(&self) {
        let mut said = None;
        for n in 1u64.. {
            tokio::time::sleep(LOOK).await;
            // How it goes, for the log: every ten minutes, if it does.
            if let Some(now) = self.uploads.as_ref().and_then(|u| u.room().so_far()).filter(|now| n % 10 == 0 && said.as_ref() != Some(now)) {
                tracing::info!("bridge: {now}");
                said = Some(now);
            }
            let _turn = self.turn.lock().await;
            if let Err(e) = self.look().await {
                tracing::warn!("bridge: couldn't say again that a copy is there: {e}");
            }
        }
    }

    /// Before we stop: what Fletcher asked for is done and answered, for
    /// `limit` at most. It doesn't ask for a post twice.
    pub async fn finish(&self, limit: Duration) {
        let done = async {
            while self.asked.load(Ordering::Relaxed) > 0 {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        if tokio::time::timeout(limit, done).await.is_err() {
            tracing::warn!("bridge: stopping with {} of Fletcher's requests unanswered", self.asked.load(Ordering::Relaxed));
        }
        // For the answers to get out.
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    async fn look(&self) -> Result<(), String> {
        let lost = self.client.history_lost();
        let now = now_ms();
        let before = self.state();
        let mut st = before.clone();
        let mut again: BTreeMap<ServerId, Vec<GroupId>> = BTreeMap::new();
        {
            let mut told = self.told.lock().unwrap();
            told.retain(|g| !lost.contains(g));
            for gs in st.guilds.values_mut() {
                for c in gs.channels.values_mut().filter(|c| c.copied > 0 && !c.copying && !c.off) {
                    c.told &= !lost.contains(&c.group);
                    if c.told || now < c.told_at.saturating_add(AGAIN) {
                        continue;
                    }
                    if told.contains(&c.group) {
                        c.told = true;
                    } else {
                        again.entry(gs.server.clone()).or_default().push(c.group);
                    }
                }
            }
        }
        if st != before {
            self.save(st)?;
        }
        // Nor while Signal has no room for the answers, which can be hours.
        let full = self.uploads.as_ref().is_some_and(|u| u.room().full_for() > FULL);
        again.retain(|server, _| !full && self.client.manifest(server).is_some());
        for (server, groups) in again {
            tracing::info!("bridge: saying again that {} channels' copies are there", groups.len());
            self.tell(&server, groups).await?;
        }
        Ok(())
    }
}
