//! File downloads that leave the presage thread free (see DESIGN.md,
//! Staying connected).
//!
//! presage's `get_attachment` reads a file with futures' `read_to_end` into
//! a buffer the file's size. Each time that read is polled again after
//! waiting on the network, it zero-fills all the room still empty, so every
//! piece that arrives costs work in proportion to the whole file. An update
//! (50 to 80 MB) kept the presage thread busy for the whole download, 15
//! minutes and more, and everything else on that thread waited: the
//! websocket's keepalives, the reconnects ("reqwest error") and the
//! database's answers. Here each read goes into a fixed piece and is copied
//! on.

use crate::{other, Mgr};
use futures::{AsyncRead, AsyncReadExt as _};
use guild_core::backend::{BResult, BackendError};
use guild_core::files_again::Seal;
use presage::libsignal_service::attachment_cipher::decrypt_in_place;
use presage::libsignal_service::prelude::ServiceError;
use presage::libsignal_service::push_service::PushService;
use presage::proto::AttachmentPointer;
use sha2::{Digest as _, Sha256};
use std::cell::RefCell;

/// The most one read takes.
const PIECE: usize = 64 << 10;
/// The most set aside up front, whatever size the server or sender claims.
const MAX_RESERVE: usize = 128 << 20;

thread_local! {
    /// The file servers' client, one per presage thread (one per account),
    /// made again when the connection starts over (reconnect.rs).
    static CDN: RefCell<Option<PushService>> = const { RefCell::new(None) };
}

/// Read `r` to its end, `expect` bytes or so, in pieces: work in proportion
/// to what arrives, giving way to the thread's other tasks as it goes.
pub(crate) async fn read_all<R: AsyncRead + Unpin>(mut r: R, expect: usize) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(expect.min(MAX_RESERVE));
    let mut piece = vec![0; PIECE];
    loop {
        let n = r.read(&mut piece).await?;
        if n == 0 {
            return Ok(out);
        }
        out.extend_from_slice(&piece[..n]);
        // A fast network can have the next piece ready every time: yield
        // when this task's turn (tokio's budget) is used up.
        tokio::task::consume_budget().await;
    }
}

/// An attachment, downloaded, checked and decrypted, as presage's
/// `Manager::get_attachment` does, but read with [`read_all`], and hashed
/// and decrypted off the presage thread. And how it was sealed, for the day
/// it's asked for again (same_file.rs).
pub(crate) async fn attachment(m: &Mgr, ptr: &AttachmentPointer) -> BResult<(Vec<u8>, Option<Seal>)> {
    let mut push = file_servers(m);
    let dl = push.get_attachment(ptr).await.map_err(|e| refused(ptr, e))?;
    let expect = dl.content_length.or(ptr.size.map(u64::from)).unwrap_or(0) as usize;
    let data = read_all(dl.stream, expect).await.map_err(other)?;
    let ptr = ptr.clone();
    tokio::task::spawn_blocking(move || open_sealed(data, &ptr)).await.map_err(other)?
}

/// How a file we have was sealed, from its first bytes on the file servers
/// (docs/design/files-again.md).
pub(crate) async fn find_seal(m: &Mgr, ptr: AttachmentPointer, bytes: Vec<u8>) -> BResult<Option<Seal>> {
    let start = file_servers(m).get_attachment_start(&ptr, 16).await.map_err(|e| refused(&ptr, e))?;
    let iv = first_bytes(start).await.map_err(other)?;
    tokio::task::spawn_blocking(move || crate::same_file::seal_from(&ptr, iv, bytes)).await.map_err(other)
}

/// The first 16 bytes of `r`, which is dropped then, and its connection
/// with it: a server that ignores ranges would send the whole file.
async fn first_bytes(mut r: impl AsyncRead + Unpin) -> std::io::Result<[u8; 16]> {
    let mut iv = [0; 16];
    r.read_exact(&mut iv).await?;
    Ok(iv)
}

/// Why a file server didn't give a file: it isn't there any more (404, and
/// 403 on the oldest one, as Signal's own apps read them), or anything else.
fn refused(ptr: &AttachmentPointer, e: ServiceError) -> BackendError {
    let status = match &e {
        ServiceError::Http(e) => e.status().map(|s| s.as_u16()),
        _ => None,
    };
    let gone = status == Some(404) || (status == Some(403) && ptr.cdn_number() == 0);
    // Not translated: for the log; the app has words for a file that's gone.
    if gone { BackendError::NotFound("the file".into()) } else { other(e) }
}

/// Check the download against its digest, decrypt it and drop the padding.
/// The seal is None if its padding isn't all zeros: then it can't be made
/// again from the file alone.
// Not translated: a broken file's details, as they come.
pub(crate) fn open_sealed(mut data: Vec<u8>, ptr: &AttachmentPointer) -> BResult<(Vec<u8>, Option<Seal>)> {
    let key: [u8; 64] = ptr.key().try_into().map_err(|_| other("a damaged attachment key"))?;
    if ptr.digest().is_empty() {
        return Err(other("the attachment has no digest"));
    }
    if Sha256::digest(&data).as_slice() != ptr.digest() {
        return Err(BackendError::WrongFile);
    }
    let iv: Option<[u8; 16]> = data.get(..16).and_then(|b| b.try_into().ok());
    decrypt_in_place(key, &mut data).map_err(other)?;
    let padded = data.len();
    let len = ptr.size.map_or(padded, |s| (s as usize).min(padded));
    let zeros = data[len..].iter().all(|b| *b == 0);
    data.truncate(len);
    let seal = iv.zip(u32::try_from(padded).ok()).filter(|_| zeros).map(|(iv, padded)| Seal { iv, padded });
    Ok((data, seal))
}

/// Signal's file servers take no account credentials (libsignal-service
/// asks them unidentified), so this client is our own.
fn file_servers(m: &Mgr) -> PushService {
    CDN.with(|c| {
        c.borrow_mut()
            .get_or_insert_with(|| PushService::new(m.registration_data().signal_servers, None, crate::admin::USER_AGENT))
            .clone()
    })
}

/// Make the file servers' client again on its next use, with new
/// connections, as a fresh start would.
pub(crate) fn forget_client() {
    CDN.with(|c| c.borrow_mut().take());
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::TryStreamExt as _;
    use std::io::{Read as _, Write as _};
    use std::pin::Pin;
    use std::task::{Context, Poll};
    use std::time::{Duration, Instant};

    /// What the bridge uploads for copied history (guild-signalcli's
    /// uploads/, its own code, for its workspace can't reach this one's):
    /// its handle says here what it says there, and the file opens.
    #[test]
    fn opens_what_the_bridge_uploads() {
        use crate::mapping::{attachment_of, pointer_from_id};
        use guild_signalcli::uploads::{seal, Pointer, What};
        use presage::libsignal_service::prelude::AttachmentIdentifier;
        for (len, voice, gif) in [(0, false, false), (1000, true, false), (70_000, false, true)] {
            let file: Vec<u8> = (0..len).map(|i| (i * 7) as u8).collect();
            let sealed = seal::seal(file.clone()).unwrap();
            let what = What { content_type: "video/mp4".into(), file_name: Some("owl.mp4".into()), dimensions: Some((640, 480)), voice, gif };
            let a = Pointer::new(&what, len, &sealed, 3, "made-up", 1_767_225_600_000).attachment();
            let p = pointer_from_id(&a.id).unwrap();
            assert_eq!(attachment_of(&p), a, "the very handle we'd make");
            assert_eq!((p.cdn_number(), p.upload_timestamp()), (3, 1_767_225_600_000));
            assert_eq!(p.attachment_identifier, Some(AttachmentIdentifier::CdnKey("made-up".into())));
            let (opened, seal) = open_sealed(sealed.bytes, &p).unwrap();
            assert!(opened == file, "{len}");
            assert_eq!(seal, guild_core::files_again::Seal::from_bytes(&sealed.seal), "the seal it keeps is the one we'd keep");
        }
    }

    /// A network's worth of `size` bytes in `piece`-sized reads, each after
    /// a wait; counts the room the reader offers each time.
    struct Trickle {
        left: usize,
        piece: usize,
        waited: bool,
        offered: usize,
    }

    impl AsyncRead for Trickle {
        fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut [u8]) -> Poll<std::io::Result<usize>> {
            self.offered += buf.len();
            if self.left == 0 {
                return Poll::Ready(Ok(0));
            }
            if !std::mem::replace(&mut self.waited, true) {
                cx.waker().wake_by_ref();
                return Poll::Pending;
            }
            self.waited = false;
            let n = self.piece.min(self.left).min(buf.len());
            buf[..n].fill(7);
            self.left -= n;
            Poll::Ready(Ok(n))
        }
    }

    /// futures' `read_to_end` offers (and first zero-fills) all the room
    /// left each time: for 4 MB in 16 KB pieces, about 1 GB of work. Ours
    /// offers one piece's room per read, 8 times what arrives here.
    #[tokio::test]
    async fn a_download_does_work_in_proportion_to_its_size() {
        let size = 4 << 20;
        let mut r = Trickle { left: size, piece: 16 << 10, waited: false, offered: 0 };
        let got = read_all(&mut r, size).await.unwrap();
        assert_eq!(got.len(), size);
        assert!(got.iter().all(|b| *b == 7));
        assert!(r.offered <= 16 * size, "offered {} MB to read {} MB", r.offered >> 20, size >> 20);
    }

    /// An HTTP server on this machine that sends `size` bytes in 16 KB
    /// writes, at most 64 MB/s, to each request.
    fn file_server(size: usize) -> u16 {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(mut s) = s else { return };
                let _ = s.read(&mut [0; 4096]);
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {size}\r\n\r\n");
                let piece = [7u8; 16 << 10];
                let mut sent = 0;
                while sent < size {
                    let n = piece.len().min(size - sent);
                    if s.write_all(&piece[..n]).is_err() {
                        break;
                    }
                    sent += n;
                    if sent % (64 << 10) == 0 {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                }
            }
        });
        port
    }

    /// A stand-in for Signal's chat server: it answers each byte with it.
    fn echo_server() -> u16 {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(mut s) = s else { return };
                std::thread::spawn(move || {
                    let mut b = [0; 1];
                    while matches!(s.read(&mut b), Ok(1)) {
                        if s.write_all(&b).is_err() {
                            return;
                        }
                    }
                });
            }
        });
        port
    }

    /// Connect and take turns four times, as a TCP and TLS handshake and a
    /// websocket upgrade do.
    async fn handshake(port: u16) -> Duration {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let t = Instant::now();
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        for i in 0..4u8 {
            s.write_all(&[i]).await.unwrap();
            assert_eq!(s.read_u8().await.unwrap(), i);
        }
        t.elapsed()
    }

    /// The outage on the Mac: a big file (an update) downloading on the
    /// presage thread, a current-thread runtime and LocalSet, while the
    /// receive loop reconnects on the same thread. The download reads
    /// libsignal-service's own stream (reqwest's body, as `get_from_cdn`
    /// makes it, from a client set up as `PushService::new` does). Each
    /// reconnect must finish well inside reqwest's 10 s connect limit; with
    /// presage's read it took seconds a turn, and the connect timed out.
    #[test]
    fn a_big_download_leaves_the_thread_free_to_reconnect() {
        const SIZE: usize = 48 << 20;
        const LIMIT: Duration = Duration::from_secs(1);
        let (files, chat) = (file_server(SIZE), echo_server());
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let local = tokio::task::LocalSet::new();
        let (got, worst, tries) = local.block_on(&rt, async move {
            let download = tokio::task::spawn_local(async move {
                let client = reqwest::Client::builder()
                    .connect_timeout(Duration::from_secs(10))
                    .read_timeout(Duration::from_secs(65))
                    .http1_only()
                    .build()
                    .unwrap();
                let resp = client.get(format!("http://127.0.0.1:{files}/attachments/x")).send().await.unwrap();
                let stream = resp.bytes_stream().map_err(std::io::Error::other).into_async_read();
                read_all(stream, SIZE).await.unwrap().len()
            });
            let (mut worst, mut tries) = (Duration::ZERO, 0);
            while !download.is_finished() && worst < LIMIT {
                worst = worst.max(handshake(chat).await);
                tries += 1;
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let got = if download.is_finished() { download.await.unwrap() } else { download.abort(); 0 };
            (got, worst, tries)
        });
        assert!(worst < LIMIT, "a reconnect took {worst:?} while a file downloaded on its thread ({tries} tried)");
        assert_eq!(got, SIZE);
        assert!(tries > 0, "the download ended before a reconnect was tried");
    }

    #[test]
    fn a_file_is_checked_decrypted_and_unpadded() {
        use presage::libsignal_service::attachment_cipher::encrypt_in_place;
        let key = [3u8; 64];
        let plain = b"a file's contents".to_vec();
        let seal = |padding: [u8; 15]| {
            let mut sealed = [plain.as_slice(), &padding].concat();
            encrypt_in_place([9; 16], key, &mut sealed);
            sealed
        };
        let of = |data: &[u8]| AttachmentPointer { key: Some(key.to_vec()), digest: Some(Sha256::digest(data).to_vec()), size: Some(plain.len() as u32), ..Default::default() };
        let sealed = seal([0; 15]);
        assert_eq!(open_sealed(sealed.clone(), &of(&sealed)).unwrap(), (plain.clone(), Some(Seal { iv: [9; 16], padded: 32 })));
        assert!(matches!(open_sealed(sealed.clone(), &of(b"another")), Err(BackendError::WrongFile)));
        assert!(open_sealed(sealed.clone(), &AttachmentPointer { digest: None, ..of(&sealed) }).is_err(), "nothing to check it by");
        let mut bent = sealed;
        bent[20] ^= 1;
        assert!(open_sealed(bent.clone(), &of(&bent)).is_err(), "a wrong MAC");
        // Padded with something else, it opens, but couldn't be made again.
        let odd = seal([1; 15]);
        assert_eq!(open_sealed(odd.clone(), &of(&odd)).unwrap(), (plain.clone(), None));
    }

    /// A server that ignores ranges would send the whole file.
    #[tokio::test]
    async fn only_the_first_bytes_are_read() {
        let mut r = Trickle { left: 4 << 20, piece: 16 << 10, waited: false, offered: 0 };
        assert_eq!(first_bytes(&mut r).await.unwrap(), [7; 16]);
        assert_eq!(r.left, (4 << 20) - 16);
        let mut short = Trickle { left: 15, piece: 4, waited: false, offered: 0 };
        assert!(first_bytes(&mut short).await.is_err());
    }

    /// One answer, with this status.
    async fn answer_of(status: u16) -> ServiceError {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let _ = s.read(&mut [0; 4096]);
            let _ = write!(s, "HTTP/1.1 {status} No\r\nContent-Length: 0\r\n\r\n");
        });
        reqwest::get(format!("http://127.0.0.1:{port}/attachments/x")).await.unwrap().error_for_status().unwrap_err().into()
    }

    #[tokio::test]
    async fn a_file_thats_gone_is_told_from_one_that_didnt_come() {
        let on = |cdn| AttachmentPointer { cdn_number: Some(cdn), ..Default::default() };
        let gone = |ptr, e| matches!(refused(&ptr, e), BackendError::NotFound(_));
        assert!(gone(on(3), answer_of(404).await) && gone(on(0), answer_of(404).await));
        assert!(gone(on(0), answer_of(403).await) && gone(AttachmentPointer::default(), answer_of(403).await));
        assert!(!gone(on(3), answer_of(403).await), "refused, for now");
        assert!(!gone(on(3), answer_of(500).await) && !gone(on(0), answer_of(429).await));
    }
}
