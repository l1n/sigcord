//! Managing a plain Signal group (one outside any server), as Signal's own
//! apps do: the rules and words are `crate::plain_group`'s; this changes
//! the group through the backend, which retries on a conflict (see
//! `group_retry.rs`). Each change is checked first, so a refusal says why
//! in plain words before anything is sent; a change Signal still refuses
//! gets core's words too (`group_failed.rs`).

use super::{CResult, Client, ClientError};
use crate::admin_view::InviteCandidate;
use crate::backend::{GroupChange, GroupInfo, WhoMay};
use crate::ids::{dm_peer, Aci, GroupId};
use crate::plain_group::{self, Permission, PlainGroupView};
use crate::tr;
use std::sync::Arc;
use crate::word;

impl Client {
    /// The group, if it's a plain Signal group we know: not a server's,
    /// not a 1:1 chat, not one of the app's own hidden groups.
    fn plain_info(&self, group: &GroupId) -> CResult<GroupInfo> {
        let e = self.inner.engine.lock().unwrap();
        if dm_peer(group).is_some() || e.locate(group).is_some() || e.app_group(group) {
            return Err(ClientError::Invalid(word!("That isn't a Signal group outside a server.").into()));
        }
        e.group(group).cloned().ok_or_else(|| ClientError::Invalid(word!("That group isn't known here yet.").into()))
    }

    /// Whether `group` is a plain Signal group we're in: it has group
    /// settings, Invite and the group link.
    pub fn is_plain_group(&self, group: &GroupId) -> bool {
        self.plain_info(group).is_ok_and(|g| g.members.contains(&self.me()))
    }

    /// A plain group's settings, for both apps to draw.
    pub fn plain_group(&self, group: &GroupId) -> CResult<PlainGroupView> {
        let info = self.plain_info(group)?;
        let me = self.me();
        let e = self.inner.engine.lock().unwrap();
        Ok(plain_group::view(&info, &me, &|a| if a == &me { tr!("You", in "yourself, in a list of people").into() } else { e.display_name(a, None) }))
    }

    /// Who from our contacts could be added: not us, not in it already
    /// (nor invited or asking), matching `query` by name or number, in the
    /// server invite list's order.
    pub async fn plain_group_candidates(&self, group: &GroupId, query: &str) -> CResult<Vec<InviteCandidate>> {
        let info = self.plain_info(group)?;
        let me = self.me();
        let contacts: Vec<_> = self
            .contacts()
            .await
            .into_iter()
            .filter(|c| c.aci != me && !info.members.contains(&c.aci) && !info.pending.contains(&c.aci) && !info.requesting.contains(&c.aci))
            .collect();
        let mut list: Vec<_> = contacts.iter().filter(|c| crate::admin_view::invite_matches(c, query)).collect();
        list.sort_by(|a, b| crate::admin_view::invite_order(a, b));
        list.dedup_by(|a, b| a.aci == b.aci);
        Ok(list
            .into_iter()
            .map(|c| InviteCandidate {
                aci: c.aci.0.clone(),
                label: crate::admin_view::contact_label(c),
                name: c.name.trim().into(),
                number: c.number.as_deref().map(str::trim).filter(|n| !n.is_empty() && !c.name.trim().is_empty()).map(String::from),
            })
            .collect())
    }

    /// Make `change` to a plain group, after Signal's rules say we may.
    /// `couldnt` says it for a notice if Signal refuses ("Couldn't add Ada").
    async fn change_plain<S: Into<String>>(&self, group: &GroupId, change: GroupChange, couldnt: impl Fn() -> S) -> CResult<()> {
        let info = self.plain_info(group)?;
        let left = change.left_to_do(&info);
        if left.is_empty() {
            return Ok(());
        }
        if let Some(why) = plain_group::refusal(&info, &self.me(), &left) {
            return Err(ClientError::Invalid(why.into()));
        }
        self.inner.backend.update_group(group, change).await.map_err(|e| self.group_failed(couldnt, e))?;
        // The settings show it at once, and the next change starts from it,
        // rather than waiting for the update event.
        self.refresh_group(group).await;
        Ok(())
    }

    pub(super) fn name_of(&self, who: &Aci) -> String {
        self.inner.engine.lock().unwrap().display_name(who, None)
    }

    /// Add people (Signal adds them at once if it can, else invites them).
    /// Returns the notice: "Added Ada and Grace to Family."
    pub async fn add_to_group(&self, group: &GroupId, who: &[Aci]) -> CResult<String> {
        let info = self.plain_info(group)?;
        let me = self.me();
        let who: Vec<Aci> = who.iter().filter(|a| **a != me && !info.members.contains(a) && !info.pending.contains(a)).cloned().collect();
        if who.is_empty() {
            return Err(ClientError::Invalid(word!("They're already in this group, or invited.").into()));
        }
        if let Some(a) = who.iter().find(|a| info.requesting.contains(a)) {
            return Err(ClientError::said(|| tr!("{name} asked to join: approve them instead.", name = self.name_of(a))));
        }
        let names: Vec<String> = who.iter().map(|a| self.name_of(a)).collect();
        let names = crate::lang::list(&names);
        self.change_plain(group, GroupChange { add_members: who, ..Default::default() }, || tr!("Couldn't add {names}")).await?;
        Ok(tr!("Added {names} to {group}.", group = group_name(&info)))
    }

    /// Remove someone, or take back an invite.
    pub async fn remove_from_group(&self, group: &GroupId, who: &Aci) -> CResult<()> {
        if who == &self.me() {
            return Err(ClientError::Invalid(word!("To go, leave the group.", in "you can't take yourself out of a group with the button for others").into()));
        }
        let name = self.name_of(who);
        self.change_plain(group, GroupChange { remove_members: vec![who.clone()], ..Default::default() }, || tr!("Couldn't remove {name}")).await
    }

    /// Make someone an admin, or (`on` false) take it back.
    pub async fn set_group_admin(&self, group: &GroupId, who: &Aci, on: bool) -> CResult<()> {
        let info = self.plain_info(group)?;
        if !info.members.contains(who) {
            return Err(ClientError::Invalid(word!("Only members can be admins.").into()));
        }
        let name = self.name_of(who);
        let change = if on { GroupChange { make_admin: vec![who.clone()], ..Default::default() } } else { GroupChange { revoke_admin: vec![who.clone()], ..Default::default() } };
        self.change_plain(group, change, || if on { tr!("Couldn't make {name} an admin") } else { tr!("Couldn't remove {name} as an admin") }).await
    }

    /// The group link on or off. Turning it on keeps whether an admin
    /// approves new members (off for a link that was off, as in Signal).
    pub async fn set_group_link(&self, group: &GroupId, on: bool) -> CResult<()> {
        let info = self.plain_info(group)?;
        let approval = info.invite_link.as_ref().is_some_and(|l| l.approval);
        let change = GroupChange { invite_link: Some(on), link_approval: on.then_some(approval), ..Default::default() };
        self.change_plain(group, change, || if on { tr!("Couldn't turn the group link on") } else { tr!("Couldn't turn the group link off") }).await
    }

    /// Whether joining through the link waits for an admin (Signal's
    /// "Approve new members"); the link stays as it is.
    pub async fn set_group_link_approval(&self, group: &GroupId, approval: bool) -> CResult<()> {
        let info = self.plain_info(group)?;
        if info.invite_link.is_none() {
            return Err(ClientError::Invalid(word!("Turn the group link on first.").into()));
        }
        let couldnt = || if approval { tr!("Couldn't make new members wait for an admin") } else { tr!("Couldn't let new members in without an admin") };
        self.change_plain(group, GroupChange { link_approval: Some(approval), ..Default::default() }, couldnt).await
    }

    /// A new link: the old one stops working.
    pub async fn reset_group_link(&self, group: &GroupId) -> CResult<()> {
        let info = self.plain_info(group)?;
        if info.invite_link.is_none() {
            return Err(ClientError::Invalid(word!("The group link is off.").into()));
        }
        self.change_plain(group, GroupChange { reset_invite_link: true, ..Default::default() }, || tr!("Couldn't reset the group link")).await
    }

    /// The link to share, if it's on and we may share it (admins, and
    /// anyone who may add people).
    pub fn group_link(&self, group: &GroupId) -> CResult<String> {
        let v = self.plain_group(group)?;
        if !v.link.on {
            return Err(ClientError::Invalid(if v.link.can_change { word!("The group link is off: turn it on in Group Settings.") } else { word!("This group has no link: an admin can turn it on.") }.into()));
        }
        if v.link.url.is_empty() {
            return Err(ClientError::Invalid(word!("Only admins can share this group's link.").into()));
        }
        Ok(v.link.url)
    }

    /// Let in, or turn down, someone asking to join through the link.
    pub async fn answer_group_request(&self, group: &GroupId, who: &Aci, approve: bool) -> CResult<()> {
        let info = self.plain_info(group)?;
        if !info.requesting.contains(who) {
            return Err(ClientError::Invalid(word!("They aren't asking to join any more.").into()));
        }
        let name = self.name_of(who);
        let change = if approve { GroupChange { add_members: vec![who.clone()], ..Default::default() } } else { GroupChange { remove_members: vec![who.clone()], ..Default::default() } };
        self.change_plain(group, change, || if approve { tr!("Couldn't approve {name}", in "someone who asked to join a group") } else { tr!("Couldn't deny {name}", in "someone who asked to join a group") }).await
    }

    /// The name and description (either may stay as it is).
    pub async fn edit_group_details(&self, group: &GroupId, title: Option<&str>, description: Option<&str>) -> CResult<()> {
        let title = title.map(plain_group::title_ok).transpose().map_err(|e| ClientError::Invalid(e.into()))?;
        let description = description.map(|d| d.trim().to_string());
        // Signal's limit.
        if description.as_ref().is_some_and(|d| d.chars().count() > 480) {
            return Err(ClientError::Invalid(word!("A group's description can be at most 480 characters.").into()));
        }
        self.change_plain(group, GroupChange { title, description, ..Default::default() }, || tr!("Couldn't change the group's details")).await
    }

    /// A new photo from a picture file, made square as Signal's are, or
    /// (None) no photo.
    pub async fn set_group_photo(&self, group: &GroupId, path: Option<&str>) -> CResult<()> {
        let bytes = match path {
            Some(p) => read_photo(p)?,
            None => vec![],
        };
        let couldnt = || if path.is_some() { tr!("Couldn't change the group's photo") } else { tr!("Couldn't remove the group's photo") };
        self.change_plain(group, GroupChange { avatar: Some(bytes), ..Default::default() }, couldnt).await
    }

    /// Who may add people, edit the group's details, or send messages.
    pub async fn set_group_permission(&self, group: &GroupId, permission: Permission, who: WhoMay) -> CResult<()> {
        self.change_plain(group, permission.change(who), || tr!("Couldn't change what members may do")).await
    }

    /// Leave a plain group. Its only admin makes someone else one first,
    /// as Signal asks.
    pub async fn leave_plain_group(&self, group: &GroupId) -> CResult<()> {
        let v = self.plain_group(group)?;
        if !v.leave_first.is_empty() {
            return Err(ClientError::Invalid(v.leave_first.into()));
        }
        self.inner.backend.leave_group(group).await.map_err(|e| self.group_failed(|| if v.title.is_empty() { tr!("Couldn't leave the group").to_string() } else { tr!("Couldn't leave {group}", group = v.title) }, e))
    }

    /// The group's photo, if it has one and the backend can get it; kept on
    /// disk under its key, so it shows offline.
    pub async fn group_photo(&self, group: &GroupId) -> Option<Arc<Vec<u8>>> {
        let key = self.plain_info(group).ok()?.avatar;
        if key.is_empty() {
            return None;
        }
        let blob = format!("gp:{key}");
        if let Some(b) = self.cached_blob(&blob) {
            return Some(Arc::new(b));
        }
        match self.inner.backend.group_avatar(group).await {
            Ok(Some(b)) => {
                self.keep_blob(&blob, &b);
                Some(Arc::new(b))
            }
            Ok(None) => None,
            Err(e) => {
                tracing::debug!("no group photo: {e}");
                None
            }
        }
    }
}

/// A picture file as a group's photo: square, as Signal's are.
pub(super) fn read_photo(path: &str) -> CResult<Vec<u8>> {
    let raw = std::fs::read(path).map_err(|e| ClientError::said(|| crate::lang::because(tr!("Couldn't read that picture"), &e.to_string())))?;
    crate::my_profile::prepare_photo(&raw, None).map_err(|e| ClientError::said(|| e.to_string()))
}

fn group_name(info: &GroupInfo) -> String {
    match info.title.trim() {
        "" => tr!("the group", in "a Signal group without a name, in the middle of a sentence").into(),
        t => t.into(),
    }
}
