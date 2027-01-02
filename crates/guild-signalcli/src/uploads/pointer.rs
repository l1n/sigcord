//! What a message says of an attachment: Signal's `AttachmentPointer`, and
//! the apps' handle for one, which is that pointer's bytes
//! (`Attachment::handle`, as guild-presage's mapping.rs has it). Only the fields we write
//! or read; SignalService.proto has the rest.

use super::seal::Sealed;
use super::What;
use guild_core_signal::backend::Attachment;
use guild_core_signal::files_again::Place as Where;
use prost::Message as _;

const VOICE: u32 = 1;
const GIF: u32 = 8;

// prost gives it a `Debug`; nothing here prints one (the key's in it).
#[derive(Clone, PartialEq, prost::Message)]
pub struct Pointer {
    #[prost(string, optional, tag = "2")]
    pub content_type: Option<String>,
    #[prost(bytes = "vec", optional, tag = "3")]
    pub key: Option<Vec<u8>>,
    #[prost(uint32, optional, tag = "4")]
    pub size: Option<u32>,
    #[prost(bytes = "vec", optional, tag = "6")]
    pub digest: Option<Vec<u8>>,
    #[prost(string, optional, tag = "7")]
    pub file_name: Option<String>,
    #[prost(uint32, optional, tag = "8")]
    pub flags: Option<u32>,
    #[prost(uint32, optional, tag = "9")]
    pub width: Option<u32>,
    #[prost(uint32, optional, tag = "10")]
    pub height: Option<u32>,
    #[prost(uint64, optional, tag = "13")]
    pub upload_timestamp: Option<u64>,
    #[prost(uint32, optional, tag = "14")]
    pub cdn_number: Option<u32>,
    #[prost(oneof = "Place", tags = "1, 15")]
    pub place: Option<Place>,
}

/// Its name on the file server. (One of two, as in Signal's own message, so
/// that ours are the same bytes as the apps'.)
#[derive(Clone, PartialEq, prost::Oneof)]
pub enum Place {
    /// On Signal's first file server, long ago.
    #[prost(fixed64, tag = "1")]
    Id(u64),
    #[prost(string, tag = "15")]
    Key(String),
}

impl Pointer {
    /// For a file of `size` bytes, uploaded at `now` (ms).
    pub fn new(what: &What, size: u64, sealed: &Sealed, cdn: u32, cdn_key: &str, now: u64) -> Pointer {
        Pointer {
            content_type: Some(what.content_type.clone()),
            key: Some(sealed.key.to_vec()),
            size: Some(size as u32),
            digest: Some(sealed.digest.to_vec()),
            file_name: what.file_name.clone(),
            flags: Some(if what.voice { VOICE } else { 0 } | if what.gif { GIF } else { 0 }),
            width: what.dimensions.map(|(w, _)| w),
            height: what.dimensions.map(|(_, h)| h),
            upload_timestamp: Some(now),
            cdn_number: Some(cdn),
            place: Some(Place::Key(cdn_key.to_string())),
        }
    }

    /// As the apps hand it about.
    pub fn attachment(&self) -> Attachment {
        let flags = self.flags.unwrap_or(0);
        Attachment {
            id: Attachment::handle(&self.encode_to_vec()),
            content_type: self.content_type.clone().unwrap_or_default(),
            file_name: self.file_name.clone(),
            size: self.size.unwrap_or(0).into(),
            width: self.width.unwrap_or(0),
            height: self.height.unwrap_or(0),
            voice: flags & VOICE != 0,
            gif: flags & GIF != 0,
        }
    }

    pub fn cdn_key(&self) -> Option<&str> {
        match &self.place {
            Some(Place::Key(k)) => Some(k),
            _ => None,
        }
    }

    /// Where it is, as others are told.
    pub fn told(&self) -> Option<Where> {
        Some(Where { cdn: self.cdn_number?, key: self.cdn_key()?.into(), uploaded: self.upload_timestamp.unwrap_or(0) })
    }

    /// The same file, but there.
    pub fn at(self, there: Where) -> Pointer {
        Pointer { cdn_number: Some(there.cdn), place: Some(Place::Key(there.key)), upload_timestamp: Some(there.uploaded), ..self }
    }

    pub fn of(id: &str) -> Option<Pointer> {
        Pointer::decode(Attachment::pointer(id).ok()?.as_slice()).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What guild-presage takes (its `opens_what_the_bridge_uploads` has all
    /// of it): every byte there is, so the two letters that differ are here.
    #[test]
    fn handles_are_in_the_apps_base64() {
        let p = Pointer { key: Some((0..=255).collect()), ..Default::default() };
        let id = p.attachment().id;
        assert!(id.contains(['-', '_']) && !id.contains(['+', '/', '=']), "{id}");
        assert!(Pointer::of(&id) == Some(p));
    }
}
