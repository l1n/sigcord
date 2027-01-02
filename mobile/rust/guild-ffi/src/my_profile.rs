//! "My profile": our own Signal profile (name, About, its emoji, photo).
//!
//! ```text
//! my_profile → {given_name, family_name, about, about_emoji, has_avatar}
//! own_username → {title, name?, link?, none?, note, link_note?, copy, copy_link,
//!                 share_link, copied, link_copied, menu}
//!   our Signal username and its link as last read from Signal
//!   (guild_core::own_username); ask again on `{"type": "servers"}`
//! photo_open {path} → {width, height, preview}
//!   the picked picture the right way up; preview is a base64 JPEG of it
//!   (at most 1024 px), for choosing the square
//! photo_prepare {path, crop?: {x, y, size}} → base64 JPEG
//!   the photo Signal would get: that square, at most 640 px, no metadata
//! set_my_profile {given_name, family_name?, about?, about_emoji?,
//!                 photo?: {kind: "keep"} | {kind: "remove"} | {kind: "set", path, crop?}}
//! ```
//!
//! A crop's `x` and `y` are its left and top as shares of the picture's
//! width and height (as `photo_open` gives them), `size` its side as a share
//! of the shorter side. Errors are Signal's rules in words, for the form.
//! After a save, `{"type": "profile", "who": aci}` says to drop our photo
//! and name, with `servers` and `members` when the name changed.

use super::{Req, Session, B64};
use base64::Engine as _;
use guild_core::{lang, tr, ClientError};
use guild_core::my_profile::{self, PhotoEdit, ProfileEdit, SquareCrop, PHOTO_MAX_INPUT};
use guild_core::Client;
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::Read as _;
use std::sync::Arc;

#[derive(Deserialize, Debug, Default)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum PhotoReq {
    #[default]
    Keep,
    Remove,
    Set {
        path: String,
        #[serde(default)]
        crop: Option<SquareCrop>,
    },
}

/// A picked picture: an absolute path to a regular file, read up to the
/// size we take (a device file would never end).
pub(crate) fn read_picture(path: &str) -> anyhow::Result<Vec<u8>> {
    let p = std::path::Path::new(path);
    // Not translated: the app's own mistake.
    anyhow::ensure!(guild_core::files::is_absolute(p), "the picture's path must be absolute");
    let meta = std::fs::metadata(p).map_err(|e| ClientError::said(|| lang::because(tr!("Couldn't read that picture"), &e.to_string())))?;
    // Not translated: the phone's picker gives files.
    anyhow::ensure!(meta.is_file(), "not a picture file");
    let mut bytes = Vec::new();
    std::fs::File::open(p)?.take(PHOTO_MAX_INPUT as u64 + 1).read_to_end(&mut bytes)?;
    // One byte over the limit is enough for the size error.
    Ok(bytes)
}

pub(crate) fn handle(s: &Arc<Session>, c: &Client, req: Req) -> anyhow::Result<Value> {
    Ok(match req {
        Req::MyProfile => super::to_value(s.rt.block_on(c.my_profile())?)?,
        Req::OwnUsername => super::to_value(c.own_username())?,
        Req::PhotoOpen { path } => {
            let src = my_profile::open_photo(&read_picture(&path)?)?;
            json!({"width": src.width, "height": src.height, "preview": B64.encode(&src.preview)})
        }
        Req::PhotoPrepare { path, crop } => json!(B64.encode(my_profile::prepare_photo(&read_picture(&path)?, crop)?)),
        Req::SetMyProfile { given_name, family_name, about, about_emoji, photo } => {
            let photo = match photo {
                PhotoReq::Keep => PhotoEdit::Keep,
                PhotoReq::Remove => PhotoEdit::Remove,
                PhotoReq::Set { path, crop } => PhotoEdit::Set { image: read_picture(&path)?, crop },
            };
            s.rt.block_on(c.set_my_profile(ProfileEdit { given_name, family_name, about, about_emoji, photo }))?;
            Value::Null
        }
        _ => unreachable!("not a my-profile request"),
    })
}
