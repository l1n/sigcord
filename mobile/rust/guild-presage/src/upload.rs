//! Uploading a message's files, with what the apps show meanwhile (see
//! DESIGN.md, Sending files).
//!
//! libsignal-service encrypts a file and uploads it in one call: it asks
//! for the upload form over its own authenticated connection (crate
//! private), then PUTs the whole encrypted file as one request body read
//! into memory first. Nothing we hand it can count bytes as they go, short
//! of changing its source. So this reports stages, and whole files as
//! they finish ("measured: false", a spinner rather than a bar). A cancel
//! drops the upload's future, which aborts its request; nothing has gone
//! to anyone until the caller commits.

use crate::{other, Mgr};
use guild_core::backend::{BResult, BackendError, OutgoingMessage};
use guild_core::outbox::SendProgress;
use presage::libsignal_service::sender::AttachmentSpec;
use presage::proto::AttachmentPointer;
use std::path::Path;

/// What presage needs to upload the file at `path`.
pub(crate) fn spec_for(path: &str, len: usize, voice: bool) -> AttachmentSpec {
    AttachmentSpec {
        content_type: crate::mapping::mime_of(path).into(),
        length: len,
        file_name: Path::new(path).file_name().map(|f| f.to_string_lossy().into_owned()),
        preview: None,
        voice_note: voice.then_some(true),
        borderless: None,
        width: None,
        height: None,
        caption: None,
        blur_hash: None,
    }
}

/// Signal loops (and mutes) a flagged GIF.
pub(crate) fn flag_gif(p: &mut AttachmentPointer) {
    p.flags = Some(p.flags.unwrap_or(0) | presage::proto::attachment_pointer::Flags::Gif as u32);
}

/// Upload `msg`'s files, in order, telling `progress` as each one is up.
pub(crate) async fn files(m: &Mgr, msg: &OutgoingMessage, progress: &SendProgress) -> BResult<Vec<AttachmentPointer>> {
    if msg.attachments.is_empty() {
        return Ok(vec![]);
    }
    let mut uploads = vec![];
    for path in &msg.attachments {
        let bytes = guild_core::at_rest::read(path).map_err(other)?;
        uploads.push((spec_for(path, bytes.len(), msg.voice), bytes));
    }
    let total: u64 = uploads.iter().map(|(_, b)| b.len() as u64).sum();
    progress.uploading(0, total, false);
    let done = std::cell::Cell::new(0u64);
    let each = uploads.into_iter().map(|(spec, bytes)| {
        let (len, done) = (bytes.len() as u64, &done);
        async move {
            // A stalled upload fails, to retry (see cdn.rs).
            let p = crate::cdn::within(crate::cdn::limit(Some(len)), async { m.upload_attachment(spec, bytes).await.map_err(other)?.map_err(other) }).await?;
            done.set(done.get() + len);
            progress.uploading(done.get(), total, false);
            Ok::<_, BackendError>(p)
        }
    });
    let mut pointers = progress.unless_cancelled(futures::future::try_join_all(each)).await?;
    if msg.gif {
        pointers.iter_mut().for_each(flag_gif);
    }
    Ok(pointers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specs_say_what_the_file_is() {
        let s = spec_for("/tmp/outgoing/x/voice-message.m4a", 1234, true);
        assert_eq!(s.length, 1234);
        assert_eq!(s.file_name.as_deref(), Some("voice-message.m4a"));
        assert_eq!(s.voice_note, Some(true));
        assert_eq!(s.content_type, crate::mapping::mime_of("voice-message.m4a"));
        let s = spec_for("/tmp/night sky.png", 10, false);
        assert_eq!(s.voice_note, None);
        assert_eq!(s.content_type, "image/png");
    }

    #[test]
    fn gifs_are_flagged_to_loop() {
        let mut p = AttachmentPointer { flags: Some(presage::proto::attachment_pointer::Flags::VoiceMessage as u32), ..Default::default() };
        flag_gif(&mut p);
        let f = p.flags.unwrap();
        assert_ne!(f & presage::proto::attachment_pointer::Flags::Gif as u32, 0);
        assert_ne!(f & presage::proto::attachment_pointer::Flags::VoiceMessage as u32, 0, "keeps the others");
    }

    #[tokio::test]
    async fn a_cancel_stops_before_anything_goes() {
        // The upload itself needs Signal; what matters offline is that a
        // cancel during it leaves nothing to commit.
        let p = SendProgress::none();
        assert!(p.cancel());
        let r = p.unless_cancelled(std::future::pending::<BResult<()>>()).await;
        assert!(matches!(r, Err(BackendError::Cancelled)));
        assert!(matches!(p.commit(), Err(BackendError::Cancelled)));
    }
}
