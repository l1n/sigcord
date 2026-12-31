//! Where cleaning meets what goes to Signal.

use super::{clean, Res, Trouble};
use crate::backend::{BackendError, StickerUpload};

/// A sticker pack's pictures, as they may go.
pub fn clean_pack(mut pack: StickerUpload) -> Res<StickerUpload> {
    for (image, _) in &mut pack.stickers {
        *image = clean(std::mem::take(image))?;
    }
    Ok(pack)
}

impl From<Trouble> for BackendError {
    fn from(t: Trouble) -> Self {
        match t {
            Trouble::Stopped => BackendError::Cancelled,
            t => BackendError::Other(t.to_string()),
        }
    }
}
