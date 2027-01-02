//! Announcement-only, and whether an admin ended it, from presage's stored
//! group (DESIGN.md, Announcement-only groups; docs/design/ended-groups.md).
//!
//! Our presage keeps both flags with the rest of the group
//! (third_party/presage/SIGCORD-PATCH.md): it fetches the whole group
//! whenever a message names a newer revision, before we see the message,
//! and our own changes save the group they fetch (admin.rs). So they're
//! right as soon as presage's copy is, and on start.
//!
//! A group stored before the patch reads them back as unknown. Each such
//! group is fetched once a run and saved, so from then on presage's copy
//! has them; until then it shows as neither, as before.

use crate::{admin, emit_group, Mgr, State};
use guild_core::backend::BackendEvent;
use presage::libsignal_service::groups_v2::Group as Fetched;
use presage::libsignal_service::protocol::Aci as LAci;
use presage::model::groups::Group;
use presage::store::ContentsStore;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use tokio::sync::mpsc;

/// Groups fetched for the flag this run, or being fetched: one try each,
/// so a group the server won't give us isn't asked for over and over.
#[derive(Default)]
pub(crate) struct Tried(RefCell<HashSet<[u8; 32]>>);

/// Whether presage's copy lacks a flag and we can fetch it: only full
/// members can (the server refuses someone only invited).
pub(crate) fn lacks_flag(g: &Group, me: &LAci) -> bool {
    (g.announcements_only.is_none() || g.terminated.is_none()) && g.is_member(me)
}

/// Fetch `mk`'s group in the background (once this run), save it, and tell
/// the client again.
pub(crate) fn fill(m: &Mgr, ev: &mpsc::UnboundedSender<BackendEvent>, st: &Rc<State>, mk: [u8; 32]) {
    if !st.filled.0.borrow_mut().insert(mk) {
        return;
    }
    let (m, ev, st) = (m.clone(), ev.clone(), st.clone());
    tokio::task::spawn_local(async move {
        match admin::with_admin(&m, &st, async |a| a.fetch(&mk).await).await {
            Ok(g) => {
                if save_unless_older(m.store(), mk, g).await {
                    emit_group(&m, &ev, &st, mk).await;
                }
            }
            Err(e) => tracing::info!("couldn't read a stored group's flags: {e}"),
        }
    });
}

/// Save a fetched group, unless presage has meanwhile stored a newer
/// revision (which then has the flag too). Whether it was saved.
pub(crate) async fn save_unless_older<S: ContentsStore>(store: &S, mk: [u8; 32], g: Fetched) -> bool {
    let stored = store.group(mk).await.ok().flatten().map(|s| s.revision);
    if stored.is_some_and(|r| r > g.version) {
        return false;
    }
    match store.save_group(mk, g).await {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!("saving a group: {e}");
            false
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::mapping::group_info;
    use presage::libsignal_service::groups_v2::{AccessControl, AccessRequired, Member, Role};
    use presage::libsignal_service::prelude::ProfileKey;
    use presage_store_sqlite::{OnNewIdentity, SqliteStore};
    use uuid::Uuid;

    async fn store(name: &str) -> SqliteStore {
        let dir = std::env::temp_dir().join(format!("guild-stored-group-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        SqliteStore::open(&format!("sqlite://{}", dir.join("store.db").display()), OnNewIdentity::Trust).await.unwrap()
    }

    fn me() -> LAci {
        LAci::from(Uuid::from_bytes([1; 16]))
    }

    /// A group as the group server gives it (decrypted), at `version`.
    pub(crate) fn fetched(version: u32, announce: bool) -> Fetched {
        Fetched {
            title: "Notices".into(),
            avatar: String::new(),
            disappearing_messages_timer: None,
            access_control: Some(AccessControl {
                attributes: AccessRequired::Administrator,
                members: AccessRequired::Member,
                add_from_invite_link: AccessRequired::Unsatisfiable,
                member_label: AccessRequired::Member,
            }),
            version,
            members: vec![Member {
                aci: me(),
                role: Role::Default,
                profile_key: ProfileKey::create([2; 32]),
                joined_at_version: 0,
                label: None,
                label_emoji: None,
            }],
            members_pending_profile_key: vec![],
            members_pending_admin_approval: vec![],
            invite_link_password: vec![],
            description_text: None,
            announcements_only: announce,
            members_banned: vec![],
            terminated: false,
        }
    }

    /// What presage does with a group change: fetch the group at its new
    /// revision and save it. The flag survives the save and a fresh read
    /// (as after a restart), into what the client is told; and the rest of
    /// what's told (who may edit, add people) with it.
    #[tokio::test]
    async fn a_saved_group_keeps_announcement_only() {
        let s = store("keeps").await;
        let mk = [3; 32];
        s.save_group(mk, fetched(4, false)).await.unwrap();
        assert_eq!(s.group(mk).await.unwrap().unwrap().announcements_only, Some(false));
        // An admin made it announcement-only: revision 5.
        s.save_group(mk, fetched(5, true)).await.unwrap();
        let g = s.group(mk).await.unwrap().unwrap();
        assert_eq!((g.revision, g.announcements_only), (5, Some(true)));
        assert!(!lacks_flag(&g, &me()));
        let info = group_info(&mk, &g);
        assert!(info.announcement_only);
        assert_eq!(info.access, guild_core::backend::GroupAccess { details: guild_core::backend::WhoMay::Admins, members: guild_core::backend::WhoMay::Members });
        // Read again from disk, as on the next start.
        drop(s);
        let dir = std::env::temp_dir().join(format!("guild-stored-group-{}-keeps", std::process::id()));
        let again = SqliteStore::open(&format!("sqlite://{}", dir.join("store.db").display()), OnNewIdentity::Trust).await.unwrap();
        assert!(group_info(&mk, &again.group(mk).await.unwrap().unwrap()).announcement_only);
        // And off again.
        again.save_group(mk, fetched(6, false)).await.unwrap();
        assert!(!group_info(&mk, &again.group(mk).await.unwrap().unwrap()).announcement_only);
    }

    /// A group stored before the patch reads back as unknown, to be fetched
    /// once; a fetched copy older than what presage has meanwhile stored
    /// isn't saved over it.
    #[tokio::test]
    async fn an_older_copy_lacks_the_flag_until_fetched() {
        let s = store("older").await;
        let mk = [4; 32];
        let mut old: Group = fetched(7, true).into();
        old.announcements_only = None;
        s.save_group(mk, old).await.unwrap();
        let g = s.group(mk).await.unwrap().unwrap();
        assert_eq!(g.announcements_only, None);
        assert!(lacks_flag(&g, &me()));
        assert!(!group_info(&mk, &g).announcement_only, "unknown is taken as off, as before");
        // Only members can fetch it.
        assert!(!lacks_flag(&g, &LAci::from(Uuid::from_bytes([9; 16]))));
        // presage meanwhile stored revision 8: our older fetch stays out.
        s.save_group(mk, fetched(8, false)).await.unwrap();
        assert!(!save_unless_older(&s, mk, fetched(7, true)).await);
        assert_eq!(s.group(mk).await.unwrap().unwrap().announcements_only, Some(false));
        // The same revision, or newer, is saved.
        assert!(save_unless_older(&s, mk, fetched(8, true)).await);
        assert_eq!(s.group(mk).await.unwrap().unwrap().announcements_only, Some(true));
        // Stored by the version that knew of announcement-only alone.
        let mut before: Group = fetched(8, true).into();
        before.terminated = None;
        s.save_group(mk, before).await.unwrap();
        let g = s.group(mk).await.unwrap().unwrap();
        assert!(lacks_flag(&g, &me()) && !group_info(&mk, &g).ended);
        assert!(save_unless_older(&s, mk, Fetched { terminated: true, ..fetched(8, true) }).await);
        let g = s.group(mk).await.unwrap().unwrap();
        assert!(!lacks_flag(&g, &me()) && group_info(&mk, &g).ended);
    }

    /// The flag rides in the access control column's JSON (no migration),
    /// which a presage without the patch reads as it always did.
    #[test]
    fn the_stored_json_reads_without_the_patch() {
        let json = r#"{"attributes":"Administrator","members":"Member","add_from_invite_link":"Unsatisfiable","member_label":"Member","announcements_only":true}"#;
        let plain: presage::model::groups::AccessControl = serde_json::from_str(json).unwrap();
        assert_eq!(plain.members, AccessRequired::Member);
    }
}
