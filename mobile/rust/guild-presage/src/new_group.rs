//! A plain Signal group made by us (New Group, Introduce), as Signal's own
//! apps make one (see guild-core's docs/design/plain-groups.md, Starting
//! one): their access defaults rather than a server's, whoever we can't
//! add directly invited, and those invited told of it.
//!
//! The group's master key comes from the caller and stays the same across
//! tries, as Signal-iOS keeps its `NewGroupSeed`: a try whose answer got
//! lost may have made the group, and then it's there to fetch.

use crate::admin::{encrypted_group, profile_key_of, publish, service_err, with_admin, Admin};
use crate::{other, Mgr, State};
use guild_core::backend::{BResult, BackendError, BackendEvent, NewPlainGroup};
use guild_core::ids::{Aci, GroupRef};
use presage::libsignal_service::groups_v2::{AccessControl, AccessRequired, Group, GroupMemberCandidate};
use presage::libsignal_service::protocol::{Aci as LAci, ServiceId};
use presage::libsignal_service::zkgroup::profiles::ExpiringProfileKeyCredential;
use presage::proto::{self, DataMessage, GroupContextV2};
use std::rc::Rc;
use tokio::sync::mpsc;

/// Who may do what in a new group, from Signal's apps: every member edits
/// its details and adds people, and there's no link (Signal-Android's
/// GroupsV2Operations.createNewGroup, Signal-iOS's
/// GroupAccess.defaultForV2, Signal-Desktop's createGroupV2).
fn access() -> AccessControl {
    AccessControl {
        attributes: AccessRequired::Member,
        members: AccessRequired::Member,
        add_from_invite_link: AccessRequired::Unsatisfiable,
        member_label: AccessRequired::Member,
    }
}

/// `members` for the new group: with a profile key credential, a member at
/// once; without one (no profile key known, or Signal has none for them),
/// invited. An answer that may be another a moment later (no connection, a
/// limit) stops it instead, before anything is made: as Signal-Android
/// does, so a bad network doesn't turn members into invitations.
async fn candidates(
    me: LAci,
    members: &[Aci],
    mut credential: impl AsyncFnMut(LAci) -> BResult<Option<ExpiringProfileKeyCredential>>,
) -> BResult<Vec<GroupMemberCandidate>> {
    let mut out: Vec<GroupMemberCandidate> = vec![];
    for a in members {
        // Not translated: ours, or Signal's, and nothing a person can mend.
        let aci = crate::mapping::uuid_of(a).map(LAci::from).ok_or_else(|| other(format!("not an ACI: {}", a.0)))?;
        if aci == me || out.iter().any(|c| c.service_id == ServiceId::from(aci)) {
            continue;
        }
        let credential = match credential(aci).await {
            Ok(c) => c,
            Err(BackendError::NotFound(_) | BackendError::Forbidden(_)) => None,
            Err(e) => return Err(e),
        };
        out.push(GroupMemberCandidate { service_id: aci.into(), credential });
    }
    Ok(out)
}

/// Signal's group server, for making one group. A trait so tests can play
/// it offline.
trait Maker {
    async fn create(&mut self, group: proto::Group) -> BResult<()>;
    async fn fetch(&mut self) -> BResult<Group>;
}

struct Server<'a> {
    admin: &'a mut Admin,
    mk: [u8; 32],
}

impl Maker for Server<'_> {
    async fn create(&mut self, group: proto::Group) -> BResult<()> {
        self.admin.gm.create_group(&mut rand::rng(), &self.mk, group).await.map_err(service_err)?;
        Ok(())
    }
    async fn fetch(&mut self) -> BResult<Group> {
        self.admin.fetch(&self.mk).await
    }
}

/// Make the group, or find it made: by this try, whatever became of its
/// answer, or by an earlier one (the server refuses to make it twice).
async fn make(server: &mut impl Maker, group: proto::Group) -> BResult<Group> {
    let made = server.create(group).await;
    match (made, server.fetch().await) {
        (_, Ok(g)) => Ok(g),
        (Err(e), Err(_)) | (Ok(()), Err(e)) => Err(e),
    }
}

/// What tells someone invited of the group, as Signal's apps send them the
/// new group's update too: presage's group send goes to members only, and
/// without this they'd never hear of it.
fn invitation(mk: &[u8; 32], revision: u32, ts: u64) -> DataMessage {
    DataMessage {
        timestamp: Some(ts),
        group_v2: Some(GroupContextV2 { master_key: Some(mk.to_vec()), revision: Some(revision), group_change: None }),
        ..Default::default()
    }
}

/// Whom to send [`invitation`] to.
fn invited(group: &Group) -> Vec<ServiceId> {
    group.members_pending_profile_key.iter().map(|p| p.address).collect()
}

pub(crate) async fn create(m: Mgr, st: &Rc<State>, ev: &mpsc::UnboundedSender<BackendEvent>, new: NewPlainGroup) -> BResult<GroupRef> {
    let mk = new.key.0;
    let group = with_admin(&m, st, async |a| {
        let mine = a.credential(a.me, a.my_key).await?;
        let people = {
            let admin = &*a;
            candidates(admin.me, &new.members, async |aci| match profile_key_of(&m, aci).await {
                Some(k) => admin.credential(aci, k).await.map(Some),
                None => Ok(None),
            })
            .await?
        };
        let photo = match new.photo.as_deref() {
            Some(bytes) => a.gm.upload_avatar(&mut rand::rng(), &mk, &guild_core::clean_media::clean(bytes.to_vec())?).await.map_err(service_err)?,
            None => String::new(),
        };
        let proto = encrypted_group(&mk, a.spp(), &new.title, "", &access(), photo, new.timer, &mine, &people)?;
        make(&mut Server { admin: a, mk }, proto).await
    })
    .await?;
    let (invited, revision) = (invited(&group), group.version);
    publish(&m, st, ev, mk, group).await;
    for who in invited {
        let ts = guild_core::ids::now_ms();
        if let Err(e) = crate::session_lock::send(&mut m.clone(), who, invitation(&mk, revision, ts), ts).await {
            tracing::warn!("telling someone they're invited to a new group: {e}");
        }
    }
    Ok(GroupRef { id: crate::group_id_of(&mk), master_key: Some(new.key) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use presage::libsignal_service::groups_v2::{decrypt_group, Role};
    use presage::libsignal_service::prelude::ProfileKey;
    use presage::libsignal_service::zkgroup::{ServerSecretParams, Timestamp};
    use uuid::Uuid;

    /// Plays Signal's zkgroup server: a profile key credential.
    fn issue(server: &ServerSecretParams, aci: LAci) -> ExpiringProfileKeyCredential {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let today = Timestamp::from_epoch_seconds(now / 86400 * 86400);
        let key = ProfileKey::create(rand::random());
        let spp = server.get_public_params();
        let ctx = spp.create_profile_key_credential_request_context(rand::random(), aci, key);
        let expires = Timestamp::from_epoch_seconds(today.epoch_seconds() + 5 * 86400);
        let resp = server.issue_expiring_profile_key_credential(rand::random(), &ctx.get_request(), aci, key.get_commitment(aci), expires).unwrap();
        spp.receive_expiring_profile_key_credential(&ctx, &resp, today).unwrap()
    }

    fn aci() -> LAci {
        LAci::from(Uuid::new_v4())
    }

    fn gaci(a: LAci) -> Aci {
        crate::mapping::aci_of(a.into())
    }

    /// Signal's server for one new group: makes it once, and may lose the
    /// answer, or not be there.
    #[derive(Default)]
    struct Fake {
        mk: [u8; 32],
        group: Option<proto::Group>,
        lose: bool,
        down: bool,
        made: u32,
    }

    impl Maker for Fake {
        async fn create(&mut self, group: proto::Group) -> BResult<()> {
            if self.down {
                return Err(other("unreachable"));
            }
            if self.group.is_some() {
                return Err(other("409"));
            }
            self.group = Some(group);
            self.made += 1;
            if self.lose { Err(other("timed out")) } else { Ok(()) }
        }
        async fn fetch(&mut self) -> BResult<Group> {
            match &self.group {
                Some(g) if !self.down => decrypt_group(&self.mk, g.clone()).map_err(other),
                _ => Err(BackendError::NotFound("group".into())),
            }
        }
    }

    // Verified offline only: a locally generated zkgroup server stands in
    // for Signal's.
    #[tokio::test]
    async fn made_as_signals_apps_make_one() {
        let server = ServerSecretParams::generate(rand::random());
        let (me, ada, bo, cy, dee) = (aci(), aci(), aci(), aci(), aci());
        let asked = [ada, bo, me, ada, cy, dee].map(gaci);
        let mut looked = vec![];
        let people = candidates(me, &asked, async |a| {
            looked.push(a);
            match a {
                a if a == bo => Ok(None),
                a if a == cy => Err(BackendError::NotFound("a profile key credential".into())),
                a if a == dee => Err(BackendError::Forbidden("server said 401".into())),
                a => Ok(Some(issue(&server, a))),
            }
        })
        .await
        .unwrap();
        assert_eq!(looked, [ada, bo, cy, dee], "each once, not us");

        let mk: [u8; 32] = rand::random();
        let proto = encrypted_group(&mk, &server.get_public_params(), "Trio", "", &access(), "groups/abc".into(), Some(604_800), &issue(&server, me), &people).unwrap();
        let mut s = Fake { mk, lose: true, ..Default::default() };
        // Its answer lost, then asked again: the group, made once.
        let g = make(&mut s, proto.clone()).await.unwrap();
        assert_eq!(make(&mut s, proto.clone()).await.unwrap().title, "Trio");
        assert_eq!(s.made, 1);

        assert_eq!((g.title.as_str(), g.avatar.as_str(), g.announcements_only), ("Trio", "groups/abc", false));
        assert_eq!(g.disappearing_messages_timer.as_ref().map(|t| t.duration), Some(604_800), "the account's default");
        assert_eq!(g.members.iter().map(|m| (m.aci, m.role)).collect::<Vec<_>>(), [(me, Role::Administrator), (ada, Role::Default)]);
        assert_eq!(invited(&g), [bo, cy, dee].map(ServiceId::from));
        assert!(!g.members[1].profile_key.get_bytes().is_empty(), "members hold each other's profile keys");
        let a = g.access_control.as_ref().unwrap();
        assert_eq!((a.members, a.attributes), (AccessRequired::Member, AccessRequired::Member));
        assert_eq!((a.add_from_invite_link, a.member_label), (AccessRequired::Unsatisfiable, AccessRequired::Member));

        // Not made: the first error, not the fetch's.
        let mut s = Fake { mk, down: true, ..Default::default() };
        assert!(make(&mut s, proto).await.unwrap_err().to_string().contains("unreachable"));
    }

    /// No connection isn't "can't be added": nothing is made.
    #[tokio::test]
    async fn a_bad_network_doesnt_turn_members_into_invitations() {
        for e in [other("connection reset"), BackendError::RateLimited { retry_after: None }] {
            let mut e = Some(e);
            assert!(candidates(aci(), &[gaci(aci())], async |_| Err(e.take().unwrap())).await.is_err());
        }
    }

    #[test]
    fn those_invited_are_told_which_group() {
        let m = invitation(&[7; 32], 0, 5);
        let g = m.group_v2.unwrap();
        assert_eq!((g.master_key.as_deref(), g.revision, m.timestamp, m.body), (Some(&[7u8; 32][..]), Some(0), Some(5), None));
    }
}
