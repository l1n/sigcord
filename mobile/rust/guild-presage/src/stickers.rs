//! Sticker pack upload (server emoji), the way Signal Desktop's sticker
//! creator does it: a random pack key, the manifest and every image
//! encrypted with the key derived from it, an upload form from
//! `GET /v1/sticker/pack/form/{count}`, then an S3-style POST of each file to
//! CDN 0. The server picks the pack id.

use crate::admin::{checked_bytes, identified_push};
use crate::{mapping, other, Mgr};
use guild_core::{lang, tr};
use guild_core::backend::{BResult, BackendError, StickerUpload};
use guild_core::ids::PackRef;
use presage::libsignal_service::configuration::Endpoint;
use presage::libsignal_service::prelude::ProtobufMessage;
use presage::libsignal_service::push_service::{AttachmentV2UploadAttributes, HttpAuthOverride};
use presage::libsignal_service::sticker_cipher::{derive_key, encrypt_in_place};
use presage::proto::{pack, Pack};

/// Signal's sticker creator allows at most 200 stickers per pack.
pub use guild_core::backend::STICKERS_IN_PACK as MAX_STICKERS;

/// The plaintext manifest. Sticker ids are positions; the cover is the one
/// chosen, else sticker 0.
pub fn manifest(upload: &StickerUpload) -> Pack {
    let sticker = |id: usize, (bytes, emoji): &(Vec<u8>, String)| pack::Sticker {
        id: Some(id as u32),
        emoji: Some(emoji.clone()),
        content_type: Some(mapping::sniff_image(bytes).to_string()),
    };
    Pack {
        title: Some(upload.title.clone()),
        author: Some(upload.author.clone()),
        cover: {
            let at = upload.cover.map(|c| c as usize).filter(|&c| c < upload.stickers.len()).unwrap_or(0);
            upload.stickers.get(at).map(|s| sticker(at, s))
        },
        stickers: upload.stickers.iter().enumerate().map(|(i, s)| sticker(i, s)).collect(),
    }
}

/// Encrypt one file of the pack (manifest or image) under the pack key.
pub fn encrypt(pack_key: &[u8; 32], mut plaintext: Vec<u8>) -> BResult<Vec<u8>> {
    let key = derive_key(pack_key).map_err(other)?;
    encrypt_in_place(rand::random(), key, &mut plaintext);
    Ok(plaintext)
}

pub(crate) async fn upload(m: &Mgr, upload: StickerUpload) -> BResult<PackRef> {
    let n = upload.stickers.len();
    if n == 0 || n > MAX_STICKERS {
        // Not translated: the sticker maker says it before.
        return Err(other(format!("a sticker pack needs 1 to {MAX_STICKERS} stickers, not {n}")));
    }
    let pack_key: [u8; 32] = rand::random();
    let manifest = encrypt(&pack_key, manifest(&upload).encode_to_vec())?;
    let mut push = identified_push(m)?;

    let resp = push
        .request(
            reqwest::Method::GET,
            Endpoint::service(format!("/v1/sticker/pack/form/{n}")),
            HttpAuthOverride::NoOverride,
        )
        .map_err(crate::admin::service_err)?
        .send()
        .await
        .map_err(other)?;
    let form: serde_json::Value = serde_json::from_slice(&checked_bytes(resp).await?).map_err(other)?;
    // Not translated: ours, or Signal's, and nothing a person can mend.
    let pack_id = form["packId"].as_str().ok_or_else(|| other("upload form without packId"))?.to_string();
    let attrs = |v: &serde_json::Value| -> BResult<AttachmentV2UploadAttributes> {
        serde_json::from_value(v.clone()).map_err(other)
    };
    // Not translated: ours, or Signal's, and nothing a person can mend.
    let slots = form["stickers"].as_array().ok_or_else(|| other("upload form without stickers"))?;
    if slots.len() != n {
        // Not translated: ours, or Signal's, and nothing a person can mend.
        return Err(other(format!("asked for {n} sticker upload slots, got {}", slots.len())));
    }

    push.upload_to_cdn0("", attrs(&form["manifest"])?, "file".into(), std::io::Cursor::new(manifest))
        .await
        .map_err(crate::admin::service_err)?;
    for (i, (bytes, _)) in upload.stickers.into_iter().enumerate() {
        // Slots carry their sticker id; fall back to position.
        let slot = slots.iter().find(|s| s["id"].as_u64() == Some(i as u64)).unwrap_or(&slots[i]);
        let ciphertext = encrypt(&pack_key, bytes)?;
        push.upload_to_cdn0("", attrs(slot)?, "file".into(), std::io::Cursor::new(ciphertext))
            .await
            .map_err(|e| match crate::admin::service_err(e) {
                BackendError::Other(e) => other(lang::because(&tr!("uploading sticker {i}", in "what didn't work, and why follows"), &e)),
                e => e,
            })?;
    }
    Ok(PackRef { pack_id, pack_key: hex::encode(pack_key) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use presage::libsignal_service::sticker_cipher::decrypt_in_place;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n rest";
    const WEBP: &[u8] = b"RIFF\0\0\0\0WEBPVP8 rest";

    // Offline only: checks we produce what presage's own sticker download
    // path (derive_key + decrypt_in_place + Pack::decode) reads back.
    #[test]
    fn manifest_and_images_decrypt_like_presage_downloads_them() {
        let upload = StickerUpload {
            title: "Guild emoji".into(),
            author: "mods".into(),
            stickers: vec![(PNG.to_vec(), "🦀".into()), (WEBP.to_vec(), "🎉".into())],
            cover: None,
        };
        let key: [u8; 32] = rand::random();
        let mut ct = encrypt(&key, manifest(&upload).encode_to_vec()).unwrap();
        decrypt_in_place(derive_key(&key).unwrap(), &mut ct).unwrap();
        let pack = Pack::decode(ct.as_slice()).unwrap();
        assert_eq!(pack.title.as_deref(), Some("Guild emoji"));
        assert_eq!(pack.author.as_deref(), Some("mods"));
        assert_eq!(pack.cover.as_ref().and_then(|c| c.id), Some(0));
        let s: Vec<_> = pack
            .stickers
            .iter()
            .map(|s| (s.id.unwrap(), s.emoji.clone().unwrap(), s.content_type.clone().unwrap()))
            .collect();
        assert_eq!(s, vec![(0, "🦀".into(), "image/png".into()), (1, "🎉".into(), "image/webp".into())]);

        let mut img = encrypt(&key, WEBP.to_vec()).unwrap();
        assert_ne!(&img[16..16 + WEBP.len().min(16)], &WEBP[..WEBP.len().min(16)]);
        decrypt_in_place(derive_key(&key).unwrap(), &mut img).unwrap();
        assert_eq!(img, WEBP);
    }

    /// A chosen cover is named by its sticker's id; one out of range is
    /// the first, as with none.
    #[test]
    fn the_manifest_names_the_chosen_cover() {
        let mut upload = StickerUpload {
            title: "Made".into(),
            author: "me".into(),
            stickers: vec![(PNG.to_vec(), "🦀".into()), (WEBP.to_vec(), "🎉".into())],
            cover: Some(1),
        };
        let c = manifest(&upload).cover.unwrap();
        assert_eq!((c.id, c.emoji.as_deref(), c.content_type.as_deref()), (Some(1), Some("🎉"), Some("image/webp")));
        upload.cover = Some(7);
        assert_eq!(manifest(&upload).cover.and_then(|c| c.id), Some(0));
    }
}
