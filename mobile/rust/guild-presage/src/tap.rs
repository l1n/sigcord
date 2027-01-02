//! What presage's receive stream is doing, read from its log lines (see
//! DESIGN.md, Broken sessions and retry receipts).
//!
//! presage decrypts each envelope inside its message stream and tells us
//! little about it: a retry receipt arrives as `Received::DecryptionError`
//! naming the person but not the receipt; a message we couldn't decrypt, the
//! same, without the device or the time it was sent; and nothing marks when
//! it is in the middle of an envelope's session. Its checkout is read-only,
//! but each of those is in its tracing: libsignal-service's `open_envelope`
//! span (the envelope's time and, unsealed, device), presage's error lines
//! (the receipt itself; why an envelope couldn't be opened) and libsignal's
//! own failure line (the sender's device and ratchet key).
//!
//! So while presage's stream is polled, [`Tap`] is the tracing subscriber:
//! it hands everything on to the app's own unchanged and notes those few
//! lines. It also turns them on when the app's filter wouldn't (a span the
//! app doesn't want gets an id of ours, and nothing is passed on), so this
//! works the same with any log settings.

use std::cell::{Cell, RefCell};
use std::sync::OnceLock;
use tracing::callsite::Identifier;
use tracing::field::{Field, Visit};
use tracing::level_filters::LevelFilter;
use tracing::span::{Attributes, Id, Record};
use tracing::subscriber::{Interest, NoSubscriber, Subscriber};
use tracing::{Dispatch, Event, Level, Metadata};

/// A retry receipt as presage logs it (`DecryptionErrorMessage`'s fields).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RetryRequest {
    /// The ratchet key of the message they couldn't decrypt (serialized,
    /// with its type byte); none for a sender-key message.
    pub ratchet_key: Option<Vec<u8>>,
    /// When the message they couldn't decrypt was sent.
    pub timestamp: Option<u64>,
    /// Which of our account's devices sent it.
    pub device_id: Option<u32>,
}

/// What was noted about one envelope.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Seen {
    /// The envelope's time (its client timestamp).
    pub sent_at: Option<u64>,
    /// The sender's device, when the envelope says (not sealed).
    pub source_device: Option<u32>,
    /// A retry receipt in it.
    pub retry: Option<RetryRequest>,
    /// Why it couldn't be opened (libsignal's error, as presage logs it).
    pub error: Option<String>,
    /// Whose message we couldn't decrypt, as libsignal names them
    /// (service id, device).
    pub failed_from: Option<(String, u32)>,
    /// That message's ratchet key, as `ratchet_key` above.
    pub ratchet_key: Option<Vec<u8>>,
}

impl Seen {
    /// The failed message was a repeat of one already decrypted (the same
    /// envelope delivered twice). Signal's apps drop those quietly.
    pub fn duplicate(&self) -> bool {
        self.error.as_deref().is_some_and(|e| e.contains("old counter"))
    }
}

thread_local! {
    static SEEN: RefCell<Seen> = RefCell::new(Seen::default());
    /// Envelopes being opened: span id and, for our own ids, how many
    /// handles to it are alive.
    static OPEN: RefCell<Vec<Open>> = const { RefCell::new(Vec::new()) };
    /// What the app's subscriber said about the callsite just asked about.
    static INNER_ON: RefCell<Option<(Identifier, bool)>> = const { RefCell::new(None) };
    static NEXT: Cell<u64> = const { Cell::new(1) };
    /// Envelopes presage couldn't open. It yields nothing for most of them
    /// (only a sealed one with a known sender comes back as an error), so
    /// session_lock.rs hands these on by themselves.
    static FAILED: RefCell<Vec<Seen>> = const { RefCell::new(Vec::new()) };
}

/// A span that's open: its id, how many handles on it are ours to count, and
/// whether it's a write or an envelope.
struct Open {
    id: u64,
    handles: usize,
    write: bool,
}

/// The envelopes presage couldn't open since last asked.
pub(crate) fn take_failed() -> Vec<Seen> {
    FAILED.take()
}

/// Our own span ids: the top half all ones, which tracing-subscriber's
/// registry (slab indices) never reaches.
const OURS: u64 = 0xFFFF_FFFF_0000_0000;

fn ours_id(id: &Id) -> bool {
    id.into_u64() & OURS == OURS
}

/// presage's store has a transaction that writes, or is asking for one.
fn write_span(m: &Metadata<'_>) -> bool {
    m.is_span() && m.name() == "write_transaction" && m.target().starts_with("presage_store_sqlite")
}

/// A span we follow until it closes.
fn followed(m: &Metadata<'_>) -> bool {
    envelope_span(m) || write_span(m)
}

fn envelope_span(m: &Metadata<'_>) -> bool {
    m.is_span() && m.name() == "open_envelope" && m.target().starts_with("libsignal_service")
}

fn noted_event(m: &Metadata<'_>) -> bool {
    m.is_event() && *m.level() <= Level::WARN && (m.target().starts_with("presage") || m.target().starts_with("libsignal_protocol"))
}

/// Whether presage is in the middle of opening an envelope (between
/// loading a session and storing it back).
pub(crate) fn in_envelope() -> bool {
    OPEN.with(|o| o.borrow().iter().any(|s| !s.write))
}

/// Whether presage's stream is in the middle of writing to the database,
/// which everyone else who writes then waits for.
pub(crate) fn writing() -> bool {
    OPEN.with(|o| o.borrow().iter().any(|s| s.write))
}

/// What was noted since the last call.
pub(crate) fn take() -> Seen {
    SEEN.with(|s| s.take())
}

/// The tap, in front of whatever subscriber is the default now.
pub(crate) fn dispatch() -> Dispatch {
    let inner = tracing::dispatcher::get_default(Dispatch::clone);
    let max = LevelFilter::current().max(LevelFilter::INFO);
    if inner.is::<NoSubscriber>() {
        static BESIDE: OnceLock<Dispatch> = OnceLock::new();
        BESIDE.get_or_init(|| Dispatch::new(Silent));
    }
    Dispatch::new(Tap { inner, max })
}

/// Wants nothing, and is there so that a tap isn't the only subscriber.
/// While there's just one, tracing asks only the current thread's default
/// about a new span or line: one first met outside the tap (our own write to
/// the database, not the stream's) would be off for good, also inside it.
struct Silent;

impl Subscriber for Silent {
    fn register_callsite(&self, _: &'static Metadata<'static>) -> Interest {
        Interest::never()
    }
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        false
    }
    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(LevelFilter::OFF)
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, _: &Event<'_>) {}
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

pub(crate) struct Tap {
    inner: Dispatch,
    max: LevelFilter,
}

impl Tap {
    fn inner_said(m: &Metadata<'_>) -> Option<bool> {
        INNER_ON.with(|c| c.borrow_mut().take_if(|(cs, _)| *cs == m.callsite()).map(|(_, on)| on))
    }
}

impl Subscriber for Tap {
    fn register_callsite(&self, m: &'static Metadata<'static>) -> Interest {
        let inner = self.inner.register_callsite(m);
        if followed(m) || noted_event(m) {
            Interest::sometimes()
        } else {
            inner
        }
    }

    fn enabled(&self, m: &Metadata<'_>) -> bool {
        let on = self.inner.enabled(m);
        if followed(m) || noted_event(m) {
            INNER_ON.with(|c| *c.borrow_mut() = Some((m.callsite(), on)));
            return true;
        }
        on
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(self.max)
    }

    fn new_span(&self, a: &Attributes<'_>) -> Id {
        let m = a.metadata();
        if !followed(m) {
            return self.inner.new_span(a);
        }
        let write = write_span(m);
        if !write {
            // A new envelope: whatever was noted before belongs to an earlier one.
            let mut v = Notes::default();
            a.record(&mut v);
            let (sent_at, source_device) = v.envelope.as_deref().map(parse_envelope).unwrap_or_default();
            SEEN.with(|s| *s.borrow_mut() = Seen { sent_at, source_device, ..Default::default() });
        }
        let id = if Tap::inner_said(m).unwrap_or(true) {
            self.inner.new_span(a)
        } else {
            let n = NEXT.with(|c| {
                let n = c.get();
                c.set(n.wrapping_add(1) & 0xFFFF_FFFF);
                n
            });
            Id::from_u64(OURS | n.max(1))
        };
        OPEN.with(|o| o.borrow_mut().push(Open { id: id.into_u64(), handles: 1, write }));
        id
    }

    fn record(&self, span: &Id, values: &Record<'_>) {
        if !ours_id(span) {
            self.inner.record(span, values)
        }
    }

    fn record_follows_from(&self, span: &Id, follows: &Id) {
        if !ours_id(span) && !ours_id(follows) {
            self.inner.record_follows_from(span, follows)
        }
    }

    fn event(&self, e: &Event<'_>) {
        let m = e.metadata();
        // libsignal's `log` lines come through tracing-log, asked about
        // under their own target but sent under its fixed callsite.
        let said = Tap::inner_said(m);
        if said.is_some() || noted_event(m) {
            note(e);
        }
        if said.unwrap_or(true) {
            self.inner.event(e)
        }
    }

    fn enter(&self, span: &Id) {
        if !ours_id(span) {
            self.inner.enter(span)
        }
    }

    fn exit(&self, span: &Id) {
        if !ours_id(span) {
            self.inner.exit(span)
        }
    }

    fn clone_span(&self, id: &Id) -> Id {
        if ours_id(id) {
            let raw = id.into_u64();
            OPEN.with(|o| o.borrow_mut().iter_mut().filter(|s| s.id == raw).for_each(|s| s.handles += 1));
            return id.clone();
        }
        self.inner.clone_span(id)
    }

    fn try_close(&self, id: Id) -> bool {
        let raw = id.into_u64();
        let closed = if ours_id(&id) {
            OPEN.with(|o| {
                let mut o = o.borrow_mut();
                match o.iter_mut().find(|s| s.id == raw) {
                    Some(s) => {
                        s.handles = s.handles.saturating_sub(1);
                        s.handles == 0
                    }
                    None => true,
                }
            })
        } else {
            self.inner.try_close(id)
        };
        if closed {
            OPEN.with(|o| o.borrow_mut().retain(|s| s.id != raw));
        }
        closed
    }
}

/// The fields we read: a message, an error, a span's envelope.
#[derive(Default)]
struct Notes {
    message: Option<String>,
    error: Option<String>,
    envelope: Option<String>,
}

impl Visit for Notes {
    fn record_str(&mut self, f: &Field, value: &str) {
        self.put(f, value.to_string());
    }

    fn record_debug(&mut self, f: &Field, value: &dyn std::fmt::Debug) {
        self.put(f, format!("{value:?}"));
    }
}

impl Notes {
    fn put(&mut self, f: &Field, value: String) {
        match f.name() {
            "message" => self.message = Some(value),
            "error" => self.error = Some(value),
            "envelope" => self.envelope = Some(value),
            _ => {}
        }
    }
}

fn note(e: &Event<'_>) {
    let mut v = Notes::default();
    e.record(&mut v);
    let Some(msg) = v.message else { return };
    SEEN.with(|s| {
        let mut s = s.borrow_mut();
        if msg.contains("got error decrypting a message") {
            if let Some(r) = v.error.as_deref().and_then(parse_retry) {
                s.retry = Some(r);
            }
        } else if msg.contains("error opening envelope") {
            if let Some(err) = v.error {
                if s.failed_from.is_none() {
                    s.failed_from = parse_not_found(&err);
                }
                s.error = Some(err);
            }
            FAILED.with(|f| f.borrow_mut().push(s.clone()));
        } else if let Some((who, device, key)) = parse_failure(&msg) {
            s.failed_from = Some((who, device));
            s.ratchet_key = Some(key);
        }
    });
}

/// The number after `key: ` in `s`, if there is one.
fn number_after(s: &str, key: &str) -> Option<u64> {
    let rest = &s[s.find(key)? + key.len()..];
    let rest = rest.strip_prefix("Some(").unwrap_or(rest);
    let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// libsignal-service's `debug_envelope`: "Envelope { source_address: ..,
/// source_device: .., server_guid: .., client_timestamp: .., content: .. }".
fn parse_envelope(s: &str) -> (Option<u64>, Option<u32>) {
    let sealed = s.contains("source_address: None");
    let device = if sealed { None } else { number_after(s, "source_device: ").and_then(|d| u32::try_from(d).ok()).filter(|d| *d > 0) };
    (number_after(s, "client_timestamp: "), device)
}

/// presage's `DecryptionErrorMessage { ratchet_key: Some([5, ..]),
/// timestamp: Some(..), device_id: Some(..) }`.
pub(crate) fn parse_retry(s: &str) -> Option<RetryRequest> {
    if !s.contains("DecryptionErrorMessage") {
        return None;
    }
    let ratchet_key = s.find("ratchet_key: Some([")
        .and_then(|i| {
            let rest = &s[i + "ratchet_key: Some([".len()..];
            let list = &rest[..rest.find(']')?];
            list.split(',').map(|b| b.trim().parse::<u8>().ok()).collect::<Option<Vec<u8>>>()
        })
        .filter(|k| !k.is_empty());
    Some(RetryRequest {
        ratchet_key,
        timestamp: number_after(s, "timestamp: "),
        device_id: number_after(s, "device_id: ").and_then(|d| u32::try_from(d).ok()),
    })
}

/// "<service id>.<device>" at the start of `s`.
fn address(s: &str) -> Option<(String, u32)> {
    let end = s.find(|c: char| c.is_whitespace() || c == ',' || c == ':').unwrap_or(s.len());
    let (who, device) = s[..end].rsplit_once('.')?;
    Some((who.to_string(), device.parse().ok()?))
}

/// libsignal's "session with <who>.<device> not found".
fn parse_not_found(s: &str) -> Option<(String, u32)> {
    address(&s[s.find("session with ")? + "session with ".len()..])
}

/// libsignal's "Message from <who>.<device> failed to decrypt; sender
/// ratchet public key <hex> message counter <n>". The key comes back
/// serialized (its 0x05 type byte first), as a retry receipt carries it.
// Not translated: read in a log line, not said.
fn parse_failure(s: &str) -> Option<(String, u32, Vec<u8>)> {
    const FROM: &str = "Message from ";
    const KEY: &str = "sender ratchet public key ";
    let (who, device) = address(&s[s.find(FROM)? + FROM.len()..])?;
    let rest = &s[s.find(KEY)? + KEY.len()..];
    let hex = &rest[..rest.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(rest.len())];
    let raw = hex::decode(hex).ok().filter(|k| k.len() == 32)?;
    let mut key = vec![0x05];
    key.extend(raw);
    Some((who, device, key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use presage::libsignal_service::protocol::{CiphertextMessageType, DecryptionErrorMessage, KeyPair, Timestamp};
    use prost::Message as _;

    const ADA: &str = "a0000000-0000-4000-8000-000000000001";

    fn with_tap<T>(f: impl FnOnce() -> T) -> T {
        let tap = dispatch();
        tracing::dispatcher::with_default(&tap, f)
    }

    /// presage logs the receipt's proto with `?`: that text reads back to
    /// what the receipt says.
    #[test]
    fn a_retry_receipt_reads_back_from_presages_line() {
        let key = KeyPair::generate(&mut rand::rng()).public_key.serialize().to_vec();
        let dem = presage::proto::DecryptionErrorMessage { ratchet_key: Some(key.clone()), timestamp: Some(1_797_741_213_980), device_id: Some(3) };
        let seen = with_tap(|| {
            tracing::error!(target: "presage::manager::registered", error = ?dem, "got error decrypting a message");
            take()
        });
        assert_eq!(seen.retry, Some(RetryRequest { ratchet_key: Some(key), timestamp: Some(1_797_741_213_980), device_id: Some(3) }));
        // A sender-key one has no ratchet key.
        let dem = presage::proto::DecryptionErrorMessage { ratchet_key: None, timestamp: Some(5), device_id: Some(4) };
        assert_eq!(parse_retry(&format!("{dem:?}")), Some(RetryRequest { ratchet_key: None, timestamp: Some(5), device_id: Some(4) }));
        // libsignal's own encoding of one agrees.
        let bytes = DecryptionErrorMessage::for_original(&[], CiphertextMessageType::SenderKey, Timestamp::from_epoch_millis(5), 4).unwrap();
        let back = presage::proto::DecryptionErrorMessage::decode(bytes.serialized()).unwrap();
        assert_eq!(back, dem);
    }

    /// The envelope span marks an envelope being opened, with the app's
    /// logging on or off, and carries its time and (unsealed) device.
    #[test]
    fn the_envelope_span_is_seen_whatever_the_app_logs() {
        for app_logs in [false, true] {
            let run = || {
                with_tap(|| {
                    assert!(!in_envelope());
                    let span = tracing::info_span!(target: "libsignal_service::cipher", "open_envelope",
                        envelope = "Envelope { source_address: None, source_device: 0, server_guid: None, client_timestamp: 1797743464865, content: 120 bytes, }");
                    let copy = span.clone();
                    assert!(in_envelope());
                    drop(span);
                    assert!(in_envelope(), "a handle is still alive");
                    drop(copy);
                    assert!(!in_envelope());
                    take()
                })
            };
            let seen = if app_logs { tracing::subscriber::with_default(tracing_subscriber::registry(), run) } else { run() };
            assert_eq!((seen.sent_at, seen.source_device), (Some(1_797_743_464_865), None), "app logs: {app_logs}");
        }
        let unsealed = format!("Envelope {{ source_address: Some(Aci({ADA})), source_device: 2, server_guid: None, client_timestamp: 7, content: 1 bytes, }}");
        assert_eq!(parse_envelope(&unsealed), (Some(7), Some(2)));
    }

    /// What we couldn't decrypt: libsignal's failure line names the device
    /// and ratchet key; presage's line the error.
    #[test]
    fn a_failure_names_the_device_and_key() {
        let key = KeyPair::generate(&mut rand::rng()).public_key;
        let line = format!(
            "Message from {ADA}.2 failed to decrypt; sender ratchet public key {} message counter 4\nCandidate session 0 failed with 'invalid Whisper message: MAC verification failed', had 1 receiver chains",
            hex::encode(key.public_key_bytes())
        );
        let seen = with_tap(|| {
            tracing::error!(target: "libsignal_protocol::session_management", "{line}");
            tracing::error!(target: "presage::manager::registered", error = "Sealed sender decryption error: error: invalid Whisper message: decryption failed, usmc: true", "error opening envelope, message will be skipped!");
            take()
        });
        assert_eq!(seen.failed_from, Some((ADA.to_string(), 2)));
        assert_eq!(seen.ratchet_key, Some(key.serialize().to_vec()));
        assert!(seen.error.unwrap().contains("decryption failed"));

        let gone = format!("Sealed sender decryption error: error: session with {ADA}.2 not found: decrypt, usmc: true");
        assert_eq!(parse_not_found(&gone), Some((ADA.to_string(), 2)));
        let dup = Seen { error: Some("Protocol error: message with old counter 11 / 10".into()), ..Default::default() };
        assert!(dup.duplicate());
    }

    /// libsignal's own line, through `log` and tracing-log as in the apps:
    /// a message whose MAC doesn't check names its device and ratchet key.
    #[tokio::test]
    async fn libsignals_failure_line_is_read() {
        use crate::sim::Device;
        use presage::libsignal_service::protocol::{CiphertextMessage, SignalMessage};
        use tracing_subscriber::util::SubscriberInitExt as _;
        // spam_token.rs's tests may have set it up first.
        let _ = tracing_subscriber::registry().try_init();
        let (us, friend) = (Device::new(ADA, 3), Device::new("a0000000-0000-4000-8000-0000000000b2", 1));
        us.start_session(&friend).await;
        let hi = us.encrypt(&friend.addr, b"hi").await.unwrap();
        friend.decrypt(&us.addr, &hi).await.unwrap();
        let CiphertextMessage::SignalMessage(m) = friend.encrypt(&us.addr, b"hello").await.unwrap() else { panic!("not a whisper message") };
        let mut bytes = m.serialized().to_vec();
        *bytes.last_mut().unwrap() ^= 1;
        let broken = CiphertextMessage::SignalMessage(SignalMessage::try_from(&bytes[..]).unwrap());
        let _tap = tracing::dispatcher::set_default(&dispatch());
        assert!(us.decrypt(&friend.addr, &broken).await.is_err());
        let seen = take();
        assert_eq!(seen.failed_from, Some((friend.addr.name().to_string(), 1)));
        assert_eq!(seen.ratchet_key, Some(m.sender_ratchet_key().serialize().to_vec()));
    }

    /// The store's own transactions, by the name it gives them.
    #[tokio::test]
    async fn a_write_is_seen_until_its_over() {
        use std::future::Future as _;
        use presage::store::ContentsStore as _;
        let dir = std::env::temp_dir().join(format!("sg-tap-write-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let url = format!("sqlite://{}", dir.join("store.db").display());
        let mut store = presage_store_sqlite::SqliteStore::open(&url, presage_store_sqlite::OnNewIdentity::Trust).await.unwrap();
        let tap = dispatch();
        let mut seen = false;
        {
            let mut write = std::pin::pin!(store.clear_profiles());
            std::future::poll_fn(|cx| {
                let r = tracing::dispatcher::with_default(&tap, || write.as_mut().poll(cx));
                assert!(!in_envelope());
                seen |= r.is_pending() && writing();
                r
            })
            .await
            .unwrap();
        }
        assert!(seen && !writing());
        presage::store::Store::close(&store).await.unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Everything else goes to the app's subscriber as before.
    #[test]
    fn other_lines_pass_through() {
        use std::sync::{Arc, Mutex};
        use tracing_subscriber::layer::SubscriberExt as _;
        #[derive(Clone, Default)]
        struct Lines(Arc<Mutex<Vec<String>>>);
        impl<S: Subscriber> tracing_subscriber::Layer<S> for Lines {
            fn on_event(&self, e: &Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
                let mut v = Notes::default();
                e.record(&mut v);
                self.0.lock().unwrap().push(v.message.unwrap_or_default());
            }
        }
        let lines = Lines::default();
        let app = tracing_subscriber::registry().with(lines.clone()).with(tracing_subscriber::filter::LevelFilter::INFO);
        tracing::subscriber::with_default(app, || {
            with_tap(|| {
                tracing::info!("hello");
                tracing::debug!("not wanted by the app");
                let _s = tracing::info_span!("work").entered();
                tracing::error!(target: "presage::manager::registered", error = "x", "error opening envelope, message will be skipped!");
            })
        });
        assert_eq!(*lines.0.lock().unwrap(), vec!["hello".to_string(), "error opening envelope, message will be skipped!".to_string()]);
    }
}
