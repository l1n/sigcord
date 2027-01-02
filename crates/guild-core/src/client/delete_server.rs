//! Deleting a server we own (see DESIGN.md, Deleting a server). Signal
//! can't delete a group, so: the deletion goes to the control group
//! first, and members' sigcord forgets the server; then everyone else is
//! taken out of each of its groups and the links turned off, and we leave
//! them. Every step is planned from the groups as they are now, so it can
//! run again at any point: a deletion the app closed in the middle of
//! carries on at the next start, and every minute after while it can't
//! finish.

use super::*;
use crate::delete_server;
use std::time::Instant;

/// Rounds of taking people out in one go: someone let in meanwhile (by
/// another admin, or asking before the link went off) goes in the next.
const ROUNDS: usize = 5;

/// How long after an unfinished try before trying again by itself.
const RETRY: Duration = Duration::from_secs(60);

/// The deletions under way here: whether to go round again (someone new
/// turned up in a group while one ran), and when each was last tried.
#[derive(Default)]
pub(crate) struct Deleting {
    running: HashMap<ServerId, bool>,
    tried: HashMap<ServerId, Instant>,
}

impl Client {
    /// Delete a server we own, as Discord's Delete Server does (the
    /// owner's alone). It's gone from here at once, and from members'
    /// sigcord when the deletion reaches them; then its Signal groups are
    /// emptied and left. True when that's all done; false when some of
    /// it couldn't be yet (Signal unreachable, say; a notice says so):
    /// the server is still deleted, and the rest carries on by itself.
    /// Asked again for a server we deleted here and haven't finished,
    /// it tries the rest again now.
    pub async fn delete_server(&self, server: &ServerId) -> CResult<bool> {
        // Not translated: only bots have another.
        self.require_admin_backend("deleting a server")?;
        if self.deleted_server(server).is_some_and(|d| d.finishing.is_some()) {
            return self.finish_deleting(server, true).await;
        }
        let owner = self.inner.engine.lock().unwrap().manifest(server).map(|m| m.owner.clone()).ok_or(ClientError::NoServer)?;
        if owner != self.me() {
            return Err(Rejection::OwnerOnly.into());
        }
        let ch = self.inner.engine.lock().unwrap().begin_deleting(server)?;
        self.emit(ch);
        // On disk before anything goes out: from here, a restart carries on.
        self.save_now();
        self.finish_deleting(server, true).await
    }

    /// Our own PNI, if the backend can say (see DESIGN.md, Deleting a
    /// server, Made under our PNI).
    pub async fn own_pni(&self) -> Option<Aci> {
        self.inner.backend.own_pni().await
    }

    /// The servers we hold that `owner` owns, named in them or not: the
    /// server list leaves out one that doesn't name us, as one made under
    /// our PNI doesn't.
    pub fn servers_owned_by(&self, owner: &Aci) -> Vec<ServerId> {
        let e = self.inner.engine.lock().unwrap();
        e.server_ids().into_iter().filter(|s| e.manifest(s).is_some_and(|m| &m.owner == owner)).collect()
    }

    /// Why [`Self::delete_pni_server`] would refuse `server`, made under
    /// `pni`, as we know its groups now; `None` if it wouldn't.
    pub fn pni_server_refusal(&self, server: &ServerId, pni: &Aci) -> Option<String> {
        self.inner.engine.lock().unwrap().pni_server_refusal(server, pni)
    }

    /// Delete a server made under our PNI, while the backend took that
    /// for our ACI (see DESIGN.md, Deleting a server, Made under our PNI):
    /// only one nobody else could have used. Its groups are read from
    /// Signal first, so that's judged on who is there now. Then it goes
    /// as with [`Self::delete_server`] (forgotten at once, its groups
    /// left, carrying on by itself if that can't finish yet), except
    /// that no deletion is sent.
    pub async fn delete_pni_server(&self, server: &ServerId) -> CResult<bool> {
        // Not translated: only bots have another.
        self.require_admin_backend("deleting a server")?;
        if self.deleted_server(server).is_some_and(|d| d.finishing.is_some()) {
            return self.finish_deleting(server, true).await;
        }
        let groups: Vec<GroupId> = {
            let e = self.inner.engine.lock().unwrap();
            let m = e.manifest(server).ok_or(ClientError::NoServer)?;
            std::iter::once(m.control_group.id).chain(m.channels.iter().map(|c| c.group.id)).collect()
        };
        let pni = self.own_pni().await.ok_or_else(|| ClientError::Invalid(word!("Signal doesn't say what our PNI is.", in "a PNI is the second id an account has on Signal; why an old server can't be deleted").into()))?;
        let all = self.inner.backend.groups().await?;
        let mut ch = vec![];
        let dropped = {
            let mut e = self.inner.engine.lock().unwrap();
            for info in all.into_iter().filter(|i| groups.contains(&i.group.id)) {
                ch.extend(e.handle(BackendEvent::GroupUpdated { info }).0);
            }
            e.begin_dropping_pni_server(server, &pni)
        };
        self.emit(ch);
        self.emit(dropped.map_err(|e| ClientError::Invalid(e.into()))?);
        // On disk before anything goes out: from here, a restart carries on.
        self.save_now();
        self.finish_deleting(server, true).await
    }

    /// What we keep of a server deleted while we were in it.
    pub fn deleted_server(&self, server: &ServerId) -> Option<delete_server::DeletedServer> {
        self.inner.engine.lock().unwrap().deleted_server(server).cloned()
    }

    /// Carry on deleting `server`, which we started here. One run at a
    /// time per server; asking while one runs sends it round again.
    /// `tell`: the person is waiting, so say what went wrong.
    pub(crate) async fn finish_deleting(&self, server: &ServerId, tell: bool) -> CResult<bool> {
        {
            let mut d = self.inner.deleting.lock().unwrap();
            if let Some(again) = d.running.get_mut(server) {
                *again = true;
                return Ok(false);
            }
            d.running.insert(server.clone(), false);
            d.tried.insert(server.clone(), Instant::now());
        }
        let r = self.finish_deleting_once(server, tell).await;
        self.inner.deleting.lock().unwrap().running.remove(server);
        r
    }

    async fn finish_deleting_once(&self, server: &ServerId, tell: bool) -> CResult<bool> {
        let me = self.me();
        let Some(d) = self.inner.engine.lock().unwrap().deleted_server(server).cloned() else { return Err(ClientError::NoServer) };
        if d.finishing.is_none() {
            return Ok(true);
        }
        let say = |text: String| {
            tracing::warn!("deleting {}: {text}", server.0);
            if tell {
                self.notice(text);
            }
        };
        // The deletion first: members take it before they're taken out,
        // and then can't be told.
        let mark = self.inner.engine.lock().unwrap().deletion_to_send(server);
        if let Some((control, delta)) = mark {
            if let Err(e) = self.run_one(Command::SendControl { group: control, event: ControlEvent::Delta { delta } }).await {
                tracing::warn!("couldn't send a server's deletion: {e}");
                say(delete_server::unfinished_notice(&d.name));
                return Ok(false);
            }
            self.inner.engine.lock().unwrap().deletion_sent(server);
            self.save_now();
        }
        let mut plan = delete_server::Plan::default();
        let mut failed = None;
        for _ in 0..ROUNDS {
            self.reread_groups(&d.groups).await;
            plan = delete_server::plan(&d.groups, self.inner.engine.lock().unwrap().groups(), &me);
            let again = {
                let mut r = self.inner.deleting.lock().unwrap();
                r.running.insert(server.clone(), false).unwrap_or(false)
            };
            if plan.settled() && !again {
                break;
            }
            failed = None;
            for (g, change) in &plan.ops {
                // Tried again by the backend if it met another change.
                if let Err(e) = self.inner.backend.update_group(g, change.clone()).await {
                    failed = Some(e);
                }
            }
        }
        if !plan.settled() {
            say(match failed {
                Some(e) => super::group_failed::group_change_words(&delete_server::couldnt_empty(&d.name), &e, true),
                None => delete_server::unfinished_notice(&d.name),
            });
            return Ok(false);
        }
        // Channels first, the control group last.
        for g in plan.leave.iter().chain(&plan.stuck).rev() {
            if let Err(e) = self.inner.backend.leave_group(g).await {
                say(super::group_failed::group_change_words(&delete_server::couldnt_leave(&d.name), &e, true));
                return Ok(false);
            }
        }
        self.inner.engine.lock().unwrap().deletion_finished(server);
        self.save_now();
        tracing::info!("deleted {}: its groups are emptied and left", server.0);
        Ok(true)
    }

    /// The deleted server's groups as Signal has them now.
    async fn reread_groups(&self, groups: &[GroupId]) {
        let Ok(all) = self.inner.backend.groups().await else { return };
        let mut e = self.inner.engine.lock().unwrap();
        for info in all.into_iter().filter(|i| groups.contains(&i.group.id)) {
            // Only kept: someone new in it is this run's to take out.
            let _ = e.handle(BackendEvent::GroupUpdated { info });
        }
    }

    /// Deletions the app closed in the middle of (at start), or that
    /// couldn't finish a minute or more ago: carry on with them.
    pub(crate) fn resume_deleting(&self, at_start: bool) {
        let unfinished = self.inner.engine.lock().unwrap().deletions_unfinished();
        let d = self.inner.deleting.lock().unwrap();
        for server in unfinished {
            let due = at_start || d.tried.get(&server).is_none_or(|t| t.elapsed() >= RETRY);
            if due && !d.running.contains_key(&server) {
                self.spawn_finish_deleting(server);
            }
        }
    }

    pub(crate) fn spawn_finish_deleting(&self, server: ServerId) {
        let c = self.clone();
        tokio::spawn(async move {
            if let Err(e) = c.finish_deleting(&server, false).await {
                tracing::warn!("carrying on deleting {}: {e}", server.0);
            }
        });
    }
}
