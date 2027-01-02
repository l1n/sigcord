//! Call links: the credentials Signal's call server wants.
//!
//! Joining (or reading) a link presents today's *call-link auth credential*,
//! which Signal's chat server hands out beside the group credentials
//! (`GET /v1/certificate/auth/group`, its `callLinkAuthCredentials`, which
//! libsignal-service doesn't read). Creating a link presents a one-time
//! *create credential* for the link's room (`POST /v1/call-link/create-auth`).
//! Both are zkgroup credentials under Signal's *generic* server params, and
//! the presentations are tied to the link's root key, so the call server
//! learns neither who we are nor more than that we may.
//!
//! The parsing and proving are plain functions, tested against params made
//! here; only `call_link_auth` and `call_link_create_auth` talk to Signal.
//!
//! Not translated: ours, or Signal's, and nothing a person can mend: the log has it.

use crate::{other, Mgr};
use base64::Engine as _;
use guild_core::backend::{BResult, CallLinkAuth, CallLinkCreateAuth};
use presage::libsignal_service::configuration::Endpoint;
use presage::libsignal_service::protocol::Aci as LAci;
use presage::libsignal_service::push_service::HttpAuthOverride;
use presage::libsignal_service::zkgroup::call_links::{
    CallLinkAuthCredentialResponse, CallLinkSecretParams, CreateCallLinkCredentialRequestContext,
    CreateCallLinkCredentialResponse,
};
use presage::libsignal_service::zkgroup::generic_server_params::GenericServerPublicParams;
use presage::libsignal_service::zkgroup::{self, ServerPublicParams, Timestamp};

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

/// Signal's production params, as Signal-Desktop's config/production.json
/// has them (`genericServerPublicParams`, `serverPublicParams`).
const GENERIC_SERVER_PUBLIC_PARAMS: &str = "AeCO67P9mIv1yUHkdeZ9JF789GDbox61GvTqq3S4kYc1ADUWxWHQygU390tv1oRWt9WjkdZlU7mKkifF59ftjE+2ZlMmxns6I+ySiLpR8FEmfu+TGpVp3zYTjNV93obJJTyBCCsSHVETCyQRbKdCyb5TMa6LGrvcZaX0Q/VAavhuNA/m4kSiRMgSnYrUjGhVekdDnF+7xioo4wvFnxjIDh7uJQrYOWD6MloNGX7St5gbysTuQQ7i/HI38b9V8x8mKazuDSXxB//BKGZx/XHkK8cHX+QK1MPxYUVM1/CBI5oW";
const SERVER_PUBLIC_PARAMS: &str = "AMhf5ywVwITZMsff/eCyudZx9JDmkkkbV6PInzG4p8x3VqVJSFiMvnvlEKWuRob/1eaIetR31IYeAbm0NdOuHH8Qi+Rexi1wLlpzIo1gstHWBfZzy1+qHRV5A4TqPp15YzBPm0WSggW6PbSn+F4lf57VCnHF7p8SvzAA2ZZJPYJURt8X7bbg+H3i+PEjH9DXItNEqs2sNcug37xZQDLm7X36nOoGPs54XsEGzPdEV+itQNGUFEjY6X9Uv+Acuks7NpyGvCoKxGwgKgE5XyJ+nNKlyHHOLb6N1NuHyBrZrgtY/JYJHRooo5CEqYKBqdFnmbTVGEkCvJKxLnjwKWf+fEPoWeQFj5ObDjcKMZf2Jm2Ae69x+ikU5gBXsRmoF94GXTLfN0/vLt98KDPnxwAQL9j5V1jGOY8jQl6MLxEs56cwXN0dqCnImzVH3TZT1cJ8SW1BRX6qIVxEzjsSGx3yxF3suAilPMqGRp4ffyopjMD1JXiKR2RwLKzizUe5e8XyGOy9fplzhw3jVzTRyUZTRSZKkMLWcQ/gv0E4aONNqs4P+NameAZYOD12qRkxosQQP5uux6B2nRyZ7sAV54DgFyLiRcq1FvwKw2EPQdk4HDoePrO/RNUbyNddnM/mMgj4FW65xCoT1LmjrIjsv/Ggdlx46ueczhMgtBunx1/w8k8V+l8LVZ8gAT6wkU5J+DPQalQguMg12Jzug3q4TbdHiGCmD9EunCwOmsLuLJkz6EcSYXtrlDEnAM+hicw7iergYLLlMXpfTdGxJCWJmP4zqUFeTTmsmhsjGBt7NiEB/9pFFEB3pSbf4iiUukw63Eo8Aqnf4iwob6X1QviCWuc8t0LUlT9vALgh/f2DPVOOmR0RW6bgRvc7DSF20V/omg+YBw==";

const DAY: u64 = 24 * 60 * 60;

fn today() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    now - now % DAY
}

pub(crate) fn generic_params() -> BResult<GenericServerPublicParams> {
    let bytes = B64.decode(GENERIC_SERVER_PUBLIC_PARAMS).map_err(other)?;
    GenericServerPublicParams::try_from(bytes.as_slice()).map_err(|_| other("bad generic server params"))
}

/// The key the call server's endorsements are checked against.
pub(crate) fn endorsement_public_key() -> BResult<Vec<u8>> {
    let bytes = B64.decode(SERVER_PUBLIC_PARAMS).map_err(other)?;
    let params: ServerPublicParams = zkgroup::deserialize(&bytes).map_err(|_| other("bad server params"))?;
    Ok(zkgroup::serialize(&params.get_endorsement_public_key()))
}

/// From the group credentials' answer: the call-link credential for `day`,
/// presented for the link with `root_key`.
pub(crate) fn present_auth(
    answer: &[u8],
    me: LAci,
    day: u64,
    params: &GenericServerPublicParams,
    root_key: &[u8],
) -> BResult<Vec<u8>> {
    let v: serde_json::Value = serde_json::from_slice(answer).map_err(other)?;
    let found = v["callLinkAuthCredentials"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|c| c["redemptionTime"].as_u64() == Some(day))
        .ok_or_else(|| other("Signal sent no call-link credential for today"))?;
    let bytes = B64.decode(found["credential"].as_str().unwrap_or_default()).map_err(other)?;
    let response: CallLinkAuthCredentialResponse =
        zkgroup::deserialize(&bytes).map_err(|_| other("unreadable call-link credential"))?;
    let at = Timestamp::from_epoch_seconds(day);
    let credential = response.receive(me, at, params).map_err(|_| other("Signal's call-link credential didn't verify"))?;
    let link = CallLinkSecretParams::derive_from_root_key(root_key);
    Ok(zkgroup::serialize(&credential.present(me, at, params, &link, rand::random())))
}

/// What to ask Signal for to create a link in `room_id`.
pub(crate) fn create_request(room_id: &[u8]) -> (CreateCallLinkCredentialRequestContext, Vec<u8>) {
    let ctx = CreateCallLinkCredentialRequestContext::new(room_id, rand::random());
    let body = serde_json::json!({"createCallLinkCredentialRequest": B64.encode(zkgroup::serialize(&ctx.get_request()))});
    (ctx, body.to_string().into_bytes())
}

/// From Signal's answer to `create_request`: the create credential,
/// presented, and the link's public params.
pub(crate) fn present_create(
    ctx: CreateCallLinkCredentialRequestContext,
    answer: &[u8],
    me: LAci,
    params: &GenericServerPublicParams,
    root_key: &[u8],
    room_id: &[u8],
) -> BResult<CallLinkCreateAuth> {
    let v: serde_json::Value = serde_json::from_slice(answer).map_err(other)?;
    let bytes = B64.decode(v["credential"].as_str().unwrap_or_default()).map_err(other)?;
    let response: CreateCallLinkCredentialResponse =
        zkgroup::deserialize(&bytes).map_err(|_| other("unreadable call-link create credential"))?;
    let credential = ctx.receive(response, me, params).map_err(|_| other("Signal's create credential didn't verify"))?;
    let link = CallLinkSecretParams::derive_from_root_key(root_key);
    Ok(CallLinkCreateAuth {
        presentation: zkgroup::serialize(&credential.present(room_id, me, params, &link, rand::random())),
        public_params: zkgroup::serialize(&link.get_public_params()),
    })
}

/// Today's group credentials' answer, fetched once a day.
pub(crate) async fn credentials_answer(m: &Mgr, cache: &std::cell::RefCell<Option<(u64, Vec<u8>)>>) -> BResult<(u64, Vec<u8>)> {
    let day = today();
    if let Some((d, body)) = cache.borrow().as_ref().filter(|(d, _)| *d == day) {
        return Ok((*d, body.clone()));
    }
    let path = format!(
        "/v1/certificate/auth/group?redemptionStartSeconds={day}&redemptionEndSeconds={}&pniAsServiceId=true",
        day + 7 * DAY
    );
    let push = crate::admin::identified_push(m)?;
    let resp = push
        .request(reqwest::Method::GET, Endpoint::service(path), HttpAuthOverride::NoOverride)
        .map_err(crate::admin::service_err)?
        .send()
        .await
        .map_err(other)?;
    let body = crate::admin::checked_bytes(resp).await?;
    *cache.borrow_mut() = Some((day, body.clone()));
    Ok((day, body))
}

pub(crate) async fn call_link_auth(m: &Mgr, cache: &std::cell::RefCell<Option<(u64, Vec<u8>)>>, root_key: &[u8]) -> BResult<CallLinkAuth> {
    let (day, answer) = credentials_answer(m, cache).await?;
    let me = LAci::from(m.registration_data().service_ids.aci);
    Ok(CallLinkAuth {
        presentation: present_auth(&answer, me, day, &generic_params()?, root_key)?,
        endorsement_public_key: endorsement_public_key()?,
    })
}

pub(crate) async fn call_link_create_auth(m: &Mgr, root_key: &[u8], room_id: &[u8]) -> BResult<CallLinkCreateAuth> {
    let (ctx, body) = create_request(room_id);
    let push = crate::admin::identified_push(m)?;
    let resp = push
        .request(reqwest::Method::POST, Endpoint::service("/v1/call-link/create-auth"), HttpAuthOverride::NoOverride)
        .map_err(crate::admin::service_err)?
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await
        .map_err(other)?;
    let answer = crate::admin::checked_bytes(resp).await?;
    let me = LAci::from(m.registration_data().service_ids.aci);
    present_create(ctx, &answer, me, &generic_params()?, root_key, room_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use presage::libsignal_service::zkgroup::call_links::{
        CallLinkAuthCredentialPresentation, CreateCallLinkCredentialPresentation, CreateCallLinkCredentialRequest,
    };
    use presage::libsignal_service::zkgroup::generic_server_params::{GenericServerSecretParams, GenericServerSecretParamsStandard};

    fn server() -> GenericServerSecretParams {
        GenericServerSecretParams::from(GenericServerSecretParamsStandard::generate(rand::random()))
    }

    fn me() -> LAci {
        LAci::from_uuid_bytes([7; 16])
    }

    #[test]
    fn production_params_read() {
        generic_params().unwrap();
        assert!(!endorsement_public_key().unwrap().is_empty());
    }

    /// As the call server would: a credential issued, our presentation of it
    /// checks out for the link, and not for another.
    #[test]
    fn auth_presents() {
        let server = server();
        let public = server.get_public_params();
        let day = today();
        let issued = CallLinkAuthCredentialResponse::issue_credential(me(), Timestamp::from_epoch_seconds(day), &server, rand::random());
        let answer = serde_json::json!({
            "credentials": [],
            "callLinkAuthCredentials": [
                {"credential": B64.encode(zkgroup::serialize(&issued)), "redemptionTime": day},
            ],
        });
        let root_key = [3u8; 16];
        let bytes = present_auth(answer.to_string().as_bytes(), me(), day, &public, &root_key).unwrap();
        let p: CallLinkAuthCredentialPresentation = zkgroup::deserialize(&bytes).unwrap();
        let now = Timestamp::from_epoch_seconds(day + 60);
        let link = CallLinkSecretParams::derive_from_root_key(&root_key).get_public_params();
        p.verify(now, &server, &link).unwrap();
        let other_link = CallLinkSecretParams::derive_from_root_key(&[4u8; 16]).get_public_params();
        assert!(p.verify(now, &server, &other_link).is_err());
        // No credential for that day: a clear error, not a panic.
        assert!(present_auth(answer.to_string().as_bytes(), me(), day + DAY, &public, &root_key).is_err());
    }

    #[test]
    fn create_presents() {
        let server = server();
        let public = server.get_public_params();
        let (root_key, room_id) = ([5u8; 16], [6u8; 32]);
        let (ctx, body) = create_request(&room_id);
        // The server's side: read the request, issue.
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let req: CreateCallLinkCredentialRequest =
            zkgroup::deserialize(&B64.decode(v["createCallLinkCredentialRequest"].as_str().unwrap()).unwrap()).unwrap();
        let at = Timestamp::from_epoch_seconds(today());
        let issued = req.issue(me(), at, &server, rand::random());
        let answer = serde_json::json!({"credential": B64.encode(zkgroup::serialize(&issued)), "redemptionTime": today()});
        let auth = present_create(ctx, answer.to_string().as_bytes(), me(), &public, &root_key, &room_id).unwrap();
        let p: CreateCallLinkCredentialPresentation = zkgroup::deserialize(&auth.presentation).unwrap();
        let link = CallLinkSecretParams::derive_from_root_key(&root_key).get_public_params();
        p.verify(&room_id, at, &server, &link).unwrap();
        assert_eq!(auth.public_params, zkgroup::serialize(&link));
    }
}
