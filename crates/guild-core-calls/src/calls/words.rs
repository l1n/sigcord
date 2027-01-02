//! Calls in words, said once for every app (docs/design/shared-logic.md):
//! why a call ended, how a 1:1 call is going, what a ring's notification
//! says, and call links.

use super::CallPhase;
use crate::lang::{self, Word};
use crate::{tr, word};
use serde::{Deserialize, Serialize};

/// Calling, joining or answering while another call holds the microphone.
pub const ALREADY_IN_CALL: Word = word!("You're already in a call.");
/// Making a call link whose admin passkey couldn't be saved.
pub const LINK_NOT_KEPT: Word = word!("Couldn't save the new call link's key on this device, so the link wasn't made.");
/// A 1:1 call's Reactions with our camera and screen off: they're drawn
/// into the video we send, so there's nothing to draw them into.
pub const VIDEO_REACTION_HINT: Word = word!("Turn on your camera to send reactions.");

pub(super) const CALL_ENDED: Word = word!("Call ended");
pub(super) const CONNECTING: Word = word!("Connecting…", in "a call");
const CALL_FAILED: Word = word!("Call failed");
const MISSED: Word = word!("Missed call");
const INCOMING_VOICE: Word = word!("Incoming voice call");

/// Nobody answered, as RingRTC calls it.
// Not translated: a reason, not words.
pub(super) const TIMEOUT: &str = "Timeout";

/// Why a 1:1 call ended, as the call card says it for a moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EndWords {
    pub text: String,
    /// Bad news (missed, failed, busy): drawn as a warning.
    pub bad: bool,
}

/// Why a 1:1 call ended, in a few words; None closes the card quietly
/// (another of our devices took it, we declined it, or a new call
/// follows). `incoming`: they called; `answered`: it connected; `name`:
/// theirs. A reason that isn't one of the engine's is already words (an app's own,
/// say why starting the call failed) and shows as it is.
pub fn end_words(phase: &CallPhase, incoming: bool, answered: bool, name: &str) -> Option<EndWords> {
    let reason = match phase {
        // An offer turned away: theirs we missed; ours never got going.
        CallPhase::Rejected(_) if incoming => return Some(bad(MISSED.text())),
        CallPhase::Rejected(_) => return Some(bad(CALL_FAILED.text())),
        CallPhase::Ended(r) => r.as_str(),
        _ => return None,
    };
    Some(match reason {
        // Another of our devices took it, turned it down, or was busy.
        "RemoteHangupAccepted" | "RemoteHangupDeclined" | "RemoteHangupBusy" => return None,
        // Both called at once, or they called again: a new call follows.
        "RemoteGlare" | "RemoteReCall" => return None,
        // We declined it ourselves.
        "LocalHangup" if incoming && !answered => return None,
        "RemoteHangup" if incoming && !answered => bad(MISSED.text()),
        TIMEOUT if incoming => bad(MISSED.text()),
        TIMEOUT => bad(tr!("No answer", in "why a call ended")),
        "RemoteBusy" => bad(&tr!("{name} is on another call")),
        "RemoteHangupNeedPermission" => bad(&tr!("{name} hasn't accepted your message request")),
        "ConnectionFailure" => bad(tr!("Connection lost", in "why a call ended")),
        "InternalFailure" | "SignalingFailure" | "GlareFailure" => bad(CALL_FAILED.text()),
        // The engine's are ASCII without a space; words in Japanese have
        // none either.
        r if r.contains(' ') || !r.is_ascii() => bad(r),
        _ => EndWords { text: CALL_ENDED.text().into(), bad: false },
    })
}

/// [`end_words`] for a phase as the FFI's call events name it ("ended",
/// "rejected", …), with its reason.
pub fn end_words_named(phase: &str, reason: &str, incoming: bool, answered: bool, name: &str) -> Option<EndWords> {
    let phase = match phase {
        "ended" => CallPhase::Ended(reason.into()),
        "rejected" => CallPhase::Rejected(reason.into()),
        _ => CallPhase::Concluded,
    };
    end_words(&phase, incoming, answered, name)
}

fn bad(text: &str) -> EndWords {
    EndWords { text: text.into(), bad: true }
}

/// Beside a call's line in an app that can't take calls itself (the
/// Windows desktop, signal-cli): what to do about one that's on. `state`
/// as the line names it (`CallView`); None once there's nothing to do.
pub fn on_your_phone(state: &str) -> Option<&'static str> {
    match state {
        "ringing" => Some(tr!("Answer on your phone", in "a call that's ringing, and can't be answered here")),
        "started" => Some(tr!("Join on your phone", in "a call that's on, and can't be joined here")),
        _ => None,
    }
}

/// What's ringing us, for its notification: a 1:1 call (their name), or
/// a group's call (who started it, and where: [`place_label`]'s parts).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ring {
    Direct {
        name: String,
        #[serde(default)]
        video: bool,
    },
    Group {
        from: String,
        place: String,
        #[serde(default)]
        server: Option<String>,
    },
}

/// A ring's notification, as Signal's apps word it: who's calling and how
/// for a 1:1 call; the group, and who's calling, for a group's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RingWords {
    pub title: String,
    pub body: String,
}

pub fn ring_words(ring: &Ring) -> RingWords {
    let someone = |n: &str| if n.trim().is_empty() { tr!("Someone", in "a caller whose name isn't known").to_string() } else { n.trim().to_string() };
    match ring {
        Ring::Direct { name, video } => RingWords { title: someone(name), body: if *video { tr!("Incoming video call") } else { INCOMING_VOICE.text() }.into() },
        Ring::Group { from, place, server } => RingWords { title: place_label(place, server.as_deref()), body: tr!("{name} is calling you", name = someone(from)) },
    }
}

/// A group call's place, as its panel and ring say it: "Lounge / Night
/// Owls" for a server's channel, a group chat's own name, or "Group call"
/// when it has none.
pub fn place_label(channel: &str, server: Option<&str>) -> String {
    let channel = channel.trim();
    match (channel, server.map(str::trim).filter(|s| !s.is_empty())) {
        ("", _) => tr!("Group call", in "a call in a group that has no name").into(),
        (channel, Some(server)) => tr!("{channel} / {server}", in "where a call is: a voice channel, and its server"),
        (c, None) => c.to_string(),
    }
}

/// How a 1:1 call is going, under the other person's name: "Calling…",
/// "Ringing…", "Connected · 0:42". `phase` as the call state names it
/// (`DirectPhase`'s names); `elapsed` since it connected (ms). Empty when
/// there's no call.
pub fn direct_status(phase: &str, video: bool, elapsed: u64) -> String {
    match phase {
        // Both apps answer with voice; the caller can turn video on after.
        "incoming" if video => tr!("Incoming video call · you'll answer with voice").into(),
        "incoming" => INCOMING_VOICE.text().into(),
        "starting" | "outgoing" => tr!("Calling…", in "a call you make: it's being set up").into(),
        "ringing" => tr!("Ringing…", in "a call you make: it rings where they are").into(),
        "connecting" => CONNECTING.text().into(),
        "connected" => lang::facts([tr!("Connected", in "a call, before how long it has been on").into(), crate::fmt::clock(elapsed)]),
        _ => String::new(),
    }
}

/// A 1:1 call's Reactions button, which draws the emoji into the video we
/// send (docs/design/calls.md, Reactions in our video): offered once the
/// call's connected, where this app can send video; `hint` says why it's
/// resting when our camera and screen are off. None: no button.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VideoReact {
    pub hint: Option<&'static str>,
}

pub fn video_react(connected: bool, can_video: bool, sending: bool) -> Option<VideoReact> {
    (connected && can_video).then(|| VideoReact { hint: (!sending).then(|| VIDEO_REACTION_HINT.text()) })
}

/// Why we're out of a group call, in a few words (None: we left). A join
/// Signal's call server turned down says what it answered
/// ("SfuClientFailedToJoin/400", see `calls::refused_reason`).
pub fn group_end_words(reason: &str) -> Option<String> {
    if let Some(status) = super::refused_status(reason) {
        return Some(refused_words(status));
    }
    Some(match reason {
        "DeviceExplicitlyDisconnected" => return None,
        "HasMaxDevices" => tr!("The call is full"),
        "SfuClientFailedToJoin" | "IceFailedWhileConnecting" | "FailedToCreatePeerConnectionFactory" | "FailedToNegotiatedSrtpKeys" | "FailedToCreatePeerConnection" | "FailedToStartPeerConnection" => {
            tr!("Couldn't connect to the call")
        }
        "IceFailedAfterConnected" => tr!("Lost the connection to the call"),
        "ServerExplicitlyDisconnected" => tr!("The call server disconnected you"),
        "RemovedFromCall" => tr!("You were removed from the call"),
        "DeniedRequestToJoinCall" => tr!("You weren't let into the call"),
        "CallManagerIsBusy" => tr!("You're in another call"),
        "ServerChangedDemuxId" => tr!("The call restarted: join again"),
        "InternalFailure" => CALL_FAILED.text(),
        _ => tr!("Disconnected from the call"),
    }
    .to_string())
}

/// A join Signal's call server answered with an HTTP error, in words, its
/// status kept for anyone asking for help.
fn refused_words(status: u16) -> String {
    match status {
        400 => tr!("Couldn't join: Signal's call server refused the request (400)").into(),
        401 | 403 => tr!("Couldn't join: Signal's call server didn't let you in ({code})", code = status),
        429 => tr!("Couldn't join: Signal's call server is busy, try again later (429)").into(),
        500..=599 => tr!("Couldn't join: Signal's call server had a problem ({code})", code = status),
        _ => tr!("Couldn't join: Signal's call server said {code}", in "a number, such as 418", code = status),
    }
}

/// Join pressed again before a refused join's wait is over: why it was
/// refused, and how long is left ("… Try again in 8s").
pub fn join_wait_words(why: &str, wait_ms: u64) -> String {
    tr!("{why}. Try again in {time}", in "why a call couldn't be joined, and how long until Join works again", time = crate::fmt::countdown(wait_ms.div_ceil(1000)))
}

/// A Signal call link's key, from text that is one
/// (`https://signal.link/call/#key=bcdf-ghkm-…`, case aside, the scheme
/// optional, with whatever else follows the key); None for anything else.
/// The call engine checks the key itself.
pub fn parse_call_link(text: &str) -> Option<String> {
    let t = text.trim();
    let t = t.get(..8).filter(|s| s.eq_ignore_ascii_case("https://")).map_or(t, |_| &t[8..]);
    let rest = t.get(..18).filter(|p| p.eq_ignore_ascii_case("signal.link/call/#")).map(|_| &t[18..])?;
    let key = rest.split('&').find_map(|kv| kv.get(..4).filter(|k| k.eq_ignore_ascii_case("key=")).map(|_| &kv[4..]))?;
    let key: String = key.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    (!key.is_empty()).then(|| key.to_ascii_lowercase())
}

/// A call link's name as shown ("Call link" when it has none).
pub fn link_title(name: &str) -> String {
    let n = name.trim();
    if n.is_empty() {
        tr!("Call link", in "a link to a call, that has no name").into()
    } else {
        n.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ended(r: &str, incoming: bool, answered: bool) -> Option<String> {
        end_words(&CallPhase::Ended(r.into()), incoming, answered, "Ada").map(|w| w.text)
    }

    #[test]
    fn why_calls_end() {
        assert_eq!(ended("Timeout", false, false).as_deref(), Some("No answer"));
        assert_eq!(ended("Timeout", true, false).as_deref(), Some("Missed call"));
        assert_eq!(ended("RemoteBusy", false, false).as_deref(), Some("Ada is on another call"));
        assert_eq!(ended("RemoteHangup", false, true).as_deref(), Some("Call ended"));
        assert_eq!(ended("LocalHangup", false, true).as_deref(), Some("Call ended"));
        assert_eq!(ended("RemoteHangupNeedPermission", false, false).as_deref(), Some("Ada hasn't accepted your message request"));
        assert_eq!(ended("SignalingFailure", false, false).as_deref(), Some("Call failed"));
        assert_eq!(ended("ConnectionFailure", false, true).as_deref(), Some("Connection lost"));
        assert_eq!(ended("InternalFailure", true, true).as_deref(), Some("Call failed"));
        assert_eq!(ended("Couldn't start the call: no microphone", false, false).as_deref(), Some("Couldn't start the call: no microphone"));
        // Another device took it: the card just goes.
        assert_eq!(ended("RemoteHangupAccepted", true, false), None);
        assert_eq!(ended("RemoteHangupDeclined", true, false), None);
        assert_eq!(ended("RemoteHangupBusy", true, false), None);
        assert_eq!(ended("RemoteGlare", false, false), None);
        // We declined; they gave up.
        assert_eq!(ended("LocalHangup", true, false), None);
        assert_eq!(ended("RemoteHangup", true, false).as_deref(), Some("Missed call"));
        assert_eq!(end_words(&CallPhase::Rejected("busy".into()), true, false, "Ada"), Some(EndWords { text: "Missed call".into(), bad: true }));
        assert_eq!(end_words(&CallPhase::Rejected("NotStarted".into()), false, false, "Ada").map(|w| w.text).as_deref(), Some("Call failed"));
        assert_eq!(end_words(&CallPhase::Concluded, false, true, "Ada"), None);
        assert!(!end_words(&CallPhase::Ended("LocalHangup".into()), false, true, "Ada").unwrap().bad);
    }

    #[test]
    fn where_no_calls_are_the_phone_takes_them() {
        assert_eq!(on_your_phone("ringing"), Some("Answer on your phone"));
        assert_eq!(on_your_phone("started"), Some("Join on your phone"));
        for over in ["missed", "answered", "unanswered", ""] {
            assert_eq!(on_your_phone(over), None, "{over}");
        }
    }

    #[test]
    fn rings_in_words() {
        let w = ring_words(&Ring::Direct { name: "Ada".into(), video: false });
        assert_eq!((w.title.as_str(), w.body.as_str()), ("Ada", "Incoming voice call"));
        assert_eq!(ring_words(&Ring::Direct { name: " ".into(), video: true }).body, "Incoming video call");
        assert_eq!(ring_words(&Ring::Direct { name: " ".into(), video: true }).title, "Someone");
        let g = ring_words(&Ring::Group { from: "Ada".into(), place: "Lounge".into(), server: Some("Night Owls".into()) });
        assert_eq!((g.title.as_str(), g.body.as_str()), ("Lounge / Night Owls", "Ada is calling you"));
        assert_eq!(ring_words(&Ring::Group { from: "Ada".into(), place: "".into(), server: None }).title, "Group call");
        assert_eq!(place_label("Family", None), "Family");
        assert_eq!(place_label("Family", Some(" ")), "Family");
    }

    #[test]
    fn a_direct_calls_status() {
        assert_eq!(direct_status("starting", false, 0), "Calling…");
        assert_eq!(direct_status("outgoing", false, 0), "Calling…");
        assert_eq!(direct_status("ringing", false, 0), "Ringing…");
        assert_eq!(direct_status("connecting", false, 0), "Connecting…");
        assert_eq!(direct_status("connected", false, 62_000), "Connected · 1:02");
        assert_eq!(direct_status("incoming", false, 0), "Incoming voice call");
        assert_eq!(direct_status("incoming", true, 0), "Incoming video call · you'll answer with voice");
        assert_eq!(direct_status("", false, 0), "");
    }

    #[test]
    fn reactions_in_our_video() {
        assert_eq!(video_react(false, true, true), None, "not before it's connected");
        assert_eq!(video_react(true, false, true), None, "not where we can't send video");
        assert_eq!(video_react(true, true, true), Some(VideoReact { hint: None }));
        assert_eq!(video_react(true, true, false), Some(VideoReact { hint: Some(VIDEO_REACTION_HINT.text()) }));
    }

    #[test]
    fn why_group_calls_end() {
        assert_eq!(group_end_words("DeviceExplicitlyDisconnected"), None);
        assert_eq!(group_end_words("HasMaxDevices").as_deref(), Some("The call is full"));
        assert_eq!(group_end_words("SfuClientFailedToJoin").as_deref(), Some("Couldn't connect to the call"));
        assert_eq!(group_end_words("SomethingNew").as_deref(), Some("Disconnected from the call"));
        // The call server's answer, when the engine saw it.
        assert_eq!(group_end_words("SfuClientFailedToJoin/400").as_deref(), Some("Couldn't join: Signal's call server refused the request (400)"));
        assert_eq!(group_end_words("SfuClientFailedToJoin/403").as_deref(), Some("Couldn't join: Signal's call server didn't let you in (403)"));
        assert_eq!(group_end_words("SfuClientFailedToJoin/502").as_deref(), Some("Couldn't join: Signal's call server had a problem (502)"));
        assert_eq!(group_end_words("SfuClientFailedToJoin/418").as_deref(), Some("Couldn't join: Signal's call server said 418"));
        assert_eq!(group_end_words("SfuClientFailedToJoin/x").as_deref(), Some("Disconnected from the call"));
        assert_eq!(join_wait_words("Couldn't join", 7_200), "Couldn't join. Try again in 8s");
        assert_eq!(join_wait_words("Couldn't join", 90_000), "Couldn't join. Try again in 1m");
    }

    #[test]
    fn call_links() {
        assert_eq!(parse_call_link(" https://signal.link/call/#key=bcdf-ghkm "), Some("bcdf-ghkm".into()));
        assert_eq!(parse_call_link("HTTPS://SIGNAL.LINK/CALL/#key=BCDF-ghkm&epoch=1"), Some("bcdf-ghkm".into()));
        assert_eq!(parse_call_link("https://signal.link/call/#epoch=2&key=bcdf"), Some("bcdf".into()));
        assert_eq!(parse_call_link("https://signal.link/call/#key="), None);
        assert_eq!(parse_call_link("https://example.com/?u=https://signal.link/call/#key=bcdf"), None);
        assert_eq!(parse_call_link("signal.link/call/#key=bcdf"), Some("bcdf".into()), "typed without its scheme");
        assert_eq!(parse_call_link("http://signal.link/call/#key=bcdf"), None);
        assert_eq!(parse_call_link("https://signal.group/#abc"), None);
        assert_eq!(parse_call_link(""), None);
        assert_eq!(link_title("  Book club "), "Book club");
        assert_eq!(link_title(" "), "Call link");
    }
}
