//! Changing a Signal group while someone else may be changing it too.
//!
//! Signal's group server numbers each group's states. A change names the
//! revision it makes (the one it was built on, plus one), and the server
//! refuses it (409) when another change took that number first: another
//! admin's, or the same account's other device reconciling the same
//! manifest change (the owner's devices don't wait, see DESIGN.md,
//! Reconciliation). Signal's own apps then fetch the group again, rebuild
//! the change against it, and send what's left. Every backend does that
//! here, with the same tries and pauses: [`retry_conflicts`] around one
//! fetch, build and write.

use crate::backend::{BResult, BackendError, GroupChange, GroupInfo};
use crate::ids::Aci;
use std::future::Future;
use std::time::Duration;

/// Tries for one group change before giving up and saying so. Two devices
/// that collided rarely collide again after a random pause; five covers a
/// busy group with several admins.
pub const ATTEMPTS: u32 = 5;

/// Run `attempt` (fetch the group, build the change against it, write it)
/// until it lands, finds nothing left to do, or fails for a reason other
/// than [`BackendError::Conflict`]. Between tries it waits a little, at
/// random, so two devices that collided don't collide again in step.
/// (A closure giving a future rather than an async closure: the futures
/// of those don't prove `Send`, which the `Backend` trait's need.)
pub async fn retry_conflicts<T, F: Future<Output = BResult<T>>>(mut attempt: impl FnMut() -> F) -> BResult<T> {
    let mut tries = 0;
    loop {
        tries += 1;
        match attempt().await {
            Err(BackendError::Conflict) if tries < ATTEMPTS => {
                let wait = pause(tries, uuid::Uuid::new_v4().as_u128() as u64);
                tracing::info!(tries, wait_ms = wait.as_millis() as u64, "group change met another one; fetching the group again");
                tokio::time::sleep(wait).await;
            }
            Err(BackendError::Conflict) => {
                tracing::warn!(tries, "group change kept meeting others; giving up for now");
                return Err(BackendError::Conflict);
            }
            other => return other,
        }
    }
}

/// How long to wait after the `tries`th attempt met a conflict, from a
/// random number: 50 ms plus up to 200 ms more per try so far.
pub fn pause(tries: u32, random: u64) -> Duration {
    let spread = 200 * u64::from(tries.max(1));
    Duration::from_millis(50 + random % spread)
}

impl GroupChange {
    /// What of this change `now` doesn't have yet: rebuilt against a
    /// newer state after a conflict. Empty when someone else already made
    /// it, which counts as done. A new link password can't be seen to be
    /// done, so it stays while the link is (or is being turned) on.
    pub fn left_to_do(&self, now: &GroupInfo) -> GroupChange {
        let in_group = |a: &Aci| now.members.contains(a) || now.pending.contains(a);
        let keep = |list: &[Aci], f: &dyn Fn(&Aci) -> bool| list.iter().filter(|&a| f(a)).cloned().collect::<Vec<_>>();
        let add_members = keep(&self.add_members, &|a| !in_group(a));
        let remove_members = keep(&self.remove_members, &|a| in_group(a) || now.requesting.contains(a));
        let make_admin = keep(&self.make_admin, &|a| !now.admins.contains(a));
        let revoke_admin = keep(&self.revoke_admin, &|a| now.admins.contains(a));
        let approval = now.invite_link.as_ref().map(|l| l.approval);
        // A link turned on asks for approval unless the change says not.
        let (invite_link, link_approval) = match self.invite_link {
            Some(true) if approval == Some(self.link_approval.unwrap_or(true)) => (None, None),
            Some(true) => (Some(true), self.link_approval),
            Some(false) => (approval.is_some().then_some(false), None),
            None => (None, self.link_approval.filter(|want| approval.is_some_and(|a| a != *want))),
        };
        let link_on = self.invite_link.unwrap_or(approval.is_some());
        // A new photo can't be seen to be done, so it stays; a removal is
        // done once there's none.
        let avatar = self.avatar.clone().filter(|a| !a.is_empty() || !now.avatar.is_empty());
        GroupChange {
            add_members,
            remove_members,
            make_admin,
            revoke_admin,
            title: self.title.clone().filter(|t| *t != now.title),
            description: self.description.clone().filter(|d| *d != now.description),
            announcement_only: self.announcement_only.filter(|a| *a != now.announcement_only),
            invite_link,
            reset_invite_link: self.reset_invite_link && link_on,
            link_approval,
            details_access: self.details_access.filter(|a| *a != now.access.details),
            members_access: self.members_access.filter(|a| *a != now.access.members),
            avatar,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::GroupLink;
    use crate::ids::{GroupId, GroupRef};
    use std::sync::atomic::{AtomicU32, Ordering};

    fn a(s: &str) -> Aci {
        Aci(s.into())
    }

    fn info() -> GroupInfo {
        GroupInfo {
            group: GroupRef { id: GroupId([7; 32]), master_key: None },
            title: "🦉 Night Owls · #general".into(),
            description: "Channel".into(),
            members: [a("owner"), a("ada"), a("bo")].into(),
            admins: [a("owner"), a("ada")].into(),
            announcement_only: false,
            pending: [a("inv")].into(),
            requesting: [a("asks")].into(),
            invite_link: None,
            disappearing_timer: None,
            access: Default::default(),
            avatar: String::new(),
            ended: false,
        }
    }

    #[test]
    fn what_someone_else_already_did_is_dropped() {
        let change = GroupChange {
            add_members: vec![a("bo"), a("inv"), a("zed"), a("asks")],
            remove_members: vec![a("gone"), a("ada"), a("asks"), a("inv")],
            make_admin: vec![a("ada"), a("bo")],
            revoke_admin: vec![a("bo"), a("ada")],
            title: Some("🦉 Night Owls · #general".into()),
            description: Some("New topic".into()),
            announcement_only: Some(false),
            invite_link: Some(true),
            reset_invite_link: true,
            ..Default::default()
        };
        let left = change.left_to_do(&info());
        assert_eq!(left.add_members, [a("zed"), a("asks")], "members and the invited stay; adding someone who asked approves them");
        assert_eq!(left.remove_members, [a("ada"), a("asks"), a("inv")]);
        assert_eq!((left.make_admin, left.revoke_admin), (vec![a("bo")], vec![a("ada")]));
        assert_eq!((left.title, left.description.as_deref(), left.announcement_only), (None, Some("New topic"), None));
        assert_eq!((left.invite_link, left.reset_invite_link), (Some(true), true));
    }

    #[test]
    fn a_change_made_twice_is_done() {
        let mut now = info();
        now.members.insert(a("zed"));
        now.admins.insert(a("zed"));
        now.invite_link = Some(GroupLink { url: "https://signal.group/#x".into(), approval: true });
        let change = GroupChange {
            add_members: vec![a("zed")],
            make_admin: vec![a("zed")],
            remove_members: vec![a("long-gone")],
            invite_link: Some(true),
            title: Some(now.title.clone()),
            ..Default::default()
        };
        assert!(change.left_to_do(&now).is_empty());
        // Off is off; a reset of a link that's off resets nothing.
        let off = GroupChange { invite_link: Some(false), reset_invite_link: true, ..Default::default() };
        assert!(off.left_to_do(&info()).is_empty());
        assert_eq!(off.left_to_do(&now).invite_link, Some(false));
        assert!(!off.left_to_do(&now).reset_invite_link);
        let reset = GroupChange { reset_invite_link: true, ..Default::default() };
        assert!(reset.left_to_do(&now).reset_invite_link, "a link that's on gets its new password");
    }

    #[test]
    fn link_approval_access_and_photo() {
        use crate::backend::{GroupAccess, WhoMay};
        let mut now = info();
        now.invite_link = Some(GroupLink { url: "https://signal.group/#x".into(), approval: true });
        now.access = GroupAccess { details: WhoMay::Members, members: WhoMay::Admins };
        // On without approval, from on with it: the approval changes.
        let open = GroupChange { invite_link: Some(true), link_approval: Some(false), ..Default::default() };
        assert_eq!((open.left_to_do(&now).invite_link, open.left_to_do(&now).link_approval), (Some(true), Some(false)));
        // Approval alone, while the link is on; nothing while it's off.
        let ask = GroupChange { link_approval: Some(false), ..Default::default() };
        assert_eq!(ask.left_to_do(&now).link_approval, Some(false));
        assert!(GroupChange { link_approval: Some(true), ..Default::default() }.left_to_do(&now).is_empty());
        assert!(ask.left_to_do(&info()).is_empty(), "no link, nothing to approve");
        let mut opened = now.clone();
        opened.invite_link.as_mut().unwrap().approval = false;
        assert!(open.left_to_do(&opened).is_empty(), "someone else already opened it");
        // Access: only what differs.
        let access = GroupChange { details_access: Some(WhoMay::Members), members_access: Some(WhoMay::Members), ..Default::default() };
        let left = access.left_to_do(&now);
        assert_eq!((left.details_access, left.members_access), (None, Some(WhoMay::Members)));
        // A new photo stays; removing one that's gone is done.
        let photo = GroupChange { avatar: Some(vec![1, 2, 3]), ..Default::default() };
        assert_eq!(photo.left_to_do(&now).avatar, Some(vec![1, 2, 3]));
        let remove = GroupChange { avatar: Some(vec![]), ..Default::default() };
        assert!(remove.left_to_do(&now).is_empty());
        now.avatar = "cdn-key".into();
        assert_eq!(remove.left_to_do(&now).avatar, Some(vec![]));
    }

    #[test]
    fn pauses_are_short_random_and_grow() {
        for r in [0, 1, 199, 200, 12345, u64::MAX] {
            assert!((50..250).contains(&(pause(1, r).as_millis() as u64)));
            assert!((50..450).contains(&(pause(2, r).as_millis() as u64)));
        }
        assert_ne!(pause(1, 3), pause(1, 4));
        let total: u128 = (1..ATTEMPTS).map(|t| pause(t, u64::MAX - 1).as_millis()).sum();
        assert!(total < 3_000, "giving up takes seconds, not minutes: {total} ms");
    }

    #[tokio::test]
    async fn conflicts_are_tried_again_until_the_change_lands() {
        let tries = &AtomicU32::new(0);
        let r = retry_conflicts(move || async move { if tries.fetch_add(1, Ordering::SeqCst) < 2 { Err(BackendError::Conflict) } else { Ok(7) } }).await;
        assert_eq!((r.unwrap(), tries.load(Ordering::SeqCst)), (7, 3));
    }

    #[tokio::test]
    async fn other_failures_are_not_tried_again_and_conflicts_stop() {
        let tries = &AtomicU32::new(0);
        let r: BResult<()> = retry_conflicts(move || async move {
            tries.fetch_add(1, Ordering::SeqCst);
            Err(BackendError::Forbidden("not an admin".into()))
        })
        .await;
        assert!(matches!(r, Err(BackendError::Forbidden(_))));
        assert_eq!(tries.load(Ordering::SeqCst), 1);

        let tries = &AtomicU32::new(0);
        let r: BResult<()> = retry_conflicts(move || async move {
            tries.fetch_add(1, Ordering::SeqCst);
            Err(BackendError::Conflict)
        })
        .await;
        assert!(matches!(r, Err(BackendError::Conflict)));
        assert_eq!(tries.load(Ordering::SeqCst), ATTEMPTS);
    }
}
