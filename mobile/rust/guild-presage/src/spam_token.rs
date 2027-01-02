//! Signal's reporting tokens (see DESIGN.md, Reporting).
//!
//! Signal's server puts a `report_spam_token` on some envelopes (1:1 sends,
//! sealed or not, when its spam checker gives one; never group sends).
//! Signal-Android keeps the latest one per sender (`MessageDecryptor`,
//! after the envelope is opened, under the sender it opened to) and sends
//! it with a spam report. presage
//! decodes and opens envelopes itself and drops the field: no envelope ever
//! reaches us, and no log line of libsignal-service's carries the token.
//!
//! One line does carry the whole envelope: tungstenite, which reads
//! libsignal-service's websocket, logs every frame it receives (`log` at
//! TRACE, "received frame") with its payload in hex. That websocket's task
//! runs on the presage thread (a current-thread runtime), so [`watch`]
//! makes [`Frames`] that thread's default subscriber, as tap.rs's `Tap` is
//! while presage's stream is polled: it hands everything on to the app's
//! subscriber unchanged, and reads those lines itself, whatever the app
//! logs. A frame that is a whole envelope request with a token leaves
//! (server GUID, token) waiting; when presage then yields that envelope's
//! message, [`opened`] keeps the token under its sender, in a small file
//! beside presage's database.
//!
//! What it costs: the `log` crate's level goes to TRACE, so every `log`
//! call in the app now asks the app's subscriber (which still drops it),
//! and tungstenite spells out each frame it receives in hex. A line about a
//! frame we send is dropped at its first words, before its payload is
//! spelled out. Nothing read here is logged.

use base64::Engine as _;
use guild_core::at_rest::Vault;
use presage::libsignal_service::prelude::Uuid;
use presage::libsignal_service::proto::{web_socket_message, Envelope, WebSocketMessage};
use prost::Message as _;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::fmt::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tracing::callsite::Identifier;
use tracing::field::{Field, Visit};
use tracing::level_filters::LevelFilter;
use tracing::span::{Attributes, Id, Record};
use tracing::subscriber::{Interest, Subscriber};
use tracing::{Dispatch, Event, Level, Metadata};

/// Where tungstenite logs the frames it reads (its `log` target).
const TARGET: &str = "tungstenite::protocol::frame";
/// A crate anywhere in the app can have `log` leave its TRACE calls out of
/// release builds (RingRTC did: third_party/ringrtc/SIGCORD-PATCH.md), and
/// every spam report would go without its token, unnoticed. Such a build
/// stops here instead.
const _: () = assert!(log::STATIC_MAX_LEVEL as usize == log::LevelFilter::Trace as usize, "log's TRACE lines are compiled out of this build, so no reporting token would be read");
/// How a received frame's line starts ("writing frame " for ours).
// Not translated: read in a log line, not said.
const RECEIVED: &str = "received frame ";
/// No longer line is read: Signal's server sends nothing near this big
/// (an envelope is 256 KB at most), and a frame this size isn't one.
const MAX_LINE: usize = 2 << 20;
/// Envelopes with a token not yet opened. The server sends at most 256
/// envelopes before we answer them.
const MAX_WAITING: usize = 512;
/// Senders whose latest token is kept; the oldest go first.
const MAX_SENDERS: usize = 500;

/// (server GUID, token) for envelopes read but not yet opened.
static WAITING: Mutex<VecDeque<(Uuid, Vec<u8>)>> = Mutex::new(VecDeque::new());

thread_local! {
    /// The frame line just asked about: its callsite, and whether the app's
    /// subscriber wanted it.
    static ASKED: RefCell<Option<(Identifier, bool)>> = const { RefCell::new(None) };
    /// One presage thread per linked account, so this is that account's.
    static TOKENS: RefCell<Tokens> = RefCell::new(Tokens::default());
}

/// From now on, read this thread's websocket frames for tokens. Keep the
/// guard for as long as the thread runs.
pub(crate) fn watch() -> tracing::dispatcher::DefaultGuard {
    let_frames_through();
    tracing::dispatcher::set_default(&dispatch())
}

/// tungstenite's frame lines are TRACE: let `log` pass them on (the app's
/// subscriber still filters them out). Again when the backend opens, in
/// case the app set its logging up (which lowers it) since.
fn let_frames_through() {
    log::set_max_level(log::LevelFilter::Trace);
}

/// [`Frames`], in front of whatever subscriber is the default now.
fn dispatch() -> Dispatch {
    Dispatch::new(Frames { inner: tracing::dispatcher::get_default(Dispatch::clone) })
}

pub(crate) struct Frames {
    inner: Dispatch,
}

fn frame_line(m: &Metadata<'_>) -> bool {
    m.is_event() && *m.level() == Level::TRACE && m.target() == TARGET
}

impl Subscriber for Frames {
    fn register_callsite(&self, m: &'static Metadata<'static>) -> Interest {
        self.inner.register_callsite(m)
    }

    fn enabled(&self, m: &Metadata<'_>) -> bool {
        let on = self.inner.enabled(m);
        // A `log` record is asked about under its own target, then sent
        // under tracing-log's fixed callsite for its level.
        if frame_line(m) {
            ASKED.with(|a| *a.borrow_mut() = Some((m.callsite(), on)));
            return true;
        }
        on
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(LevelFilter::TRACE)
    }

    fn new_span(&self, a: &Attributes<'_>) -> Id {
        self.inner.new_span(a)
    }

    fn record(&self, span: &Id, values: &Record<'_>) {
        self.inner.record(span, values)
    }

    fn record_follows_from(&self, span: &Id, follows: &Id) {
        self.inner.record_follows_from(span, follows)
    }

    fn event(&self, e: &Event<'_>) {
        let asked = ASKED.with(|a| a.borrow_mut().take_if(|(cs, _)| *cs == e.metadata().callsite()).map(|(_, on)| on));
        if asked.is_some() {
            note(e);
        }
        if asked.unwrap_or(true) {
            self.inner.event(e)
        }
    }

    fn enter(&self, span: &Id) {
        self.inner.enter(span)
    }

    fn exit(&self, span: &Id) {
        self.inner.exit(span)
    }

    fn clone_span(&self, id: &Id) -> Id {
        self.inner.clone_span(id)
    }

    fn try_close(&self, id: Id) -> bool {
        self.inner.try_close(id)
    }

    fn current_span(&self) -> tracing_core::span::Current {
        self.inner.current_span()
    }
}

/// A `log` record's text and target, as tracing-log hands them on.
#[derive(Default)]
struct Line {
    text: Option<String>,
    target: Option<String>,
}

impl Visit for Line {
    fn record_str(&mut self, f: &Field, value: &str) {
        if f.name() == "log.target" {
            self.target = Some(value.to_string());
        }
    }

    fn record_debug(&mut self, f: &Field, value: &dyn fmt::Debug) {
        if f.name() == "message" {
            let mut s = Received::default();
            if write!(s, "{value:?}").is_ok() {
                self.text = Some(s.0);
            }
        }
    }
}

/// A received frame's line as it's spelled out. Any other line (a frame we
/// send) is given up on at its first words, before its payload is.
#[derive(Default)]
struct Received(String);

impl fmt::Write for Received {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let had = self.0.len();
        if had < RECEIVED.len() {
            let head = &s.as_bytes()[..s.len().min(RECEIVED.len() - had)];
            if !RECEIVED.as_bytes()[had..].starts_with(head) {
                return Err(fmt::Error);
            }
        }
        if had + s.len() > MAX_LINE {
            return Err(fmt::Error);
        }
        self.0.push_str(s);
        Ok(())
    }
}

fn note(e: &Event<'_>) {
    let mut line = Line::default();
    e.record(&mut line);
    if line.target.as_deref() != Some(TARGET) {
        return;
    }
    if let Some(bytes) = line.text.as_deref().and_then(payload) {
        note_message(&bytes);
    }
}

/// The payload of tungstenite's "received frame" line (its `Frame`'s
/// Display: final, reserved bits, opcode, lengths, `payload: 0x<hex>`):
/// only a whole binary message in one frame, uncompressed. A message
/// split over frames is skipped (its token is lost): not worth piecing
/// together from log lines.
// Not translated: read in a log line, not said.
fn payload(line: &str) -> Option<Vec<u8>> {
    let field = |key: &str| line.find(key).map(|i| line[i + key.len()..].lines().next().unwrap_or("").trim());
    if !line.starts_with(RECEIVED) || field("final: ")? != "true" || field("reserved: ")? != "false false false" || field("opcode: ")? != "BINARY" {
        return None;
    }
    hex::decode(field("payload: 0x")?).ok()
}

/// A websocket message from the server: an envelope with a token waits
/// for its message to be opened.
fn note_message(bytes: &[u8]) {
    let Ok(msg) = WebSocketMessage::decode(bytes) else { return };
    if msg.r#type() != web_socket_message::Type::Request {
        return;
    }
    let Some(body) = msg.request.filter(|r| r.is_signal_service_envelope()).and_then(|r| r.body) else { return };
    let Ok(envelope) = Envelope::decode(body.as_slice()) else { return };
    let Some(guid) = envelope.parse_server_guid() else { return };
    let Some(token) = envelope.report_spam_token.filter(|t| !t.is_empty()) else { return };
    let mut w = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    if w.len() >= MAX_WAITING {
        w.pop_front();
    }
    w.push_back((guid, token));
}

/// The token the envelope with this server GUID came with, if any.
fn claim(guid: Uuid) -> Option<Vec<u8>> {
    let mut w = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    let i = w.iter().position(|(g, _)| *g == guid)?;
    w.remove(i).map(|(_, t)| t)
}

/// presage opened a message from `sender` (someone else): keep the token
/// its envelope came with, as Signal-Android does once it has opened one.
pub(crate) fn opened(sender: Uuid, guid: Option<Uuid>) {
    if let Some(token) = guid.and_then(claim) {
        TOKENS.with(|t| t.borrow_mut().set(sender, token));
    }
}

/// The latest token from `sender`, for a spam report about them.
pub(crate) fn of(sender: Uuid) -> Option<Vec<u8>> {
    TOKENS.with(|t| t.borrow().get(sender).map(<[u8]>::to_vec))
}

/// Keep the tokens in a file beside the store at `db`.
pub(crate) fn keep_beside(db: &Path, vault: &Vault) {
    let_frames_through();
    let tokens = Tokens::open(db.with_file_name("spam-tokens.json"), vault.clone());
    TOKENS.with(|t| *t.borrow_mut() = tokens);
}

/// The latest token per sender, oldest first.
#[derive(Default)]
struct Tokens {
    file: Option<PathBuf>,
    vault: Vault,
    kept: Vec<(Uuid, Vec<u8>)>,
}

impl Tokens {
    /// `[[aci, base64 token], ...]`, oldest first.
    fn open(file: PathBuf, vault: Vault) -> Self {
        let b64 = base64::engine::general_purpose::STANDARD;
        let rows: Vec<(String, String)> = vault.read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let kept = rows.into_iter().filter_map(|(a, t)| Some((Uuid::parse_str(&a).ok()?, b64.decode(t).ok().filter(|t| !t.is_empty())?))).collect();
        Tokens { file: Some(file), vault, kept }
    }

    fn get(&self, who: Uuid) -> Option<&[u8]> {
        self.kept.iter().find(|(u, _)| *u == who).map(|(_, t)| t.as_slice())
    }

    fn set(&mut self, who: Uuid, token: Vec<u8>) {
        if self.get(who) == Some(token.as_slice()) {
            return;
        }
        self.kept.retain(|(u, _)| *u != who);
        self.kept.push((who, token));
        if self.kept.len() > MAX_SENDERS {
            let extra = self.kept.len() - MAX_SENDERS;
            self.kept.drain(..extra);
        }
        self.save();
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        let b64 = base64::engine::general_purpose::STANDARD;
        let rows: Vec<(String, String)> = self.kept.iter().map(|(u, t)| (u.to_string(), b64.encode(t))).collect();
        let text = serde_json::to_string(&rows).unwrap_or_default();
        if let Err(e) = self.vault.write_private(file, text.as_bytes()) {
            tracing::debug!("spam tokens: could not write: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use presage::libsignal_service::proto::{WebSocketRequestMessage, WebSocketResponseMessage};
    use std::io::{Cursor, Read};
    use std::sync::{Arc, Mutex as StdMutex};
    use tungstenite::protocol::frame::coding::{Data, OpCode};
    use tungstenite::protocol::frame::Frame;
    use tungstenite::protocol::{Role, WebSocket};

    const ADA: &str = "a0000000-0000-4000-8000-0000000000ad";

    /// An envelope request as Signal's server sends it (WebSocketMessage).
    fn envelope_request(guid: Uuid, token: Option<&[u8]>) -> Vec<u8> {
        let env = Envelope {
            source_service_id: Some(ADA.into()),
            source_device_id: Some(1),
            server_guid: Some(guid.to_string()),
            client_timestamp: Some(1_797_000_000_000),
            content: Some(vec![1, 2, 3]),
            report_spam_token: token.map(<[u8]>::to_vec),
            ..Default::default()
        };
        WebSocketMessage {
            r#type: Some(web_socket_message::Type::Request as i32),
            request: Some(WebSocketRequestMessage { verb: Some("PUT".into()), path: Some("/api/v1/message".into()), body: Some(env.encode_to_vec()), id: Some(7), ..Default::default() }),
            ..Default::default()
        }
        .encode_to_vec()
    }

    /// The bytes a server-side tungstenite writes for these messages.
    fn wire(messages: &[Vec<u8>]) -> Vec<u8> {
        let mut server = WebSocket::from_raw_socket(Pipe::default(), Role::Server, None);
        for m in messages {
            server.send(tungstenite::Message::binary(m.clone())).unwrap();
        }
        server.get_ref().out.clone()
    }

    /// An in-memory socket: reads `input`, keeps what's written.
    #[derive(Default)]
    struct Pipe {
        input: Cursor<Vec<u8>>,
        out: Vec<u8>,
    }

    impl Read for Pipe {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            match self.input.read(buf)? {
                0 => Err(std::io::ErrorKind::WouldBlock.into()),
                n => Ok(n),
            }
        }
    }

    impl std::io::Write for Pipe {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.out.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// The line tungstenite logs for a frame reads back to its payload;
    /// any other frame, or a line about one we send, to nothing.
    #[test]
    fn a_frame_line_reads_back_to_its_payload() {
        let bytes = envelope_request(Uuid::new_v4(), Some(&[9, 8, 7]));
        let line = format!("received frame {}", Frame::message(bytes.clone(), OpCode::Data(Data::Binary), true));
        assert_eq!(payload(&line), Some(bytes.clone()));
        let part = format!("received frame {}", Frame::message(bytes.clone(), OpCode::Data(Data::Binary), false));
        assert_eq!(payload(&part), None, "a fragment");
        let text = format!("received frame {}", Frame::message("hi".as_bytes().to_vec(), OpCode::Data(Data::Text), true));
        assert_eq!(payload(&text), None);
        let ours = format!("writing frame {}", Frame::message(bytes, OpCode::Data(Data::Binary), true));
        assert_eq!(payload(&ours), None);
        // A line about a frame we send stops at its first words, before
        // its payload is spelled out.
        let mut s = Received::default();
        assert!(write!(s, "{}", format_args!("writing frame {}", 5)).is_err());
        assert!(s.0.len() <= RECEIVED.len());
    }

    /// End to end, as on the presage thread: tungstenite reads frames in a
    /// task of its own (libsignal-service's websocket task), the app's
    /// subscriber sees none of it, and the token goes under the sender
    /// once presage has opened the message.
    #[test]
    fn a_token_on_the_wire_is_kept_for_its_sender() {
        use tracing_subscriber::layer::SubscriberExt as _;
        use tracing_subscriber::util::SubscriberInitExt as _;
        // The apps' `log` records come through tracing-log, as here, with
        // `log`'s level where their own filter put it (guild-log's: info,
        // and debug for ours): too low for tungstenite's frame lines.
        let _ = tracing_subscriber::registry().try_init();
        log::set_max_level(log::LevelFilter::Debug);
        #[derive(Clone, Default)]
        struct Lines(Arc<StdMutex<Vec<String>>>);
        impl<S: Subscriber> tracing_subscriber::Layer<S> for Lines {
            fn on_event(&self, e: &Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
                let mut line = Line::default();
                e.record(&mut line);
                self.0.lock().unwrap().push(format!("{} {}", e.metadata().target(), line.target.unwrap_or_default()));
            }
        }
        let lines = Lines::default();
        let app = tracing_subscriber::registry().with(lines.clone()).with(LevelFilter::INFO);
        let (with, without, other) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let ada = Uuid::parse_str(ADA).unwrap();
        std::thread::spawn(move || {
            tracing::subscriber::with_default(app, || {
                let _frames = watch();
                let response = WebSocketMessage {
                    r#type: Some(web_socket_message::Type::Response as i32),
                    response: Some(WebSocketResponseMessage { id: Some(1), status: Some(200), body: Some(envelope_request(other, Some(&[1]))), ..Default::default() }),
                    ..Default::default()
                }
                .encode_to_vec();
                let input = wire(&[envelope_request(with, Some(&[0xfb, 0xff, 1])), envelope_request(without, None), response]);
                let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
                rt.block_on(async move {
                    tokio::spawn(async move {
                        let mut client = WebSocket::from_raw_socket(Pipe { input: Cursor::new(input), out: vec![] }, Role::Client, None);
                        for _ in 0..3 {
                            client.read().unwrap();
                        }
                        // And one going out, which is never read.
                        client.send(tungstenite::Message::binary(envelope_request(Uuid::new_v4(), Some(&[2])))).unwrap();
                    })
                    .await
                    .unwrap();
                });
                assert_eq!(of(ada), None, "not until presage opens it");
                opened(ada, Some(without));
                opened(ada, Some(other));
                assert_eq!(of(ada), None, "no token, or not an envelope");
                opened(ada, Some(with));
                assert_eq!(of(ada), Some(vec![0xfb, 0xff, 1]));
            })
        })
        .join()
        .unwrap();
        assert!(!lines.0.lock().unwrap().iter().any(|t| t.contains("tungstenite")), "{:?}", lines.0.lock().unwrap());
    }

    /// The latest token per sender, kept in a file of our own across runs.
    #[test]
    fn tokens_are_kept_beside_the_store() {
        let dir = std::env::temp_dir().join(format!("sg-spam-tokens-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("spam-tokens.json");
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let mut t = Tokens::open(file.clone(), Vault::plain());
        t.set(a, vec![1]);
        t.set(b, vec![2]);
        t.set(a, vec![3]);
        let back = Tokens::open(file.clone(), Vault::plain());
        assert_eq!((back.get(a), back.get(b)), (Some(&[3u8][..]), Some(&[2u8][..])));
        assert_eq!(back.kept.last().map(|(u, _)| *u), Some(a), "the newest last");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let mut many = Tokens::default();
        for i in 0..MAX_SENDERS + 5 {
            many.set(Uuid::from_u128(i as u128 + 1), vec![1]);
        }
        assert_eq!(many.kept.len(), MAX_SENDERS);
        assert_eq!(many.get(Uuid::from_u128(1)), None, "the oldest went");
        std::fs::write(&file, "not json").unwrap();
        assert!(Tokens::open(file, Vault::plain()).kept.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
