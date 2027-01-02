//! Discord's roles in a bridged server, and who they let into what
//! (`roles.rs`; docs/design/bridges.md, Discord's roles).

use super::*;
use guild_core::manifest::{ChannelKind, Manifest, Permissions, Visibility};
use guild_core::mock::GroupTrouble;

/// What the bridge's account needs there. Not Administrator.
pub(super) const RIGHTS: Permissions = Permissions(Permissions::MANAGE_WEBHOOKS.0 | Permissions::MANAGE_CHANNELS.0 | Permissions::MANAGE_ROLES.0 | Permissions::MANAGE_EMOJI.0);
pub(super) const MODS: u64 = 1;
pub(super) const STAFF: u64 = 2;
pub(super) const GENERAL: u64 = 20;
pub(super) const DEN: u64 = 21;

/// Lantern Hall, Owen's, with Ada and Ben in it, and a Discord server bridged
/// into it: #general for everyone, and #den, which only some read there.
pub(super) struct Hall {
    pub(super) net: MockNetwork,
    pub(super) account: MockBackend,
    pub(super) dir: PathBuf,
    pub(super) s: Side,
    pub(super) owen: Client,
    pub(super) ada: Client,
    pub(super) sid: ServerId,
    /// The role Owen gave the bridge.
    pub(super) bridge: RoleId,
}

pub(super) async fn hall(rights: Permissions) -> Hall {
    let dir = tmp();
    let net = MockNetwork::new();
    let account = net.account("Bridge");
    let s = start(account.clone(), &dir).await;
    let owen = Client::start(Arc::new(net.account("Owen")), opts()).await;
    let ada = Client::start(Arc::new(net.account("Ada")), opts()).await;
    let sid = owen.create_server("Lantern Hall", None).await.unwrap();
    let keepers = owen.create_role(&sid, "Staff", 0xff0000, Permissions::KICK_MEMBERS, true).await.unwrap();
    owen.invite(&sid, &ada.me(), true).await.unwrap();
    owen.invite(&sid, &account.me(), true).await.unwrap();
    let bridge = owen.create_role(&sid, "Bridge", 0, rights, false).await.unwrap();
    owen.set_role(&sid, &account.me(), &bridge, true).await.unwrap();
    let me = account.me();
    until("the bridge has its rights", || s.bridge.client.manifest(&sid).is_some_and(|m| m.members.get(&me).is_some_and(|x| x.roles.contains(&bridge)) && m.role(&keepers).is_some())).await;
    s.bridge.attach_ok.lock().unwrap().insert(1, sid.clone());
    Hall { net, account, dir, s, owen, ada, sid, bridge }
}

impl Hall {
    pub(super) async fn bridge(&self) -> Value {
        self.s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "attach": "Lantern Hall", "channels": [{"id": GENERAL, "name": "den-talk"}, {"id": DEN, "name": "den", "private": true}]})).await
    }

    /// Discord's picture: Mods above Staff, and who reads #den.
    pub(super) async fn roles(&self, readers: &[u64]) -> Value {
        self.s.call("roles", picture(readers)).await
    }

    pub(super) fn m(&self) -> Manifest {
        self.s.bridge.client.manifest(&self.sid).unwrap()
    }

    pub(super) fn named(&self, role: &str) -> RoleId {
        self.m().roles.iter().find(|r| r.name == role).unwrap_or_else(|| panic!("no role {role}")).id.clone()
    }

    pub(super) fn den(&self) -> guild_core::manifest::Channel {
        self.m().channels.iter().find(|c| c.name == "den").unwrap().clone()
    }

    pub(super) fn in_den(&self, who: &Aci) -> bool {
        self.net.group(&self.den().group.id).is_some_and(|g| g.members.contains(who))
    }

    pub(super) async fn give(&self, who: &Aci, role: &RoleId, on: bool) {
        until("Owen has the role", || self.owen.manifest(&self.sid).is_some_and(|m| m.role(role).is_some())).await;
        self.owen.set_role(&self.sid, who, role, on).await.unwrap();
        until("and the bridge what he did", || self.m().members[who].roles.contains(role) == on).await;
    }

    /// Into #den, as Fletcher does while it's private there.
    pub(super) async fn post(&self, id: u64) -> Value {
        self.s.call("post", json!({"channel": DEN, "id": id, "author": {"name": "Dee"}, "content": format!("secret {id}"), "private": true})).await
    }

    pub(super) async fn posted(&self, id: u64) -> Value {
        for _ in 0..500 {
            let r = self.post(id).await;
            if r.get("later").is_none() {
                return r;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("it waits for ever: {}", self.post(id).await);
    }

    pub(super) async fn restart(self) -> Hall {
        self.s.stop().await;
        let s = start(self.account.clone(), &self.dir).await;
        Hall { s, ..self }
    }

    pub(super) async fn end(self) {
        self.s.stop().await;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub(super) fn picture(readers: &[u64]) -> Value {
    json!({
        "guild": 1,
        "roles": [
            {"id": MODS, "name": "Mods", "color": 0x00ff00, "position": 5, "hoist": true},
            {"id": STAFF, "name": "staff", "position": 3, "mentionable": true},
        ],
        "channels": [{"id": GENERAL, "everyone": true}, {"id": DEN, "roles": readers}],
    })
}

fn readers(roles: &[&RoleId]) -> Visibility {
    Visibility::Roles(roles.iter().map(|r| (*r).clone()).collect())
}

/// Discord's roles are made in Lantern without a permission, below its own,
/// and as they are on Discord; its own of the same name stays apart. #den is
/// for the bridge alone until the roles are there, then for exactly those that
/// read it, and the bridge's account is never an administrator. What it takes
/// to be let in is a role, from whoever may give them in Lantern.
#[tokio::test]
async fn private_channels_open_to_the_roles_that_read_them() {
    let h = hall(RIGHTS).await;
    let before = h.owen.manifest(&h.sid).unwrap();
    let r = h.bridge().await;
    assert!(r["skipped"].as_array().unwrap().is_empty() && r["missing"].as_array().unwrap().is_empty(), "no Administrator needed: {r}");
    let own = h.named("Discord bridge");
    assert_eq!(h.den().visibility, readers(&[&own]), "closed at first");
    assert!(h.post(100).await["later"].is_u64(), "and takes no post before its readers are compared");

    let r = h.roles(&[MODS]).await;
    let (mods, staff) = (h.named("Mods"), h.named("staff (Discord)"));
    assert_eq!((r["roles"].clone(), r["open"].clone(), r["admins"].clone(), r["clash"].clone(), r["changed"].clone()), (json!(2), json!(["21"]), json!([]), json!(["2"]), json!(true)), "{r}");
    assert_eq!(h.den().visibility, readers(&[&own, &mods]));
    let m = h.m();
    let order: Vec<&str> = m.sorted_roles().iter().map(|r| r.name.as_str()).collect();
    assert_eq!(order, ["Bridge", "Staff", "Mods", "staff (Discord)", "Discord bridge"], "below Lantern's own, in Discord's order");
    let was = m.role(&mods).unwrap();
    assert_eq!((was.color, was.hoist, was.mentionable, was.permissions), (0x00ff00, true, false, Permissions::NONE));
    assert!(m.role(&staff).unwrap().mentionable && m.role(&staff).unwrap().permissions == Permissions::NONE);
    for r in &before.roles {
        assert_eq!(m.role(&r.id), Some(r), "Lantern's own are as they were");
    }
    for (who, was) in before.members.iter().filter(|(a, _)| **a != h.account.me()) {
        assert_eq!(&m.members[who].roles, &was.roles, "and nobody is given any");
    }

    // The same picture: nothing to do.
    let v = m.version;
    assert_eq!((h.roles(&[MODS]).await["changed"].clone(), h.m().version), (json!(false), v));

    // Owen gives Ada the role: she's in, and reads what's posted.
    assert!(!h.in_den(&h.ada.me()));
    h.give(&h.ada.me(), &mods, true).await;
    until("Ada is in #den", || h.in_den(&h.ada.me())).await;
    let at = h.posted(100).await["sent_at"].as_u64().unwrap();
    let den = h.den().group.id;
    until("and reads it", || h.ada.messages(&den, 50, None).iter().any(|m| m.sent_at == at)).await;

    // Renamed, recoloured, moved on Discord: here too.
    let mut p = picture(&[MODS]);
    p["roles"] = json!([{"id": MODS, "name": "Wardens", "color": 7, "position": 2}, {"id": STAFF, "name": "Crew", "position": 3}]);
    h.s.call("roles", p.clone()).await;
    let m = h.m();
    assert_eq!((m.role(&mods).unwrap().name.as_str(), m.role(&mods).unwrap().color, m.role(&staff).unwrap().name.as_str()), ("Wardens", 7, "Crew"));
    assert!(m.role(&staff).unwrap().position > m.role(&mods).unwrap().position);
    // Deleted there: gone here, and with it what it opened. Not while
    // somebody above the bridge has it, but it opens nothing and nobody else
    // keeps it.
    h.give(&h.owen.me(), &mods, true).await;
    p["roles"] = json!([{"id": STAFF, "name": "Crew"}]);
    p["channels"] = json!([{"id": DEN, "roles": [STAFF]}]);
    let r = h.s.call("roles", p.clone()).await;
    assert_eq!((r["leftover"].clone(), h.den().visibility), (json!(1), readers(&[&own, &staff])), "{r}");
    assert!(h.m().members[&h.ada.me()].roles.is_empty());
    until("Ada is out", || !h.in_den(&h.ada.me())).await;
    h.give(&h.owen.me(), &mods, false).await;
    let r = h.s.call("roles", p).await;
    assert_eq!((r["roles"].clone(), r["leftover"].clone()), (json!(1), json!(0)));
    assert!(h.m().role(&mods).is_none());
    h.end().await;
}

/// Fewer roles read it on Discord: whoever that puts out is out of the Signal
/// group before the next post goes in, also if Signal doesn't take the change
/// for a while. The post isn't lost, and other channels' go on.
#[tokio::test]
async fn a_post_waits_until_those_put_out_are_out() {
    let h = hall(RIGHTS).await;
    h.bridge().await;
    h.roles(&[MODS, STAFF]).await;
    let (mods, staff) = (h.named("Mods"), h.named("staff (Discord)"));
    h.give(&h.ada.me(), &mods, true).await;
    until("Ada is in #den", || h.in_den(&h.ada.me())).await;
    h.posted(100).await;

    h.net.trouble_groups(&h.account.me(), Some(GroupTrouble::Down));
    h.net.trouble_groups(&h.owen.me(), Some(GroupTrouble::Down));
    h.roles(&[STAFF]).await;
    assert_eq!(h.den().visibility, readers(&[&h.named("Discord bridge"), &staff]));
    for _ in 0..5 {
        let r = h.post(101).await;
        assert!(r["later"].is_u64() && r["why"].as_str().unwrap().contains("Signal group"), "{r}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let edit = h.s.call("edit", json!({"id": 100, "author": {"name": "Dee"}, "content": "more", "private": true})).await;
    assert!(edit["later"].is_u64(), "nor an edit");
    let video = h.s.call("card_video", json!({"id": 100, "url": "https://example.org/owls", "path": "", "private": true})).await;
    assert!(video["later"].is_u64(), "nor a card's video");
    let old = h.s.call("history", json!({"channel": DEN, "items": [{"id": 90, "author": {"name": "Dee"}, "content": "old"}], "private": true})).await;
    assert!(old["later"].is_u64(), "nor what's copied");
    let general = h.s.call("post", json!({"channel": GENERAL, "id": 102, "author": {"name": "Dee"}, "content": "hi", "private": false})).await;
    assert!(general["sent_at"].is_u64(), "#general doesn't wait: {general}");
    h.net.trouble_groups(&h.account.me(), None);
    h.net.trouble_groups(&h.owen.me(), None);
    let at = h.posted(101).await["sent_at"].as_u64().unwrap();
    assert!(!h.in_den(&h.ada.me()));
    let den = h.den().group.id;
    assert!(!h.ada.messages(&den, 50, None).iter().any(|m| m.sent_at == at), "Ada never had it");
    h.end().await;
}

/// After a restart nothing goes in by what was known before it: Fletcher's
/// picture comes first, and what it narrows is done. An unbridged channel is
/// compared again before it goes on, too.
#[tokio::test]
async fn nothing_goes_in_before_the_first_picture() {
    let h = hall(RIGHTS).await;
    h.bridge().await;
    h.roles(&[MODS]).await;
    h.give(&h.ada.me(), &h.named("Mods"), true).await;
    until("Ada is in #den", || h.in_den(&h.ada.me())).await;
    h.posted(100).await;
    let h = h.restart().await;
    let r = h.post(101).await;
    assert!(r["later"].is_u64() && r["why"].as_str().unwrap().contains("compared"), "{r}");
    assert!(h.in_den(&h.ada.me()), "nobody is put out for it: what's there stays as it is");
    h.roles(&[]).await;
    h.posted(101).await;
    assert!(!h.in_den(&h.ada.me()));

    h.s.call("unmirror", json!({"guild": 1, "channels": [DEN]})).await;
    h.bridge().await;
    assert!(h.post(102).await["later"].is_u64(), "bridged again: compared first");
    // A Fletcher from before the roles says nothing of who reads it there:
    // to one that's open to roles it can't post.
    h.roles(&[MODS]).await;
    let old = json!({"channel": DEN, "id": 103, "author": {"name": "Dee"}, "content": "hi"});
    assert!(h.s.bridge.handle("post", old.clone()).await.unwrap_err().contains("version of Fletcher"));
    h.roles(&[]).await;
    assert!(h.s.call("post", old).await["sent_at"].is_u64(), "one for admins only goes on as it did");
    h.end().await;
}

/// What somebody in the server chose stays, and is said: who reads a channel,
/// a role they deleted (until an admin asks for it again), a permission they
/// gave one. The bridge's own role stays its alone.
#[tokio::test]
async fn whats_chosen_there_stays() {
    let h = hall(RIGHTS).await;
    h.bridge().await;
    h.roles(&[MODS]).await;
    let (mods, staff, own) = (h.named("Mods"), h.named("staff (Discord)"), h.named("Discord bridge"));
    until("Owen has it all", || h.owen.manifest(&h.sid).is_some_and(|m| m.channels.iter().any(|c| c.name == "den" && c.visibility == readers(&[&mods, &own])))).await;

    // A role deleted here isn't made again, nor is the channel somebody's
    // choice for it.
    h.owen.delete_role(&h.sid, &mods).await.unwrap();
    until("the bridge knows", || h.m().role(&mods).is_none()).await;
    let r = h.roles(&[MODS, STAFF]).await;
    assert_eq!((r["deleted"].clone(), r["hand"].clone(), r["open"].clone()), (json!(["1"]), json!([]), json!(["21"])), "{r}");
    assert_eq!(h.den().visibility, readers(&[&staff, &own]));
    let mut p = picture(&[MODS]);
    p["remake"] = json!(true);
    assert_eq!(h.s.call("roles", p).await["deleted"], json!([]));
    let again = h.named("Mods");
    assert!(again != mods && h.den().visibility == readers(&[&again, &own]), "asked for, it's made again, and nobody has it");

    // The readers, by hand.
    let den = h.den().id;
    until("Owen has it", || h.owen.manifest(&h.sid).is_some_and(|m| m.role(&again).is_some())).await;
    h.owen.edit(&h.sid, |m| {
        m.channels.iter_mut().find(|c| c.id == den).unwrap().visibility = readers(&[&staff, &own]);
        Ok(())
    })
    .await
    .unwrap();
    until("the bridge knows", || h.den().visibility == readers(&[&staff, &own])).await;
    let r = h.roles(&[MODS]).await;
    assert_eq!((r["hand"].clone(), h.den().visibility), (json!(["21"]), readers(&[&staff, &own])), "{r}");
    h.bridge().await;
    h.roles(&[]).await;
    assert_eq!(h.den().visibility, readers(&[&staff, &own]), "also when it's bridged again");
    assert!(h.post(100).await["sent_at"].is_u64(), "and it's bridged as before");
    h.s.bridge.compared.lock().unwrap().clear();
    assert!(h.post(101).await["later"].is_u64(), "whose roles are right is asked first there too");
    h.roles(&[]).await;
    h.posted(101).await;

    // The bridge's own role, given to Ada, would have her read everything.
    h.give(&h.ada.me(), &own, true).await;
    h.roles(&[]).await;
    assert!(!h.m().members[&h.ada.me()].roles.contains(&own));
    h.end().await;
}

/// A channel of Lantern's own that everyone there reads, when its Discord
/// channel turns private: it's not the bridge's to close, so nothing more
/// goes in, and that's said. One the bridge made is closed.
#[tokio::test]
async fn a_channel_that_turns_private_takes_nothing_everyone_reads() {
    let h = hall(RIGHTS).await;
    let town = h.owen.create_channel(&h.sid, "town", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    until("the bridge is in #town", || h.m().channel(&town).is_some_and(|c| h.s.bridge.client.group_info(&c.group.id).is_some_and(|g| g.members.contains(&h.account.me())))).await;
    h.s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "attach": "Lantern Hall", "channels": [{"id": GENERAL, "name": "town"}, {"id": DEN, "name": "den"}]})).await;
    let post = |channel: u64, id: u64, private: bool| h.s.call("post", json!({"channel": channel, "id": id, "author": {"name": "Dee"}, "content": "x", "private": private}));
    assert!(post(GENERAL, 100, false).await["sent_at"].is_u64() && post(DEN, 101, false).await["sent_at"].is_u64(), "no picture needed for what everyone reads on Discord");
    until("Ada is in both", || h.in_den(&h.ada.me())).await;
    // Private there from here on, and no picture came yet.
    assert!(post(DEN, 102, true).await["later"].is_u64());
    assert_eq!(post(GENERAL, 103, true).await, json!({"held": true}));
    let mut p = picture(&[]);
    p["channels"] = json!([{"id": GENERAL, "roles": [MODS]}, {"id": DEN, "roles": []}]);
    let r = h.s.call("roles", p).await;
    assert_eq!((r["held"].clone(), r["admins"].clone()), (json!(["20"]), json!(["21"])), "{r}");
    assert_eq!(h.m().channel(&town).unwrap().visibility, Visibility::Everyone, "Lantern's own is never changed");
    assert_eq!(post(GENERAL, 103, true).await, json!({"held": true}));
    h.posted(102).await;
    assert!(!h.in_den(&h.ada.me()));
    assert!(post(GENERAL, 104, false).await["sent_at"].is_u64(), "open again there: on it goes");
    h.end().await;
}

/// Bridged while the account was an administrator, channels for admins only
/// and all: it says what it needs instead and whether it can do without, and
/// once that's taken away everything goes on.
#[tokio::test]
async fn administrator_can_be_taken_away_again() {
    let h = hall(Permissions::ADMINISTRATOR).await;
    h.bridge().await;
    // As a bridge from before the roles left it.
    let den = h.den().id;
    h.s.bridge.client.edit(&h.sid, |m| {
        m.channels.iter_mut().find(|c| c.id == den).unwrap().visibility = readers(&[]);
        Ok(())
    })
    .await
    .unwrap();
    let mut st = h.s.bridge.state();
    let g = st.guilds.get_mut(&1).unwrap();
    g.roles = Default::default();
    g.channels.get_mut(&DEN).unwrap().readers = None;
    h.s.bridge.save(st).unwrap();
    let status = h.s.call("status", json!({})).await["guilds"][0]["administrator"].clone();
    assert_eq!(status, json!({"give": ["manage_webhooks", "manage_channels", "manage_roles", "manage_emoji"], "blind": ["21"]}), "not yet");

    let r = h.roles(&[MODS]).await;
    assert_eq!((r["open"].clone(), r["hand"].clone(), r["administrator"]["blind"].clone()), (json!(["21"]), json!([]), json!([])), "{r}");
    h.owen.edit_role(&h.sid, &h.bridge, guild_core::client::RoleEdit { permissions: Some(RIGHTS), ..Default::default() }).await.unwrap();
    until("it's an administrator no more", || !h.m().permissions_of(&h.account.me()).contains(Permissions::ADMINISTRATOR)).await;
    assert!(h.s.call("status", json!({})).await["guilds"][0]["administrator"].is_null());
    h.posted(100).await;
    let r = h.roles(&[STAFF]).await;
    assert_eq!((r["changed"].clone(), r["missing"].clone()), (json!(true), json!([])));
    h.posted(101).await;
    assert!(h.in_den(&h.account.me()));
    // And it takes on another channel, with all of what it said to give it.
    let more = |rights: Permissions| {
        let (h, n) = (&h, 22 + rights.contains(Permissions::MANAGE_WEBHOOKS) as u64);
        async move {
            h.owen.edit_role(&h.sid, &h.bridge, guild_core::client::RoleEdit { permissions: Some(rights), ..Default::default() }).await.unwrap();
            until("the bridge knows", || h.m().role(&h.bridge).is_some_and(|r| r.permissions == rights)).await;
            h.s.bridge.handle("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "attach": "Lantern Hall", "channels": [{"id": n, "name": format!("attic {n}"), "private": true}]})).await
        }
    };
    let marked = || h.m().bridges[0].channels.as_ref().map_or(0, |c| c.len());
    let before = marked();
    let r = more(Permissions(RIGHTS.0 & !Permissions::MANAGE_WEBHOOKS.0)).await.unwrap();
    assert_eq!((r["missing"].clone(), marked()), (json!(["manage_webhooks"]), before), "it isn't marked as bridged, which is why it asks for Manage webhooks");
    let r = more(RIGHTS).await.unwrap();
    assert_eq!((r["missing"].clone(), marked()), (json!([]), before + 2));
    h.end().await;
}

/// Without Manage roles there are none, and what's private stays closed; what
/// has to close closes all the same.
#[tokio::test]
async fn without_manage_roles_nothing_opens() {
    let h = hall(Permissions(Permissions::MANAGE_WEBHOOKS.0 | Permissions::MANAGE_CHANNELS.0)).await;
    h.s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "attach": "Lantern Hall", "channels": [{"id": DEN, "name": "den"}]})).await;
    assert_eq!(h.den().visibility, Visibility::Everyone);
    let before = h.m().roles.clone();
    let r = h.roles(&[MODS]).await;
    assert_eq!((r["missing"].clone(), r["roles"].clone(), r["admins"].clone()), (json!(["manage_roles", "manage_emoji"]), json!(0), json!(["21"])), "{r}");
    assert_eq!((h.den().visibility, h.m().roles.clone()), (readers(&[]), before));
    // Given it: all there with the next picture, no command needed.
    h.owen.edit_role(&h.sid, &h.bridge, guild_core::client::RoleEdit { permissions: Some(RIGHTS), ..Default::default() }).await.unwrap();
    until("it may make roles", || h.m().permissions_of(&h.account.me()).contains(Permissions::MANAGE_ROLES)).await;
    assert_eq!(h.roles(&[MODS]).await["open"], json!(["21"]));
    h.end().await;
}

/// Detached and attached again: the roles and channels the bridge made are
/// its own still, so they're kept in step again rather than left open to
/// whoever had a role.
#[tokio::test]
async fn attached_again_its_roles_are_still_its_own() {
    let h = hall(RIGHTS).await;
    h.bridge().await;
    h.roles(&[MODS]).await;
    let mods = h.named("Mods");
    let u = h.s.call("unmirror", json!({"guild": 1})).await;
    assert_eq!(u["detached"], json!(true));
    assert!(h.m().role(&mods).is_some(), "nothing is deleted");
    h.s.bridge.attach_ok.lock().unwrap().insert(1, h.sid.clone());
    let r = h.bridge().await;
    assert_eq!(r["channels"]["21"]["made"], json!(true), "{r}");
    let r = h.roles(&[STAFF]).await;
    assert_eq!((r["roles"].clone(), r["hand"].clone(), h.named("Mods")), (json!(2), json!([]), mods), "{r}");
    assert_eq!(h.den().visibility, readers(&[&h.named("staff (Discord)"), &h.named("Discord bridge")]));
    h.end().await;
}

/// A server the bridge made: the same, without a role of its own, as it owns
/// it. Mirroring it again leaves a channel open to its roles.
#[tokio::test]
async fn in_its_own_server_too() {
    let dir = tmp();
    let net = MockNetwork::new();
    let s = start(net.account("Bridge"), &dir).await;
    let guild = |private: bool| json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": GENERAL, "name": "general"}, {"id": DEN, "name": "den", "private": private}]});
    let r = s.call("mirror", guild(false)).await;
    let sid = ServerId(r["server"].as_str().unwrap().into());
    let den = || s.bridge.client.manifest(&sid).unwrap().channels.iter().find(|c| c.name == "den").unwrap().visibility.clone();
    assert_eq!(den(), Visibility::Everyone);
    s.call("mirror", guild(true)).await;
    assert_eq!(den(), readers(&[]), "private there since: closed");
    let r = s.call("roles", picture(&[MODS])).await;
    assert_eq!((r["open"].clone(), r["administrator"].clone()), (json!(["21"]), Value::Null), "{r}");
    let m = s.bridge.client.manifest(&sid).unwrap();
    assert_eq!(m.roles.len(), 2);
    let mods = m.roles.iter().find(|r| r.name == "Mods").unwrap().id.clone();
    assert_eq!(den(), readers(&[&mods]));
    s.call("mirror", guild(true)).await;
    assert_eq!(den(), readers(&[&mods]), "mirrored again: as it was");
    s.call("mirror", guild(false)).await;
    assert_eq!(den(), Visibility::Everyone);
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// On signal-cli's JSON rather than the mock: whoever loses a role is taken
/// out of the Signal group by a change signal-cli is given, and a post waits
/// for it, through one that fails.
#[tokio::test]
async fn signal_cli_takes_them_out_first() {
    use guild_signalcli::{SignalCliBackend, SignalCliOptions};
    let dir = tmp();
    std::fs::create_dir_all(&dir).unwrap();
    let fake = format!("{}/../guild-signalcli/tests/fake_signal_cli.py", env!("CARGO_MANIFEST_DIR"));
    let o = SignalCliOptions { binary: "env".into(), prefix_args: vec!["python3".into(), "-I".into(), fake], timeout: support::WAIT, direct: true, ..Default::default() };
    let cli = Arc::new(SignalCliBackend::start(o).await.unwrap());
    let s = start_on(cli.clone(), &dir).await;
    let bob = Aci("00000000-0000-4000-8000-00000000000b".into());
    let r = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": GENERAL, "name": "general"}, {"id": DEN, "name": "den", "private": true}]})).await;
    let (sid, den) = (ServerId(r["server"].as_str().unwrap().into()), group_of(&r, "21"));
    s.call("roles", picture(&[MODS, STAFF])).await;
    let c = &s.bridge.client;
    c.invite(&sid, &bob, true).await.unwrap();
    let mods = c.manifest(&sid).unwrap().roles.iter().find(|r| r.name == "Mods").unwrap().id.clone();
    c.set_role(&sid, &bob, &mods, true).await.unwrap();
    let members = || async {
        let l = cli.call("listGroups", json!({}), support::WAIT).await.unwrap();
        l.as_array().unwrap().iter().find(|g| g["id"] == den.to_base64()).unwrap()["members"].as_array().unwrap().iter().map(|m| m["uuid"].as_str().unwrap().to_string()).collect::<Vec<_>>()
    };
    support::until_async("Bob is in #den's Signal group", || async { members().await.contains(&bob.0) }).await;
    until("and the bridge knows", || c.group_info(&den).is_some_and(|g| g.members.contains(&bob))).await;

    cli.call("fakeFail", json!({"method": "updateGroup", "n": 2}), support::WAIT).await.unwrap();
    s.call("roles", picture(&[STAFF])).await;
    let post = || s.call("post", json!({"channel": DEN, "id": 100, "author": {"name": "Dee"}, "content": "secret", "private": true}));
    let mut waited = 0;
    while post().await["later"].is_u64() {
        waited += 1;
        assert!(waited < 3000, "it waits for ever");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(waited > 0);
    assert!(!members().await.contains(&bob.0), "out before the post went in");
    let sent = cli.call("fakeSent", json!({}), support::WAIT).await.unwrap();
    assert_eq!(sent.as_array().unwrap().iter().filter(|m| m["to"] == den.to_base64() && m["message"].as_str().is_some_and(|t| t.contains("secret"))).count(), 1);
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// As many roles as Discord allows, with names as long as it allows, and 27
/// channels each read by half of them: it all goes, and an app that knows
/// nothing of it yet gets it whole.
#[tokio::test]
async fn as_many_roles_as_discord_allows() {
    const ROLES: u64 = 249; // and @everyone
    let h = hall(RIGHTS).await;
    let channels: Vec<Value> = (0..27).map(|i| json!({"id": 1000 + i, "name": format!("private-{i}"), "private": true})).collect();
    h.s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "attach": "Lantern Hall", "channels": channels})).await;
    // Nothing in them that packs well.
    let names: Vec<String> = (0..=ROLES).map(|i| format!("{i:03} {}", (0..3).map(|_| uuid::Uuid::new_v4().simple().to_string()).collect::<String>())).collect();
    let name = |i: u64| names[i as usize].clone();
    let roles: Vec<Value> = (1..=ROLES).map(|i| json!({"id": i, "name": name(i), "color": i, "position": i})).collect();
    let reads: Vec<Value> = (0..27).map(|c| json!({"id": 1000 + c, "roles": (1..=ROLES).filter(|r| (r + c) % 2 == 0).collect::<Vec<_>>()})).collect();
    let before = h.net.chat_attempts(&h.account.me(), &h.m().control_group.id).len();
    let r = h.s.call("roles", json!({"guild": 1, "roles": roles, "channels": reads})).await;
    let messages = h.net.chat_attempts(&h.account.me(), &h.m().control_group.id).len() - before;
    assert!(messages < 60, "{messages} messages to everyone for it");
    assert_eq!((r["roles"].clone(), r["open"].as_array().unwrap().len()), (json!(ROLES), 27), "{r}");
    let m = h.m();
    for c in 0..27u64 {
        let ch = m.channels.iter().find(|x| x.name == format!("private-{c}")).unwrap();
        let Visibility::Roles(who) = &ch.visibility else { panic!("open to everyone") };
        let who: std::collections::BTreeSet<String> = who.iter().map(|r| m.role(r).unwrap().name.clone()).filter(|n| n != "Discord bridge").collect();
        assert_eq!(who, (1..=ROLES).filter(|r| (r + c) % 2 == 0).map(name).collect());
    }
    until("Owen has them all", || h.owen.manifest(&h.sid).as_ref() == Some(&m)).await;
    let new = Client::start(Arc::new(h.net.account("New")), opts()).await;
    h.owen.invite(&h.sid, &new.me(), true).await.unwrap();
    until("and so has somebody new", || new.manifest(&h.sid).is_some_and(|m| m.roles.len() as u64 > ROLES)).await;
    h.end().await;
}
