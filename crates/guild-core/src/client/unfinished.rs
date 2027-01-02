//! Our edits and the groups we're to leave, until Signal took them (see
//! DESIGN.md, Reconciliation, "Changes that haven't gone out" and "Groups
//! still to leave"). `client/reconciling.rs` does the same for who's in
//! the groups; one episode of trouble with a server gives one notice,
//! whichever of them meets it first.

use super::group_failed::group_change_words;
use super::*;
use crate::delete_server;
use crate::removals::{self, Trouble};
use crate::unfinished::{self, LeftGroup};
use crate::tr;

/// Rounds of emptying a group in one go, as for a server's deletion: it's
/// planned again each time from who is there.
const ROUNDS: usize = 5;

#[derive(Default)]
pub(crate) struct Unfinished {
    paces: HashMap<ServerId, Pace>,
    /// Servers we've said Signal can't be reached for.
    said: HashSet<ServerId>,
    /// One at a time per server: sending its edits, and leaving groups.
    sending: HashMap<ServerId, Turn>,
    leaving: HashMap<ServerId, Turn>,
}
type Turn = Arc<tokio::sync::Mutex<()>>;

impl Unfinished {
    fn busy(&self, s: &ServerId) -> bool {
        [&self.sending, &self.leaving].iter().any(|m| m.get(s).is_some_and(|t| t.try_lock().is_err()))
    }
}

/// When a server's turn comes again.
struct Pace {
    fails: u32,
    tried_at: u64,
    /// The clock's time; None: not by itself, as Signal refused.
    due: Option<u64>,
    trouble: Trouble,
}

impl Pace {
    fn is_due(&self, now: u64) -> bool {
        // A clock set back since doesn't make us wait for it.
        self.due.is_some_and(|d| now >= d || now < self.tried_at)
    }
}

impl Client {
    fn turn(&self, server: &ServerId, of: impl FnOnce(&mut Unfinished) -> &mut HashMap<ServerId, Turn>) -> Turn {
        of(&mut self.inner.unfinished.lock().unwrap()).entry(server.clone()).or_default().clone()
    }

    /// Whether to try the server now: not while Signal asked us to wait.
    fn may_try(&self, server: &ServerId) -> bool {
        let u = self.inner.unfinished.lock().unwrap();
        u.paces.get(server).is_none_or(|p| !p.trouble.holds_all() || p.is_due(now_ms()))
    }

    /// Send our edits of the server, oldest first: each is made on the
    /// one before. Whether all are out. What isn't goes again later.
    pub(super) async fn send_changes(&self, server: &ServerId) -> bool {
        let turn = self.turn(server, |u| &mut u.sending);
        let _ours = turn.lock().await;
        loop {
            let Some((group, delta)) = self.inner.engine.lock().unwrap().next_unsent(server) else { break };
            if !self.may_try(server) {
                return false;
            }
            let id = delta.id.clone();
            match self.send_change(&group, delta).await {
                Ok(()) => self.inner.engine.lock().unwrap().change_sent(server, &id),
                Err(e) => {
                    let gone = {
                        let mut eng = self.inner.engine.lock().unwrap();
                        let out = Trouble::of(&e) == Trouble::Refused && !eng.group(&group).is_some_and(|i| i.members.contains(&self.me()));
                        if out {
                            eng.drop_unsent(server);
                        }
                        out
                    };
                    // Leaving a server we're out of already is no trouble.
                    if !gone || self.inner.engine.lock().unwrap().leaving_noted(server).is_none() {
                        let name = self.left_name(server);
                        self.did_not_go(server, &e, || tr!("Couldn't send your change to “{server}”", server = name));
                    }
                    if gone {
                        self.finished(server);
                    }
                    return gone;
                }
            }
        }
        if self.inner.engine.lock().unwrap().leaving_noted(server).is_none() {
            self.finished(server);
        }
        true
    }

    async fn send_change(&self, control: &GroupId, delta: crate::delta::ManifestDelta) -> BResult<()> {
        for body in control::encode(&ControlEvent::Delta { delta }) {
            self.inner.backend.send(control, OutgoingMessage { body, ..Default::default() }).await?;
        }
        Ok(())
    }

    /// Before the server's groups are changed: whoever does the same from
    /// an older copy of the server would undo it.
    pub(super) async fn send_changes_if_due(&self, server: &ServerId) {
        let due = self.inner.unfinished.lock().unwrap().paces.get(server).is_none_or(|p| p.is_due(now_ms()));
        if due && self.inner.engine.lock().unwrap().unsent_count(server) > 0 {
            self.send_changes(server).await;
        }
    }

    /// Send what's unsent, then leave the groups we're to leave. The edit
    /// goes first: others must hear of it while we're still in the control
    /// group, and before their apps see people gone.
    pub(super) async fn carry_on(&self, server: &ServerId) {
        if !self.send_changes(server).await {
            return;
        }
        let turn = self.turn(server, |u| &mut u.leaving);
        let _ours = turn.lock().await;
        if self.inner.engine.lock().unwrap().groups_to_leave(server).is_empty() {
            if self.inner.engine.lock().unwrap().unsent_count(server) == 0 {
                self.finished(server);
            }
            return;
        }
        if !self.may_try(server) {
            return;
        }
        let mut failed: Option<(BackendError, LeftGroup)> = None;
        let groups = self.inner.engine.lock().unwrap().groups_to_leave(server);
        for left in groups {
            if self.stopped() {
                return;
            }
            match self.leave_one(server, &left).await {
                Ok(()) => self.inner.engine.lock().unwrap().group_left(server, &left.group),
                Err(e) => {
                    tracing::warn!("{:?}: couldn't leave it: {e}", left.group);
                    let t = Trouble::of(&e);
                    // One worth trying again says when.
                    if failed.as_ref().is_none_or(|(f, _)| Trouble::of(f) == Trouble::Refused) {
                        failed = Some((e, left));
                    }
                    if t.holds_all() {
                        break;
                    }
                }
            }
        }
        let name = self.left_name(server);
        match failed {
            None => self.finished(server),
            Some((e, LeftGroup { deleted: Some(c), .. })) => self.did_not_go(server, &e, || tr!("Couldn't empty the Signal group of #{channel}, which you deleted", channel = c)),
            Some((e, _)) => self.did_not_go(server, &e, || delete_server::couldnt_leave(&name)),
        }
    }

    /// [`Client::carry_on`] after an edit of ours, unless that just failed:
    /// then it's all for later.
    pub(super) async fn carry_on_now(&self, server: &ServerId) {
        if self.inner.engine.lock().unwrap().unsent_count(server) == 0 {
            self.carry_on(server).await;
        }
    }

    /// One group: everyone else out of a deleted channel's first, then us.
    async fn leave_one(&self, server: &ServerId, left: &LeftGroup) -> BResult<()> {
        let (g, me) = (left.group, self.me());
        let mut refused = false;
        for _ in 0..ROUNDS {
            let all = self.inner.backend.groups().await?;
            let listed = all.into_iter().find(|i| i.group.id == g);
            let Some(info) = listed.filter(|i| i.members.contains(&me)) else { return Ok(()) };
            let ops = {
                let mut e = self.inner.engine.lock().unwrap();
                let _ = e.handle(BackendEvent::GroupUpdated { info });
                // Taken back while we were at it.
                if !e.groups_to_leave(server).contains(left) {
                    return Ok(());
                }
                delete_server::plan(&[g], e.groups(), &me).ops
            };
            match ops.into_iter().next().filter(|_| left.deleted.is_some()) {
                Some((_, change)) => self.inner.backend.update_group(&g, change).await?,
                None => match self.inner.backend.leave_group(&g).await {
                    // Maybe because we're out: an admin's app that sees us
                    // gone from the server takes us out of its groups too.
                    Err(e) if !refused && Trouble::of(&e) == Trouble::Refused => refused = true,
                    r => return r,
                },
            }
        }
        Err(BackendError::Conflict)
    }

    /// The server's name, though it may be gone from our lists.
    fn left_name(&self, server: &ServerId) -> String {
        let e = self.inner.engine.lock().unwrap();
        e.manifest(server).map(|m| m.name.clone()).or_else(|| e.leaving_noted(server).map(|l| l.server.clone())).unwrap_or_default()
    }

    /// Something for the server didn't go: when to try again, and a notice
    /// unless this trouble has had one. `couldnt` as in `group_change_words`.
    fn did_not_go(&self, server: &ServerId, e: &BackendError, couldnt: impl Fn() -> String) {
        tracing::warn!("server {}: {}: {e}", server.0, crate::lang::english(&couldnt));
        let trouble = Trouble::of(e);
        let again = {
            let mut u = self.inner.unfinished.lock().unwrap();
            let p = u.paces.entry(server.clone()).or_insert(Pace { fails: 0, tried_at: 0, due: None, trouble });
            let again = p.fails > 0 && p.trouble == trouble;
            p.fails = p.fails.saturating_add(1);
            (p.tried_at, p.trouble) = (now_ms(), trouble);
            let wait = removals::next_try(&[trouble], true, p.fails, self.inner.opts.group_retry, uuid::Uuid::new_v4().as_u128() as u64);
            p.due = wait.map(|w| p.tried_at.saturating_add(w.as_millis() as u64));
            again
        };
        if self.first_said(server, trouble, again) {
            self.notice(group_change_words(&couldnt(), e, true));
        }
        self.emit(vec![Change::Channels { server: crate::engine::HOME.into() }]);
    }

    /// Whether to say so: once until everything of the server's went
    /// through. A refusal is another matter, said when it's new.
    pub(super) fn first_said(&self, server: &ServerId, trouble: Trouble, again: bool) -> bool {
        if trouble == Trouble::Refused {
            return !again;
        }
        self.inner.unfinished.lock().unwrap().said.insert(server.clone())
    }

    fn finished(&self, server: &ServerId) {
        let was = self.inner.unfinished.lock().unwrap().paces.remove(server).is_some();
        if was {
            self.emit(vec![Change::Channels { server: crate::engine::HOME.into() }]);
        }
        self.all_quiet(server);
    }

    /// Nothing is failing for the server: the next trouble is news.
    pub(super) fn all_quiet(&self, server: &ServerId) {
        let repairing = self.inner.repairs.lock().unwrap().contains_key(server);
        let mut u = self.inner.unfinished.lock().unwrap();
        if !repairing && !u.paces.contains_key(server) {
            u.said.remove(server);
        }
    }

    /// Carry on with what's due (from the save loop), or was left when the
    /// app closed.
    pub(crate) fn resume_unfinished(&self) {
        let servers = self.inner.engine.lock().unwrap().servers_unfinished();
        let now = now_ms();
        let due: Vec<ServerId> = {
            let mut u = self.inner.unfinished.lock().unwrap();
            let due: Vec<ServerId> = servers.into_iter().filter(|s| !u.busy(s) && u.paces.get(s).is_none_or(|p| p.is_due(now))).collect();
            // One try, not one each tick until it ends.
            for s in &due {
                if let Some(p) = u.paces.get_mut(s) {
                    p.due = Some(now.saturating_add(removals::MOST_REMOVING.as_millis() as u64));
                }
            }
            due
        };
        for server in due {
            let c = self.clone();
            self.inner.rt.spawn(async move { c.carry_on(&server).await });
        }
    }

    /// Connected again: see `repair_soon`.
    pub(super) fn unfinished_soon(&self) {
        let first = self.inner.opts.group_retry.as_millis() as u64;
        for p in self.inner.unfinished.lock().unwrap().paces.values_mut().filter(|p| !p.trouble.holds_all()) {
            p.due = p.due.map(|d| d.min(p.tried_at.saturating_add(first)));
        }
    }

    /// Signal took the spam check's answer.
    pub(super) fn unfinished_checked(&self) {
        for p in self.inner.unfinished.lock().unwrap().paces.values_mut().filter(|p| matches!(p.trouble, Trouble::Check(_))) {
            p.due = Some(0);
        }
    }

    /// Try Again on Home's card ([`crate::views::HomeView::unfinished`]).
    /// Not while Signal wants us to wait.
    pub fn retry_unfinished(&self) {
        for p in self.inner.unfinished.lock().unwrap().paces.values_mut().filter(|p| !p.trouble.holds_all()) {
            p.due = Some(0);
        }
        self.resume_unfinished();
    }

    /// The card on Home: only what failed once, not each edit on its way.
    pub(super) fn unfinished_view(&self) -> Option<removals::RemovingView> {
        let (paces, busy): (HashMap<ServerId, Trouble>, bool) = {
            let u = self.inner.unfinished.lock().unwrap();
            (u.paces.iter().map(|(s, p)| (s.clone(), p.trouble)).collect(), u.paces.keys().any(|s| u.busy(s)))
        };
        let e = self.inner.engine.lock().unwrap();
        let mut rows: Vec<unfinished::Row> = paces
            .into_iter()
            .map(|(server, trouble)| {
                let l = e.leaving_noted(&server);
                let name = e.manifest(&server).map(|m| m.name.clone()).or_else(|| l.map(|l| l.server.clone())).unwrap_or_default();
                unfinished::Row { name, unsent: e.unsent_count(&server), groups: l.map(|l| l.groups.clone()).unwrap_or_default(), trouble, server }
            })
            .collect();
        rows.sort_by(|a, b| (a.name.to_lowercase(), &a.server).cmp(&(b.name.to_lowercase(), &b.server)));
        unfinished::view(&rows, busy)
    }
}
