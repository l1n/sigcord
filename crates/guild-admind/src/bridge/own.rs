//! The servers the bridge's account owns, for `guild-admind ctl` (the dev
//! bot's socket, devbot/mod.rs): `own-servers` lists them, and
//! `delete-own-server` deletes one the bridge made that nothing bridges
//! into any more (see DESIGN.md, Deleting a server).
//!
//! Only one the bridge made itself: a server it was let into (attached)
//! is its admins', even if they handed it the ownership. A guild record
//! that isn't attached is only ever made with its server (`mirror_own`),
//! so that's the proof; a server with no record at all might be anyone's.
//!
//! Ours too: one made under the account's PNI, while the bridge took that
//! for itself, if nobody but us could ever have used it (see DESIGN.md,
//! Deleting a server, Made under our PNI).

use super::*;
use guild_core::manifest::Manifest;

/// How long a socket request waits for Fletcher's request in progress.
const TURN_WAIT: Duration = Duration::from_secs(60);

impl Bridge {
    /// Requests change what the bridge remembers, so the socket's take
    /// their turn with Fletcher's; it doesn't wait out a long one.
    async fn socket_turn(&self) -> Result<tokio::sync::MutexGuard<'_, ()>, String> {
        tokio::time::timeout(TURN_WAIT, self.turn.lock()).await.map_err(|_| "the bridge is busy with one of Fletcher's requests; try again".to_string())
    }

    /// `own-servers`: each server the bridge's account owns, with what
    /// `delete-own-server` would say to it.
    pub async fn own_servers(&self) -> Result<Value, String> {
        let _turn = self.socket_turn().await?;
        let pni = self.client.own_pni().await;
        let st = self.state();
        let me = self.client.me();
        let mut sids: Vec<ServerId> = self.client.servers().into_iter().map(|v| ServerId(v.id)).collect();
        // One made under our PNI doesn't name us, so isn't in that list.
        let under_pni: Vec<ServerId> = pni.as_ref().map(|p| self.client.servers_owned_by(p)).unwrap_or_default();
        sids.extend(under_pni.into_iter().filter(|s| !sids.contains(s)).collect::<Vec<_>>());
        let list: Vec<Value> = sids
            .into_iter()
            .filter_map(|sid| {
                let m = self.client.manifest(&sid).filter(|m| m.owner == me || Some(&m.owner) == pni.as_ref())?;
                let guilds: Vec<&GuildState> = st.guilds.values().filter(|g| g.server == sid).collect();
                Some(json!({
                    "server": sid.0,
                    "name": m.name,
                    "members": others(&m, &me, pni.as_ref()),
                    "pni": m.owner != me,
                    "channels": m.channels.len(),
                    "guilds": st.guilds.iter().filter(|(_, g)| g.server == sid).map(|(k, _)| id_str(*k)).collect::<Vec<_>>(),
                    "made": made(&guilds),
                    "live": guilds.iter().flat_map(|g| g.channels.values()).filter(|c| !c.off).count(),
                    "refusal": refusal(&self.client, &st, &sid, &m, &me, pni.as_ref(), false),
                }))
            })
            .collect();
        Ok(json!({"servers": list}))
    }

    /// `delete-own-server`: refused unless the bridge's account owns it,
    /// made it, bridges nothing into it and (without `force`) is alone in
    /// it. Then deleted, and its guild records go, so mirroring that guild
    /// again makes a new server. One deleted but not yet emptied (Signal
    /// was unreachable, say) is tried again. One made under our PNI is
    /// deleted without a word to anyone, so never with anyone in it.
    pub async fn delete_own_server(&self, server: &str, force: bool) -> Result<Value, String> {
        let _turn = self.socket_turn().await?;
        let sid = ServerId(server.to_string());
        let me = self.client.me();
        let pni = self.client.own_pni().await;
        let (name, owner) = match self.client.manifest(&sid) {
            Some(m) => {
                if let Some(why) = refusal(&self.client, &self.state(), &sid, &m, &me, pni.as_ref(), force) {
                    return Err(why);
                }
                (m.name.clone(), m.owner.clone())
            }
            None => match self.client.deleted_server(&sid) {
                Some(d) if (d.owner == me || Some(&d.owner) == pni.as_ref()) && d.finishing.is_some() => (d.name, d.owner),
                Some(d) => return Err(format!("{} is deleted already.", d.name)),
                None => return Err("The bridge's account isn't in a server with that id.".into()),
            },
        };
        let finished = if owner == me { self.client.delete_server(&sid).await } else { self.client.delete_pni_server(&sid).await };
        let finished = finished.map_err(e2s)?;
        let mut st = self.state();
        let forgot: Vec<u64> = st.guilds.iter().filter(|(_, g)| g.server == sid).map(|(k, _)| *k).collect();
        if !forgot.is_empty() || st.left.values().any(|g| g.server == sid) {
            st.guilds.retain(|_, g| g.server != sid);
            st.left.retain(|_, g| g.server != sid);
            self.save(st)?;
        }
        self.with_links(|all| all.retain(|_, g| g.server.as_ref() != Some(&sid)))?;
        {
            let mut ok = self.attach_ok.lock().unwrap();
            let before = ok.len();
            ok.retain(|_, s| s != &sid);
            if ok.len() != before {
                self.store.save_attach_ok(&ok)?;
            }
        }
        tracing::info!("deleted {}, finished: {finished}", sid.0);
        Ok(json!({"deleted": sid.0, "name": name, "finished": finished, "forgot": forgot.iter().map(|k| id_str(*k)).collect::<Vec<_>>()}))
    }
}

/// Members other than the bridge's account (by its ACI or its PNI).
fn others(m: &Manifest, me: &Aci, pni: Option<&Aci>) -> usize {
    m.members.keys().filter(|a| *a != me && Some(*a) != pni).count()
}

/// Made by the bridge: it has the server's guild records, none attached.
fn made(guilds: &[&GuildState]) -> bool {
    !guilds.is_empty() && guilds.iter().all(|g| !g.attached && g.channels.values().all(|c| !c.attached))
}

/// Why `delete-own-server` won't delete it, or None. `pni`: the
/// account's, if the backend says.
fn refusal(client: &Client, st: &State, sid: &ServerId, m: &Manifest, me: &Aci, pni: Option<&Aci>, force: bool) -> Option<String> {
    let name = &m.name;
    let under_pni = pni.filter(|p| *p == &m.owner);
    if &m.owner != me && under_pni.is_none() {
        return Some(format!("The bridge's account doesn't own {name}."));
    }
    let guilds: Vec<(&u64, &GuildState)> = st.guilds.iter().filter(|(_, g)| &g.server == sid).collect();
    if guilds.is_empty() {
        return Some(format!("The bridge has no record of making {name}: its owner can delete it in sigcord."));
    }
    if !made(&guilds.iter().map(|(_, g)| *g).collect::<Vec<_>>()) {
        return Some(format!("{name} was there before the bridge (it was attached to it): only its people delete it."));
    }
    if let Some((k, g)) = guilds.iter().find(|(_, g)| g.channels.values().any(|c| !c.off)) {
        let n = g.channels.values().filter(|c| !c.off).count();
        return Some(format!("Discord server {} still bridges {n} channel{} into {name}: stop bridging it first.", id_str(**k), if n == 1 { "" } else { "s" }));
    }
    // Nobody can be told it's deleted: so nobody else in it, even with
    // force, and core judges that.
    if let Some(pni) = under_pni {
        return client.pni_server_refusal(sid, pni);
    }
    let n = others(m, me, None);
    if n > 0 && !force {
        return Some(format!("{name} has {n} other member{}: add \"force\": true to delete it anyway.", if n == 1 { "" } else { "s" }));
    }
    None
}

#[async_trait::async_trait]
impl crate::devbot::Own for Bridge {
    async fn own_servers(&self) -> Result<Value, String> {
        Bridge::own_servers(self).await
    }
    async fn delete_own_server(&self, server: &str, force: bool) -> Result<Value, String> {
        Bridge::delete_own_server(self, server, force).await
    }
}
