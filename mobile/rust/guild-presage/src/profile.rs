//! Writing our own Signal profile (name, About, its emoji, photo), as
//! Signal's apps do: `PUT /v1/profile` with each field encrypted under our
//! profile key, the photo encrypted the same way and uploaded to the CDN,
//! then a "fetch latest: local profile" sync so our other devices fetch it.
//!
//! libsignal-service-rs has a profile writer, but it can't upload a photo
//! (it panics), it goes over an identified websocket (a second one would
//! push out presage's receiving connection) and it leaves out the payment
//! address and phone-number sharing, which the server would then clear. So
//! this writes over identified HTTPS, keeping those two as they were.
//!
//! The storage service is never written. See DESIGN.md ("Our own profile").

use crate::admin::{checked_bytes, identified_push};
use crate::{other, Mgr};
use base64::Engine as _;
use guild_core::{lang, tr};
use guild_core::backend::{AvatarUpdate, BResult, BackendError, BackendEvent, ProfileUpdate};
use guild_core::ids::now_ms;
use presage::libsignal_service::configuration::Endpoint;
use presage::libsignal_service::content::ContentBody;
use presage::libsignal_service::prelude::{ProfileKey, Uuid};
use presage::libsignal_service::profile_cipher::ProfileCipher;
use presage::libsignal_service::profile_name::ProfileName;
use presage::libsignal_service::protocol::{Aci as LAci, ServiceId};
use presage::libsignal_service::push_service::{AttachmentV2UploadAttributes, HttpAuthOverride, PushService};
use presage::libsignal_service::zkgroup;
use presage::proto::sync_message::{fetch_latest, Content as SyncContent, FetchLatest};
use presage::proto::SyncMessage;
use presage::store::ContentsStore;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

/// What we keep from the profile as it is: the photo's path, and the
/// fields we don't edit, as the server holds them (still encrypted).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Current {
    pub avatar: Option<String>,
    pub payment_address: Option<String>,
    pub phone_number_sharing: Option<String>,
    pub unrestricted_unidentified_access: bool,
}

impl Current {
    /// From `GET /v1/profile/{aci}/{version}`.
    // Not translated: ours, or Signal's, and nothing a person can mend.
    pub(crate) fn parse(json: &[u8]) -> BResult<Current> {
        let v: serde_json::Value = serde_json::from_slice(json).map_err(|e| other(format!("your profile, as Signal sent it: {e}")))?;
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).filter(|x| !x.is_empty()).map(str::to_owned);
        Ok(Current {
            avatar: s("avatar"),
            payment_address: s("paymentAddress"),
            phone_number_sharing: s("phoneNumberSharing"),
            unrestricted_unidentified_access: v.get("unrestrictedUnidentifiedAccess").and_then(|x| x.as_bool()).unwrap_or(false),
        })
    }
}

fn version_of(key: ProfileKey, aci: LAci) -> BResult<String> {
    // zkgroup serializes a version as its 64 hex digits.
    String::from_utf8(zkgroup::serialize(&key.get_profile_key_version(aci))).map_err(other)
}

/// The `PUT /v1/profile` body.
// Not translated: ours, or Signal's, and nothing a person can mend.
pub(crate) fn body<R: rand::RngCore + rand::CryptoRng>(
    key: ProfileKey,
    aci: LAci,
    u: &ProfileUpdate,
    current: &Current,
    rng: &mut R,
) -> BResult<serde_json::Value> {
    guild_core::my_profile::check_update(u).map_err(other)?;
    let cipher = ProfileCipher::new(key);
    let name = ProfileName { given_name: u.given_name.as_str(), family_name: u.family_name.as_deref() };
    let enc = |e| other(format!("could not encrypt your profile: {e}"));
    let name = cipher.encrypt_name(name, rng).map_err(enc)?;
    let about = cipher.encrypt_about(u.about.clone().unwrap_or_default(), rng).map_err(enc)?;
    let emoji = cipher.encrypt_emoji(u.about_emoji.clone().unwrap_or_default(), rng).map_err(enc)?;
    // The server: no avatar clears it, same keeps it, else a new upload.
    let (avatar, same_avatar) = match &u.avatar {
        AvatarUpdate::Keep => (current.avatar.is_some(), current.avatar.is_some()),
        AvatarUpdate::Remove => (false, false),
        AvatarUpdate::Set(_) => (true, false),
    };
    let mut body = serde_json::json!({
        "version": version_of(key, aci)?,
        "name": B64.encode(name),
        "about": B64.encode(about),
        "aboutEmoji": B64.encode(emoji),
        "avatar": avatar,
        "sameAvatar": same_avatar,
        "commitment": B64.encode(zkgroup::serialize(&key.get_commitment(aci))),
    });
    // Left out, the server would clear them. No badge list: it keeps ours.
    if let Some(p) = &current.payment_address {
        body["paymentAddress"] = p.clone().into();
    }
    if let Some(p) = &current.phone_number_sharing {
        body["phoneNumberSharing"] = p.clone().into();
    }
    Ok(body)
}

/// The photo as the CDN gets it: a random nonce, then AES-256-GCM under our
/// profile key, unpadded (as Signal's apps send it; `ProfileCipher`
/// decrypts it).
// Not translated: ours, or Signal's, and nothing a person can mend.
pub(crate) fn encrypt_avatar<R: rand::RngCore + rand::CryptoRng>(key: ProfileKey, jpeg: &[u8], rng: &mut R) -> BResult<Vec<u8>> {
    use aes_gcm::aead::Aead;
    use aes_gcm::{Aes256Gcm, KeyInit};
    let cipher = Aes256Gcm::new(&key.get_bytes().into());
    let mut nonce = [0u8; 12];
    rng.fill_bytes(&mut nonce);
    let sealed = cipher.encrypt(&nonce.into(), jpeg).map_err(|_| other("could not encrypt the photo"))?;
    let mut out = nonce.to_vec();
    out.extend_from_slice(&sealed);
    Ok(out)
}

/// presage's copy of the profile we just wrote, so it reads back at once
/// (its own copy stays fresh for a day).
pub(crate) fn as_stored(u: &ProfileUpdate, avatar: Option<String>, current: &Current) -> presage::libsignal_service::Profile {
    presage::libsignal_service::Profile {
        name: Some(ProfileName { given_name: u.given_name.clone(), family_name: u.family_name.clone() }),
        about: u.about.clone(),
        about_emoji: u.about_emoji.clone(),
        avatar,
        unrestricted_unidentified_access: current.unrestricted_unidentified_access,
    }
}

async fn current(push: &mut PushService, aci: LAci, key: ProfileKey) -> BResult<Current> {
    let path = format!("/v1/profile/{}/{}", aci.service_id_string(), version_of(key, aci)?);
    let resp = push
        .request(reqwest::Method::GET, Endpoint::service(path), HttpAuthOverride::NoOverride)
        .map_err(other)?
        .send()
        .await
        .map_err(|e| other(lang::because(tr!("could not reach Signal", in "why something wasn't saved or sent, and what the system says follows"), &e.to_string())))?;
    match checked_bytes(resp).await {
        Ok(json) => Current::parse(&json),
        // Nothing at this version yet: nothing to keep.
        Err(BackendError::NotFound(_)) => Ok(Current::default()),
        Err(e) => Err(e),
    }
}

/// Upload a new photo to the form the PUT answered with; its path.
// Not translated: ours, or Signal's, and nothing a person can mend.
async fn upload_photo(push: &mut PushService, key: ProfileKey, answer: &[u8], jpeg: &[u8]) -> BResult<String> {
    // The form's key is the photo's path in the profile.
    let form: serde_json::Value = serde_json::from_slice(answer).map_err(|e| other(format!("Signal's photo upload form: {e}")))?;
    let path = form["key"].as_str().filter(|k| !k.is_empty()).ok_or_else(|| other("Signal's photo upload form has no key"))?.to_string();
    let attrs: AttachmentV2UploadAttributes = serde_json::from_value(form).map_err(other)?;
    let sealed = encrypt_avatar(key, jpeg, &mut rand::rng())?;
    push.upload_to_cdn0("", attrs, "file".into(), std::io::Cursor::new(sealed)).await.map_err(other)?;
    Ok(path)
}

/// Write our profile, then tell our other devices.
pub(crate) async fn set(mut m: Mgr, ev: &tokio::sync::mpsc::UnboundedSender<BackendEvent>, u: ProfileUpdate) -> BResult<()> {
    guild_core::my_profile::check_update(&u).map_err(other)?;
    let reg = m.registration_data();
    let (uuid, key): (Uuid, ProfileKey) = (reg.service_ids.aci, reg.profile_key());
    let aci = LAci::from(uuid);
    let mut push = identified_push(&m)?;
    // Read first: a failed read writes nothing, so nothing is cleared.
    let current = current(&mut push, aci, key).await?;
    let body = body(key, aci, &u, &current, &mut rand::rng())?;
    let resp = push
        .request(reqwest::Method::PUT, Endpoint::service("/v1/profile".to_string()), HttpAuthOverride::NoOverride)
        .map_err(other)?
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(serde_json::to_vec(&body).map_err(other)?)
        .send()
        .await
        .map_err(|e| other(lang::because(tr!("could not reach Signal", in "why something wasn't saved or sent, and what the system says follows"), &e.to_string())))?;
    let answer = checked_bytes(resp).await?;
    let avatar = match &u.avatar {
        AvatarUpdate::Keep => current.avatar.clone(),
        AvatarUpdate::Remove => None,
        AvatarUpdate::Set(jpeg) => match upload_photo(&mut push, key, &answer, jpeg).await {
            Ok(path) => {
                let mut s = m.store().clone();
                if let Err(e) = s.save_profile_avatar(uuid, key, &path, jpeg).await {
                    tracing::debug!("could not keep our new photo: {e}");
                }
                Some(path)
            }
            // The rest is written: read it back here, and tell our devices.
            Err(e) => {
                forget_own(&m).await;
                let _ = ev.send(BackendEvent::ProfileChanged { who: crate::mapping::aci_of(uuid) });
                if let Err(e) = tell_my_devices(&mut m).await {
                    tracing::warn!("profile saved, but our other devices weren't told: {e}");
                }
                return Err(other(lang::because(tr!("your name and About are saved, but the photo didn't upload"), &e.user_text())));
            }
        },
    };
    let mut s = m.store().clone();
    if let Err(e) = s.save_profile(uuid, key, as_stored(&u, avatar, &current), chrono::Utc::now()).await {
        tracing::debug!("could not keep our new profile: {e}");
    }
    // Saved either way; our other devices still refresh it within a day.
    if let Err(e) = tell_my_devices(&mut m).await {
        tracing::warn!("profile saved, but our other devices weren't told: {e}");
    }
    Ok(())
}

fn fetch_local_profile() -> SyncMessage {
    SyncMessage {
        content: Some(SyncContent::FetchLatest(FetchLatest { r#type: Some(fetch_latest::Type::LocalProfile as i32) })),
        ..SyncMessage::with_padding(&mut rand::rng())
    }
}

/// Signal's "fetch latest: local profile", to our other devices, as Signal
/// Desktop and Android send it after writing the profile.
async fn tell_my_devices(m: &mut Mgr) -> BResult<()> {
    let me = m.registration_data().service_ids.aci;
    crate::session_lock::send(m, ServiceId::Aci(me.into()), fetch_local_profile(), now_ms()).await.map_err(other)?;
    Ok(())
}

/// Another of our devices changed our profile.
pub(crate) fn local_profile_changed(body: &ContentBody) -> bool {
    matches!(
        body,
        ContentBody::SynchronizeMessage(SyncMessage { content: Some(SyncContent::FetchLatest(f)), .. })
            if f.r#type() == fetch_latest::Type::LocalProfile
    )
}

/// Make presage fetch our profile again when next asked: its copy is kept
/// for a day, so mark it as fetched long ago.
pub(crate) async fn forget_own(m: &Mgr) {
    let reg = m.registration_data();
    let (uuid, key) = (reg.service_ids.aci, reg.profile_key());
    let mut s = m.store().clone();
    if let Ok(Some(p)) = s.profile(uuid, key).await {
        if let Err(e) = s.save_profile(uuid, key, p, chrono::DateTime::UNIX_EPOCH).await {
            tracing::debug!("could not expire our stored profile: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> ProfileKey {
        ProfileKey::create([7; 32])
    }

    fn aci() -> LAci {
        LAci::from(Uuid::from_u128(0x1234_5678_9abc_def0_1234_5678_9abc_def0))
    }

    fn update(avatar: AvatarUpdate) -> ProfileUpdate {
        ProfileUpdate {
            given_name: "Ada".into(),
            family_name: Some("Lovelace".into()),
            about: Some("Analytical engines".into()),
            about_emoji: Some("⚙️".into()),
            avatar,
        }
    }

    fn bytes(v: &serde_json::Value, k: &str) -> Vec<u8> {
        B64.decode(v[k].as_str().unwrap()).unwrap()
    }

    fn photo() -> Vec<u8> {
        let png = guild_core::png::draw_emoji(700, 0x2266AA, guild_core::png::Face::Smile);
        guild_core::my_profile::prepare_photo(&png, None).unwrap()
    }

    #[test]
    fn the_body_decrypts_to_what_was_entered_and_fits_the_servers_sizes() {
        let current = Current { avatar: Some("profiles/old".into()), ..Default::default() };
        let b = body(key(), aci(), &update(AvatarUpdate::Keep), &current, &mut rand::rng()).unwrap();
        let c = ProfileCipher::new(key());
        let name = c.decrypt_name(bytes(&b, "name")).unwrap().unwrap();
        assert_eq!((name.given_name.as_str(), name.family_name.as_deref()), ("Ada", Some("Lovelace")));
        assert_eq!(c.decrypt_about(bytes(&b, "about")).unwrap(), "Analytical engines");
        assert_eq!(c.decrypt_emoji(bytes(&b, "aboutEmoji")).unwrap(), "⚙️");
        // Signal's server takes only these ciphertext sizes (nonce, padded
        // text, tag), so the padding brackets must be Signal's.
        assert!([81, 285].contains(&bytes(&b, "name").len()));
        assert!([156, 282, 540].contains(&bytes(&b, "about").len()));
        assert_eq!(bytes(&b, "aboutEmoji").len(), 60);
        assert_eq!(bytes(&b, "commitment").len(), 97);
        let version = b["version"].as_str().unwrap();
        assert_eq!(version.len(), 64);
        assert_eq!(version.as_bytes(), key().get_profile_key_version(aci()).hex_bytes());
        assert_eq!((b["avatar"].as_bool(), b["sameAvatar"].as_bool()), (Some(true), Some(true)), "kept");
        assert!(b.get("paymentAddress").is_none() && b.get("phoneNumberSharing").is_none() && b.get("badgeIds").is_none());
    }

    #[test]
    fn longest_names_and_about_still_fit() {
        let u = ProfileUpdate {
            given_name: "ŵ".repeat(26),
            family_name: Some("ŵ".repeat(26)),
            about: Some("ŵ".repeat(140)),
            about_emoji: Some("👩🏽‍💻".into()),
            avatar: AvatarUpdate::Remove,
        };
        let b = body(key(), aci(), &u, &Current::default(), &mut rand::rng()).unwrap();
        assert_eq!(bytes(&b, "name").len(), 285);
        assert_eq!(bytes(&b, "about").len(), 540);
        assert_eq!(ProfileCipher::new(key()).decrypt_emoji(bytes(&b, "aboutEmoji")).unwrap(), "👩🏽‍💻");
        // No family name: no separator.
        let solo = ProfileUpdate { family_name: None, about: None, about_emoji: None, ..u };
        let b = body(key(), aci(), &solo, &Current::default(), &mut rand::rng()).unwrap();
        let name = ProfileCipher::new(key()).decrypt_name(bytes(&b, "name")).unwrap().unwrap();
        assert_eq!((name.given_name, name.family_name), ("ŵ".repeat(26), None));
        assert_eq!(ProfileCipher::new(key()).decrypt_about(bytes(&b, "about")).unwrap(), "");
    }

    #[test]
    fn photo_flags_follow_the_servers_rules() {
        let flags = |a: AvatarUpdate, cur: &Current| {
            let b = body(key(), aci(), &update(a), cur, &mut rand::rng()).unwrap();
            (b["avatar"].as_bool().unwrap(), b["sameAvatar"].as_bool().unwrap())
        };
        let had = Current { avatar: Some("profiles/old".into()), ..Default::default() };
        let none = Current::default();
        assert_eq!(flags(AvatarUpdate::Keep, &had), (true, true));
        assert_eq!(flags(AvatarUpdate::Keep, &none), (false, false));
        assert_eq!(flags(AvatarUpdate::Remove, &had), (false, false));
        assert_eq!(flags(AvatarUpdate::Set(photo()), &had), (true, false));
    }

    #[test]
    fn what_we_dont_edit_goes_back_as_it_was() {
        let json = br#"{"identityKey":"BQ","name":"bmFtZQ==","about":null,"avatar":"profiles/abc","paymentAddress":"cGF5bWVudA==","phoneNumberSharing":"c2hhcmluZw==","unrestrictedUnidentifiedAccess":true,"capabilities":{},"badges":[]}"#;
        let cur = Current::parse(json).unwrap();
        assert_eq!(
            cur,
            Current {
                avatar: Some("profiles/abc".into()),
                payment_address: Some("cGF5bWVudA==".into()),
                phone_number_sharing: Some("c2hhcmluZw==".into()),
                unrestricted_unidentified_access: true,
            }
        );
        let b = body(key(), aci(), &update(AvatarUpdate::Remove), &cur, &mut rand::rng()).unwrap();
        assert_eq!((b["paymentAddress"].as_str(), b["phoneNumberSharing"].as_str()), (Some("cGF5bWVudA=="), Some("c2hhcmluZw==")));
        assert_eq!(Current::parse(b"{}").unwrap(), Current::default());
        assert!(Current::parse(b"<html>").is_err());
        // What presage keeps for us after the write.
        let stored = as_stored(&update(AvatarUpdate::Keep), cur.avatar.clone(), &cur);
        assert_eq!(stored.name.unwrap().to_string(), "Ada Lovelace");
        assert_eq!((stored.avatar.as_deref(), stored.unrestricted_unidentified_access), (Some("profiles/abc"), true));
    }

    #[test]
    fn unchecked_updates_are_refused_before_anything_is_sent() {
        for bad in [
            ProfileUpdate { given_name: String::new(), ..update(AvatarUpdate::Keep) },
            ProfileUpdate { given_name: "x".repeat(27), ..update(AvatarUpdate::Keep) },
            ProfileUpdate { family_name: Some("Love\0lace".into()), ..update(AvatarUpdate::Keep) },
            update(AvatarUpdate::Set(guild_core::png::draw_emoji(64, 0, guild_core::png::Face::Smile))),
        ] {
            assert!(body(key(), aci(), &bad, &Current::default(), &mut rand::rng()).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_photo_decrypts_with_the_profile_key() {
        let jpeg = photo();
        let sealed = encrypt_avatar(key(), &jpeg, &mut rand::rng()).unwrap();
        assert_eq!(sealed.len(), 12 + jpeg.len() + 16);
        assert_eq!(ProfileCipher::new(key()).decrypt_avatar(&sealed).unwrap(), jpeg);
        assert!(ProfileCipher::new(ProfileKey::create([8; 32])).decrypt_avatar(&sealed).is_err());
        assert_ne!(encrypt_avatar(key(), &jpeg, &mut rand::rng()).unwrap()[..12], sealed[..12], "a fresh nonce each time");
    }

    #[test]
    fn local_profile_syncs_are_told_apart() {
        let sync = |t: fetch_latest::Type| {
            ContentBody::SynchronizeMessage(SyncMessage { content: Some(SyncContent::FetchLatest(FetchLatest { r#type: Some(t as i32) })), ..Default::default() })
        };
        assert!(local_profile_changed(&sync(fetch_latest::Type::LocalProfile)));
        assert!(!local_profile_changed(&sync(fetch_latest::Type::StorageManifest)));
        assert!(!local_profile_changed(&ContentBody::SynchronizeMessage(SyncMessage::default())));
        // What we send is the one we recognise.
        assert!(local_profile_changed(&ContentBody::SynchronizeMessage(fetch_local_profile())));
    }
}
