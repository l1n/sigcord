//! Sending to a group, and saying why it didn't go (see DESIGN.md,
//! Sending to groups on presage).
//!
//! presage sends a group message to each member in turn: no sender keys,
//! no multi-recipient send. Each goes sealed (sealed sender) when presage
//! has the member's profile key, and in the open otherwise. Signal limits
//! open sends to people an account hasn't talked with, and past that
//! answers with a spam check (a captcha) or a rate limit, which fails the
//! whole send. A newly linked device has profile keys only for contacts,
//! so a server's channels went out mostly in the open. Signal's apps take a
//! member's key from the group itself when they have none; so do we,
//! before each send.
//!
//! Every step logs a line with counts, ids and timings only (never a
//! message, a name or a number), so a shared log says where a send stopped.
//! A send that takes far longer than its group's size explains is given
//! up on with an error, rather than leaving the message waiting forever.
//!
//! Typing indicators go in the background, one at a time, never while a
//! message is going, and a message cancels one still going: presage has no
//! send lock, and two sends encrypting for the same person at once can both
//! use the same message counter, so one of them wouldn't decrypt.

use crate::{mapping, Dest, Mgr};
use guild_core::{lang, tr, tr_n};
use guild_core::backend::{BResult, BackendError};
use guild_core::ids::GroupId;
use presage::libsignal_service::content::ContentBody;
use presage::libsignal_service::prelude::{ProfileKey, Uuid};
use presage::libsignal_service::protocol::ServiceId;
use presage::libsignal_service::push_service::ServiceError;
use presage::libsignal_service::sender::MessageSenderError;
use presage::store::ContentsStore;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::{Duration, Instant};

thread_local! {
    /// Groups whose members' keys were filled in, at that revision. One
    /// presage thread per linked account, so this is that account's.
    static FILLED: RefCell<HashMap<[u8; 32], (u32, Keys)>> = RefCell::new(HashMap::new());
    /// The typing indicator on its way: to which chat, started or stopped,
    /// and how to cancel it.
    static TYPING: RefCell<Option<(GroupId, bool, tokio::task::AbortHandle)>> = const { RefCell::new(None) };
    /// Messages (anything but typing) on their way.
    static SENDING: Cell<usize> = const { Cell::new(0) };
}

/// A short tag for a group in the log: enough to follow one send, nothing
/// that opens the group (its id is a hash of its key, never the key).
pub(crate) fn tag(mk: &[u8; 32]) -> String {
    hex::encode(&mapping::group_id_of(mk).0[..4])
}

/// What a group's members' profile keys looked like before a send.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Keys {
    /// Members other than us.
    pub others: usize,
    /// Of those, presage had a key for (sealed sender).
    pub known: usize,
    /// Keys taken from the group's member list just now.
    pub filled: usize,
}

/// Give presage a profile key, from the group's member list, for each
/// member it has none for (as Signal's apps learn keys from groups), so the
/// send to them goes sealed. A key presage already has is left alone: one
/// from the person themselves is the better one.
pub(crate) async fn fill_keys<S: ContentsStore>(store: &mut S, me: Uuid, members: impl IntoIterator<Item = (Uuid, ProfileKey)>) -> Keys {
    let mut k = Keys::default();
    for (who, key) in members {
        if who == me {
            continue;
        }
        k.others += 1;
        match store.profile_key(&ServiceId::Aci(who.into())).await {
            Ok(Some(_)) => k.known += 1,
            Ok(None) if key.get_bytes() != [0; 32] => match store.upsert_profile_key(&who, key).await {
                Ok(_) => {
                    k.known += 1;
                    k.filled += 1;
                }
                Err(e) => tracing::debug!("group send: could not keep a member's profile key: {e}"),
            },
            Ok(None) => {}
            Err(e) => tracing::debug!("group send: could not read a member's profile key: {e}"),
        }
    }
    k
}

/// Fill the group's keys once per revision (its members don't change
/// within one). None if presage doesn't have the group (it fetches it).
async fn prepare(m: &Mgr, mk: &[u8; 32]) -> Option<(u32, Keys)> {
    let group = match m.store().group(*mk).await {
        Ok(Some(g)) => g,
        Ok(None) => return None,
        Err(e) => {
            tracing::warn!(group = %tag(mk), "group send: could not read the group: {e}");
            return None;
        }
    };
    if let Some(done) = FILLED.with(|f| f.borrow().get(mk).copied()).filter(|(rev, _)| *rev == group.revision) {
        return Some(done);
    }
    let me = Uuid::from(m.registration_data().service_ids.aci);
    let mut store = m.store().clone();
    let keys = fill_keys(&mut store, me, group.members.iter().map(|x| (Uuid::from(x.aci), x.profile_key))).await;
    FILLED.with(|f| f.borrow_mut().insert(*mk, (group.revision, keys)));
    Some((group.revision, keys))
}

/// What a send carries, for the log.
fn kind(body: &ContentBody) -> &'static str {
    match body {
        ContentBody::DataMessage(d) if d.reaction.is_some() => "reaction",
        ContentBody::DataMessage(d) if d.delete.is_some() => "delete",
        ContentBody::DataMessage(d) if d.body.is_some() || !d.attachments.is_empty() || d.sticker.is_some() || d.poll_create.is_some() => "message",
        ContentBody::DataMessage(_) => "data",
        ContentBody::EditMessage(_) => "edit",
        ContentBody::TypingMessage(_) => "typing",
        _ => "other",
    }
}

/// How long a send to `others` people may take before we call it failed:
/// generous, as each member costs a round trip or two (more for a newly
/// linked device, which sets up a session with each first).
pub(crate) fn time_limit(others: usize, typing: bool) -> Duration {
    let (base, each, cap) = if typing { (20, 1, 120) } else { (45, 2, 600) };
    Duration::from_secs((base + each * others as u64).min(cap))
}

/// Counts a message as on its way while it lives (a send given up on, or
/// cancelled, included).
struct Sending;

impl Sending {
    fn start() -> Self {
        SENDING.with(|n| n.set(n.get() + 1));
        Sending
    }
}

impl Drop for Sending {
    fn drop(&mut self) {
        SENDING.with(|n| n.set(n.get().saturating_sub(1)));
    }
}

/// A message going out another way (a story, stories.rs): it cancels the
/// typing indicator going and counts as a message while it lives.
pub(crate) fn message_going() -> impl Drop {
    if let Some((_, _, h)) = TYPING.with(|t| t.borrow_mut().take()) {
        h.abort();
    }
    Sending::start()
}

/// Send through presage, logging each step and giving a clear error when
/// it fails. Anything but a typing indicator first cancels the one going.
pub(crate) async fn deliver(m: &mut Mgr, to: &Dest, body: ContentBody, ts: u64) -> BResult<()> {
    let _sending = (kind(&body) != "typing").then(|| {
        if let Some((_, _, h)) = TYPING.with(|t| t.borrow_mut().take()) {
            h.abort();
            tracing::debug!("typing: cancelled for a message");
        }
        Sending::start()
    });
    match to {
        Dest::Group(mk) => to_group(m, *mk, body, ts).await,
        // To ourselves: libsignal sends it to our other devices only.
        Dest::Peer(u) => crate::session_lock::send(m, ServiceId::Aci((*u).into()), body, ts).await.map(|_| ()).map_err(peer_error),
    }
}

async fn to_group(m: &mut Mgr, mk: [u8; 32], body: ContentBody, ts: u64) -> BResult<()> {
    let what = kind(&body);
    let typing = what == "typing";
    let g = tag(&mk);
    let started = Instant::now();
    let prepared = prepare(m, &mk).await;
    let others = prepared.map(|(_, k)| k.others).unwrap_or(0);
    match prepared {
        Some((revision, k)) if typing => {
            tracing::debug!(group = %g, what, members = k.others, sealed = k.known, filled = k.filled, revision, "group send: starting")
        }
        Some((revision, k)) => {
            tracing::info!(group = %g, what, members = k.others, sealed = k.known, filled = k.filled, revision, "group send: starting")
        }
        None => tracing::warn!(group = %g, what, "group send: this device doesn't have the group yet; presage fetches it"),
    }
    let limit = time_limit(others, typing);
    // The lock first: the time limit is for the send, not the wait for a turn.
    let turn = crate::session_lock::hold().await;
    let out = tokio::time::timeout(limit, m.send_message_to_group(&mk, body, ts)).await;
    drop(turn);
    if let Ok(Ok(c)) = &out {
        crate::send_log::sent_to_group(m, &mk, c, ts).await;
    }
    let ms = started.elapsed().as_millis() as u64;
    match out {
        Ok(Ok(_)) => {
            if typing {
                tracing::debug!(group = %g, what, ms, "group send: done");
            } else {
                tracing::info!(group = %g, what, ms, "group send: done");
            }
            Ok(())
        }
        Ok(Err(e)) => {
            let why = explain(&e);
            tracing::warn!(group = %g, what, members = others, ms, kind = why.kind, "group send failed: {}", why.detail);
            Err(crate::challenge::send_error(&e, why))
        }
        Err(_) => {
            tracing::warn!(group = %g, what, members = others, ms, limit_s = limit.as_secs(), "group send failed: no answer in time");
            Err(BackendError::Other(tr!("Signal didn't answer in time, so some people may not have it. Try again.").into()))
        }
    }
}

/// What to do with a typing indicator.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TypingPlan {
    Send,
    /// A message is going, or the same indicator still is (another would
    /// only queue behind it).
    Skip,
    /// Another is going (the other way, or to another chat): cancel it,
    /// send this.
    Replace,
}

/// `sending`: a message is on its way. `going`: the indicator on its way,
/// as (to this chat, started).
pub(crate) fn typing_plan(sending: bool, going: Option<(bool, bool)>, started: bool) -> TypingPlan {
    match going {
        _ if sending => TypingPlan::Skip,
        None => TypingPlan::Send,
        Some((true, s)) if s == started => TypingPlan::Skip,
        Some(_) => TypingPlan::Replace,
    }
}

/// A typing indicator, sent in the background: never waited on (core
/// ignores how it went; to a group it goes to each member in turn). Not at
/// all if typing indicators are off in the account's settings, as in Signal.
pub(crate) async fn typing(m: Mgr, st: &crate::State, g: GroupId, started: bool) {
    use presage::proto::{typing_message, TypingMessage};
    if !m.settings().typing_indicators {
        tracing::debug!("typing: off in Signal's settings; not sent");
        return;
    }
    let to = match crate::dest(&m, st, &g).await {
        Ok(to) => to,
        Err(e) => {
            tracing::debug!("typing: no such chat: {e}");
            return;
        }
    };
    let sending = SENDING.with(|n| n.get()) > 0;
    let going = TYPING.with(|t| t.borrow().as_ref().map(|(to, s, _)| (*to == g, *s)));
    match typing_plan(sending, going, started) {
        TypingPlan::Skip => {
            tracing::debug!(sending, "typing: a message or the same indicator is going; skipped");
            return;
        }
        TypingPlan::Replace => {
            if let Some((_, _, h)) = TYPING.with(|t| t.borrow_mut().take()) {
                h.abort();
            }
        }
        TypingPlan::Send => {}
    }
    let group = matches!(to, Dest::Group(_));
    let ts = guild_core::ids::now_ms();
    let action = if started { typing_message::Action::Started } else { typing_message::Action::Stopped };
    let t = TypingMessage { timestamp: Some(ts), action: Some(action as i32), group_id: group.then(|| g.0.to_vec()) };
    let task = tokio::task::spawn_local(async move {
        let mut m = m;
        if let Err(e) = deliver(&mut m, &to, ContentBody::TypingMessage(t), ts).await {
            tracing::debug!("typing: not sent: {e}");
        }
        TYPING.with(|t| {
            let mut t = t.borrow_mut();
            if t.as_ref().is_some_and(|(to, s, _)| *to == g && *s == started) {
                *t = None;
            }
        });
    });
    // Before the task first runs (it can't until we yield).
    TYPING.with(|t| *t.borrow_mut() = Some((g, started, task.abort_handle())));
}

/// Why a send failed: words for the person, a kind and a detail for the
/// log (no ids, tokens or numbers in either).
pub(crate) struct Why {
    pub kind: &'static str,
    pub text: String,
    pub detail: String,
}

fn network(detail: String) -> Why {
    Why { kind: "network", text: tr!("Couldn't reach Signal. Check the connection, then try again.").into(), detail: plain(&detail) }
}

/// An error's text, for the log: long runs of digits (numbers, ids) and
/// anything that looks like a key or an id taken out, and cut short.
pub(crate) fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        let digits = word.chars().filter(|c| c.is_ascii_digit()).count();
        let hexish = word.len() >= 16 && word.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
        let opaque = word.len() >= 20 && word.chars().all(|c| c.is_ascii_alphanumeric() || "+/=_-".contains(c));
        out.push_str(if digits >= 5 || hexish || opaque { "…" } else { word.as_str() });
        word.clear();
    };
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || "+/=_-".contains(c) {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    if out.chars().count() > 160 {
        out = out.chars().take(160).collect::<String>() + "…";
    }
    out
}

fn service(e: &ServiceError) -> Why {
    match e {
        ServiceError::RateLimitExceeded { retry_after } => {
            let wait = retry_after.map(|d| d.num_seconds()).filter(|s| *s > 0);
            let text = match wait {
                Some(s) if s < 120 => tr_n!(s, "Signal is limiting how fast this device sends. Try again in 1 second.", "Signal is limiting how fast this device sends. Try again in {s} seconds."),
                Some(s) if s < 7200 => tr_n!(m = (s + 59) / 60, "Signal is limiting how fast this device sends. Try again in 1 minute.", "Signal is limiting how fast this device sends. Try again in {m} minutes."),
                Some(s) => tr_n!(h = (s + 3599) / 3600, "Signal is limiting how fast this device sends. Try again in 1 hour.", "Signal is limiting how fast this device sends. Try again in {h} hours."),
                None => tr!("Signal is limiting how fast this device sends. Try again in a few minutes.").into(),
            };
            // Not translated: for the log.
            Why { kind: "rate_limited", text, detail: format!("retry after {wait:?} s") }
        }
        ServiceError::ProofRequiredError(_) => challenge(),
        ServiceError::Unauthorized => Why {
            kind: "unauthorized",
            text: tr!("Signal refused this device. If you unlinked it on your phone, link it again.").into(),
            detail: "401/403".into(),
        },
        ServiceError::DeprecatedVersion => Why {
            kind: "outdated",
            text: tr!("Signal says this version is too old to send. Update sigcord.").into(),
            // Not translated: `detail` is for the log.
            detail: "deprecated version".into(),
        },
        ServiceError::Timeout { .. }
        | ServiceError::SendError { .. }
        | ServiceError::IO(_)
        | ServiceError::WsError(_)
        | ServiceError::WsClosing { .. }
        | ServiceError::Http(_)
        | ServiceError::Grpc(_)
        | ServiceError::GrpcTransport(_) => network(e.to_string()),
        ServiceError::UnregisteredRecipient | ServiceError::NotFoundError => not_registered(),
        ServiceError::UnhandledResponseCode { status, .. } => Why { kind: "server", text: tr!("Signal's server said {status}. Try again."), detail: status.to_string() },
        other => Why { kind: "service", text: couldnt_send(other), detail: plain(&other.to_string()) },
    }
}

fn not_registered() -> Why {
    // Not translated: `detail` is for the log.
    Why { kind: "not_registered", text: tr!("Someone in this chat isn't on Signal any more.").into(), detail: "recipient not registered".into() }
}

// Not translated: the app shows the challenge itself, in core's words.
fn challenge() -> Why {
    Why {
        kind: "challenge",
        // The send itself fails with the challenge (challenge.rs), which
        // the app answers with Verify.
        text: "Signal wants to check you're human".into(),
        detail: "proof required".into(),
    }
}

/// Any other reason: what a library says, as it comes.
fn couldnt_send(e: &impl std::fmt::Display) -> String {
    lang::because(tr!("Couldn't send", in "a message, and why follows"), &e.to_string())
}

/// Words for a failed send.
pub(crate) fn explain<E: std::error::Error>(e: &presage::Error<E>) -> Why {
    use presage::Error as P;
    match e {
        P::MessageSenderError(s) => match s.as_ref() {
            MessageSenderError::ServiceError(se) => service(se),
            MessageSenderError::ProofRequired { .. } => challenge(),
            MessageSenderError::UntrustedIdentity { .. } => Why {
                kind: "identity",
                text: tr!("Someone's safety number changed and Signal wouldn't send. Check it in their chat, then try again.").into(),
                // Not translated: `detail` is for the log.
                detail: "untrusted identity".into(),
            },
            MessageSenderError::MaximumRetriesLimitExceeded => Why {
                kind: "devices",
                text: tr!("Signal kept changing someone's device list. Try again.").into(),
                // Not translated: `detail` is for the log.
                detail: "maximum retries".into(),
            },
            MessageSenderError::NotFound { .. } => not_registered(),
            other => Why { kind: "sender", text: couldnt_send(other), detail: plain(&other.to_string()) },
        },
        P::ServiceError(se) => service(se),
        P::UnknownGroup => Why {
            kind: "unknown_group",
            text: tr!("This device couldn't load the group from Signal (were you removed?). Try again in a moment.").into(),
            // Not translated: `detail` is for the log.
            detail: "unknown group".into(),
        },
        // Not translated: `detail` is for the log.
        P::RelinkNecessary => Why { kind: "unauthorized", text: tr!("Signal says to link this device again.").into(), detail: "relink necessary".into() },
        P::Timeout(_) => network("timeout".into()),
        P::MessagePipeNotStarted | P::MessagePipeInterruptedError => network(e.to_string()),
        // Not translated: `detail` is for the log.
        P::ProtocolError(_) => Why { kind: "protocol", text: lang::because(tr!("Couldn't encrypt it", in "a message that wasn't sent"), &e.to_string()), detail: "protocol error".into() },
        P::Store(_) => Why { kind: "store", text: lang::because(tr!("Couldn't use this device's Signal data"), &e.to_string()), detail: plain(&e.to_string()) },
        // Ours (session_lock.rs).
        P::IoError(io) if io.kind() == std::io::ErrorKind::TimedOut => {
            Why { kind: "other", text: couldnt_send(&tr!("the send took too long")), detail: plain(&e.to_string()) }
        }
        _ => Why { kind: "other", text: couldnt_send(e), detail: plain(&e.to_string()) },
    }
}

/// The person's words for a failed 1:1 send (logged as a kind).
pub(crate) fn peer_error<E: std::error::Error>(e: presage::Error<E>) -> BackendError {
    let why = explain(&e);
    tracing::warn!(kind = why.kind, "1:1 send failed: {}", why.detail);
    crate::challenge::send_error(&e, why)
}

#[cfg(test)]
mod tests {
    use super::*;
    use presage_store_sqlite::{OnNewIdentity, SqliteStore};

    fn uuid(n: u8) -> Uuid {
        Uuid::from_bytes([n; 16])
    }

    async fn store(name: &str) -> SqliteStore {
        let dir = std::env::temp_dir().join(format!("guild-group-send-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        SqliteStore::open(&format!("sqlite://{}", dir.join("store.db").display()), OnNewIdentity::Trust).await.unwrap()
    }

    #[tokio::test]
    async fn members_without_a_known_key_take_the_groups() {
        let mut s = store("keys").await;
        let (me, ada, bo, cy) = (uuid(1), uuid(2), uuid(3), uuid(4));
        let ada_own = ProfileKey::create([5; 32]);
        s.upsert_profile_key(&ada, ada_own).await.unwrap();
        let members = [
            (me, ProfileKey::create([1; 32])),
            // The group has an older key of Ada's: hers stays.
            (ada, ProfileKey::create([6; 32])),
            (bo, ProfileKey::create([7; 32])),
            // No key at all: nothing to fill in (that send goes in the open).
            (cy, ProfileKey::create([0; 32])),
        ];
        let k = fill_keys(&mut s, me, members).await;
        assert_eq!(k, Keys { others: 3, known: 2, filled: 1 });
        let key_of = |u: Uuid| {
            let s = s.clone();
            async move { s.profile_key(&ServiceId::Aci(u.into())).await.unwrap().map(|k| k.get_bytes()) }
        };
        assert_eq!(key_of(ada).await, Some([5; 32]), "her own key isn't replaced");
        assert_eq!(key_of(bo).await, Some([7; 32]), "from the group: sealed sender now");
        assert_eq!(key_of(cy).await, None);
        assert_eq!(key_of(me).await, None, "ours isn't a member's");
        // Again: all known, nothing new.
        let again = fill_keys(&mut s, me, members).await;
        assert_eq!(again, Keys { others: 3, known: 2, filled: 0 });
    }

    #[test]
    fn time_limits_grow_with_the_group_and_stop_somewhere() {
        assert_eq!(time_limit(0, false), Duration::from_secs(45));
        assert_eq!(time_limit(10, false), Duration::from_secs(65));
        assert_eq!(time_limit(10_000, false), Duration::from_secs(600));
        assert_eq!(time_limit(10, true), Duration::from_secs(30));
        assert_eq!(time_limit(10_000, true), Duration::from_secs(120));
    }

    #[test]
    fn errors_say_what_to_do_without_ids_or_tokens() {
        type E = presage::Error<std::io::Error>;
        let sender = |s: MessageSenderError| -> E { presage::Error::MessageSenderError(Box::new(s)) };
        let aci = ServiceId::Aci(uuid(9).into());
        let cases: Vec<(E, &str)> = vec![
            (sender(MessageSenderError::ProofRequired { token: "secret-token".into(), options: vec!["captcha".into()] }), "challenge"),
            (sender(MessageSenderError::ServiceError(ServiceError::RateLimitExceeded { retry_after: Some(chrono::Duration::seconds(300)) })), "rate_limited"),
            (sender(MessageSenderError::ServiceError(ServiceError::WsClosing { reason: "gone" })), "network"),
            (sender(MessageSenderError::UntrustedIdentity { address: aci }), "identity"),
            (sender(MessageSenderError::NotFound { service_id: aci }), "not_registered"),
            (presage::Error::ServiceError(ServiceError::Unauthorized), "unauthorized"),
            (presage::Error::UnknownGroup, "unknown_group"),
        ];
        for (e, kind) in cases {
            let why = explain(&e);
            assert_eq!(why.kind, kind, "{e}");
            for leak in ["secret-token", &uuid(9).to_string()] {
                assert!(!why.text.contains(leak) && !why.detail.contains(leak), "{kind}: {} / {}", why.text, why.detail);
            }
        }
        let rate = |s: Option<i64>| explain(&sender(MessageSenderError::ServiceError(ServiceError::RateLimitExceeded { retry_after: s.map(chrono::Duration::seconds) })));
        for (s, when) in [(Some(1), "in 1 second."), (Some(90), "in 90 seconds."), (Some(300), "in 5 minutes."), (Some(7200), "in 2 hours."), (None, "in a few minutes.")] {
            assert_eq!(rate(s).text, format!("Signal is limiting how fast this device sends. Try again {when}"));
        }
        // In another language it's said in that, and the log's part isn't.
        let timed_out = || explain(&E::IoError(std::io::Error::new(std::io::ErrorKind::TimedOut, "the send took too long")));
        assert_eq!(timed_out().text, "Couldn't send: the send took too long");
        let logged = (rate(Some(300)).detail, timed_out().detail);
        lang::with(lang::MADE_UP, || {
            assert!(rate(Some(300)).text.starts_with('[') && !timed_out().text.contains("too long"), "{}", timed_out().text);
            assert_eq!((rate(Some(300)).detail, timed_out().detail), logged);
        });
    }

    #[test]
    fn log_details_lose_numbers_ids_and_keys() {
        let id = Uuid::from_bytes([0xab; 16]).to_string();
        let said = format!("Unexpected response: HTTP 500 for {id} from +15550100 token dGhpcyBpcyBhIHNlY3JldCB0b2tlbg== at 3 s");
        assert_eq!(plain(&said), "Unexpected response: HTTP 500 for … from … token … at 3 s");
        assert_eq!(plain(&"ab ".repeat(200)).chars().count(), 161);
    }

    #[test]
    fn sends_are_named_for_the_log() {
        use presage::proto::{data_message, DataMessage, EditMessage, TypingMessage};
        let text = DataMessage { body: Some("hi".into()), ..Default::default() };
        assert_eq!(kind(&ContentBody::DataMessage(text)), "message");
        let react = DataMessage { reaction: Some(data_message::Reaction::default()), ..Default::default() };
        assert_eq!(kind(&ContentBody::DataMessage(react)), "reaction");
        assert_eq!(kind(&ContentBody::EditMessage(EditMessage::default())), "edit");
        assert_eq!(kind(&ContentBody::TypingMessage(TypingMessage::default())), "typing");
        assert_eq!(kind(&ContentBody::DataMessage(DataMessage::default())), "data");
    }

    #[test]
    fn typing_never_queues_or_overlaps_a_message() {
        assert_eq!(typing_plan(false, None, true), TypingPlan::Send);
        assert_eq!(typing_plan(false, Some((true, true)), true), TypingPlan::Skip, "every 5 s while typing");
        assert_eq!(typing_plan(false, Some((true, true)), false), TypingPlan::Replace, "stopped: say so now");
        assert_eq!(typing_plan(false, Some((true, false)), true), TypingPlan::Replace);
        assert_eq!(typing_plan(false, Some((false, true)), true), TypingPlan::Replace, "one at a time, whichever chat");
        assert_eq!(typing_plan(true, None, true), TypingPlan::Skip, "never alongside a message");
        assert_eq!(typing_plan(true, Some((true, true)), false), TypingPlan::Skip);
    }

    #[test]
    fn a_message_counts_as_going_until_done_or_dropped() {
        assert_eq!(SENDING.with(|n| n.get()), 0);
        let a = Sending::start();
        let b = Sending::start();
        assert_eq!(SENDING.with(|n| n.get()), 2);
        drop(a);
        drop(b);
        assert_eq!(SENDING.with(|n| n.get()), 0);
    }

    #[test]
    fn tags_are_short_and_not_the_key() {
        let mk = [3u8; 32];
        let t = tag(&mk);
        assert_eq!(t.len(), 8);
        assert!(!hex::encode(mk).contains(&t));
    }
}
