//! Carrying a server's manifest out on its Signal groups (see DESIGN.md,
//! Reconciliation): what `planner.rs` plans, removals first, and again
//! until it went through. What failed is tried again by itself, however
//! long the app or the network was away; `crate::removals` says when.

use super::*;
use crate::removals::{self, Trouble};
use std::collections::BTreeMap;
use std::time::Instant;

/// What a server's last pass couldn't do.
#[derive(Default)]
pub(crate) struct Repair {
    /// Passes in a row with something failing.
    fails: u32,
    /// When the last one ended (ms).
    tried_at: u64,
    /// When to try again by itself (ms). The clock's time, not a timer's:
    /// those stop while a phone or laptop sleeps.
    due: Option<u64>,
    /// Signal asked us to wait: nothing goes before `due`.
    held: bool,
    pub(super) trouble: BTreeMap<GroupId, Trouble>,
    /// The changes that failed. Any news of the server has us look at its
    /// groups again, and in a busy one that would be a try each time: the
    /// same change waits until it's `due`.
    failed: BTreeMap<GroupId, GroupChange>,
    /// Groups we've said Signal refuses to change.
    told: BTreeSet<GroupId>,
}
pub(crate) type Repairs = HashMap<ServerId, Repair>;

impl Repair {
    fn waits(&self, now: u64) -> bool {
        // A clock set back since doesn't make us wait for it.
        self.held && now >= self.tried_at && self.due.is_some_and(|d| now < d)
    }

    /// Why this very change failed, while it isn't time to try it again.
    /// One Signal refused has its next chance in an hour, if anything has
    /// us look.
    fn too_soon(&self, g: &GroupId, change: &GroupChange, now: u64) -> Option<Trouble> {
        let until = self.due.unwrap_or(self.tried_at.saturating_add(removals::MOST.as_millis() as u64));
        let same = self.failed.get(g) == Some(change);
        (same && (self.tried_at..until).contains(&now)).then(|| self.trouble.get(g).copied()).flatten()
    }
}

/// Our turn at a server's groups: one at a time per server, given back
/// however it ends (a cancelled future included).
struct Turn<'a> {
    c: &'a Client,
    server: &'a ServerId,
    done: bool,
}

impl<'a> Turn<'a> {
    /// None if one is under way, which then goes around again.
    fn take(c: &'a Client, server: &'a ServerId) -> Option<Turn<'a>> {
        let mut r = c.inner.reconciling.lock().unwrap();
        if let Some(again) = r.get_mut(server) {
            *again = true;
            return None;
        }
        r.insert(server.clone(), false);
        Some(Turn { c, server, done: false })
    }

    /// Whether to go around again; if not, the turn is over.
    fn again(&mut self) -> bool {
        let mut r = self.c.inner.reconciling.lock().unwrap();
        if r.get(self.server).copied().unwrap_or(false) {
            r.insert(self.server.clone(), false);
            return true;
        }
        r.remove(self.server);
        self.done = true;
        false
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        if !self.done {
            self.c.inner.reconciling.lock().unwrap().remove(self.server);
        }
    }
}

impl Client {
    /// Bring every Signal group of the server in line with the manifest.
    /// Runs at most once at a time per server; a request that arrives while
    /// one is running makes it go around again. What Signal doesn't take
    /// is tried again later by itself; asked for like this, now.
    pub async fn reconcile(&self, server: &ServerId) -> CResult<Plan> {
        if let Some(r) = self.inner.repairs.lock().unwrap().get_mut(server) {
            r.failed.clear();
        }
        self.reconcile_due(server).await
    }

    /// The same, leaving what failed to its time.
    pub(super) async fn reconcile_due(&self, server: &ServerId) -> CResult<Plan> {
        if !self.capabilities().group_admin {
            return Ok(Plan::default());
        }
        let Some(mut turn) = Turn::take(self, server) else {
            self.inner.reconcile_asked.notify_waiters();
            return Ok(Plan::default());
        };
        self.leave_it_to_the_owner(server).await;
        self.send_changes_if_due(server).await;
        self.admit_through_link(server).await;
        loop {
            let plan = self.reconcile_once(server).await;
            if !turn.again() {
                self.inner.last_plan.lock().unwrap().insert(server.clone(), plan.clone());
                // The display says "now" while we're at it.
                if self.inner.engine.lock().unwrap().removals_noted(server).is_some() {
                    self.emit(vec![Change::Members { server: server.0.clone() }]);
                }
                return Ok(plan);
            }
        }
    }

    /// Give the owner's client time to do it first, unless we are the
    /// owner's, or someone is to be taken out by our own doing: whoever
    /// kicks may well close the app right after.
    async fn leave_it_to_the_owner(&self, server: &ServerId) {
        let me = self.me();
        let ours = || {
            let e = self.inner.engine.lock().unwrap();
            e.manifest(server).is_some_and(|m| m.owner == me || (m.updated_by == me && e.removals_noted(server).is_some()))
        };
        let wait = tokio::time::sleep(self.inner.opts.admin_reconcile_delay);
        tokio::pin!(wait);
        loop {
            // Listening before we look, so a kick in between isn't missed.
            let asked = self.inner.reconcile_asked.notified();
            tokio::pin!(asked);
            asked.as_mut().enable();
            if ours() || self.stopped() {
                return;
            }
            tokio::select! {
                _ = &mut wait => return,
                _ = asked => {}
            }
        }
    }

    /// An open invite link: let in whoever asks. Not someone just taken
    /// out, whose request is from before: that is turned down first.
    async fn admit_through_link(&self, server: &ServerId) {
        let me = self.me();
        let joins: Vec<Aci> = {
            let e = self.inner.engine.lock().unwrap();
            match e.manifest(server) {
                Some(m) if m.invites == InviteMode::Open && m.invite_live(now_ms()) && m.permissions_of(&me).contains(Permissions::INVITE_MEMBERS) => {
                    let out = e.removals_noted(server).and_then(|o| o.get(&m.control_group.id));
                    let asking = e.join_requests(server).into_iter().filter(|a| !out.is_some_and(|o| o.contains(a)));
                    asking.take(m.invite_limits.left() as usize).collect()
                }
                _ => vec![],
            }
        };
        for who in joins {
            if let Err(e) = self.admit(server, &who, true).await {
                tracing::warn!("letting someone in through the link failed: {e}");
            }
        }
    }

    /// What there is to do now, and what of it are removals. None when
    /// it isn't ours to do.
    fn plan_pass(&self, server: &ServerId) -> Option<(Plan, GroupId, bool)> {
        let me = self.me();
        let mut e = self.inner.engine.lock().unwrap();
        let owed = e.removals_left(server);
        let m = e.manifest(server)?;
        // Only its owner and managers carry out a manifest. Being a
        // Signal admin of its groups gives anyone else no say: a
        // server we hold that doesn't name us (one made while we
        // had our own ACI wrong names that as its owner) must not
        // have us adding whoever it lists. A member who is still a
        // Signal admin only makes its owner and managers Signal
        // admins: after a handover, only the old owner can.
        let control = m.control_group.id;
        if m.owner != me && !m.wants_signal_admin(&me) {
            let plan = m.is_member(&me).then(|| planner::promotions_only(planner::plan(m, e.groups(), &me), m, e.groups()))?;
            return Some((plan, control, false));
        }
        let plan = removals::with_owed(planner::plan(m, e.groups(), &me), &owed, e.groups(), &me);
        for (g, who) in &owed {
            if !e.groups().get(g).is_some_and(|i| i.admins.contains(&me)) {
                tracing::info!("{g:?}: {} to take out, but we aren't a Signal admin of it", who.len());
            }
        }
        // Those our copy shows and nothing noted: kept too until they're out.
        let removing: removals::Owed = plan.ops.iter().filter(|(_, c)| !c.remove_members.is_empty()).map(|(g, c)| (*g, c.remove_members.iter().cloned().collect())).collect();
        let any = !removing.is_empty();
        e.owe_removals(server, removing);
        Some((plan, control, any))
    }

    async fn reconcile_once(&self, server: &ServerId) -> Plan {
        let Some((plan, control, removing)) = self.plan_pass(server) else {
            self.inner.repairs.lock().unwrap().remove(server);
            return Plan::default();
        };
        if self.inner.repairs.lock().unwrap().get(server).is_some_and(|r| r.waits(now_ms())) {
            return plan;
        }
        if removing && self.inner.opts.data_dir.is_some() {
            // On disk before Signal is asked: from here, a restart carries on.
            let c = self.clone();
            let _ = tokio::task::spawn_blocking(move || c.flush(false)).await;
        }
        let mut trouble: BTreeMap<GroupId, Trouble> = BTreeMap::new();
        let mut failed: BTreeMap<GroupId, GroupChange> = BTreeMap::new();
        let mut tried = false;
        let mut errors: Vec<(GroupId, BackendError)> = vec![];
        for (gid, change) in removals::in_order(&plan, &control) {
            // A group whose removal failed isn't worth a second request now.
            if trouble.contains_key(&gid) {
                continue;
            }
            let too_soon = self.inner.repairs.lock().unwrap().get(server).and_then(|r| r.too_soon(&gid, &change, now_ms()));
            if let Some(t) = too_soon {
                trouble.insert(gid, t);
                failed.insert(gid, change);
                continue;
            }
            // What's left is done after the restart.
            if self.stopped() {
                return plan;
            }
            tried = true;
            let started = Instant::now();
            // A change that met someone else's (our other device's,
            // another admin's) was tried again by the backend; an error is
            // one that kept meeting them, or failed some other way.
            let r = self.inner.backend.update_group(&gid, change.clone()).await;
            self.log_change(&gid, &change, &r, started.elapsed()).await;
            match r {
                Ok(()) => self.inner.engine.lock().unwrap().removed_from(server, &gid, &change.remove_members),
                Err(e) => {
                    let t = Trouble::of(&e);
                    trouble.insert(gid, t);
                    failed.insert(gid, change);
                    errors.push((gid, e));
                    if t.holds_all() {
                        break;
                    }
                }
            }
        }
        self.tell_errors(server, errors);
        // Nothing new to say about what only waited.
        if tried || trouble.is_empty() {
            self.settle_repair(server, trouble, failed);
        }
        if tried {
            self.reread_after(server).await;
        }
        if removing {
            self.emit(vec![Change::Members { server: server.0.clone() }]);
        }
        plan
    }

    /// A pass's failures, in one notice (two if Signal refused some and
    /// the rest only didn't get there), unless said already.
    fn tell_errors(&self, server: &ServerId, errors: Vec<(GroupId, BackendError)>) {
        if errors.is_empty() {
            return;
        }
        let (refused, later): (Vec<_>, Vec<_>) = errors.into_iter().partition(|(_, e)| Trouble::of(e) == Trouble::Refused);
        let news = {
            let mut repairs = self.inner.repairs.lock().unwrap();
            let told = &mut repairs.entry(server.clone()).or_default().told;
            refused.iter().filter(|(g, _)| told.insert(*g)).count() > 0
        };
        for (errors, say) in [(&refused, news), (&later, !later.is_empty() && self.first_said(server, Trouble::Later, false))] {
            if let Some((_, e)) = errors.first().filter(|_| say) {
                let groups: Vec<GroupId> = errors.iter().map(|(g, _)| *g).collect();
                self.notice(self.group_change_notice(server, &groups, e));
            }
        }
    }

    /// Pick up the new group state right away rather than waiting for the
    /// update events.
    async fn reread_after(&self, server: &ServerId) {
        // That re-reads every group, so it can be the first we hear
        // of one someone else just added us to: what joining it
        // calls for (asking for its server, its history) must run
        // now, as the update event that follows will find us
        // already in. Reconciling again is what we're doing.
        if let Ok(groups) = self.inner.backend.groups().await {
            let mut follow_up = vec![];
            for info in groups {
                let (ch, cmds) = self.inner.engine.lock().unwrap().handle(BackendEvent::GroupUpdated { info });
                self.emit(ch);
                follow_up.extend(cmds.into_iter().filter(|c| !matches!(c, Command::Reconcile { server: s } if s == server)));
            }
            self.run(follow_up).await;
        }
    }

    /// One line per group change, so a debug log says what a pass did: a
    /// short group tag and counts, never who.
    // Not translated: for the log.
    async fn log_change(&self, g: &GroupId, c: &GroupChange, r: &BResult<()>, took: Duration) {
        let rest = GroupChange { add_members: vec![], remove_members: vec![], ..c.clone() };
        let (add, remove, more) = (c.add_members.len(), c.remove_members.len(), if rest.is_empty() { "" } else { ", and settings" });
        let ms = took.as_millis();
        match r {
            Ok(()) => {
                let at = match self.inner.backend.group_revision(g).await {
                    Some(v) => format!("at revision {v}"),
                    None => "at a revision we aren't told".into(),
                };
                tracing::info!("{g:?}: {add} to add, {remove} to take out{more}: done, {at}, in {ms} ms");
            }
            Err(e) => tracing::warn!("{g:?}: {add} to add, {remove} to take out{more}: failed after {ms} ms: {e}"),
        }
    }

    /// After a pass: when to try what failed again.
    fn settle_repair(&self, server: &ServerId, trouble: BTreeMap<GroupId, Trouble>, failed: BTreeMap<GroupId, GroupChange>) {
        let removing = self.inner.engine.lock().unwrap().removals_noted(server).is_some();
        let mut repairs = self.inner.repairs.lock().unwrap();
        if trouble.is_empty() {
            repairs.remove(server);
            drop(repairs);
            self.all_quiet(server);
            return;
        }
        let r = repairs.entry(server.clone()).or_default();
        r.fails = r.fails.saturating_add(1);
        r.tried_at = now_ms();
        r.told.retain(|g| trouble.contains_key(g));
        let all: Vec<Trouble> = trouble.values().copied().collect();
        let wait = removals::next_try(&all, removing, r.fails, self.inner.opts.group_retry, uuid::Uuid::new_v4().as_u128() as u64);
        r.due = wait.map(|w| r.tried_at.saturating_add(w.as_millis() as u64));
        r.held = all.iter().any(Trouble::holds_all);
        r.trouble = trouble;
        r.failed = failed;
        match wait {
            Some(w) => tracing::info!("server {}: {} group changes to try again in {} s", server.0, r.trouble.len(), w.as_secs()),
            None => tracing::info!("server {}: Signal refused {} group changes; not trying again by itself", server.0, r.trouble.len()),
        }
    }

    /// Try again what is due (from the save loop).
    pub(crate) fn resume_repairs(&self) {
        let now = now_ms();
        let due: Vec<ServerId> = {
            let running = self.inner.reconciling.lock().unwrap();
            let mut repairs = self.inner.repairs.lock().unwrap();
            let ready = repairs.iter_mut().filter(|(s, r)| r.due.is_some_and(|d| now >= d || now < r.tried_at) && !running.contains_key(*s));
            ready
                .map(|(s, r)| {
                    r.due = None;
                    r.failed.clear();
                    s.clone()
                })
                .collect()
        };
        for server in due {
            self.spawn_reconcile(server);
        }
    }

    /// Connected again: what the network kept from going needn't wait out
    /// its time, though a connection that comes and goes doesn't have us
    /// trying at each turn.
    pub(crate) fn repair_soon(&self) {
        let first = self.inner.opts.group_retry.as_millis() as u64;
        for r in self.inner.repairs.lock().unwrap().values_mut().filter(|r| !r.held) {
            r.due = r.due.map(|d| d.min(r.tried_at.saturating_add(first)));
        }
    }

    /// Signal took the spam check's answer: what it held up goes now.
    pub(crate) fn repair_checked(&self) {
        for r in self.inner.repairs.lock().unwrap().values_mut() {
            if r.trouble.values().any(|t| matches!(t, Trouble::Check(_))) {
                r.held = false;
                r.due = Some(0);
                r.failed.clear();
            }
        }
    }

    /// Try again now to take people out of the server's Signal groups
    /// ([`removals::RemovingView::retry`]). Not while Signal wants us to
    /// wait.
    pub fn retry_removals(&self, server: &ServerId) {
        if let Some(r) = self.inner.repairs.lock().unwrap().get_mut(server) {
            if r.waits(now_ms()) {
                return;
            }
            r.failed.clear();
        }
        self.spawn_reconcile(server.clone());
    }

    pub(crate) fn spawn_reconcile(&self, server: ServerId) {
        let c = self.clone();
        self.inner.rt.spawn(async move {
            if let Err(e) = c.reconcile_due(&server).await {
                tracing::warn!("reconcile failed: {e}");
            }
        });
    }

    /// Whom the server's Signal groups may still hold though they were
    /// taken out, for those who may take people out.
    pub(crate) fn removing(&self, server: &str) -> Option<removals::RemovingView> {
        let sid = ServerId(server.into());
        let busy = self.inner.reconciling.lock().unwrap().contains_key(&sid);
        let trouble = self.inner.repairs.lock().unwrap().get(&sid).map(|r| r.trouble.clone()).unwrap_or_default();
        let e = self.inner.engine.lock().unwrap();
        let owed = e.removals_noted(&sid)?;
        let m = e.manifest(&sid)?;
        let can = crate::admin_view::Can::of(m, e.me());
        if !(can.kick || can.ban || can.manage_roles) {
            return None;
        }
        removals::view(m, e.groups(), e.me(), &|a| e.display_name(a, Some(m)), &removals::Going { owed, trouble: &trouble, busy })
    }
}
