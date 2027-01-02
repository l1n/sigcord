//! The bridge says which channels it carries, in its own entry of the
//! server's manifest (`guild_core::manifest::Bridge::channels`): our apps
//! put Discord's mark on those (see DESIGN.md, Bridges).

use super::*;
use std::collections::BTreeSet;

impl Bridge {
    /// After a guild's channels changed, and at the start: one edit, or none
    /// when the manifest says it already. A mark isn't worth failing what
    /// Fletcher asked for, so what goes wrong is only logged; the next
    /// change, or the next start, says it again.
    pub(super) async fn say_channels(&self, server: &ServerId) {
        let channels: BTreeSet<ChannelId> =
            self.state().guilds.values().filter(|g| &g.server == server).flat_map(|g| g.channels.values()).filter(|c| !c.off).map(|c| c.id.clone()).collect();
        match self.client.bridge_channels(server, channels).await {
            Ok(true) => tracing::info!("bridge: said which channels are bridged in {}", server.0),
            Ok(false) => {}
            Err(e) => tracing::warn!("bridge: couldn't say which channels are bridged in {}: {e}", server.0),
        }
    }

    /// [`Self::say_channels`] for every server it's in: those bridged by a
    /// version from before it said. And which emoji are other servers'.
    pub(super) async fn say_all_channels(&self) {
        let servers: BTreeSet<ServerId> = self.state().guilds.values().map(|g| g.server.clone()).collect();
        for s in servers.iter().filter(|s| self.client.manifest(s).is_some()) {
            self.say_channels(s).await;
            self.say_guests(s).await;
        }
    }
}
