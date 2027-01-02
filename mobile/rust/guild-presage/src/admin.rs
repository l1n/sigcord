//! Group administration: create, change membership/roles/title/description/
//! announcement-only, leave.
//!
//! presage only consumes groups, so this drives libsignal-service-rs's
//! `GroupsManager` directly. It never opens a second *identified* websocket
//! (that would displace presage's receiving one): group auth and profile key
//! credentials go over HTTPS with the device's basic-auth credentials, and the
//! `GroupsManager` gets its own unidentified websocket.
//!
//! After a change the new group state is fetched, saved into presage's store
//! and announced to the members with an empty group message at the new
//! revision; their clients then fetch the group from the server. (presage
//! strips `group_change` from outgoing group contexts, so the signed change
//! itself is not attached.)

use crate::conflict::{change_group, Joiner, Member};
use crate::{emit_group, master_key, other, Mgr, State};
use std::collections::HashMap;
use std::rc::Rc;
use guild_core::{lang, tr, tr_n};
use guild_core::backend::{BResult, BackendError, BackendEvent, GroupChange, InvitePreview, WhoMay};
use guild_core::ids::{Aci, GroupId, GroupRef, MasterKey};
use presage::libsignal_service::configuration::{Endpoint, ServiceConfiguration, ServiceCredentials};
use presage::libsignal_service::groups_v2::{
    decrypt_group, AccessControl, AccessRequired, Group, GroupInviteLink, GroupJoinInfo, GroupMemberCandidate,
    GroupOperations, GroupsManager, InMemoryCredentialsCache, Role,
};
use presage::libsignal_service::prelude::{GroupMasterKey, GroupSecretParams, ProfileKey};
use presage::libsignal_service::protocol::{Aci as LAci, ServiceId};
use presage::libsignal_service::push_service::{HttpAuthOverride, PushService, ServiceError};
use presage::libsignal_service::utils::TryIntoE164;
use presage::libsignal_service::websocket::Unidentified;
use presage::libsignal_service::zkgroup::profiles::{ExpiringProfileKeyCredential, ExpiringProfileKeyCredentialResponse};
use presage::libsignal_service::zkgroup::{self, ServerPublicParams, Timestamp};
use presage::proto::group_change::{actions, Actions};
use presage::proto::DataMessage;
use presage::store::ContentsStore;
use tokio::sync::mpsc;

pub(crate) const USER_AGENT: &str = concat!("signal-guilds-presage/", env!("CARGO_PKG_VERSION"));

pub(crate) fn service_err(e: ServiceError) -> BackendError {
    match e {
        ServiceError::Unauthorized => BackendError::Forbidden(tr!("the group server refused the change").into()),
        ServiceError::UnhandledResponseCode { status, body } if status.as_u16() == 403 => {
            BackendError::Forbidden(lang::because(tr!("the group server refused the change"), &body))
        }
        // The group server's word for one that has ended; its body isn't the
        // JSON other servers send with it.
        ServiceError::Locked(_) => BackendError::Forbidden(tr!("the group has ended").into()),
        ServiceError::UnhandledResponseCode { status, .. } if status.as_u16() == 423 => BackendError::Forbidden(tr!("the group has ended").into()),
        ServiceError::NotFoundError => BackendError::NotFound(tr!("group", in "what Signal didn't find").into()),
        ServiceError::RateLimitExceeded { retry_after } => BackendError::RateLimited { retry_after: retry_after.and_then(|d| d.to_std().ok()) },
        ServiceError::ProofRequiredError(p) => BackendError::Challenge(guild_core::challenge::Challenge { token: p.token, options: p.options }),
        e => BackendError::Other(e.to_string()),
    }
}

fn group_ops(mk: &[u8; 32]) -> GroupOperations {
    GroupOperations::new(GroupSecretParams::derive_from_master_key(GroupMasterKey::new(*mk)))
}

// Not translated: ours, or Signal's, and nothing a person can mend.
fn laci(a: &Aci) -> BResult<LAci> {
    crate::mapping::uuid_of(a).map(LAci::from).ok_or_else(|| other(format!("not an ACI: {}", a.0)))
}

/// An HTTPS push service authenticated as this linked device.
pub(crate) fn identified_push(m: &Mgr) -> BResult<PushService> {
    Ok(PushService::new(m.registration_data().signal_servers, Some(credentials(m)?), USER_AGENT))
}

/// This linked device's credentials (for HTTPS, and gRPC's own channels).
pub(crate) fn credentials(m: &Mgr) -> BResult<ServiceCredentials> {
    let reg = m.registration_data();
    // RegistrationData keeps the password crate-private but serializes it.
    let password = serde_json::to_value(reg)
        .map_err(other)?
        .get("password")
        .and_then(|p| p.as_str())
        .map(str::to_owned)
        // Not translated: ours, or Signal's, and nothing a person can mend.
        .ok_or_else(|| other("no password in the registration data"))?;
    let creds = ServiceCredentials {
        aci: Some(reg.service_ids.aci),
        pni: Some(reg.service_ids.pni),
        phonenumber: (&reg.phone_number).try_into_e164().map_err(other)?,
        password: Some(password),
        device_id: reg.device_id.and_then(|d| d.try_into().ok()),
    };
    Ok(creds)
}

/// Status check plus body, for raw HTTPS calls on a [`PushService`].
pub(crate) async fn checked_bytes(resp: reqwest::Response) -> BResult<Vec<u8>> {
    let status = resp.status();
    let after = resp.headers().get("retry-after").and_then(|h| h.to_str().ok()?.trim().parse().ok()).map(std::time::Duration::from_secs);
    let body = resp.bytes().await.map_err(other)?.to_vec();
    match status.as_u16() {
        200..=299 => Ok(body),
        401 | 403 => Err(BackendError::Forbidden(tr!("server said {status}"))),
        404 => Err(BackendError::NotFound(tr!("server said {status}"))),
        429 => Err(BackendError::RateLimited { retry_after: after }),
        _ => Err(other(lang::because(&tr!("server said {status}"), &String::from_utf8_lossy(&body)))),
    }
}

pub(crate) struct Admin {
    push: PushService,
    pub(crate) gm: GroupsManager<InMemoryCredentialsCache>,
    pub(crate) me: LAci,
    pub(crate) my_key: ProfileKey,
}

impl Admin {
    async fn new(m: &Mgr) -> BResult<Admin> {
        let reg = m.registration_data();
        let servers = reg.signal_servers;
        let push = identified_push(m)?;
        let ws = PushService::new(servers, None, USER_AGENT)
            .ws::<Unidentified>("/v1/websocket/", "/v1/keepalive", &[], None)
            .await
            .map_err(service_err)?;
        let spp = ServiceConfiguration::from(servers).zkgroup_server_public_params;
        let gm = GroupsManager::new(reg.service_ids.clone(), push.clone(), ws, InMemoryCredentialsCache::default(), spp);
        Ok(Admin { push, gm, me: reg.service_ids.aci(), my_key: reg.profile_key() })
    }

    pub(crate) fn spp(&self) -> &ServerPublicParams {
        self.gm.server_public_params()
    }

    /// A group call's token (GET /v1/groups/token, a `GroupExternalCredential`
    /// whose token string is the proof Signal's call server takes) and each
    /// member's ACI encrypted for the group, as RingRTC wants them.
    pub(crate) async fn group_call_auth(&mut self, m: &Mgr, mk: &[u8; 32]) -> BResult<(Vec<u8>, Vec<(Aci, Vec<u8>)>)> {
        let secret = GroupSecretParams::derive_from_master_key(GroupMasterKey::new(*mk));
        let auth = self.gm.get_authorization_for_today(&mut rand::rng(), secret).await.map_err(service_err)?;
        let resp = self
            .push
            .request(reqwest::Method::GET, Endpoint::storage("/v1/groups/token"), HttpAuthOverride::Identified(auth))
            .map_err(service_err)?
            .send()
            .await
            .map_err(other)?;
        let body = checked_bytes(resp).await?;
        let acis: Vec<LAci> = match m.store().group(*mk).await.ok().flatten() {
            Some(g) => g.members.iter().map(|x| x.aci).collect(),
            None => self.fetch(mk).await?.members.iter().map(|x| x.aci).collect(),
        };
        // Not translated: ours, or Signal's, and nothing a person can mend.
        call_auth_from(&body, &secret, acis).ok_or_else(|| other("no group call token"))
    }

    pub(crate) async fn fetch(&mut self, mk: &[u8; 32]) -> BResult<Group> {
        let enc = self.gm.fetch_encrypted_group(&mut rand::rng(), mk).await.map_err(service_err)?;
        decrypt_group(mk, enc).map_err(other)
    }

    /// GET /v1/profile/{aci}/{version}/{request}?credentialType=expiringProfileKey
    /// (the HTTPS twin of libsignal-service's websocket-only helper).
    pub(crate) async fn credential(&self, aci: LAci, key: ProfileKey) -> BResult<ExpiringProfileKeyCredential> {
        let spp = self.spp();
        let context = spp.create_profile_key_credential_request_context(rand::random(), aci, key);
        let request = hex::encode(zkgroup::serialize(&context.get_request()));
        let version = String::from_utf8_lossy(&key.get_profile_key_version(aci).hex_bytes()).into_owned();
        let path = format!(
            "/v1/profile/{}/{}/{}?credentialType=expiringProfileKey",
            aci.service_id_string(),
            version,
            request
        );
        let resp = self
            .push
            .request(reqwest::Method::GET, Endpoint::service(path), HttpAuthOverride::NoOverride)
            .map_err(service_err)?
            .send()
            .await
            .map_err(other)?;
        let body = checked_bytes(resp).await?;
        let v: serde_json::Value = serde_json::from_slice(&body).map_err(other)?;
        let b64 = v
            .get("credential")
            .and_then(|c| c.as_str())
            // Not translated: ours, or Signal's, and nothing a person can mend.
            .ok_or_else(|| BackendError::NotFound("a profile key credential".into()))?;
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD.decode(b64).map_err(other)?;
        let response: ExpiringProfileKeyCredentialResponse = zkgroup::deserialize(&bytes).map_err(other)?;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(other)?.as_secs();
        spp.receive_expiring_profile_key_credential(&context, &response, Timestamp::from_epoch_seconds(now))
            .map_err(other)
    }
}

/// Run `f` with the (lazily created) admin context. Admin operations are
/// serialized, which also avoids racing ourselves on group revisions; our
/// other devices and other admins we race in `conflict::change_group`.
pub(crate) async fn with_admin<T>(
    m: &Mgr,
    st: &State,
    f: impl AsyncFnOnce(&mut Admin) -> BResult<T>,
) -> BResult<T> {
    let mut guard = st.admin.lock().await;
    if guard.is_none() {
        *guard = Some(Admin::new(m).await?);
    }
    let admin = guard.as_mut().expect("just set");
    // The phone may have made a new one since (own_key.rs).
    admin.my_key = m.registration_data().profile_key();
    let res = f(admin).await;
    if matches!(&res, Err(e) if dead_websocket(e)) {
        // Rebuild it next time.
        *guard = None;
    }
    res
}

/// The unidentified websocket is gone (`ServiceError::WsError`, `WsClosing`).
/// Only group photos come over it; the rest of [`Admin`] is HTTPS.
pub(crate) fn dead_websocket(e: &BackendError) -> bool {
    matches!(e, BackendError::Other(e) if e.to_lowercase().contains("websocket"))
}

/// A profile key for `aci`: from presage's profile keys, else from any group
/// we share with them.
pub(crate) async fn profile_key_of(m: &Mgr, aci: LAci) -> Option<ProfileKey> {
    if aci == m.registration_data().service_ids.aci() {
        return Some(m.registration_data().profile_key());
    }
    if let Ok(Some(k)) = m.store().profile_key(&ServiceId::from(aci)).await {
        return Some(k);
    }
    let groups = m.store().groups().await.ok()?;
    for (_, g) in groups.flatten() {
        // Members, and those asking to be let in.
        if let Some((_, key)) = crate::names::people_of(&g).into_iter().find(|p| p.0 == aci) {
            return Some(key);
        }
    }
    None
}

/// The access control for the groups we create for servers (a plain
/// group's is new_group.rs's): admins manage membership and
/// attributes (guild channels are administered by the engine), no invite link.
pub fn guild_access_control() -> AccessControl {
    AccessControl {
        attributes: AccessRequired::Administrator,
        members: AccessRequired::Administrator,
        add_from_invite_link: AccessRequired::Unsatisfiable,
        member_label: AccessRequired::Member,
    }
}

/// The encrypted initial group state for `GroupsManager::create_group`.
/// Candidates without a credential become pending invites.
pub fn build_new_group(
    mk: &[u8; 32],
    spp: &ServerPublicParams,
    title: &str,
    description: &str,
    self_credential: &ExpiringProfileKeyCredential,
    candidates: &[GroupMemberCandidate],
) -> BResult<presage::proto::Group> {
    encrypted_group(mk, spp, title, description, &guild_access_control(), String::new(), None, self_credential, candidates)
}

/// [`build_new_group`] with who may do what, and an uploaded photo's key
/// ("" for none): plain groups' too (new_group.rs).
#[allow(clippy::too_many_arguments)]
pub(crate) fn encrypted_group(
    mk: &[u8; 32],
    spp: &ServerPublicParams,
    title: &str,
    description: &str,
    access: &AccessControl,
    photo: String,
    timer: Option<u32>,
    self_credential: &ExpiringProfileKeyCredential,
    candidates: &[GroupMemberCandidate],
) -> BResult<presage::proto::Group> {
    group_ops(mk)
        .encrypt_group_with_credentials(
            title,
            (!description.is_empty()).then_some(description),
            timer.map(|duration| presage::libsignal_service::groups_v2::Timer { duration }).as_ref(),
            Some(access),
            self_credential,
            candidates,
            spp,
            photo,
            &mut rand::rng(),
        )
        .map_err(other)
}

/// Whom of `change`'s additions to add to `current`: people who are
/// neither members, invited nor asking (adding someone who asked approves
/// them, in `build_actions`). Someone another admin or our other device
/// just added is left out, so the change doesn't fail on them.
pub(crate) fn to_add(current: &Group, change: &GroupChange) -> BResult<Vec<LAci>> {
    let mut out = vec![];
    for aci in &change.add_members {
        let aci = laci(aci)?;
        if current.members.iter().any(|x| x.aci == aci)
            || current.members_pending_profile_key.iter().any(|p| p.address == ServiceId::from(aci))
            || current.members_pending_admin_approval.iter().any(|r| r.aci == aci)
        {
            continue;
        }
        out.push(aci);
    }
    Ok(out)
}

/// The additions of `change` to `current`, and `change` without those who
/// can't be added: `credential` gives None for them, or an answer that
/// won't change by asking again at once. Left in, one of them had Signal's
/// server, or us, refuse everything else in the change with them.
pub(crate) async fn additions(
    mk: &[u8; 32],
    spp: &ServerPublicParams,
    current: &Group,
    change: &GroupChange,
    mut credential: impl AsyncFnMut(LAci) -> BResult<Option<ExpiringProfileKeyCredential>>,
) -> BResult<(Vec<actions::AddMemberAction>, GroupChange, usize)> {
    let (mut adds, mut left_out) = (vec![], vec![]);
    for aci in to_add(current, change)? {
        match credential(aci).await {
            Ok(Some(c)) => adds.push(group_ops(mk).build_add_member_action_with_credential(&c, Role::Default, spp)),
            Ok(None) | Err(BackendError::NotFound(_) | BackendError::Forbidden(_)) => left_out.push(crate::mapping::aci_of(aci.into())),
            Err(e) => return Err(e),
        }
    }
    let mut rest = change.clone();
    rest.add_members.retain(|a| !left_out.contains(a));
    // Nor promoted: they aren't members.
    rest.make_admin.retain(|a| !left_out.contains(a));
    Ok((adds, rest, left_out.len()))
}

/// The group change for `change` against the current state, minus member
/// additions (which need server credentials; passed in as `adds`).
/// Returns `None` if nothing would change.
pub fn build_actions(
    mk: &[u8; 32],
    current: &Group,
    change: &GroupChange,
    adds: Vec<actions::AddMemberAction>,
) -> BResult<Option<Actions>> {
    let ops = group_ops(mk);
    let mut rng = rand::rng();
    let member = |a: LAci| current.members.iter().find(|m| m.aci == a);
    let pending = |a: LAci| current.members_pending_profile_key.iter().any(|p| p.address == ServiceId::from(a));
    let requesting = |a: LAci| current.members_pending_admin_approval.iter().any(|r| r.aci == a);
    // Only people who are neither members, invited nor asking get added
    // (see update_group); adding someone who asked approves them.
    let adding: Vec<LAci> = change
        .add_members
        .iter()
        .filter_map(|a| laci(a).ok())
        .filter(|a| member(*a).is_none() && !pending(*a) && !requesting(*a))
        .collect();
    let mut act = Actions { add_members: adds, ..Default::default() };
    for a in &change.add_members {
        let x = laci(a)?;
        if requesting(x) {
            let role = if change.make_admin.contains(a) { Role::Administrator } else { Role::Default };
            act.promote_members_pending_admin_approval.push(ops.build_promote_requesting_member_action(x, role).map_err(other)?);
        }
    }

    for a in &change.remove_members {
        let a = laci(a)?;
        if member(a).is_some() {
            act.delete_members.push(ops.build_remove_member_action(a).map_err(other)?);
        } else if pending(a) {
            act.delete_members_pending_profile_key
                .push(ops.build_remove_pending_member_action(ServiceId::from(a)).map_err(other)?);
        } else if requesting(a) {
            act.delete_members_pending_admin_approval.push(ops.build_remove_requesting_member_action(a).map_err(other)?);
        }
    }
    for a in &change.make_admin {
        let a = laci(a)?;
        let promote = match member(a) {
            Some(m) => m.role != Role::Administrator,
            None => adding.contains(&a),
        };
        if promote {
            act.modify_member_roles.push(ops.build_modify_member_role_action(a, Role::Administrator).map_err(other)?);
        }
    }
    for a in &change.revoke_admin {
        let a = laci(a)?;
        if member(a).is_some_and(|m| m.role == Role::Administrator) {
            act.modify_member_roles.push(ops.build_modify_member_role_action(a, Role::Default).map_err(other)?);
        }
    }
    if let Some(t) = change.title.as_deref().filter(|t| *t != current.title) {
        act.modify_title = Some(ops.build_modify_title_action(t, &mut rng));
    }
    if let Some(d) = change.description.as_deref().filter(|d| *d != current.description_text.as_deref().unwrap_or("")) {
        act.modify_description = Some(ops.build_modify_description_action(d, &mut rng));
    }
    if let Some(a) = change.announcement_only.filter(|a| *a != current.announcements_only) {
        act.modify_announcements_only = Some(actions::ModifyAnnouncementsOnlyAction { announcements_only: a });
    }
    let access = current.access_control.as_ref().map(|a| a.add_from_invite_link);
    // Any lets the link add people; Administrator makes them ask first.
    let link = |approval: bool| if approval { AccessRequired::Administrator } else { AccessRequired::Any };
    let want = match change.invite_link {
        Some(true) => Some(link(change.link_approval.unwrap_or(true))),
        Some(false) => Some(AccessRequired::Unsatisfiable),
        None => change.link_approval.filter(|_| matches!(access, Some(AccessRequired::Any | AccessRequired::Administrator))).map(link),
    };
    if let Some(w) = want.filter(|w| Some(*w) != access) {
        act.modify_add_from_invite_link_access = Some(ops.build_modify_invite_link_access_action(w));
    }
    let who = |w: WhoMay| match w {
        WhoMay::Admins => AccessRequired::Administrator,
        WhoMay::Members => AccessRequired::Member,
    };
    let now = current.access_control.as_ref();
    if let Some(w) = change.details_access.map(who).filter(|w| now.map(|a| a.attributes) != Some(*w)) {
        act.modify_attributes_access = Some(actions::ModifyAttributesAccessControlAction { attributes_access: w.into() });
    }
    if let Some(w) = change.members_access.map(who).filter(|w| now.map(|a| a.members) != Some(*w)) {
        act.modify_member_access = Some(actions::ModifyMembersAccessControlAction { members_access: w.into() });
    }
    if change.reset_invite_link || (change.invite_link == Some(true) && current.invite_link_password.is_empty()) {
        act.modify_invite_link_password = Some(ops.build_modify_invite_link_password_action(GroupInviteLink::new_password(&mut rng)));
    }

    let empty = act.add_members.is_empty()
        && act.delete_members.is_empty()
        && act.delete_members_pending_profile_key.is_empty()
        && act.modify_member_roles.is_empty()
        && act.modify_title.is_none()
        && act.modify_description.is_none()
        && act.modify_announcements_only.is_none()
        && act.promote_members_pending_admin_approval.is_empty()
        && act.delete_members_pending_admin_approval.is_empty()
        && act.modify_add_from_invite_link_access.is_none()
        && act.modify_attributes_access.is_none()
        && act.modify_member_access.is_none()
        && act.modify_invite_link_password.is_none();
    if empty {
        return Ok(None);
    }
    act.version = current.version + 1;
    // group_id and source_user_id are filled in by the server.
    Ok(Some(act))
}

/// A new group photo, once uploaded (`key`; empty removes it), added to
/// what [`build_actions`] made of the rest of the change.
pub fn with_avatar(mk: &[u8; 32], current: &Group, built: Option<Actions>, key: Option<&str>) -> Option<Actions> {
    let Some(key) = key.filter(|k| *k != current.avatar) else { return built };
    let mut act = built.unwrap_or_else(|| Actions { version: current.version + 1, ..Default::default() });
    act.modify_avatar = Some(group_ops(mk).build_modify_avatar_action(key.to_string()));
    Some(act)
}

/// The group's photo, decrypted; None if it has none.
pub(crate) async fn group_avatar(m: &Mgr, st: &Rc<State>, gid: GroupId) -> BResult<Option<Vec<u8>>> {
    let mk = master_key(m, st, &gid).await?;
    let key = m.store().group(mk).await.map_err(other)?.map(|g| g.avatar).unwrap_or_default();
    if key.is_empty() {
        return Ok(None);
    }
    let params = GroupSecretParams::derive_from_master_key(GroupMasterKey::new(mk));
    with_admin(m, st, async |a| a.gm.retrieve_avatar(&key, params).await.map_err(service_err)).await
}

/// Set our own member label (emoji + text, shown next to our name in the
/// group). `None` if it's already set that way, so syncing labels across many
/// groups doesn't bump their revisions. Empty text/emoji clear it.
pub fn build_label_action(
    mk: &[u8; 32],
    current: &Group,
    me: LAci,
    emoji: Option<&str>,
    text: &str,
) -> BResult<Option<Actions>> {
    let mine = current
        .members
        .iter()
        .find(|m| m.aci == me)
        .ok_or_else(|| BackendError::Forbidden(tr!("not a member of this group").into()))?;
    let emoji = emoji.unwrap_or("");
    if mine.label.as_deref().unwrap_or("") == text && mine.label_emoji.as_deref().unwrap_or("") == emoji {
        return Ok(None);
    }
    let secret = GroupSecretParams::derive_from_master_key(GroupMasterKey::new(*mk));
    // Labels are bare UTF-8 in a padded zkgroup blob (no GroupAttributeBlob
    // wrapper), the format libsignal-service-rs decrypts; empty means unset.
    let enc = |s: &str| if s.is_empty() { vec![] } else { secret.encrypt_blob_with_padding(rand::random(), s.as_bytes(), 0) };
    Ok(Some(Actions {
        version: current.version + 1,
        modify_member_labels: vec![actions::ModifyMemberLabelAction {
            user_id: zkgroup::serialize(&secret.encrypt_service_id(me.into())),
            label_emoji: enc(emoji),
            label_string: enc(text),
        }],
        ..Default::default()
    }))
}

pub(crate) async fn set_member_label(
    m: Mgr,
    st: &Rc<State>,
    ev: &mpsc::UnboundedSender<BackendEvent>,
    gid: GroupId,
    emoji: Option<String>,
    text: String,
) -> BResult<()> {
    let mk = master_key(&m, st, &gid).await?;
    let group = with_admin(&m, st, async |a| {
        let me = a.me;
        let landed = change_group(&mut Member { admin: a, mk }, async |_, current: &Group| {
            build_label_action(&mk, current, me, emoji.as_deref(), &text)
        })
        .await?;
        match landed {
            Some(_) => a.fetch(&mk).await.map(Some),
            None => Ok(None),
        }
    })
    .await?;
    if let Some(group) = group {
        publish(&m, st, ev, mk, group).await;
    }
    Ok(())
}

/// Save the new state and tell the members to fetch it.
pub(crate) async fn publish(m: &Mgr, st: &Rc<State>, ev: &mpsc::UnboundedSender<BackendEvent>, mk: [u8; 32], group: Group) {
    if let Err(e) = m.store().save_group(mk, group).await {
        tracing::warn!("saving group: {e}");
    }
    let ts = guild_core::ids::now_ms();
    let mut m2 = m.clone();
    let update = DataMessage { timestamp: Some(ts), ..Default::default() };
    if let Err(e) = crate::session_lock::send_to_group(&mut m2, &mk, update, ts).await {
        tracing::warn!("announcing the group change failed (members will see it on their next fetch): {e}");
    }
    emit_group(m, ev, st, mk).await;
}

pub(crate) async fn create_group(
    m: Mgr,
    st: &Rc<State>,
    ev: &mpsc::UnboundedSender<BackendEvent>,
    title: &str,
    description: &str,
    members: &[Aci],
) -> BResult<GroupRef> {
    let mk: [u8; 32] = rand::random();
    let group = with_admin(&m, st, async |a| {
        let self_cred = a.credential(a.me, a.my_key).await?;
        let mut candidates = vec![];
        for aci in members {
            let aci = laci(aci)?;
            if aci == a.me {
                continue;
            }
            let credential = match profile_key_of(&m, aci).await {
                Some(k) => match a.credential(aci, k).await {
                    Ok(c) => Some(c),
                    Err(e) => {
                        tracing::warn!("no credential for {}; inviting instead: {e}", aci.service_id_string());
                        None
                    }
                },
                None => None,
            };
            candidates.push(GroupMemberCandidate { service_id: aci.into(), credential });
        }
        let proto = build_new_group(&mk, a.spp(), title, description, &self_cred, &candidates)?;
        a.gm.create_group(&mut rand::rng(), &mk, proto).await.map_err(service_err)?;
        a.fetch(&mk).await
    })
    .await?;
    publish(&m, st, ev, mk, group).await;
    Ok(GroupRef { id: crate::group_id_of(&mk), master_key: Some(MasterKey(mk)) })
}

pub(crate) async fn update_group(
    m: Mgr,
    st: &Rc<State>,
    ev: &mpsc::UnboundedSender<BackendEvent>,
    gid: GroupId,
    change: GroupChange,
) -> BResult<()> {
    let mk = master_key(&m, st, &gid).await?;
    // Whom the last try left out, and the group as it found it.
    let (mut left_out, mut seen) = (0, None);
    let group = with_admin(&m, st, async |a| {
        // A new photo is uploaded once, before the change and its tries.
        let avatar = match change.avatar.as_deref() {
            None => None,
            Some([]) => Some(String::new()),
            Some(bytes) => Some(a.gm.upload_avatar(&mut rand::rng(), &mk, &guild_core::clean_media::clean(bytes.to_vec())?).await.map_err(service_err)?),
        };
        // Credentials asked for once, kept across tries.
        let mut creds: HashMap<LAci, ExpiringProfileKeyCredential> = HashMap::new();
        let landed = change_group(&mut Member { admin: a, mk }, async |s: &mut Member<'_>, current: &Group| {
            let admin = &*s.admin;
            let (adds, rest, out) = additions(&mk, admin.spp(), current, &change, async |aci| {
                if let Some(c) = creds.get(&aci) {
                    return Ok(Some(*c));
                }
                let Some(key) = profile_key_of(&m, aci).await else { return Ok(None) };
                let c = admin.credential(aci, key).await?;
                Ok(Some(*creds.entry(aci).or_insert(c)))
            })
            .await?;
            left_out = out;
            seen = Some(current.clone());
            Ok(with_avatar(&mk, current, build_actions(&mk, current, &rest, adds)?, avatar.as_deref()))
        })
        .await?;
        match landed {
            Some(_) => a.fetch(&mk).await.map(Some),
            None => Ok(None),
        }
    })
    .await?;
    match (group, seen) {
        (Some(group), _) => publish(&m, st, ev, mk, group).await,
        // Nothing left to do, though our copy may not show it yet: core
        // plans from that, and would ask for the same again.
        (None, Some(now)) => {
            // Only when it's news: core looks again at each update.
            if crate::revision(&m, mk).await < now.version && crate::stored_group::save_unless_older(m.store(), mk, now).await {
                emit_group(&m, ev, st, mk).await;
            }
        }
        (None, None) => {}
    }
    if left_out > 0 {
        return Err(other(tr_n!(
            left_out,
            "1 person could not be added: no profile key is known for them yet (they need to message you, share a group with you, or be a synced contact first)",
            "{left_out} people could not be added: no profile key is known for them yet (they need to message you, share a group with you, or be a synced contact first)",
            in "to a group"
        )));
    }
    Ok(())
}

fn parse_link(url: &str) -> BResult<GroupInviteLink> {
    GroupInviteLink::parse(url).ok_or_else(|| BackendError::NotFound(tr!("not a Signal group link").into()))
}

/// What a group link leads to: from our store if we're in the group, else
/// the group server's join info.
pub(crate) async fn invite_preview(m: &Mgr, st: &State, url: &str) -> BResult<InvitePreview> {
    let link = parse_link(url)?;
    let mk = link.master_key;
    let group = GroupRef { id: crate::group_id_of(&mk), master_key: Some(MasterKey(mk)) };
    let me = m.registration_data().service_ids.aci();
    if let Some(g) = m.store().group(mk).await.ok().flatten().filter(|g| g.members.iter().any(|x| x.aci == me)) {
        return Ok(InvitePreview {
            group,
            title: g.title.clone(),
            description: g.description.clone().unwrap_or_default(),
            member_count: g.members.len() as u32,
            approval: g.access_control.as_ref().is_some_and(|a| a.add_from_invite_link == AccessRequired::Administrator),
            requested: false,
            joined: true,
            server: false,
        });
    }
    let info = with_admin(m, st, async |a| a.gm.group_join_info(&mut rand::rng(), &link).await.map_err(service_err)).await?;
    if !matches!(info.add_from_invite_link, AccessRequired::Any | AccessRequired::Administrator) {
        return Err(BackendError::Forbidden(tr!("this group's invite link is off").into()));
    }
    Ok(InvitePreview {
        group,
        title: info.title,
        description: info.description_text.unwrap_or_default(),
        member_count: info.member_count,
        approval: info.add_from_invite_link == AccessRequired::Administrator,
        requested: info.pending_admin_approval,
        joined: false,
        server: false,
    })
}

/// Join through a group link, or ask to where it needs an admin's approval.
pub(crate) async fn join_by_link(
    m: Mgr,
    st: &Rc<State>,
    ev: &mpsc::UnboundedSender<BackendEvent>,
    url: &str,
) -> BResult<InvitePreview> {
    let mut p = invite_preview(&m, st, url).await?;
    if p.joined || p.requested {
        return Ok(p);
    }
    let link = parse_link(url)?;
    let mk = link.master_key;
    let joined = with_admin(&m, st, async |a| {
        let cred = a.credential(a.me, a.my_key).await?;
        let ops = group_ops(&mk);
        // Built against what the link shows now: whether it asks an admin
        // first may have changed since the preview.
        let landed = change_group(&mut Joiner { admin: a, link: &link }, async |s: &mut Joiner<'_>, info: &GroupJoinInfo| {
            if info.pending_admin_approval {
                return Ok(None);
            }
            let mut act = Actions { version: info.version + 1, ..Default::default() };
            if info.add_from_invite_link == AccessRequired::Administrator {
                act.add_members_pending_admin_approval.push(ops.build_request_to_join_action(&cred, s.admin.spp()));
            } else {
                act.add_members.push(ops.build_join_from_invite_link_action(&cred, s.admin.spp()));
            }
            Ok(Some(act))
        })
        .await?;
        match landed {
            Some(info) if info.add_from_invite_link != AccessRequired::Administrator => a.fetch(&mk).await.map(Some),
            _ => Ok(None),
        }
    })
    .await?;
    match joined {
        Some(group) => {
            publish(&m, st, ev, mk, group).await;
            p.joined = true;
        }
        None => p.requested = true,
    }
    Ok(p)
}

pub(crate) async fn leave_group(m: Mgr, st: &Rc<State>, ev: &mpsc::UnboundedSender<BackendEvent>, gid: GroupId) -> BResult<()> {
    let mk = master_key(&m, st, &gid).await?;
    if m.store().group(mk).await.ok().flatten().is_some_and(|g| g.terminated == Some(true)) {
        // Signal takes no change to one that has ended: it goes from here alone.
        m.store().mark_group_left(mk).await.map_err(other)?;
        emit_group(&m, ev, st, mk).await;
        return Ok(());
    }
    let after = with_admin(&m, st, async |a| {
        let me = a.me;
        let landed = change_group(&mut Member { admin: a, mk }, async |_, current: &Group| {
            Ok(Some(Actions {
                version: current.version + 1,
                delete_members: vec![group_ops(&mk).build_remove_member_action(me).map_err(other)?],
                ..Default::default()
            }))
        })
        .await?;
        // We can no longer fetch the group; build the new state locally so
        // the goodbye message goes to the remaining members at the new revision.
        // Not translated: ours, or Signal's, and nothing a person can mend.
        let mut current = landed.ok_or_else(|| other("leaving changed nothing"))?;
        current.members.retain(|x| x.aci != me);
        current.version += 1;
        Ok(current)
    })
    .await?;
    if let Err(e) = m.store().save_group(mk, after).await {
        tracing::warn!("saving group: {e}");
    }
    let ts = guild_core::ids::now_ms();
    let mut m2 = m.clone();
    if let Err(e) = crate::session_lock::send_to_group(&mut m2, &mk, DataMessage { timestamp: Some(ts), ..Default::default() }, ts).await {
        tracing::warn!("announcing that we left failed: {e}");
    }
    m.store().mark_group_left(mk).await.map_err(other)?;
    emit_group(&m, ev, st, mk).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use presage::libsignal_service::groups_v2::{GroupChange as Gc, Member};
    use presage::libsignal_service::prelude::ProtobufMessage;
    use presage::libsignal_service::zkgroup::profiles::AnyProfileKeyCredentialPresentation;
    use presage::libsignal_service::zkgroup::ServerSecretParams;
    use presage::proto;
    use uuid::Uuid;

    fn now() -> Timestamp {
        Timestamp::from_epoch_seconds(
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() / 86400 * 86400,
        )
    }

    /// Plays the server: issues an expiring profile key credential.
    fn issue(server: &ServerSecretParams, aci: LAci, key: ProfileKey) -> ExpiringProfileKeyCredential {
        let spp = server.get_public_params();
        let ctx = spp.create_profile_key_credential_request_context(rand::random(), aci, key);
        let expires = Timestamp::from_epoch_seconds(now().epoch_seconds() + 5 * 86400);
        let resp = server
            .issue_expiring_profile_key_credential(rand::random(), &ctx.get_request(), aci, key.get_commitment(aci), expires)
            .unwrap();
        spp.receive_expiring_profile_key_credential(&ctx, &resp, now()).unwrap()
    }

    /// What the group server does before signing: fill in the group id and the
    /// (encrypted) editor.
    fn as_server_would_sign(mk: &[u8; 32], editor: LAci, mut actions: Actions) -> proto::GroupChange {
        let secret = GroupSecretParams::derive_from_master_key(GroupMasterKey::new(*mk));
        actions.group_id = secret.get_group_identifier().to_vec();
        actions.source_user_id = group_ops(mk).build_remove_member_action(editor).unwrap().deleted_user_id;
        proto::GroupChange { actions: actions.encode_to_vec(), server_signature: vec![], change_epoch: 0 }
    }

    fn aci() -> LAci {
        LAci::from(Uuid::new_v4())
    }

    fn gaci(a: LAci) -> Aci {
        crate::mapping::aci_of(a.into())
    }

    fn member(a: LAci, role: Role) -> Member {
        Member {
            aci: a,
            role,
            profile_key: ProfileKey::create(rand::random()),
            joined_at_version: 0,
            label: None,
            label_emoji: None,
        }
    }

    // Verified offline only: a locally generated zkgroup server stands in for
    // Signal's, so this checks our encryption and presentations, not the live
    // server's acceptance rules.
    #[test]
    fn new_group_round_trips_through_decrypt_group() {
        let server = ServerSecretParams::generate(rand::random());
        let spp = server.get_public_params();
        let mk: [u8; 32] = rand::random();
        let (me, bob, carol) = (aci(), aci(), aci());
        let (my_key, bob_key) = (ProfileKey::create(rand::random()), ProfileKey::create(rand::random()));
        let candidates = vec![
            GroupMemberCandidate { service_id: bob.into(), credential: Some(issue(&server, bob, bob_key)) },
            GroupMemberCandidate { service_id: carol.into(), credential: None },
        ];
        let proto =
            build_new_group(&mk, &spp, "#general", "[signal-guilds control]", &issue(&server, me, my_key), &candidates)
                .unwrap();

        // The server would verify each member's presentation.
        let gp = GroupSecretParams::derive_from_master_key(GroupMasterKey::new(mk)).get_public_params();
        for m in &proto.members {
            let p = AnyProfileKeyCredentialPresentation::new(&m.presentation).unwrap();
            server.verify_profile_key_credential_presentation(gp, &p, now()).unwrap();
        }

        let g = decrypt_group(&mk, proto).unwrap();
        assert_eq!(g.title, "#general");
        assert_eq!(g.description_text.as_deref(), Some("[signal-guilds control]"));
        assert!(!g.announcements_only);
        let roles: Vec<_> = g.members.iter().map(|m| (m.aci, m.role, m.profile_key.get_bytes())).collect();
        assert_eq!(
            roles,
            vec![(me, Role::Administrator, my_key.get_bytes()), (bob, Role::Default, bob_key.get_bytes())]
        );
        assert_eq!(g.members_pending_profile_key.len(), 1);
        assert_eq!(g.members_pending_profile_key[0].address, ServiceId::from(carol));
        assert_eq!(g.members_pending_profile_key[0].added_by_aci, me);
        let ac = g.access_control.unwrap();
        assert_eq!(ac.members, AccessRequired::Administrator);
        assert_eq!(ac.add_from_invite_link, AccessRequired::Unsatisfiable);
    }

    /// An admin turns on "Only admins can send": presage, seeing the new
    /// revision on a message, fetches the group, decrypts it and saves it
    /// (its upsert_group). The flag reaches what the client is told, from
    /// that save and from a fresh read of the store; so does who may edit
    /// and add people. Verified offline only (see above).
    #[tokio::test]
    async fn announcement_only_reaches_the_client_through_presages_store() {
        use presage_store_sqlite::{OnNewIdentity, SqliteStore};
        let server = ServerSecretParams::generate(rand::random());
        let spp = server.get_public_params();
        let mk: [u8; 32] = rand::random();
        let me = aci();
        let mut proto = build_new_group(&mk, &spp, "Notices", "", &issue(&server, me, ProfileKey::create(rand::random())), &[]).unwrap();
        // The server's state once the change landed.
        proto.version = 1;
        proto.announcements_only = true;
        let dir = std::env::temp_dir().join(format!("guild-admin-announce-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let url = format!("sqlite://{}", dir.join("store.db").display());
        let store = SqliteStore::open(&url, OnNewIdentity::Trust).await.unwrap();
        store.save_group(mk, decrypt_group(&mk, proto.clone()).unwrap()).await.unwrap();
        let info = crate::mapping::group_info(&mk, &store.group(mk).await.unwrap().unwrap());
        assert!(info.announcement_only);
        assert_eq!(info.admins, [gaci(me)].into());
        assert_eq!(info.access, guild_core::backend::GroupAccess { details: WhoMay::Admins, members: WhoMay::Admins });
        drop(store);
        let again = SqliteStore::open(&url, OnNewIdentity::Trust).await.unwrap();
        assert!(crate::mapping::group_info(&mk, &again.group(mk).await.unwrap().unwrap()).announcement_only, "after a restart");
        // And turned off again at the next revision.
        proto.version = 2;
        proto.announcements_only = false;
        again.save_group(mk, decrypt_group(&mk, proto).unwrap()).await.unwrap();
        assert!(!crate::mapping::group_info(&mk, &again.group(mk).await.unwrap().unwrap()).announcement_only);
    }

    // Verified offline only (see above).
    #[test]
    fn group_change_round_trips_through_decrypt_group_change() {
        let server = ServerSecretParams::generate(rand::random());
        let spp = server.get_public_params();
        let mk: [u8; 32] = rand::random();
        let (me, admin2, bob, dave, erin, pending) = (aci(), aci(), aci(), aci(), aci(), aci());
        let current = Group {
            title: "old".into(),
            avatar: String::new(),
            disappearing_messages_timer: None,
            access_control: Some(guild_access_control()),
            version: 7,
            members: vec![
                member(me, Role::Administrator),
                member(admin2, Role::Administrator),
                member(bob, Role::Default),
                member(dave, Role::Default),
            ],
            members_pending_profile_key: vec![presage::libsignal_service::groups_v2::PendingMember {
                address: pending.into(),
                role: Role::Default,
                added_by_aci: me,
                timestamp: 0,
            }],
            members_pending_admin_approval: vec![],
            invite_link_password: vec![],
            description_text: Some("[signal-guilds control]".into()),
            announcements_only: false,
            members_banned: vec![],
            terminated: false,
        };
        let erin_key = ProfileKey::create(rand::random());
        let adds = vec![group_ops(&mk).build_add_member_action_with_credential(
            &issue(&server, erin, erin_key),
            Role::Default,
            &spp,
        )];
        let change = GroupChange {
            add_members: vec![gaci(erin), gaci(bob) /* already in: ignored by the caller */],
            remove_members: vec![gaci(dave), gaci(pending), gaci(aci()) /* not in the group: skipped */],
            make_admin: vec![gaci(bob), gaci(erin), gaci(admin2) /* already admin: skipped */],
            revoke_admin: vec![gaci(admin2), gaci(dave) /* not admin: skipped */],
            title: Some("new".into()),
            description: Some("[signal-guilds control]".into()), // unchanged: skipped
            announcement_only: Some(true),
            ..Default::default()
        };
        let actions = build_actions(&mk, &current, &change, adds).unwrap().unwrap();
        assert_eq!(actions.version, 8);
        assert!(actions.modify_description.is_none());

        let signed = as_server_would_sign(&mk, me, actions);
        let decoded = group_ops(&mk).decrypt_group_change(signed).unwrap();
        assert_eq!(decoded.editor, me);
        assert_eq!(decoded.version, 8);
        let mut seen = vec![];
        for c in decoded.changes {
            seen.push(match c {
                Gc::NewMember(m) => format!("add {} {:?}", m.aci == erin, m.role),
                Gc::DeleteMember(a) => format!("remove {}", a == dave),
                Gc::DeletePendingMember(s) => format!("uninvite {}", s == ServiceId::from(pending)),
                Gc::ModifyMemberRole { aci, role } => format!(
                    "role {} {role:?}",
                    if aci == bob { "bob" } else if aci == erin { "erin" } else if aci == admin2 { "admin2" } else { "?" }
                ),
                Gc::Title(t) => format!("title {t}"),
                Gc::AnnouncementOnly(a) => format!("announce {a}"),
                other => format!("unexpected {other:?}"),
            });
        }
        seen.sort();
        assert_eq!(
            seen,
            vec![
                "add true Default",
                "announce true",
                "remove true",
                "role admin2 Default",
                "role bob Administrator",
                "role erin Administrator",
                "title new",
                "uninvite true",
            ]
        );

        // Nothing to do -> no change at all.
        let noop = GroupChange { title: Some("old".into()), announcement_only: Some(false), ..Default::default() };
        assert!(build_actions(&mk, &current, &noop, vec![]).unwrap().is_none());
    }

    // Verified offline only (see above).
    #[test]
    fn invite_link_and_join_requests() {
        use presage::libsignal_service::groups_v2::RequestingMember;
        let mk: [u8; 32] = rand::random();
        let (me, zed, kim, eve) = (aci(), aci(), aci(), aci());
        let asking = |a| RequestingMember { aci: a, profile_key: ProfileKey::create(rand::random()), timestamp: 0 };
        let current = Group {
            title: "⚙ Night Owls".into(),
            avatar: String::new(),
            disappearing_messages_timer: None,
            access_control: Some(guild_access_control()),
            version: 3,
            members: vec![member(me, Role::Administrator)],
            members_pending_profile_key: vec![],
            members_pending_admin_approval: vec![asking(zed), asking(kim), asking(eve)],
            invite_link_password: vec![],
            description_text: None,
            announcements_only: false,
            members_banned: vec![],
            terminated: false,
        };
        // Approve Zed (and Kim, as an admin), turn Eve down, turn the link on.
        let change = GroupChange {
            add_members: vec![gaci(zed), gaci(kim)],
            make_admin: vec![gaci(kim)],
            remove_members: vec![gaci(eve)],
            invite_link: Some(true),
            ..Default::default()
        };
        let actions = build_actions(&mk, &current, &change, vec![]).unwrap().unwrap();
        assert!(actions.modify_member_roles.is_empty(), "the promotion carries the role");
        let decoded = group_ops(&mk).decrypt_group_change(as_server_would_sign(&mk, me, actions)).unwrap();
        let name = |a| if a == zed { "zed" } else if a == kim { "kim" } else if a == eve { "eve" } else { "?" };
        let mut seen: Vec<String> = decoded
            .changes
            .into_iter()
            .map(|c| match c {
                Gc::PromoteRequestingMember { aci, role } => format!("approve {} {role:?}", name(aci)),
                Gc::DeleteRequestingMember(a) => format!("deny {}", name(a)),
                Gc::InviteLinkAccess(a) => format!("link {a:?}"),
                Gc::InviteLinkPassword(p) => format!("password {}", !p.is_empty()),
                other => format!("unexpected {other:?}"),
            })
            .collect();
        seen.sort();
        assert_eq!(seen, ["approve kim Administrator", "approve zed Default", "deny eve", "link Administrator", "password true"]);

        // On already, with a password: nothing. Reset: a password only. Off.
        let mut on = current.clone();
        on.members_pending_admin_approval.clear();
        on.access_control.as_mut().unwrap().add_from_invite_link = AccessRequired::Administrator;
        on.invite_link_password = vec![1; 16];
        assert!(build_actions(&mk, &on, &GroupChange { invite_link: Some(true), ..Default::default() }, vec![]).unwrap().is_none());
        let reset = build_actions(&mk, &on, &GroupChange { reset_invite_link: true, ..Default::default() }, vec![]).unwrap().unwrap();
        assert!(reset.modify_invite_link_password.is_some() && reset.modify_add_from_invite_link_access.is_none());
        let off = build_actions(&mk, &on, &GroupChange { invite_link: Some(false), ..Default::default() }, vec![]).unwrap().unwrap();
        assert!(off.modify_add_from_invite_link_access.is_some() && off.modify_invite_link_password.is_none());
    }

    // Verified offline only (see above): a plain group's settings, as the
    // group server would apply them.
    #[test]
    fn link_approval_access_and_photo() {
        let mk: [u8; 32] = rand::random();
        let me = aci();
        let mut current = Group {
            title: "Family".into(),
            avatar: String::new(),
            disappearing_messages_timer: None,
            access_control: Some(guild_access_control()),
            version: 7,
            members: vec![member(me, Role::Administrator)],
            members_pending_profile_key: vec![],
            members_pending_admin_approval: vec![],
            invite_link_password: vec![],
            description_text: None,
            announcements_only: false,
            members_banned: vec![],
            terminated: false,
        };
        let seen = |current: &Group, change: GroupChange, key: Option<&str>| -> Vec<String> {
            let built = with_avatar(&mk, current, build_actions(&mk, current, &change, vec![]).unwrap(), key);
            let Some(actions) = built else { return vec![] };
            assert_eq!(actions.version, current.version + 1);
            let mut v: Vec<String> = group_ops(&mk)
                .decrypt_group_change(as_server_would_sign(&mk, me, actions))
                .unwrap()
                .changes
                .into_iter()
                .map(|c| match c {
                    Gc::InviteLinkAccess(a) => format!("link {a:?}"),
                    Gc::InviteLinkPassword(p) => format!("password {}", !p.is_empty()),
                    Gc::AttributeAccess(a) => format!("details {a:?}"),
                    Gc::MemberAccess(a) => format!("add {a:?}"),
                    Gc::Avatar(k) => format!("photo {k:?}"),
                    other => format!("unexpected {other:?}"),
                })
                .collect();
            v.sort();
            v
        };
        // The link on with no approval (Signal's default for a new link):
        // anyone with it joins.
        let on = GroupChange { invite_link: Some(true), link_approval: Some(false), ..Default::default() };
        assert_eq!(seen(&current, on.clone(), None), ["link Any", "password true"]);
        // Approval alone while it's off: nothing to send.
        assert!(seen(&current, GroupChange { link_approval: Some(true), ..Default::default() }, None).is_empty());
        current.access_control.as_mut().unwrap().add_from_invite_link = AccessRequired::Any;
        current.invite_link_password = vec![1; 16];
        assert!(seen(&current, on, None).is_empty(), "already so");
        assert_eq!(seen(&current, GroupChange { link_approval: Some(true), ..Default::default() }, None), ["link Administrator"]);

        // Who may edit details and add people.
        let everyone = GroupChange { details_access: Some(WhoMay::Members), members_access: Some(WhoMay::Members), ..Default::default() };
        assert_eq!(seen(&current, everyone, None), ["add Member", "details Member"]);
        assert!(seen(&current, GroupChange { details_access: Some(WhoMay::Admins), ..Default::default() }, None).is_empty(), "already admins");

        // A photo: its upload's key, alone or with the rest; removing it.
        assert_eq!(seen(&current, GroupChange::default(), Some("groups/abc")), ["photo \"groups/abc\""]);
        let both = GroupChange { members_access: Some(WhoMay::Members), ..Default::default() };
        assert_eq!(seen(&current, both, Some("groups/abc")), ["add Member", "photo \"groups/abc\""]);
        current.avatar = "groups/abc".into();
        assert!(seen(&current, GroupChange::default(), Some("groups/abc")).is_empty(), "the same photo");
        assert_eq!(seen(&current, GroupChange::default(), Some("")), ["photo \"\""]);
    }

    // Verified offline only (see above). Deleting a server empties each
    // of its groups in one change (guild-core's delete_server::plan):
    // members (an admin too), the invited and those asking all out, and
    // the link off (see DESIGN.md, Deleting a server).
    #[test]
    fn emptying_a_deleted_servers_group() {
        use presage::libsignal_service::groups_v2::{PendingMember, RequestingMember};
        let mk: [u8; 32] = rand::random();
        let (me, ada, mo, zed, rae) = (aci(), aci(), aci(), aci(), aci());
        let mut access = guild_access_control();
        access.add_from_invite_link = AccessRequired::Administrator;
        let current = Group {
            title: "Night Owls".into(),
            avatar: String::new(),
            disappearing_messages_timer: None,
            access_control: Some(access),
            version: 12,
            members: vec![member(me, Role::Administrator), member(ada, Role::Administrator), member(mo, Role::Default)],
            members_pending_profile_key: vec![PendingMember { address: zed.into(), role: Role::Default, added_by_aci: me, timestamp: 0 }],
            members_pending_admin_approval: vec![RequestingMember { aci: rae, profile_key: ProfileKey::create(rand::random()), timestamp: 0 }],
            invite_link_password: vec![1; 16],
            description_text: None,
            announcements_only: false,
            members_banned: vec![],
            terminated: false,
        };
        let change = GroupChange { remove_members: [ada, mo, zed, rae].map(gaci).to_vec(), invite_link: Some(false), ..Default::default() };
        let actions = build_actions(&mk, &current, &change, vec![]).unwrap().unwrap();
        assert_eq!(actions.version, 13);
        let decoded = group_ops(&mk).decrypt_group_change(as_server_would_sign(&mk, me, actions)).unwrap();
        let name = |a| if a == ada { "ada" } else if a == mo { "mo" } else if a == rae { "rae" } else { "?" };
        let mut seen: Vec<String> = decoded
            .changes
            .into_iter()
            .map(|c| match c {
                Gc::DeleteMember(a) => format!("remove {}", name(a)),
                Gc::DeletePendingMember(s) => format!("uninvite {}", s == ServiceId::from(zed)),
                Gc::DeleteRequestingMember(a) => format!("deny {}", name(a)),
                Gc::InviteLinkAccess(a) => format!("link {a:?}"),
                other => format!("unexpected {other:?}"),
            })
            .collect();
        seen.sort();
        assert_eq!(seen, ["deny rae", "link Unsatisfiable", "remove ada", "remove mo", "uninvite true"]);
    }
}

/// `GroupExternalCredential { string token = 1; }`, read by hand.
/// What RingRTC is given for a group's call, from Signal's group server's
/// answer (`GroupExternalCredential`) and the group's members: the token's
/// own UTF-8 bytes as the membership proof (as Signal's apps hand it over:
/// not base64, not the protobuf), and each member's id in the call (their
/// ACI encrypted under the group, whose SHA-256 the token names).
pub(crate) fn call_auth_from(body: &[u8], secret: &GroupSecretParams, acis: impl IntoIterator<Item = LAci>) -> Option<(Vec<u8>, Vec<(Aci, Vec<u8>)>)> {
    let token = external_credential_token(body)?;
    let members = acis
        .into_iter()
        .map(|a| {
            let id = zkgroup::serialize(&secret.encrypt_service_id(ServiceId::Aci(a)));
            (crate::mapping::aci_of(a.into()), id)
        })
        .collect();
    Some((token.into_bytes(), members))
}

pub(crate) fn external_credential_token(body: &[u8]) -> Option<String> {
    let mut i = 0;
    while i < body.len() {
        let (key, n) = varint(&body[i..])?;
        i += n;
        match key & 7 {
            0 => i += varint(&body[i..])?.1,
            1 => i += 8,
            5 => i += 4,
            2 => {
                let (len, n) = varint(&body[i..])?;
                i += n;
                let bytes = body.get(i..i + len as usize)?;
                if key >> 3 == 1 {
                    return String::from_utf8(bytes.to_vec()).ok();
                }
                i += len as usize;
            }
            _ => return None,
        }
    }
    None
}

fn varint(b: &[u8]) -> Option<(u64, usize)> {
    let mut v = 0u64;
    for (i, byte) in b.iter().enumerate().take(10) {
        v |= u64::from(byte & 0x7f) << (7 * i);
        if byte & 0x80 == 0 {
            return Some((v, i + 1));
        }
    }
    None
}

#[cfg(test)]
mod token_tests {
    #[test]
    fn reads_the_token() {
        // field 2 (varint 5), then field 1 (string "abc")
        assert_eq!(super::external_credential_token(&[0x10, 5, 0x0a, 3, b'a', b'b', b'c']).as_deref(), Some("abc"));
        assert_eq!(super::external_credential_token(&[0x0a, 9, b'a']), None);
        assert_eq!(super::external_credential_token(&[]), None);
    }

    /// A group made with libsignal, and its call token as Signal's group
    /// server makes it (RingRTC's call_sim, config.rs,
    /// generate_signed_v2_password): what RingRTC gets is the token's own
    /// bytes, members whose ids the token names, and the call goes by the
    /// group's id (from its public params), the same group the token names.
    #[test]
    fn a_call_token_from_a_real_group() {
        use super::*;
        use hmac::{Hmac, Mac as _};
        use sha2::{Digest as _, Sha256};
        let mk = [7u8; 32];
        let secret = GroupSecretParams::derive_from_master_key(GroupMasterKey::new(mk));
        let (ada_uuid, bo_uuid) = (uuid::Uuid::from_bytes([1; 16]), uuid::Uuid::from_bytes([2; 16]));
        let (ada, bo) = (LAci::from(ada_uuid), LAci::from(bo_uuid));
        let ada_id = zkgroup::serialize(&secret.encrypt_service_id(ServiceId::Aci(ada)));
        let group = crate::mapping::group_id_of(&mk);
        assert_eq!(group.0, secret.get_public_params().get_group_identifier(), "the group's id, from its public params");
        assert_ne!(group.0, mk, "not its master key");

        let user = hex::encode(Sha256::digest(&ada_id));
        let unsigned = format!("2:{user}:{}:1766188800:1", hex::encode(group.0));
        let mut mac = <Hmac<Sha256> as hmac::KeyInit>::new_from_slice(&[9; 32]).unwrap();
        mac.update(unsigned.as_bytes());
        let token = format!("{unsigned}:{}", hex::encode(&mac.finalize().into_bytes()[..10]));
        // GroupExternalCredential { token = 1 }, with a length past one byte.
        assert!(token.len() > 127);
        let mut body = vec![0x0a, (token.len() as u8 & 0x7f) | 0x80, (token.len() >> 7) as u8];
        body.extend_from_slice(token.as_bytes());

        let (proof, members) = call_auth_from(&body, &secret, [ada, bo]).unwrap();
        assert_eq!(proof, token.as_bytes());
        assert_eq!(members.iter().map(|(a, _)| a.0.clone()).collect::<Vec<_>>(), [ada_uuid.to_string(), bo_uuid.to_string()]);
        assert_eq!(members[0].1, ada_id);
        assert_eq!(members[0].1.len(), 65, "a UuidCiphertext");
        assert_eq!(hex::encode(Sha256::digest(&members[0].1)), user, "the token's user is Ada's id in the call");
        assert_ne!(members[0].1, members[1].1);
    }
}
