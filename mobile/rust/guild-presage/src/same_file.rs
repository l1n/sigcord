//! A file that Signal has deleted, uploaded again as the very same one
//! (docs/design/files-again.md). A message's pointer has the file's key and
//! the digest of its encrypted bytes; with the IV and the length it was
//! padded to, which the pointer hasn't, those bytes can be made again. So
//! what we'd upload is checked against the message's own digest first, and
//! whoever downloads it does the same (download.rs).

use crate::mapping::{attachment_id, pointer_from_id};
use crate::{other, Mgr};
use guild_core::backend::{BResult, BackendError};
use guild_core::files_again::{Place, Seal};
use presage::libsignal_service::attachment_cipher::encrypt_in_place;
use presage::libsignal_service::prelude::AttachmentIdentifier;
use presage::proto::AttachmentPointer;
use sha2::{Digest as _, Sha256};

/// Signal's own limit on a file, padded (100 MB), and room to spare: what
/// a seal may claim.
const MOST_PADDED: usize = 128 << 20;

/// The digest in a file's pointer.
pub fn mark(id: &str) -> Option<[u8; 32]> {
    pointer_from_id(id).ok()?.digest().try_into().ok()
}

/// When a file went up, as its pointer says (ms).
pub fn uploaded_at(id: &str) -> Option<u64> {
    pointer_from_id(id).ok()?.upload_timestamp.filter(|t| *t > 0)
}

/// Where a file is ([`Place`]), which is told only to who asked.
pub fn place(id: &str) -> Option<String> {
    let p = pointer_from_id(id).ok()?;
    let Some(AttachmentIdentifier::CdnKey(key)) = &p.attachment_identifier else { return None };
    Some(Place { cdn: p.cdn_number(), key: key.clone(), uploaded: p.upload_timestamp() }.to_string())
}

/// The file of `id` at `place`, which anyone may have written: only where
/// it is changes, and only to a file on one of Signal's file servers.
pub fn at(id: &str, place: &str) -> Option<String> {
    let mut p = pointer_from_id(id).ok()?;
    let Place { cdn, key, uploaded } = Place::read(place)?;
    p.cdn_number = Some(cdn);
    p.attachment_identifier = Some(AttachmentIdentifier::CdnKey(key));
    p.upload_timestamp = Some(uploaded);
    Some(attachment_id(&p))
}

/// The length Signal's apps pad a file of `len` bytes to
/// (libsignal-service's sender.rs): the next power of 1.05.
fn padded_len(len: usize) -> usize {
    (1.05f64.powf((len as f64).log(1.05).ceil()).floor() as usize).max(541).max(len)
}

/// A file's encrypted bytes, made again as `seal` says:
/// [`BackendError::WrongFile`] if they aren't those its message has.
pub fn encrypted(p: &AttachmentPointer, mut bytes: Vec<u8>, seal: &Seal) -> BResult<Vec<u8>> {
    let key: [u8; 64] = p.key().try_into().map_err(|_| BackendError::WrongFile)?;
    let padded = seal.padded as usize;
    if p.size.is_some_and(|s| s as usize != bytes.len()) || padded < bytes.len() || padded > MOST_PADDED {
        return Err(BackendError::WrongFile);
    }
    bytes.resize(padded, 0);
    encrypt_in_place(seal.iv, key, &mut bytes);
    match Sha256::digest(&bytes).as_slice() == p.digest() {
        true => Ok(bytes),
        false => Err(BackendError::WrongFile),
    }
}

/// How a file we have was sealed, from the first bytes of it on the file
/// servers. None: it isn't the same, or wasn't padded as the apps do.
pub fn seal_from(p: &AttachmentPointer, iv: [u8; 16], bytes: Vec<u8>) -> Option<Seal> {
    let seal = Seal { iv, padded: padded_len(bytes.len()).try_into().ok()? };
    encrypted(p, bytes, &seal).is_ok().then_some(seal)
}

/// Upload a message's file again, the very same bytes. Others' files too,
/// so not through upload.rs: what its sender left in it, they left.
pub(crate) async fn put(m: &Mgr, id: &str, bytes: Vec<u8>, seal: Seal) -> BResult<String> {
    let p = pointer_from_id(id).map_err(other)?;
    let size = bytes.len() as u64;
    let (p, data) = tokio::task::spawn_blocking(move || Ok::<_, BackendError>((p.clone(), encrypted(&p, bytes, &seal)?))).await.map_err(other)??;
    let up = async { m.upload_encrypted(&data).await.map_err(other)?.map_err(other) };
    let (cdn, key, digest) = crate::cdn::within(crate::cdn::limit(Some(size)), up).await?;
    if digest != p.digest() {
        return Err(BackendError::WrongFile);
    }
    let p = AttachmentPointer { cdn_number: Some(cdn), attachment_identifier: Some(AttachmentIdentifier::CdnKey(key)), upload_timestamp: Some(guild_core::ids::now_ms()), ..p };
    Ok(attachment_id(&p))
}

/// Signal's file servers, stood in for (the bridge's tests' own).
#[cfg(test)]
#[allow(dead_code)]
#[path = "../../../../crates/guild-signalcli/tests/support/signal_files.rs"]
mod signal_files;

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// As a sender's app makes one.
    fn sent(file: &[u8], key: [u8; 64], iv: [u8; 16]) -> (AttachmentPointer, Vec<u8>) {
        let mut data = file.to_vec();
        data.resize(padded_len(file.len()), 0);
        encrypt_in_place(iv, key, &mut data);
        let p = AttachmentPointer {
            content_type: Some("image/png".into()),
            key: Some(key.to_vec()),
            size: Some(file.len() as u32),
            digest: Some(Sha256::digest(&data).to_vec()),
            cdn_number: Some(3),
            attachment_identifier: Some(AttachmentIdentifier::CdnKey("first".into())),
            upload_timestamp: Some(1_700_000_000_000),
            ..Default::default()
        };
        (p, data)
    }

    #[test]
    fn the_same_file_is_the_same_bytes_again() {
        for len in [0, 1, 540, 541, 542, 70_000] {
            let file: Vec<u8> = (0..len).map(|i| (i * 7) as u8).collect();
            let (p, data) = sent(&file, [5; 64], [6; 16]);
            // The way down says how it was sealed...
            let (opened, seal) = crate::download::open_sealed(data.clone(), &p).unwrap();
            assert!(opened == file, "{len}");
            let seal = seal.unwrap();
            assert!(encrypted(&p, file.clone(), &seal).unwrap() == data, "{len}");
            // ...and so do its first bytes.
            assert_eq!(seal_from(&p, data[..16].try_into().unwrap(), file.clone()), Some(seal));
            assert_eq!(seal_from(&p, [7; 16], file.clone()), None, "another's IV");
        }
    }

    #[test]
    fn another_file_or_seal_is_refused() {
        let (p, _) = sent(b"owl", [5; 64], [6; 16]);
        let seal = Seal { iv: [6; 16], padded: 541 };
        assert!(encrypted(&p, b"owl".to_vec(), &seal).is_ok());
        for (file, seal) in [(&b"bat"[..], seal), (b"owls", seal), (b"owl", Seal { iv: [1; 16], ..seal }), (b"owl", Seal { padded: 2, ..seal }), (b"owl", Seal { padded: u32::MAX, ..seal })] {
            assert!(matches!(encrypted(&p, file.to_vec(), &seal), Err(BackendError::WrongFile)));
        }
    }

    /// The bridge puts a copied file up again (guild-signalcli's own code)
    /// and says where; our pointer, which came with the message, finds it
    /// there and opens it. And the other way: it knows our files and places
    /// by the same words. Two hand-written versions of a pointer's base64
    /// had differed, and nobody could have opened a thing.
    #[tokio::test]
    async fn opens_what_the_bridge_puts_up_again() {
        use guild_core::ids::Aci;
        use guild_signalcli::uploads::{Pace, Pointer, Uploader, What};
        let me = "3f6e0e2c-0000-4000-8000-00000000000a";
        let dir = std::env::temp_dir().join(format!("sg-again-{}", std::process::id()));
        signal_files::signal_cli_folder(&dir, me);
        for cdn in [2, 3] {
            let net = signal_files::SignalFiles::start(cdn, me).await;
            let pace = Pace { gap: std::time::Duration::from_millis(1), bytes: 1 << 40, waits: vec![] };
            let up = Uploader::new(net.servers(), Some(dir.clone()), Aci(me.into()), pace).unwrap();
            let file: Vec<u8> = (0..70_000u32).map(|i| (i * 7) as u8).collect();
            let sent = up.upload(&What { content_type: "image/png".into(), ..Default::default() }, file.clone()).await.unwrap();
            let id = sent.attachment.id;
            net.state().files.clear();
            let again = up.again(&id, file.clone(), sent.seal).await.unwrap();

            let (theirs, now) = (Pointer::of(&id).unwrap(), Pointer::of(&again).unwrap());
            assert_eq!(mark(&id).unwrap()[..], theirs.digest.unwrap(), "they name a file by the same digest");
            let told = now.told().unwrap().to_string();
            assert_eq!(place(&again).unwrap(), told);
            let there = at(&id, &told).unwrap();
            assert_eq!(there, again, "one handle, whoever makes it");
            let p = pointer_from_id(&there).unwrap();
            let Some(AttachmentIdentifier::CdnKey(key)) = &p.attachment_identifier else { panic!("no name") };
            let data = net.state().files[key].clone();
            let (opened, seal) = crate::download::open_sealed(data, &p).unwrap();
            assert!(opened == file, "on file server {cdn}");
            assert_eq!(seal.unwrap().to_bytes(), sent.seal);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What someone says of where a file is changes that and nothing else.
    #[test]
    fn a_place_changes_only_the_place() {
        let (p, data) = sent(b"owl", [5; 64], [6; 16]);
        let id = attachment_id(&p);
        assert_eq!(place(&id).unwrap(), "3/first/1700000000000");
        let there = at(&id, "2/second_-9/1767225600000").unwrap();
        let q = pointer_from_id(&there).unwrap();
        assert_eq!((place(&there).unwrap().as_str(), uploaded_at(&there)), ("2/second_-9/1767225600000", Some(1_767_225_600_000)));
        assert_eq!(AttachmentPointer { cdn_number: p.cdn_number, attachment_identifier: p.attachment_identifier.clone(), upload_timestamp: p.upload_timestamp, ..q.clone() }, p);
        assert_eq!((mark(&id), mark(&there)), (mark(&there), Some(Sha256::digest(&data).into())));
        // Another file there doesn't open as this one.
        let (_, evil) = sent(b"bat", [5; 64], [6; 16]);
        assert!(matches!(crate::download::open_sealed(evil, &q), Err(BackendError::WrongFile)));
    }

    #[test]
    fn a_place_stays_on_the_file_servers() {
        let id = attachment_id(&sent(b"owl", [5; 64], [6; 16]).0);
        // The rest of what it refuses is `Place::read`'s.
        assert_eq!(at(&id, "3/../profiles/x/1"), None);
        assert_eq!(at("not an id", "3/a/1"), None);
    }

    proptest! {
        #[test]
        fn any_place_at_all_is_no_trouble(place in "\\PC{0,200}", id in "[A-Za-z0-9+/=]{0,80}") {
            let good = attachment_id(&sent(b"owl", [5; 64], [6; 16]).0);
            let _ = (at(&id, &place), mark(&id), uploaded_at(&id), super::place(&id));
            if let Some(there) = at(&good, &place) {
                prop_assert_eq!(mark(&there), mark(&good));
            }
        }
    }
}
