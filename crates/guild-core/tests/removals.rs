//! Taking a kicked, banned or demoted person out of a server's Signal
//! groups when it doesn't go through the first time (see
//! docs/design/reconciliation.md, "Until they're out"). On the mock
//! network, whose group server can fail, refuse, or be ahead of our copy.

use guild_core::backend::*;
use guild_core::client::{Client, ClientOptions};
use guild_core::ids::*;
use guild_core::manifest::*;
use guild_core::mock::{GroupTrouble, MockBackend, MockNetwork};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

mod support;
use support::*;

/// Quick to look again, so a test waits on the thing itself.
fn opts() -> ClientOptions {
    ClientOptions {
        admin_reconcile_delay: Duration::from_millis(50),
        save_interval: Duration::from_millis(20),
        group_retry: Duration::from_millis(50),
        ..Default::default()
    }
}

/// Never tries again by itself while a test runs: what happens, happens
/// at once.
fn once() -> ClientOptions {
    ClientOptions { group_retry: Duration::from_secs(3600), ..opts() }
}

struct World {
    net: MockNetwork,
    owner_b: MockBackend,
    owner: Client,
    zed: MockBackend,
    staff: RoleId,
    sid: ServerId,
}

/// A server with #general for everyone and #staff for a role Zed has.
async fn world(o: ClientOptions) -> World {
    let net = MockNetwork::new();
    let owner_b = net.account("Owner");
    let owner = Client::start(Arc::new(owner_b.clone()), o).await;
    let sid = owner.create_server("Night Owls", None).await.unwrap();
    let staff = owner.create_role(&sid, "Staff", 0, Permissions::NONE, false).await.unwrap();
    owner.create_channel(&sid, "staff", None, ChannelKind::Text, Visibility::Roles([staff.clone()].into())).await.unwrap();
    let zed = net.account("Zed");
    let w = World { net, owner_b, owner, zed, staff, sid };
    w.owner.invite(&w.sid, &w.zed.me(), true).await.unwrap();
    w.owner.set_role(&w.sid, &w.zed.me(), &w.staff, true).await.unwrap();
    until("Zed is in every group", || w.in_groups(&w.zed.me()) == 3).await;
    w.settled().await;
    w
}

impl World {
    fn groups(&self) -> Vec<GroupId> {
        let m = self.owner.manifest(&self.sid).unwrap();
        std::iter::once(m.control_group.id).chain(m.channels.iter().map(|c| c.group.id)).collect()
    }
    fn control(&self) -> GroupId {
        self.groups()[0]
    }
    /// How many of the server's groups hold them, invited or asking too.
    fn in_groups(&self, who: &Aci) -> usize {
        self.groups().iter().filter(|g| holds(&self.net, g, who)).count()
    }
    async fn settled(&self) {
        until("nothing left to do", || self.owner.pending_plan(&self.sid).is_some_and(|p| p.ops.is_empty())).await;
    }
    /// The owner's tries at changing the control group that failed.
    fn failed(&self, who: &Aci) -> usize {
        let control = self.control();
        self.net.group_change_log().iter().filter(|(a, _, g, r)| a == who && *g == control && r.is_err()).count()
    }
    /// A second admin, who may kick.
    async fn ada(&self, o: ClientOptions) -> Client {
        let ada = Client::start(Arc::new(self.net.account("Ada")), o).await;
        let mods = self.owner.create_role(&self.sid, "Mods", 0, Permissions::KICK_MEMBERS, false).await.unwrap();
        self.owner.invite(&self.sid, &ada.me(), true).await.unwrap();
        self.owner.set_role(&self.sid, &ada.me(), &mods, true).await.unwrap();
        let v = self.owner.manifest(&self.sid).unwrap().version;
        until("Ada has the server", || ada.manifest(&self.sid).is_some_and(|m| m.version == v)).await;
        // #staff isn't hers: a manager who can't see it isn't in its group.
        let m = self.owner.manifest(&self.sid).unwrap();
        let hers = [m.control_group.id, m.channels[0].group.id];
        until("Ada is a Signal admin", || hers.iter().all(|g| self.net.group(g).unwrap().admins.contains(&ada.me()))).await;
        until("and knows it", || ada.pending_plan(&self.sid).is_some_and(|p| p.ops.is_empty() && p.blocked.len() == 1)).await;
        ada
    }
}

fn holds(net: &MockNetwork, g: &GroupId, who: &Aci) -> bool {
    net.group(g).is_some_and(|i| i.members.contains(who) || i.pending.contains(who) || i.requesting.contains(who))
}

fn temp() -> PathBuf {
    std::env::temp_dir().join(format!("sg-removals-{}", uuid::Uuid::new_v4().simple()))
}

/// The network is down as the kick goes out. Nothing else happens in the
/// server afterwards: they must be out once Signal can be reached.
#[tokio::test]
async fn a_removal_that_failed_is_tried_again_by_itself() {
    let w = world(opts()).await;
    w.net.trouble_groups(&w.owner.me(), Some(GroupTrouble::Down));
    w.owner.kick(&w.sid, &w.zed.me()).await.unwrap();
    until("a try failed", || w.failed(&w.owner.me()) > 0).await;
    assert_eq!(w.in_groups(&w.zed.me()), 3);
    w.net.trouble_groups(&w.owner.me(), None);
    until("Zed is out of every group", || w.in_groups(&w.zed.me()) == 0).await;
}

/// Someone who can't be added (no profile key known) doesn't keep a kicked
/// person in, though both changes are to the same groups.
#[tokio::test]
async fn a_removal_does_not_wait_for_an_addition() {
    let w = world(once()).await;
    let kim = w.net.account("Kim");
    w.net.refuse_adding(&kim.me(), true);
    w.owner.invite(&w.sid, &kim.me(), true).await.unwrap();
    until("adding Kim failed", || w.failed(&w.owner.me()) > 0).await;
    w.owner.kick(&w.sid, &w.zed.me()).await.unwrap();
    until("Zed is out of every group", || w.in_groups(&w.zed.me()) == 0).await;
    assert_eq!(w.in_groups(&kim.me()), 0);
}

/// Our copy of the control group is from before they were added (by our
/// phone, say): the kick still takes them out, going by Signal's copy.
#[tokio::test]
async fn a_removal_goes_by_signals_copy_of_the_group() {
    let w = stale(once()).await;
    w.net.trouble_groups(&w.owner.me(), None);
    w.owner.kick(&w.sid, &w.kim).await.unwrap();
    until("Kim is out of the control group", || !holds(&w.net, &w.control(), &w.kim)).await;
}

struct Stale {
    w: World,
    kim: Aci,
}
impl std::ops::Deref for Stale {
    type Target = World;
    fn deref(&self) -> &World {
        &self.w
    }
}

/// Kim is a member and in the control group, but the owner's client can't
/// see that: its copy is older, and it can't reach the group server.
async fn stale(o: ClientOptions) -> Stale {
    let w = world(o).await;
    let kim = w.net.account("Kim").me();
    let control = w.control();
    w.net.hold_group_copy(&w.owner.me(), &control);
    w.net.trouble_groups(&w.owner.me(), Some(GroupTrouble::Down));
    let before = w.failed(&w.owner.me());
    w.owner.invite(&w.sid, &kim, true).await.unwrap();
    until("we couldn't add Kim", || w.failed(&w.owner.me()) > before).await;
    // Our phone could.
    w.net.change_group_as(&control, &w.owner.me(), GroupChange { add_members: vec![kim.clone()], ..Default::default() });
    assert!(holds(&w.net, &control, &kim));
    Stale { w, kim }
}

/// The app closes with a removal still to do, and starts again offline.
#[tokio::test]
async fn a_removal_interrupted_by_a_restart_is_finished() {
    let dir = temp();
    let with_dir = || ClientOptions { data_dir: Some(dir.clone()), ..opts() };
    let w = world(with_dir()).await;
    let me = w.owner.me();
    w.net.trouble_groups(&me, Some(GroupTrouble::Down));
    w.owner.kick(&w.sid, &w.zed.me()).await.unwrap();
    until("a try failed", || w.failed(&me) > 0).await;
    w.owner.shutdown();
    let tries = w.failed(&me);
    let again = Client::start(Arc::new(w.net.link_device(&w.owner_b)), with_dir()).await;
    until("tried after the restart", || w.failed(&me) > tries).await;
    w.net.trouble_groups(&me, None);
    until("Zed is out of every group", || w.in_groups(&w.zed.me()) == 0).await;
    again.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

/// The same with a copy of the group that doesn't show them: what's still
/// to be made sure of is kept on disk.
#[tokio::test]
async fn a_removal_our_copy_does_not_show_outlives_a_restart() {
    let dir = temp();
    let with_dir = || ClientOptions { data_dir: Some(dir.clone()), ..opts() };
    let w = stale(with_dir()).await;
    w.owner.kick(&w.sid, &w.kim).await.unwrap();
    w.owner.shutdown();
    w.net.trouble_groups(&w.owner.me(), None);
    let again = Client::start(Arc::new(w.net.link_device(&w.owner_b)), with_dir()).await;
    until("Kim is out of the control group", || !holds(&w.net, &w.control(), &w.kim)).await;
    again.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

/// A manager kicks while the owner is away: their own client does it, at
/// once (the wait is for the owner's client, which isn't there), and
/// again when it fails.
#[tokio::test]
async fn a_managers_kick_is_carried_out_by_their_own_client() {
    let w = world(opts()).await;
    let ada = w.ada(opts()).await;
    w.owner.shutdown();
    // #staff's group isn't Ada's to change: that stays the owner's.
    let hers = [w.groups()[0], w.groups()[1]];
    w.net.trouble_groups(&ada.me(), Some(GroupTrouble::Down));
    ada.kick(&w.sid, &w.zed.me()).await.unwrap();
    until("a try failed", || w.failed(&ada.me()) > 0).await;
    w.net.trouble_groups(&ada.me(), None);
    until("Zed is out of Ada's groups", || hers.iter().all(|g| !holds(&w.net, g, &w.zed.me()))).await;
    // The owner's client comes back and does the rest.
    let owner = Client::start(Arc::new(w.net.link_device(&w.owner_b)), opts()).await;
    until("Zed is out of every group", || w.in_groups(&w.zed.me()) == 0).await;
    owner.shutdown();
}

#[tokio::test]
async fn a_managers_own_kick_does_not_wait_for_the_owners_client() {
    let w = world(opts()).await;
    let ada = w.ada(ClientOptions { admin_reconcile_delay: Duration::from_secs(3600), ..opts() }).await;
    w.owner.shutdown();
    ada.kick(&w.sid, &w.zed.me()).await.unwrap();
    until("Zed is out of the control group", || !holds(&w.net, &w.control(), &w.zed.me())).await;
}

/// Only invited (they never accepted): the invitation is taken back.
#[tokio::test]
async fn kicking_someone_only_invited_takes_the_invitation_back() {
    let w = world(opts()).await;
    let kim = w.net.account("Kim").me();
    w.net.refuse_adding(&kim, true);
    w.owner.invite(&w.sid, &kim, true).await.unwrap();
    for g in &w.groups()[..2] {
        w.net.invite_pending(g, &kim);
    }
    w.settled().await;
    w.net.trouble_groups(&w.owner.me(), Some(GroupTrouble::Down));
    let before = w.failed(&w.owner.me());
    w.owner.kick(&w.sid, &kim).await.unwrap();
    until("a try failed", || w.failed(&w.owner.me()) > before).await;
    w.net.trouble_groups(&w.owner.me(), None);
    until("Kim isn't invited any more", || w.in_groups(&kim) == 0).await;
}

/// Only asking to join, through an open link: the kick turns the request
/// down. Left there, it let them straight back in.
#[tokio::test]
async fn kicking_someone_only_asking_turns_the_request_down() {
    let w = world(opts()).await;
    w.owner.set_invites(&w.sid, InviteMode::Open).await.unwrap();
    until("the link is on", || w.net.group(&w.control()).unwrap().invite_link.is_some()).await;
    let kim_b = w.net.account("Kim");
    let kim = kim_b.me();
    w.net.refuse_adding(&kim, true);
    kim_b.join_by_link(&w.net.group(&w.control()).unwrap().invite_link.unwrap().url).await.unwrap();
    until("Kim is let in, but only asking on Signal", || w.owner.manifest(&w.sid).unwrap().is_member(&kim)).await;
    assert!(w.net.group(&w.control()).unwrap().requesting.contains(&kim));
    w.owner.kick(&w.sid, &kim).await.unwrap();
    until("Kim isn't asking any more", || w.in_groups(&kim) == 0).await;
    assert!(!w.owner.manifest(&w.sid).unwrap().is_member(&kim), "and wasn't let back in");
}

/// Losing the role that opens a channel is a removal like any other.
#[tokio::test]
async fn losing_a_role_takes_them_out_of_its_channel() {
    let w = world(opts()).await;
    let staff = w.groups()[2];
    w.net.trouble_groups(&w.owner.me(), Some(GroupTrouble::Down));
    let tries = || w.net.group_change_log().iter().filter(|(_, _, g, r)| *g == staff && r.is_err()).count();
    w.owner.set_role(&w.sid, &w.zed.me(), &w.staff, false).await.unwrap();
    until("a try failed", || tries() > 0).await;
    w.net.trouble_groups(&w.owner.me(), None);
    until("Zed is out of #staff", || !holds(&w.net, &staff, &w.zed.me())).await;
    assert_eq!(w.in_groups(&w.zed.me()), 2, "and still in the rest");
}

/// Let back in before the removal went through: they stay.
#[tokio::test]
async fn someone_let_back_in_is_not_taken_out() {
    let w = world(opts()).await;
    w.net.trouble_groups(&w.owner.me(), Some(GroupTrouble::Down));
    w.owner.kick(&w.sid, &w.zed.me()).await.unwrap();
    until("a try failed", || w.failed(&w.owner.me()) > 0).await;
    w.owner.invite(&w.sid, &w.zed.me(), true).await.unwrap();
    let kim = w.net.account("Kim").me();
    w.owner.invite(&w.sid, &kim, true).await.unwrap();
    w.net.trouble_groups(&w.owner.me(), None);
    until("Kim is in, so the groups were changed", || w.in_groups(&kim) == 2).await;
    w.settled().await;
    // #staff went with the role.
    assert!(w.groups()[..2].iter().all(|g| holds(&w.net, g, &w.zed.me())));
}

/// The owner's Mac and phone both take them out at once: one change, no
/// complaint.
#[tokio::test]
async fn two_of_our_devices_removing_at_once_agree() {
    let w = world(opts()).await;
    let phone = Client::start(Arc::new(w.net.link_device(&w.owner_b)), opts()).await;
    until("the phone has the server", || phone.manifest(&w.sid) == w.owner.manifest(&w.sid)).await;
    until("and nothing to do", || phone.pending_plan(&w.sid).is_some_and(|p| p.ops.is_empty())).await;
    let before = w.net.group_change_log().len();
    w.net.race_group_changes(2);
    phone.ban(&w.sid, &w.zed.me()).await.unwrap();
    until("Zed is out of every group", || w.in_groups(&w.zed.me()) == 0).await;
    assert!(w.net.group_change_log()[before..].iter().all(|(_, _, _, r)| r.is_ok()), "{:?}", w.net.group_change_log());
}

/// A member leaves but can't leave Signal's groups: an admin's client
/// takes them out.
#[tokio::test]
async fn a_member_who_could_not_leave_is_taken_out() {
    let w = world(opts()).await;
    let zed = Client::start(Arc::new(w.net.link_device(&w.zed)), opts()).await;
    until("Zed has the server", || zed.manifest(&w.sid).is_some()).await;
    w.net.trouble_groups(&w.zed.me(), Some(GroupTrouble::Down));
    zed.leave_server(&w.sid).await.unwrap();
    until("Zed is out of every group", || w.in_groups(&w.zed.me()) == 0).await;
}

// ------------------------------------------------- pace, and the display

fn removing(c: &Client, sid: &ServerId) -> Option<guild_core::removals::RemovingView> {
    c.members(sid.as_str()).removing
}

/// Signal wants fewer requests: nothing more goes until that's over,
/// whatever happens in the server or whoever presses Try Again.
#[tokio::test]
async fn a_rate_limit_is_waited_out() {
    let w = world(opts()).await;
    let me = w.owner.me();
    let count = || w.net.group_change_log().iter().filter(|(_, _, _, r)| r.is_err()).count();
    w.net.trouble_groups(&me, Some(GroupTrouble::Limited(Some(Duration::from_secs(3600)))));
    w.owner.kick(&w.sid, &w.zed.me()).await.unwrap();
    until("the wait shows", || removing(&w.owner, &w.sid).is_some_and(|v| v.note.contains("limiting"))).await;
    assert_eq!(count(), 1, "the first refusal ends the pass");
    let v = removing(&w.owner, &w.sid).unwrap();
    assert_eq!(v.note, "Signal is limiting how fast this device sends. sigcord will try again by itself.");
    assert_eq!(v.retry, None);
    // Each of these sets off a pass of its own.
    w.net.trouble_groups(&me, None);
    let all = w.net.group_change_log().len();
    let kim = w.net.account("Kim").me();
    w.owner.invite(&w.sid, &kim, true).await.unwrap();
    w.owner.retry_removals(&w.sid);
    w.net.set_connected(&w.owner_b, true);
    w.owner.reconcile(&w.sid).await.unwrap();
    assert_eq!(w.net.group_change_log().len(), all);
    assert_eq!(w.in_groups(&w.zed.me()), 3);
}

/// A short limit is over by itself.
#[tokio::test]
async fn after_a_rate_limit_the_removal_goes_through() {
    let w = world(opts()).await;
    w.net.trouble_groups(&w.owner.me(), Some(GroupTrouble::Limited(Some(Duration::from_millis(100)))));
    w.owner.kick(&w.sid, &w.zed.me()).await.unwrap();
    until("a try failed", || w.failed(&w.owner.me()) > 0).await;
    w.net.trouble_groups(&w.owner.me(), None);
    until("Zed is out of every group", || w.in_groups(&w.zed.me()) == 0).await;
}

/// While it's outstanding, those who may take people out see who and
/// where, with Try Again; it goes once they're out. Others see nothing.
#[tokio::test]
async fn moderators_see_a_removal_until_it_is_done() {
    let w = world(once()).await;
    let ada = w.ada(once()).await;
    let bo = Client::start(Arc::new(w.net.account("Bo")), once()).await;
    w.owner.invite(&w.sid, &bo.me(), true).await.unwrap();
    until("Bo has the server", || bo.manifest(&w.sid).is_some()).await;
    w.settled().await;
    assert_eq!(removing(&w.owner, &w.sid), None);

    w.net.trouble_groups(&w.owner.me(), Some(GroupTrouble::Down));
    w.net.trouble_groups(&ada.me(), Some(GroupTrouble::Down));
    let mut seen = w.owner.subscribe();
    w.owner.kick(&w.sid, &w.zed.me()).await.unwrap();
    until("Try Again shows", || removing(&w.owner, &w.sid).is_some_and(|v| v.retry.is_some())).await;
    let v = removing(&w.owner, &w.sid).unwrap();
    assert_eq!(v.title, "Still Being Removed");
    assert_eq!((v.people[0].name.as_str(), v.people[0].text.as_str()), ("Zed", "Still in the settings sync group, #general and #staff"));
    assert_eq!(v.note, "Signal didn't take the change yet. sigcord keeps trying by itself.");
    until("Ada sees it too", || removing(&ada, &w.sid).is_some_and(|v| v.people.iter().any(|p| p.name == "Zed"))).await;
    until("Bo has the kick", || bo.manifest(&w.sid).is_some_and(|m| !m.is_member(&w.zed.me()))).await;
    assert_eq!(removing(&bo, &w.sid), None);

    // The network is back; pressed, it goes now rather than in an hour.
    w.net.trouble_groups(&w.owner.me(), None);
    while seen.try_recv().is_ok() {}
    w.owner.retry_removals(&w.sid);
    until("Zed is out of every group", || w.in_groups(&w.zed.me()) == 0).await;
    until("nothing shows", || removing(&w.owner, &w.sid).is_none()).await;
    within("the member list is told", async {
        while !matches!(seen.recv().await, Ok(guild_core::Change::Members { .. })) {}
    })
    .await;
}

/// Someone took our Signal admin away meanwhile, so Signal refuses: not
/// tried over and over, and it says who can.
#[tokio::test]
async fn a_refused_removal_stops_and_says_who_can() {
    let w = world(opts()).await;
    let ada = w.ada(opts()).await;
    ada.shutdown();
    let general = w.groups()[1];
    w.net.revoke_admin_unheard(&general, &w.owner.me());
    let tries = || w.net.group_change_log().iter().filter(|(_, _, g, r)| *g == general && r.is_err()).count();
    w.owner.kick(&w.sid, &w.zed.me()).await.unwrap();
    let note = "You aren't a Signal admin of #general. Ada can: it happens when they next open sigcord.";
    until("only the refused one is left", || removing(&w.owner, &w.sid).is_some_and(|v| v.note == note && v.people[0].text == "Still in #general")).await;
    assert!(tries() > 0);
    assert_eq!(removing(&w.owner, &w.sid).unwrap().retry, None);
    let n = tries();
    // Twenty of the first waits.
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(tries(), n, "not tried again by itself");
}

/// The tries back off rather than hammer.
#[tokio::test]
async fn tries_back_off() {
    let w = world(opts()).await;
    w.net.trouble_groups(&w.owner.me(), Some(GroupTrouble::Down));
    w.owner.kick(&w.sid, &w.zed.me()).await.unwrap();
    until("three passes failed", || w.failed(&w.owner.me()) >= 3).await;
    let at = std::time::Instant::now();
    until("two more", || w.failed(&w.owner.me()) >= 5).await;
    // The third and fourth waits: 200 and 400 ms at least.
    assert!(at.elapsed() >= Duration::from_millis(500), "{:?}", at.elapsed());
}

/// News of the group in between, as a busy server has all the time,
/// doesn't try the same change early; asking for it does.
#[tokio::test]
async fn news_of_the_group_is_not_another_try() {
    let w = world(once()).await;
    let ada = w.ada(opts()).await;
    ada.shutdown();
    let you = w.owner.me();
    w.net.trouble_groups(&you, Some(GroupTrouble::Down));
    w.owner.kick(&w.sid, &w.zed.me()).await.unwrap();
    until("the first pass failed", || removing(&w.owner, &w.sid).is_some_and(|v| v.retry.is_some())).await;
    let n = w.failed(&you);
    for i in 0..5 {
        w.net.change_group_as(&w.control(), &ada.me(), GroupChange { description: Some(format!("news {i}")), ..Default::default() });
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(w.failed(&you), n);
    w.net.trouble_groups(&you, None);
    w.owner.retry_removals(&w.sid);
    until("out once asked again", || w.in_groups(&w.zed.me()) == 0).await;
}
