//! The one client `http_get`'s requests go through (GIPHY, the friend map's
//! tiles, the weather). Each used to make its own: a map's thirty tiles were
//! thirty clients, each with the system's certificates to read, and thirty
//! handshakes with one server.

use crate::{other, redirect_ok};
use guild_core::backend::BResult;
use std::sync::Mutex;
use std::time::Duration;

static CLIENT: Mutex<Option<reqwest::Client>> = Mutex::new(None);

/// How long a connection nobody uses is kept: a map being moved about, not
/// one that's put away, which would go on waking the radio.
const IDLE: Duration = Duration::from_secs(20);

pub(crate) fn client() -> BResult<reqwest::Client> {
    let mut kept = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = &*kept {
        return Ok(c.clone());
    }
    let made = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .pool_idle_timeout(IDLE)
        // A generic one: nothing that tells who, or which app, is asking.
        .user_agent("Mozilla/5.0")
        .redirect(reqwest::redirect::Policy::custom(|a| if a.previous().len() < 5 && redirect_ok(a.url()) { a.follow() } else { a.stop() }))
        .build()
        .map_err(other)?;
    *kept = Some(made.clone());
    Ok(made)
}

/// A request failed on its way. The network may have changed under the
/// connections (Wi-Fi to cellular), and each request on a dead one waits out
/// its 15 s: the next starts anew.
pub(crate) fn failed() {
    *CLIENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[cfg(test)]
mod tests {
    use crate::http_get;
    use std::io::{BufRead, BufReader, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// A server that keeps its connections, but hangs up on `/gone`. Its
    /// address, and how many connections it has had.
    fn serve() -> (String, Arc<AtomicUsize>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (base, had) = (format!("http://{}", listener.local_addr().unwrap()), Arc::new(AtomicUsize::new(0)));
        let count = had.clone();
        std::thread::spawn(move || {
            for s in listener.incoming() {
                let Ok(s) = s else { continue };
                count.fetch_add(1, Ordering::SeqCst);
                std::thread::spawn(move || {
                    let (mut lines, mut s) = (BufReader::new(s.try_clone().unwrap()), s);
                    loop {
                        let mut first = String::new();
                        if lines.read_line(&mut first).unwrap_or(0) == 0 || first.starts_with("GET /gone ") {
                            let _ = s.shutdown(std::net::Shutdown::Both);
                            return;
                        }
                        let mut line = String::new();
                        while lines.read_line(&mut line).unwrap_or(0) > 2 {
                            line.clear();
                        }
                        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello");
                    }
                });
            }
        });
        (base, had)
    }

    /// Tile after tile over one connection; after a failure, over a new one.
    #[tokio::test]
    async fn requests_share_a_client() {
        let (base, had) = serve();
        for n in 0..5 {
            assert_eq!(http_get(&format!("{base}/tile/{n}"), 100).await.unwrap(), b"hello");
        }
        assert_eq!(had.load(Ordering::SeqCst), 1, "connections");
        http_get(&format!("{base}/gone"), 100).await.unwrap_err();
        let before = had.load(Ordering::SeqCst);
        for n in 0..5 {
            assert_eq!(http_get(&format!("{base}/tile/{n}"), 100).await.unwrap(), b"hello");
        }
        assert_eq!(had.load(Ordering::SeqCst), before + 1);
    }
}
