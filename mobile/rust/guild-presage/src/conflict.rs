//! Changing a group that someone else is changing too. Signal's group
//! server takes a change only if it names the next revision; when another
//! one took it first (another admin's, or our account's other device
//! reconciling the same manifest change), it answers 409. Signal's apps
//! then fetch the group again, rebuild the change against it, and send
//! what's left; nothing left counts as done. Every change to a group goes
//! through [`change_group`], with guild-core's tries and pauses
//! (`group_retry.rs`; see DESIGN.md, Reconciliation).

use crate::admin::{service_err, Admin};
use guild_core::backend::{BResult, BackendError};
use guild_core::group_retry::retry_conflicts;
use presage::libsignal_service::groups_v2::{Group, GroupInviteLink, GroupJoinInfo};
use presage::libsignal_service::push_service::ServiceError;
use presage::proto::group_change::Actions;
use std::cell::RefCell;

/// The group server, for one group: its state as we may build on it, and
/// taking a change. A trait so tests can play the server offline.
pub(crate) trait GroupServer {
    type State;
    async fn fetch(&mut self) -> BResult<Self::State>;
    async fn modify(&mut self, actions: Actions) -> BResult<()>;
}

/// The group server's answer to a change: 409, another change took its
/// revision first; the rest as for any request.
pub(crate) fn modify_err(e: ServiceError) -> BackendError {
    match e {
        ServiceError::UnhandledResponseCode { status, .. } if status.as_u16() == 409 => BackendError::Conflict,
        e => service_err(e),
    }
}

/// A group we're in.
pub(crate) struct Member<'a> {
    pub admin: &'a mut Admin,
    pub mk: [u8; 32],
}

impl GroupServer for Member<'_> {
    type State = Group;
    async fn fetch(&mut self) -> BResult<Group> {
        self.admin.fetch(&self.mk).await
    }
    async fn modify(&mut self, actions: Actions) -> BResult<()> {
        self.admin.gm.modify_group(&mut rand::rng(), &self.mk, actions).await.map_err(modify_err)?;
        Ok(())
    }
}

/// A group we're joining through its link: what the link shows of it.
pub(crate) struct Joiner<'a> {
    pub admin: &'a mut Admin,
    pub link: &'a GroupInviteLink,
}

impl GroupServer for Joiner<'_> {
    type State = GroupJoinInfo;
    async fn fetch(&mut self) -> BResult<GroupJoinInfo> {
        self.admin.gm.group_join_info(&mut rand::rng(), self.link).await.map_err(service_err)
    }
    async fn modify(&mut self, actions: Actions) -> BResult<()> {
        self.admin.gm.modify_group_from_invite_link(&mut rand::rng(), self.link, actions).await.map_err(modify_err)?;
        Ok(())
    }
}

/// Fetch the group, `build` the change against it, send it; when it
/// meets another change, all of it again. `build` giving None: nothing
/// left to do, which is success. Gives the state the change that landed
/// was built on, or None if there was nothing to do.
// The tries run one after another, so the cell is never borrowed twice.
#[allow(clippy::await_holding_refcell_ref)]
pub(crate) async fn change_group<S: GroupServer>(
    server: &mut S,
    build: impl AsyncFnMut(&mut S, &S::State) -> BResult<Option<Actions>>,
) -> BResult<Option<S::State>> {
    // Each try borrows the server and `build` in turn.
    let cell = &RefCell::new((server, build));
    retry_conflicts(move || async move {
        let mut guard = cell.borrow_mut();
        let (server, build) = &mut *guard;
        let state = server.fetch().await?;
        let Some(actions) = build(server, &state).await? else { return Ok(None) };
        server.modify(actions).await?;
        Ok(Some(state))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::admin::{build_actions, guild_access_control};
    use guild_core::backend::GroupChange;
    use guild_core::ids::Aci;
    use presage::libsignal_service::groups_v2::{GroupChange as Gc, GroupOperations, Member as GMember, Role};
    use presage::libsignal_service::prelude::{GroupMasterKey, GroupSecretParams, ProfileKey, ProtobufMessage};
    use presage::libsignal_service::protocol::Aci as LAci;
    use presage::libsignal_service::zkgroup::profiles::ExpiringProfileKeyCredential;
    use presage::libsignal_service::zkgroup::{ServerSecretParams, Timestamp};
    use presage::proto;
    use uuid::Uuid;

    fn ops(mk: &[u8; 32]) -> GroupOperations {
        GroupOperations::new(GroupSecretParams::derive_from_master_key(GroupMasterKey::new(*mk)))
    }

    fn today() -> Timestamp {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        Timestamp::from_epoch_seconds(now / 86400 * 86400)
    }

    /// Plays Signal's zkgroup server: a profile key credential.
    fn issue(server: &ServerSecretParams, aci: LAci) -> ExpiringProfileKeyCredential {
        let key = ProfileKey::create(rand::random());
        let spp = server.get_public_params();
        let ctx = spp.create_profile_key_credential_request_context(rand::random(), aci, key);
        let expires = Timestamp::from_epoch_seconds(today().epoch_seconds() + 5 * 86400);
        let resp = server.issue_expiring_profile_key_credential(rand::random(), &ctx.get_request(), aci, key.get_commitment(aci), expires).unwrap();
        spp.receive_expiring_profile_key_credential(&ctx, &resp, today()).unwrap()
    }

    fn member(a: LAci, role: Role) -> GMember {
        GMember { aci: a, role, profile_key: ProfileKey::create(rand::random()), joined_at_version: 0, label: None, label_emoji: None }
    }

    /// Signal's group server for one group, offline: a change must name
    /// the next revision (else 409), and `between` lands changes by others
    /// between someone's fetch and their write.
    struct FakeServer {
        mk: [u8; 32],
        me: LAci,
        group: Group,
        between: Vec<Box<dyn FnOnce(&mut Group)>>,
        fetches: u32,
        writes: Vec<u32>,
        refused: u32,
        /// People no profile key is known for.
        keyless: Vec<LAci>,
    }

    impl FakeServer {
        fn new(me: LAci, version: u32) -> FakeServer {
            let group = Group {
                title: "🦉 Night Owls · #general".into(),
                avatar: String::new(),
                disappearing_messages_timer: None,
                access_control: Some(guild_access_control()),
                version,
                members: vec![member(me, Role::Administrator)],
                members_pending_profile_key: vec![],
                members_pending_admin_approval: vec![],
                invite_link_password: vec![],
                description_text: None,
                announcements_only: false,
                members_banned: vec![],
                terminated: false,
            };
            FakeServer { mk: rand::random(), me, group, between: vec![], fetches: 0, writes: vec![], refused: 0, keyless: vec![] }
        }

        /// Someone else's change: a member added at the next revision.
        fn someone_adds(&mut self, who: LAci) {
            self.between.push(Box::new(move |g: &mut Group| {
                g.members.push(member(who, Role::Default));
                g.version += 1;
            }));
        }
    }

    impl GroupServer for FakeServer {
        type State = Group;
        async fn fetch(&mut self) -> BResult<Group> {
            self.fetches += 1;
            let seen = self.group.clone();
            if !self.between.is_empty() {
                let land = self.between.remove(0);
                land(&mut self.group);
            }
            Ok(seen)
        }
        async fn modify(&mut self, actions: Actions) -> BResult<()> {
            if actions.version != self.group.version + 1 {
                self.refused += 1;
                return Err(modify_err(ServiceError::UnhandledResponseCode {
                    status: reqwest::StatusCode::CONFLICT,
                    body: String::new(),
                }));
            }
            // What the server checks and signs; then apply what we test.
            let mut signed = actions.clone();
            let secret = GroupSecretParams::derive_from_master_key(GroupMasterKey::new(self.mk));
            signed.group_id = secret.get_group_identifier().to_vec();
            signed.source_user_id = ops(&self.mk).build_remove_member_action(self.me).unwrap().deleted_user_id;
            let change = proto::GroupChange { actions: signed.encode_to_vec(), server_signature: vec![], change_epoch: 0 };
            let (roles, rest): (Vec<_>, Vec<_>) = ops(&self.mk)
                .decrypt_group_change(change)
                .unwrap()
                .changes
                .into_iter()
                .partition(|c| matches!(c, Gc::ModifyMemberRole { .. }));
            // Roles last: a new admin is added, then promoted.
            for c in rest.into_iter().chain(roles) {
                match c {
                    Gc::NewMember(m) => self.group.members.push(member(m.aci, m.role)),
                    Gc::ModifyMemberRole { aci, role } => self.group.members.iter_mut().filter(|m| m.aci == aci).for_each(|m| m.role = role),
                    Gc::DeleteMember(a) => self.group.members.retain(|m| m.aci != a),
                    Gc::Title(t) => self.group.title = t,
                    other => panic!("not played here: {other:?}"),
                }
            }
            self.group.version = actions.version;
            self.writes.push(actions.version);
            Ok(())
        }
    }

    fn gaci(a: LAci) -> Aci {
        crate::mapping::aci_of(a.into())
    }

    fn laci() -> LAci {
        LAci::from(Uuid::new_v4())
    }

    /// update_group's build: adds with credentials (here from a local
    /// zkgroup server), then the rest of the change.
    async fn update(s: &mut FakeServer, zk: &ServerSecretParams, change: &GroupChange) -> BResult<Option<Group>> {
        let spp = zk.get_public_params();
        change_group(s, async |s: &mut FakeServer, current: &Group| {
            let known = |a: LAci| (!s.keyless.contains(&a)).then(|| issue(zk, a));
            let (adds, rest, _) = crate::admin::additions(&s.mk, &spp, current, change, async |a| Ok(known(a))).await?;
            build_actions(&s.mk, current, &rest, adds)
        })
        .await
    }

    // Verified offline only: a fake group server stands in for Signal's
    // (its revision rule as Signal documents it; the 409 itself can't be
    // provoked from here).
    #[tokio::test]
    async fn an_add_the_other_device_already_made_is_done() {
        let zk = ServerSecretParams::generate(rand::random());
        let (me, erin) = (laci(), laci());
        let mut s = FakeServer::new(me, 132);
        // Our phone adds Erin between our fetch (132) and our write (133).
        s.someone_adds(erin);
        let change = GroupChange { add_members: vec![gaci(erin)], ..Default::default() };
        let r = update(&mut s, &zk, &change).await;
        assert!(matches!(r, Ok(None)), "nothing left to do is success: {r:?}");
        assert_eq!((s.fetches, s.refused, s.writes.len(), s.group.version), (2, 1, 0, 133));
    }

    // Verified offline only (see above).
    #[tokio::test]
    async fn what_is_left_is_rebuilt_on_the_new_revision() {
        let zk = ServerSecretParams::generate(rand::random());
        let (me, erin, kim) = (laci(), laci(), laci());
        let mut s = FakeServer::new(me, 132);
        s.someone_adds(erin);
        let change = GroupChange {
            add_members: vec![gaci(erin), gaci(kim)],
            make_admin: vec![gaci(kim)],
            title: Some("🦉 Night Owls · #lounge".into()),
            ..Default::default()
        };
        let built_on = update(&mut s, &zk, &change).await.unwrap().expect("a change landed");
        assert_eq!(built_on.version, 133, "built on the state after the other change");
        assert_eq!((s.refused, s.writes.clone()), (1, vec![134]));
        let roles: Vec<_> = s.group.members.iter().map(|m| (m.aci, m.role)).collect();
        assert_eq!(roles, [(me, Role::Administrator), (erin, Role::Default), (kim, Role::Administrator)], "Erin once, Kim added as admin");
        assert_eq!(s.group.title, "🦉 Night Owls · #lounge");
    }

    // Verified offline only (see above).
    #[tokio::test]
    async fn a_group_that_keeps_changing_is_given_up_on() {
        let zk = ServerSecretParams::generate(rand::random());
        let me = laci();
        let mut s = FakeServer::new(me, 7);
        for _ in 0..guild_core::group_retry::ATTEMPTS {
            s.someone_adds(laci());
        }
        let change = GroupChange { add_members: vec![gaci(laci())], ..Default::default() };
        let r = update(&mut s, &zk, &change).await;
        assert!(matches!(r, Err(BackendError::Conflict)), "{r:?}");
        assert_eq!((s.fetches, s.refused), (guild_core::group_retry::ATTEMPTS, guild_core::group_retry::ATTEMPTS));
    }

    // Verified offline only (see above).
    #[tokio::test]
    async fn someone_who_cannot_be_added_holds_nothing_else_up() {
        let zk = ServerSecretParams::generate(rand::random());
        let (me, erin, kim, zed) = (laci(), laci(), laci(), laci());
        let mut s = FakeServer::new(me, 7);
        s.group.members.push(member(zed, Role::Default));
        s.keyless.push(kim);
        let change = GroupChange {
            add_members: vec![gaci(erin), gaci(kim)],
            make_admin: vec![gaci(kim)],
            remove_members: vec![gaci(zed)],
            ..Default::default()
        };
        update(&mut s, &zk, &change).await.unwrap().expect("a change landed");
        let now: Vec<_> = s.group.members.iter().map(|m| (m.aci, m.role)).collect();
        assert_eq!(now, [(me, Role::Administrator), (erin, Role::Default)], "Zed out, Erin in, Kim neither added nor promoted");
    }

    #[test]
    fn a_rate_limit_and_a_spam_check_are_told_apart() {
        let limit = ServiceError::RateLimitExceeded { retry_after: Some(chrono::Duration::seconds(300)) };
        assert!(matches!(modify_err(limit), BackendError::RateLimited { retry_after: Some(d) } if d.as_secs() == 300));
        let proof = presage::libsignal_service::push_service::ProofRequired { token: "t".into(), options: vec!["captcha".into()] };
        assert!(matches!(modify_err(ServiceError::ProofRequiredError(proof)), BackendError::Challenge(c) if c.captcha()));
    }

    #[test]
    fn a_closed_websocket_is_made_anew() {
        assert!(crate::admin::dead_websocket(&service_err(ServiceError::WsClosing { reason: "x" })));
        assert!(!crate::admin::dead_websocket(&service_err(ServiceError::SendError { reason: "x".into() })));
    }

    #[test]
    fn only_409_is_a_conflict() {
        let status = |code: u16| ServiceError::UnhandledResponseCode { status: reqwest::StatusCode::from_u16(code).unwrap(), body: String::new() };
        assert!(matches!(modify_err(status(409)), BackendError::Conflict));
        assert!(matches!(modify_err(status(403)), BackendError::Forbidden(_)));
        assert!(matches!(modify_err(status(423)), BackendError::Forbidden(_)), "an ended group");
        assert!(matches!(modify_err(status(400)), BackendError::Other(_)));
        assert!(matches!(modify_err(ServiceError::NotFoundError), BackendError::NotFound(_)));
    }
}
