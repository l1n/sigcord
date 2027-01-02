//! Signal groups an admin has ended (docs/design/ended-groups.md), told by
//! the message that carries the change. Fetching the group says it too,
//! but not since when, and with "End group and delete messages" nobody is
//! left in it for the group server to let in.

use presage::libsignal_service::prelude::ProtobufMessage;
use presage::libsignal_service::zkgroup::groups::{GroupMasterKey, GroupSecretParams};
use presage::libsignal_service::zkgroup::ServerPublicParams;
use presage::model::groups::Group;
use presage::proto::group_change::Actions;
use presage::proto::{GroupChange, GroupContextV2};
use presage::store::ContentsStore;

/// The change in `ctx` ends its group: the revision it ends at. Only as the
/// group server signed it, for this group: anyone in it can send a message
/// with a change in it, and libsignal-service reads one without looking at
/// the signature.
pub(crate) fn ends(spp: &ServerPublicParams, ctx: &GroupContextV2) -> Option<u32> {
    let mk: [u8; 32] = ctx.master_key.as_deref()?.try_into().ok()?;
    let change = GroupChange::decode(ctx.group_change.as_deref()?).ok()?;
    let actions = Actions::decode(change.actions.as_slice()).ok()?;
    actions.terminate_group?;
    let id = GroupSecretParams::derive_from_master_key(GroupMasterKey::new(mk)).get_group_identifier();
    let signed = change.server_signature.as_slice().try_into().is_ok_and(|sig| spp.verify_signature(&change.actions, sig).is_ok());
    if !signed || actions.group_id != id {
        tracing::warn!("a message says a group has ended, but not in the group server's words: ignored");
        return None;
    }
    Some(actions.version)
}

/// Keep that `mk`'s group ended, if presage couldn't fetch it again. Not one
/// we've left: saving it would bring it back.
pub(crate) async fn keep<S: ContentsStore>(store: &S, mk: [u8; 32], revision: u32) {
    if store.is_group_left(mk).await.unwrap_or(true) {
        return;
    }
    let Ok(Some(g)) = store.group(mk).await else { return };
    if g.terminated == Some(true) {
        return;
    }
    let g = Group { terminated: Some(true), revision: g.revision.max(revision), ..g };
    if let Err(e) = store.save_group(mk, g).await {
        tracing::warn!("saving that a group has ended: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mapping::group_info;
    use presage::libsignal_service::zkgroup::ServerSecretParams;
    use presage::proto::group_change::actions::TerminateGroupAction;
    use presage_store_sqlite::{OnNewIdentity, SqliteStore};

    const MK: [u8; 32] = [7; 32];

    fn id(mk: [u8; 32]) -> Vec<u8> {
        GroupSecretParams::derive_from_master_key(GroupMasterKey::new(mk)).get_group_identifier().to_vec()
    }

    /// A message's group context with `actions`, signed by `server`.
    fn told(server: &ServerSecretParams, actions: Actions) -> GroupContextV2 {
        let actions = actions.encode_to_vec();
        let server_signature = server.sign([5; 32], &actions).to_vec();
        let change = GroupChange { actions, server_signature, change_epoch: 7 };
        GroupContextV2 { master_key: Some(MK.to_vec()), revision: Some(9), group_change: Some(change.encode_to_vec()) }
    }

    fn end() -> Actions {
        Actions { group_id: id(MK), version: 9, terminate_group: Some(TerminateGroupAction {}), ..Default::default() }
    }

    #[test]
    fn only_as_the_group_server_signed_it() {
        let server = ServerSecretParams::generate([1; 32]);
        let spp = server.get_public_params();
        assert_eq!(ends(&spp, &told(&server, end())), Some(9));
        // Another change, and none at all.
        assert_eq!(ends(&spp, &told(&server, Actions { terminate_group: None, ..end() })), None);
        assert_eq!(ends(&spp, &GroupContextV2 { group_change: None, ..told(&server, end()) }), None);
        // Signed by somebody else, unsigned, or for another group.
        assert_eq!(ends(&spp, &told(&ServerSecretParams::generate([2; 32]), end())), None);
        let unsigned = GroupChange { actions: end().encode_to_vec(), server_signature: vec![], change_epoch: 7 };
        assert_eq!(ends(&spp, &GroupContextV2 { group_change: Some(unsigned.encode_to_vec()), ..told(&server, end()) }), None);
        assert_eq!(ends(&spp, &told(&server, Actions { group_id: id([8; 32]), ..end() })), None);
        // Cut short on the way.
        let mut ctx = told(&server, end());
        ctx.group_change.as_mut().unwrap().truncate(20);
        assert_eq!(ends(&spp, &ctx), None);
    }

    #[tokio::test]
    async fn kept_though_nobody_may_fetch_it() {
        let dir = std::env::temp_dir().join(format!("guild-ended-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let open = async || SqliteStore::open(&format!("sqlite://{}", dir.join("store.db").display()), OnNewIdentity::Trust).await.unwrap();
        let s = open().await;
        s.save_group(MK, crate::stored_group::tests::fetched(8, false)).await.unwrap();
        assert!(!group_info(&MK, &s.group(MK).await.unwrap().unwrap()).ended);
        keep(&s, MK, 9).await;
        // Read again from disk, as on the next start.
        drop(s);
        let s = open().await;
        let g = s.group(MK).await.unwrap().unwrap();
        assert!(group_info(&MK, &g).ended);
        assert_eq!((g.revision, g.members.len(), g.title.as_str()), (9, 1, "Notices"), "the rest as it was");

        // One we've left doesn't come back; one we never had isn't made.
        s.save_group([8; 32], crate::stored_group::tests::fetched(8, false)).await.unwrap();
        s.mark_group_left([8; 32]).await.unwrap();
        keep(&s, [8; 32], 9).await;
        assert!(s.is_group_left([8; 32]).await.unwrap());
        keep(&s, [6; 32], 9).await;
        assert!(s.group([6; 32]).await.unwrap().is_none());
    }
}
