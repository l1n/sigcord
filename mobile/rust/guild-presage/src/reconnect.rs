//! Getting back to Signal after the connection drops (see DESIGN.md,
//! Staying connected).
//!
//! Waits double from 1 s to 60 s. After two attempts in a row that don't get
//! through, each next one starts from scratch, as a new process would:
//! presage's state is loaded again from the store, so its HTTP clients (their
//! pooled connections, TLS sessions and the system's proxy settings, read
//! once) and sockets are all new. A wait ends early, and the next attempt
//! starts from scratch, when the device wakes from sleep or the network it
//! would use changes, or core asks to catch up (`Backend::catch_up`): that
//! ends a connection that's up too.

use crate::Mgr;
use presage::libsignal_service::push_service::ServiceError;
use std::error::Error;
use std::fmt;
use std::net::{IpAddr, UdpSocket};
use std::time::{Duration, Instant, SystemTime};
use tokio::sync::Notify;

const FIRST: Duration = Duration::from_secs(1);
const MOST: Duration = Duration::from_secs(60);
/// Attempts in a row that fail before the next starts from scratch.
const FRESH_AFTER: u32 = 2;
/// How often a wait looks for a wake or a new network.
const LOOK: Duration = Duration::from_secs(1);
/// The wall clock gaining this much on the monotonic one, which stops while
/// the device sleeps, means it slept.
const SLEPT: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub(crate) struct Retry {
    wait: Duration,
    failed: u32,
}

impl Default for Retry {
    fn default() -> Self {
        Retry { wait: FIRST, failed: 0 }
    }
}

impl Retry {
    /// Signal's queue drained: connected.
    pub(crate) fn through(&mut self) {
        *self = Retry::default();
    }

    /// An attempt that never got through: no connection, or one that
    /// closed before the queue drained.
    pub(crate) fn failed(&mut self) {
        self.failed += 1;
    }

    /// Whether the next attempt should start from scratch.
    pub(crate) fn from_scratch(&self) -> bool {
        self.failed >= FRESH_AFTER
    }

    fn next_wait(&mut self) -> Duration {
        let wait = self.wait;
        self.wait = (self.wait * 2).min(MOST);
        wait
    }

    /// Wait before the next attempt. A wake, a new network or being `asked`
    /// ends it at once (and is returned): waits start from 1 s again.
    pub(crate) async fn pause(&mut self, watch: &mut Watch, asked: &Notify) -> Option<Change> {
        let end = tokio::time::Instant::now() + self.next_wait();
        loop {
            let now = tokio::time::Instant::now();
            if now >= end {
                return None;
            }
            let change = tokio::select! {
                _ = asked.notified() => Some(Change::Asked),
                _ = tokio::time::sleep(LOOK.min(end - now)) => watch.look(),
            };
            if let Some(change) = change {
                self.wait = FIRST;
                return Some(change);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Change {
    Woke,
    Network,
    Asked,
}

// Not translated: for the log.
impl fmt::Display for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Change::Woke => "woke from sleep",
            Change::Network => "the network changed",
            Change::Asked => "asked to catch up",
        })
    }
}

/// The addresses this device would send from to reach the internet, IPv4
/// and IPv6. A new network (or none) changes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Route {
    v4: Option<IpAddr>,
    v6: Option<IpAddr>,
}

impl Route {
    /// Connecting a UDP socket only looks the route up: nothing is sent, and
    /// the addresses are documentation ones (RFC 5737, RFC 3849).
    fn now() -> Route {
        fn via(bind: &str, to: &str) -> Option<IpAddr> {
            let s = UdpSocket::bind(bind).ok()?;
            s.connect(to).ok()?;
            s.local_addr().ok().map(|a| a.ip())
        }
        Route { v4: via("0.0.0.0:0", "192.0.2.1:443"), v6: via("[::]:0", "[2001:db8::1]:443") }
    }
}

pub(crate) struct Watch {
    route: Route,
    wall: SystemTime,
    mono: Instant,
}

impl Watch {
    pub(crate) fn new() -> Watch {
        Watch { route: Route::now(), wall: SystemTime::now(), mono: Instant::now() }
    }

    /// A wake or a new network since the last look.
    fn look(&mut self) -> Option<Change> {
        self.saw(Route::now(), SystemTime::now(), Instant::now())
    }

    fn saw(&mut self, route: Route, wall: SystemTime, mono: Instant) -> Option<Change> {
        let walked = wall.duration_since(self.wall).unwrap_or_default();
        let ticked = mono.saturating_duration_since(self.mono);
        let before = std::mem::replace(self, Watch { route, wall, mono });
        if walked > ticked + SLEPT {
            Some(Change::Woke)
        } else if route != before.route {
            Some(Change::Network)
        } else {
            None
        }
    }
}

/// This account as a new process would see it: presage's state loaded again
/// from the store, with new clients, sockets and caches.
pub(crate) async fn from_scratch(m: &Mgr) -> Option<Mgr> {
    match presage::Manager::load_registered(m.store().clone()).await {
        Ok(fresh) => Some(fresh),
        Err(e) => {
            tracing::warn!("could not start the connection to Signal over: {}", chain(&e));
            None
        }
    }
}

/// An error and every cause under it, on one line ("reqwest error" alone
/// says nothing). libsignal-service keeps a websocket's error in a variant
/// that doesn't name it as its source, so that one is followed by hand.
/// URLs are cut to their host.
pub(crate) fn chain(e: &(dyn Error + 'static)) -> String {
    let mut out = String::new();
    let mut next = Some(e);
    while let Some(e) = next {
        let text = without_urls(&e.to_string());
        // An outer error often quotes the inner one already.
        if !out.contains(&text) {
            if !out.is_empty() {
                out.push_str(": ");
            }
            out.push_str(&text);
        }
        next = match e.downcast_ref::<ServiceError>() {
            Some(ServiceError::WsError(inner)) => Some(&**inner as &(dyn Error + 'static)),
            _ => e.source(),
        };
    }
    out
}

/// reqwest's "… for url (https://host/path)" as "… to host": an
/// attachment's path names it.
// Not translated: for the log.
fn without_urls(text: &str) -> String {
    const MARK: &str = "for url (";
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find(MARK) {
        out.push_str(&rest[..i]);
        let after = &rest[i + MARK.len()..];
        let end = after.find(')').unwrap_or(after.len());
        let host = url::Url::parse(&after[..end]).ok().and_then(|u| u.host_str().map(str::to_owned));
        out.push_str("to ");
        out.push_str(host.as_deref().unwrap_or("a server"));
        rest = after.get(end + 1..).unwrap_or("");
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_double_to_a_minute_and_start_over_once_through() {
        let mut r = Retry::default();
        let waits: Vec<u64> = (0..8).map(|_| r.next_wait().as_secs()).collect();
        assert_eq!(waits, [1, 2, 4, 8, 16, 32, 60, 60]);
        r.through();
        assert_eq!(r.next_wait(), FIRST);
    }

    /// A drop after the queue drained is tried again as it was; two
    /// attempts in a row that don't get through make the next start from
    /// scratch, and so every one after, until one gets through.
    #[test]
    fn after_two_failures_each_attempt_starts_from_scratch() {
        let mut r = Retry::default();
        assert!(!r.from_scratch());
        r.failed();
        assert!(!r.from_scratch(), "one failure is often the drop itself");
        r.failed();
        assert!(r.from_scratch());
        r.failed();
        assert!(r.from_scratch());
        r.through();
        assert!(!r.from_scratch());
    }

    /// A stand-in for presage's per-account state: a client whose pooled
    /// connection the server broke. It refuses from then on (the state
    /// that went bad, kept across retries); a new one connects.
    struct Client {
        broken: bool,
    }

    impl Client {
        fn connect(&mut self, server_up: bool) -> Result<(), &'static str> {
            match (server_up, self.broken) {
                (false, _) => {
                    self.broken = true;
                    Err("connection reset")
                }
                (true, true) => Err("reqwest error"),
                (true, false) => Ok(()),
            }
        }
    }

    /// The receive loop's use of `Retry`, with a server that is down for
    /// the first two attempts. Returns the attempt that got through.
    fn reconnect(start_over: bool) -> Option<u32> {
        let (mut client, mut r) = (Client { broken: false }, Retry::default());
        for attempt in 1..=10 {
            if start_over && r.from_scratch() {
                client = Client { broken: false };
            }
            match client.connect(attempt > 2) {
                Ok(()) => {
                    r.through();
                    return Some(attempt);
                }
                Err(_) => r.failed(),
            }
        }
        None
    }

    #[test]
    fn state_that_went_bad_is_not_kept_past_two_failures() {
        assert_eq!(reconnect(false), None, "reusing the client never gets through");
        assert_eq!(reconnect(true), Some(3));
    }

    #[test]
    fn a_wake_or_a_new_network_is_seen() {
        let (wall, mono) = (SystemTime::now(), Instant::now());
        let home = Route { v4: Some([192, 168, 1, 20].into()), v6: None };
        let mut w = Watch { route: home, wall, mono };
        let s = |n| Duration::from_secs(n);
        assert_eq!(w.saw(home, wall + s(1), mono + s(1)), None);
        assert_eq!(w.saw(home, wall + s(3), mono + s(2)), None, "clocks drift a little");
        assert_eq!(w.saw(home, wall + s(600), mono + s(3)), Some(Change::Woke), "ten minutes asleep");
        let cafe = Route { v4: Some([10, 0, 0, 7].into()), v6: None };
        assert_eq!(w.saw(cafe, wall + s(601), mono + s(4)), Some(Change::Network));
        assert_eq!(w.saw(cafe, wall + s(602), mono + s(5)), None);
        let offline = Route { v4: None, v6: None };
        assert_eq!(w.saw(offline, wall + s(603), mono + s(6)), Some(Change::Network));
        // Looking for real works anywhere, online or not.
        let _ = Watch::new().look();
    }

    /// The receive loop's error, down to the socket's. (reqwest's own error
    /// can't be made outside reqwest; tungstenite's sits in the same place.)
    #[test]
    fn a_websockets_error_is_spelled_out_to_its_cause() {
        let timed_out = std::io::Error::new(std::io::ErrorKind::TimedOut, "operation timed out");
        let ws = ServiceError::WsError(Box::new(tungstenite::Error::Io(timed_out).into()));
        let e: presage::Error<std::io::Error> = presage::Error::ServiceError(ws);
        assert_eq!(e.to_string(), "libsignal-service error: Websocket error: tungstenite error", "what the log said");
        let text = chain(&e);
        assert_eq!(text, "libsignal-service error: Websocket error: tungstenite error: IO error: operation timed out");
    }

    #[test]
    fn urls_are_cut_to_their_host() {
        assert_eq!(
            without_urls("error sending request for url (https://cdn3.signal.org/attachments/abc123)"),
            "error sending request to cdn3.signal.org"
        );
        assert_eq!(without_urls("no url here"), "no url here");
    }
}
