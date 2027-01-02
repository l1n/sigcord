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

/// A file as it goes: without the place, camera and dates written into it
/// (`guild_core::clean_media`). Core has seen to that already; this is the
/// last place every file passes, so one that comes some new way goes clean
/// too, or not at all.
pub(crate) fn last_look(spec: AttachmentSpec, bytes: Vec<u8>) -> BResult<(AttachmentSpec, Vec<u8>)> {
    let bytes = guild_core::clean_media::clean(bytes)?;
    Ok((AttachmentSpec { length: bytes.len(), ..spec }, bytes))
}

/// Upload a file. The only way one of ours goes to Signal's servers in a
/// message (a test here says so).
pub(crate) async fn put(m: &Mgr, spec: AttachmentSpec, bytes: Vec<u8>) -> BResult<AttachmentPointer> {
    let (spec, bytes) = last_look(spec, bytes)?;
    m.upload_attachment(spec, bytes).await.map_err(other)?.map_err(other)
}

/// What presage needs to upload the file at `path`.
pub(crate) fn spec_for(path: &str, bytes: &[u8], voice: bool) -> AttachmentSpec {
    let kind = guild_core::file_types::sent_type(path);
    AttachmentSpec {
        content_type: kind.into(),
        length: bytes.len(),
        file_name: guild_core::file_types::sent_name(path, bytes, kind),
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

/// `msg`'s files, read, as they go up.
fn read(msg: &OutgoingMessage) -> BResult<Vec<(AttachmentSpec, Vec<u8>)>> {
    let one = |path: &String| {
        let bytes = guild_core::at_rest::read(path).map_err(other)?;
        last_look(spec_for(path, &bytes, msg.voice), bytes)
    };
    msg.attachments.iter().map(one).collect()
}

/// Upload `msg`'s files, in order, telling `progress` as each one is up.
pub(crate) async fn files(m: &Mgr, msg: &OutgoingMessage, progress: &SendProgress) -> BResult<Vec<AttachmentPointer>> {
    if msg.attachments.is_empty() {
        return Ok(vec![]);
    }
    let uploads = read(msg)?;
    let total: u64 = uploads.iter().map(|(_, b)| b.len() as u64).sum();
    progress.uploading(0, total, false);
    let done = std::cell::Cell::new(0u64);
    let each = uploads.into_iter().map(|(spec, bytes)| {
        let (len, done) = (bytes.len() as u64, &done);
        async move {
            // A stalled upload fails, to retry (see cdn.rs).
            let p = crate::cdn::within(crate::cdn::limit(Some(len)), put(m, spec, bytes)).await?;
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
    use std::path::Path;

    #[test]
    fn specs_say_what_the_file_is() {
        let s = spec_for("/tmp/outgoing/x/voice-message.m4a", &[0; 1234], true);
        assert_eq!(s.length, 1234);
        assert_eq!(s.file_name.as_deref(), Some("voice-message.m4a"));
        assert_eq!(s.voice_note, Some(true));
        assert_eq!(s.content_type, "audio/aac", "as Signal-Android's voice messages");
        let s = spec_for("/tmp/night sky.png", &[0; 10], false);
        assert_eq!(s.voice_note, None);
        assert_eq!(s.content_type, "image/png");
    }

    /// Every type core knows goes up as that type. Ten went as
    /// octet-stream, from a shorter list kept here: a .webm came as a file
    /// to save where it should play. A photo or video has no name where its
    /// type says what it is; a document or a recording keeps its own.
    #[test]
    fn files_go_up_as_what_they_are() {
        use guild_core::file_types::{TYPES, UNKNOWN};
        const PHOTO: &[u8] = b"\x89PNG\r\n\x1a\n";
        for (ext, known) in TYPES {
            let s = spec_for(&format!("/tmp/outgoing/x/owl.{ext}"), b"owls", false);
            assert_eq!(s.content_type, if ext == "m4a" { "audio/aac" } else { known }, ".{ext}");
        }
        assert_eq!(spec_for("/tmp/owl.xyz", b"owls", false).content_type, UNKNOWN);
        let name = |path: &str, bytes: &[u8]| spec_for(path, bytes, false).file_name;
        for (path, bytes) in [
            ("PXL_20261226_151208.webm", &b"\x1A\x45\xDF\xA3"[..]),
            ("VID_20261226.3gp", b"\0\0\0\x18ftyp3gp4"),
            ("IMG_0001.heif", b"\0\0\0\x18ftypmif1"),
            ("Scan 26 December.bmp", b"BM\x36\0\0\0\0\0\0\0"),
            ("PXL_20261226.png", PHOTO),
        ] {
            assert_eq!(name(path, bytes), None, "{path}");
        }
        for own in ["Owl call.wav", "Owl call.opus", "Owl call.oga", "Minutes.md", "owls.json", "build-2am.log", "owls.zip", "Minutes.pdf"] {
            assert_eq!(name(own, b"owls").as_deref(), Some(own));
        }
        // A type that says nothing still gets a plain name with its ending.
        assert_eq!(name("PXL_20261226.xyz", PHOTO).as_deref(), Some("photo.xyz"));
    }

    /// A photo with a place in it, read as a message's file is: what would
    /// go up has none, is as long as it says, and shows the same way up.
    #[test]
    fn what_goes_up_has_no_place_in_it() {
        const PLACE: &[u8] = b"+37.3349-122.0090/";
        let segment = |mark: u8, data: &[u8]| [&[0xFF, mark][..], &(data.len() as u16 + 2).to_be_bytes(), data].concat();
        // Turned right (6), then the place where a camera's notes go.
        let exif = [&b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0"[..], PLACE].concat();
        let photo = [&[0xFF, 0xD8][..], &segment(0xE1, &exif), &segment(0xDB, &[1; 65]), &segment(0xC0, &[8, 0, 1, 0, 1, 0]), &segment(0xDA, &[0; 6]), &[5; 40], &[0xFF, 0xD9], PLACE].concat();
        let path = std::env::temp_dir().join(format!("sg-upload-{}.jpg", uuid::Uuid::new_v4().simple()));
        std::fs::write(&path, &photo).unwrap();
        let msg = OutgoingMessage { attachments: vec![path.to_string_lossy().into_owned()], ..Default::default() };
        let up = read(&msg);
        let _ = std::fs::remove_file(&path);
        let up = up.unwrap();
        let has = |b: &[u8]| b.windows(PLACE.len()).any(|w| w == PLACE);
        assert!(has(&photo) && !has(&up[0].1));
        assert_eq!(up[0].0.length, up[0].1.len());
        assert!(up[0].1.windows(6).any(|w| w == b"\x01\x12\0\x03\0\0"), "which way up it is stays");
        assert_eq!(up[0].0.file_name, None, "nor a camera's name for it");
        // One that can't be followed isn't sent.
        let e = last_look(spec_for("a.mp4", b"", false), b"\0\0\0\x10ftypisom\0\0\0\0\0\0\x90\0moov".to_vec()).unwrap_err();
        assert_eq!(e.to_string(), guild_core::clean_media::DAMAGED.text());
    }

    /// presage's own upload is called from [`put`] alone, so no file goes
    /// up without the last look.
    #[test]
    fn every_upload_goes_through_here() {
        fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                match e.path() {
                    p if p.is_dir() => walk(&p, out),
                    p if p.extension().is_some_and(|x| x == "rs") => out.push(p),
                    _ => {}
                }
            }
        }
        let mut all = vec![];
        walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        let call = concat!(".upload_", "attachment");
        for p in all {
            let n = std::fs::read_to_string(&p).unwrap().matches(call).count();
            assert_eq!(n, usize::from(p.ends_with("upload.rs")), "{}: files go up through upload::put", p.display());
        }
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
