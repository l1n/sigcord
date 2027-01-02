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

use crate::Mgr;
use anyhow::{anyhow, ensure, Context as _};
use futures::{AsyncRead, AsyncReadExt as _};
use presage::libsignal_service::attachment_cipher::decrypt_in_place;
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
/// and decrypted off the presage thread.
// Not translated: a broken file's details, as they come.
pub(crate) async fn attachment(m: &Mgr, ptr: &AttachmentPointer) -> anyhow::Result<Vec<u8>> {
    let digest = ptr.digest.clone().context("the attachment has no digest")?;
    let key: [u8; 64] = ptr.key().try_into().map_err(|_| anyhow!("a damaged attachment key"))?;
    let mut push = file_servers(m);
    let dl = push.get_attachment(ptr).await?;
    let expect = dl.content_length.or(ptr.size.map(u64::from)).unwrap_or(0) as usize;
    let data = read_all(dl.stream, expect).await?;
    let size = ptr.size;
    tokio::task::spawn_blocking(move || open(data, key, &digest, size)).await?
}

/// Check the download against its digest, decrypt it and drop the padding.
// Not translated: a broken file's details, as they come.
fn open(mut data: Vec<u8>, key: [u8; 64], digest: &[u8], size: Option<u32>) -> anyhow::Result<Vec<u8>> {
    ensure!(Sha256::digest(&data).as_slice() == digest, "attachment sha256 checksum did not match");
    decrypt_in_place(key, &mut data)?;
    if let Some(len) = size.map(|s| s as usize) {
        data.truncate(len);
    }
    Ok(data)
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
            let opened = open(sealed.bytes, p.key().try_into().unwrap(), p.digest(), p.size).unwrap();
            assert!(opened == file, "{len}");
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
        let mut sealed = plain.clone();
        sealed.extend_from_slice(&[0; 15]); // Signal's padding
        encrypt_in_place([9; 16], key, &mut sealed);
        let digest = Sha256::digest(&sealed).to_vec();
        assert_eq!(open(sealed.clone(), key, &digest, Some(plain.len() as u32)).unwrap(), plain);
        assert!(open(sealed.clone(), key, &[0; 32], Some(plain.len() as u32)).is_err(), "a wrong digest");
        let mut bent = sealed;
        bent[20] ^= 1;
        let digest = Sha256::digest(&bent).to_vec();
        assert!(open(bent, key, &digest, None).is_err(), "a wrong MAC");
    }
}
