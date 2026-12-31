//! A code to scan that doesn't seem to run out (docs/design/linking.md, A
//! code lives 90 seconds). Signal's server closes a code's connection 90 s
//! after it opened, scanned or not, and nothing makes it longer; but an
//! account's codes don't exclude each other. So, as Signal's iPhone app
//! does, a new one is shown well before the last one dies, and the last one
//! is still listened to: a photo of the screen always has a minute left.

use super::Trouble;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::Duration;
use tokio::sync::Notify;

/// How long Signal keeps a code (its server's ProvisioningConnectListener).
pub const LIFETIME: Duration = Duration::from_secs(90);
/// A new one is shown this long after the last.
pub const RENEW: Duration = Duration::from_secs(30);
/// Codes shown before giving up: about an hour's worth.
const CODES: u32 = 120;
/// Tries in a row to get a code at all, before giving up: about as long.
const TRIES: u32 = 240;
/// Signal answers with a code within a second or two.
const OPENING: Duration = Duration::from_secs(20);
/// A connection that ended sooner than this never worked.
const STEADY: Duration = Duration::from_secs(10);
/// Asked for a new one, a code this young is new.
const YOUNG: u64 = 5_000;

/// A code on the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    pub url: String,
    /// When it stops working (Unix ms).
    pub until: u64,
}

/// What there is to show while nobody has scanned anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Waiting {
    /// This one, from now on. The ones before it work until their own end.
    Code(Code),
    /// No code that works: Signal can't be reached. It's tried again.
    Offline,
}

/// Asks for a brand new code at once: to send it somewhere, or after the
/// device slept. It's shown like any other; a code only just shown is shown
/// again instead. While offline, tries again now.
#[derive(Clone, Default)]
pub struct Fresh(Arc<Notify>);

impl Fresh {
    pub fn ask(&self) {
        self.0.notify_one();
    }
}

/// Where a waiter puts its code.
pub type OnUrl = Box<dyn FnOnce(String) + Send>;

struct Wait<F> {
    waiting: Pin<Box<F>>,
    url: Arc<Mutex<Option<String>>>,
    opened: u64,
    /// Shown, and until when it works.
    code: Option<Code>,
}

/// What the phone sent for whichever code it scans. `open` gets a code from
/// Signal, puts it in the box it's given and waits for the phone; `say` is
/// told what to show. Dropping this closes every code.
pub async fn scanned<T, E, F>(fresh: &Fresh, say: impl Fn(Waiting), open: impl FnMut(OnUrl) -> F) -> Result<T, Trouble>
where
    E: std::fmt::Display,
    F: Future<Output = Result<T, E>>,
{
    by_clock(crate::now_ms, fresh, say, open).await
}

/// By the clock on the wall, not by timers alone: those stop while a
/// computer sleeps, and Signal's 90 seconds don't.
async fn by_clock<T, E, F>(now: impl Fn() -> u64, fresh: &Fresh, say: impl Fn(Waiting), mut open: impl FnMut(OnUrl) -> F) -> Result<T, Trouble>
where
    E: std::fmt::Display,
    F: Future<Output = Result<T, E>>,
{
    let ms = |d: Duration| d.as_millis() as u64;
    let mut waits: Vec<Wait<F>> = vec![];
    // Codes shown, and tries in a row that gave none worth showing.
    let (mut shown, mut failed) = (0, 0);
    // When to get the next one; never, while one is on its way.
    let mut open_at = now();
    let mut offline = false;
    loop {
        if shown >= CODES {
            // Nothing new, though the last ones may still be scanned.
            if waits.is_empty() {
                return Err(Trouble::RanOut);
            }
        } else if now() >= open_at {
            let url = Arc::new(Mutex::new(None));
            let put = url.clone();
            let waiting = Box::pin(open(Box::new(move |u| *put.lock().unwrap() = Some(u))));
            waits.push(Wait { waiting, url, opened: now(), code: None });
            open_at = u64::MAX;
        }
        // Until there's something to do, but with a look now and then, for a
        // clock that jumped.
        let late_at = waits.iter().filter(|w| w.code.is_none()).map(|w| w.opened + ms(OPENING));
        let nap = late_at.chain([open_at]).min().unwrap_or(open_at).saturating_sub(now()).clamp(1, 5_000);
        let ended = tokio::select! {
            ended = changed(&mut waits) => ended,
            _ = fresh.0.notified() => {
                let last = waits.iter().filter_map(|w| w.code.as_ref()).max_by_key(|c| c.until);
                match last {
                    Some(c) if now() + ms(LIFETIME) < c.until + YOUNG => say(Waiting::Code(c.clone())),
                    // One on its way is as new as they come.
                    _ if waits.iter().any(|w| w.code.is_none()) => {}
                    _ => (shown, open_at) = (0, now()),
                }
                continue;
            }
            _ = tokio::time::sleep(Duration::from_millis(nap)) => None,
        };
        for w in waits.iter_mut().filter(|w| w.code.is_none()) {
            if let Some(url) = w.url.lock().unwrap().take() {
                let code = Code { url, until: w.opened + ms(LIFETIME) };
                w.code = Some(code.clone());
                (shown, offline) = (shown + 1, false);
                open_at = now() + ms(RENEW);
                say(Waiting::Code(code));
            }
        }
        let mut lost = false;
        match ended {
            Some((_, Ok(t))) => return Ok(t),
            Some((i, Err(e))) => {
                let w = waits.remove(i);
                let lived = now().saturating_sub(w.opened);
                match w.code {
                    Some(c) if lived >= ms(STEADY) => {
                        tracing::info!("a link code ended after {} s: {e}", lived / 1000);
                        // The one on the screen? Then another, now.
                        if !waits.iter().any(|o| o.code.as_ref().is_none_or(|o| o.until > c.until)) {
                            open_at = now();
                        }
                    }
                    _ => {
                        tracing::warn!("no link code from Signal: {e}");
                        lost = true;
                    }
                }
            }
            None => {
                if let Some(i) = waits.iter().position(|w| w.code.is_none() && now() >= w.opened + ms(OPENING)) {
                    tracing::warn!("no link code from Signal in {OPENING:?}");
                    waits.remove(i);
                    lost = true;
                }
            }
        }
        if lost {
            failed += 1;
            if failed >= TRIES {
                return Err(Trouble::Offline);
            }
            open_at = now() + (500 << failed.min(5)).min(15_000);
        } else if waits.iter().any(|w| w.code.is_some() && now() >= w.opened + ms(STEADY)) {
            failed = 0;
        }
        // Said once, and not while an earlier code still works.
        if failed > 0 && !offline && !waits.iter().any(|w| w.code.as_ref().is_some_and(|c| c.until > now())) {
            offline = true;
            say(Waiting::Offline);
        }
    }
}

/// The next waiter that ended, or none when one has a code to show.
async fn changed<T, E, F: Future<Output = Result<T, E>>>(waits: &mut [Wait<F>]) -> Option<(usize, Result<T, E>)> {
    std::future::poll_fn(|cx| {
        for (i, w) in waits.iter_mut().enumerate() {
            if let Poll::Ready(r) = w.waiting.as_mut().poll(cx) {
                return Poll::Ready(Some((i, r)));
            }
            if w.code.is_none() && w.url.lock().unwrap().is_some() {
                return Poll::Ready(None);
            }
        }
        Poll::Pending
    })
    .await
}

#[cfg(test)]
mod tests;
