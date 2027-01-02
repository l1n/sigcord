//! The calls' state for the phone, as the desktop holds it
//! (guild_core::calls::GroupCallState: the group call, its rings and the
//! 1:1 call), its 1:1 call log tracker, and the calls' words: JSON in, JSON
//! out, through `sg_pure` (and `sg_call`) with no session, since the
//! phone's call events come from Kotlin and Swift. Dart keeps the state
//! between steps (lib/calls.dart's CallController).
//!
//! ```text
//! call_state {state?, me?, input | event, around?, now} → {state, actions, view}
//!   (input: {input: "join", group, stage?, ring?} | {input: "place", peer} |
//!   {input: "accept"} | {input: "hangup"} | … (guild_core::calls::CallInput);
//!   event: a call event in the bridge's shapes; around: {blocked, dnd})
//! call_log_track {log?, event, now} → {log, line}
//! call_screen {state, names?, speaker?, now} → the call over the lock
//!   screen ({key, title, status, bad, ringing, buttons: [{id, label, on}],
//!   tick}) or null; names: {people: {aci: name}, places: {group: {place,
//!   server?}}}
//! ring_words {ring: {direct: {name, video}} | {group: {from, place, server?}}} → {title, body}
//! call_place_label {channel, server?} → "Lounge / Night Owls", "Family", "Group call"
//! call_status {phase, video, elapsed} → "Calling…", "Connected · 0:42"
//! video_react {connected, can_video, sending} → {hint} or null
//! ```
//!
//! Vectors: crates/guild-core/tests/vectors/<method>.json (pure.rs's test
//! runs them through `sg_pure`).

use crate::refusal::bad_request;
use guild_core::calls::{door, words};
use serde_json::{json, Value};

/// The methods answered here.
pub(crate) const METHODS: [&str; 7] = ["call_state", "call_log_track", "call_screen", "ring_words", "call_place_label", "call_status", "video_react"];

/// One of ours, answered; None for every other method.
// Not translated: the app's own mistake.
pub(crate) fn route(request: &str) -> Option<String> {
    // Most pure calls aren't ours: don't read them twice.
    if !METHODS.iter().any(|m| request.contains(m)) {
        return None;
    }
    let v: Value = serde_json::from_str(request).ok()?;
    let bad = |k: &str| format!("{k} missing");
    let b = |k: &str| v[k].as_bool().ok_or_else(|| bad(k));
    let r = match v.get("method")?.as_str()? {
        "call_state" => door::step_json(&v),
        "call_log_track" => door::log_json(&v),
        "call_screen" => door::screen_json(&v),
        "ring_words" => serde_json::from_value::<words::Ring>(v["ring"].clone()).map(|r| json!(words::ring_words(&r))).map_err(|e| format!("ring: {e}")),
        "call_place_label" => v["channel"].as_str().ok_or_else(|| bad("channel")).map(|c| json!(words::place_label(c, v["server"].as_str()))),
        "call_status" => v["phase"].as_str().ok_or_else(|| bad("phase")).and_then(|p| Ok(json!(words::direct_status(p, b("video")?, v["elapsed"].as_u64().unwrap_or(0))))),
        "video_react" => (|| Ok(json!(words::video_react(b("connected")?, b("can_video")?, b("sending")?))))(),
        _ => return None,
    };
    Some(match r {
        Ok(ok) => json!({"ok": ok}),
        Err(e) => json!({"err": bad_request(e).to_string()}),
    }
    .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calls::event_json;
    use guild_core::calls::{door::event_of_json, CallEvent, CallPerson, CallPhase, GroupCallPhase, RingUpdate};
    use guild_core::ids::{Aci, GroupId};

    fn ask(req: Value) -> Value {
        serde_json::from_str(&crate::pure::pure(&req.to_string())).unwrap()
    }

    #[test]
    fn through_the_pure_door() {
        let g = GroupId([3; 32]).to_base64();
        let r = ask(json!({"method": "call_state", "me": "me", "input": {"input": "join", "group": g, "stage": {"speakers": ["ada"]}}, "now": 1}));
        assert_eq!(r["ok"]["actions"], json!([{"do": "join", "group": g, "muted": true}]), "{r}");
        let r = ask(json!({"method": "call_state", "state": r["ok"]["state"], "input": {"input": "toggle_mute"}, "now": 2}));
        assert_eq!(r["ok"]["actions"][0]["do"], "note");
        assert!(ask(json!({"method": "call_state", "now": 1}))["err"].as_str().unwrap().starts_with("bad request"));
        assert!(ask(json!({"method": "call_state", "me": "me", "input": {"input": "fly"}, "now": 1}))["err"].is_string());
        let r = ask(json!({"method": "call_log_track", "event": {"event": "phase", "peer": "ada", "call": "5", "phase": "outgoing"}, "now": 1}));
        assert_eq!(r["ok"]["line"], Value::Null);
        // sg_call answers them too.
        assert!(route(&json!({"method": "call_state", "me": "me", "now": 1}).to_string()).is_some());
        assert!(route(r#"{"method":"call_join_group"}"#).is_none());
    }

    /// A 1:1 call through the door, with an id past i64's range (as
    /// Kotlin and Swift write them): it comes back as the same text.
    #[test]
    fn a_direct_call_through_the_door() {
        let id = (u64::MAX - 3).to_string();
        let r = ask(json!({"method": "call_state", "me": "me", "event": {"event": "phase", "peer": "ada", "call": id, "phase": "incoming", "video": false}, "now": 1}));
        assert_eq!(r["ok"]["actions"], json!([{"do": "incoming_call", "peer": "ada", "video": false}]), "{r}");
        assert_eq!((r["ok"]["view"]["card"].as_str(), r["ok"]["view"]["notice"].as_str()), (Some("incoming"), Some("incoming")));
        let r = ask(json!({"method": "call_state", "state": r["ok"]["state"], "input": {"input": "accept"}, "now": 2}));
        assert_eq!(r["ok"]["actions"][0], json!({"do": "accept", "call": id}), "{r}");
        assert_eq!(r["ok"]["view"]["direct"]["status"], "Connecting…");
        let r = ask(json!({"method": "ring_words", "ring": {"direct": {"name": "Ada", "video": true}}}));
        assert_eq!(r["ok"], json!({"title": "Ada", "body": "Incoming video call"}));
        assert!(ask(json!({"method": "video_react", "connected": true}))["err"].is_string());
    }

    /// What the bridge sends, core reads back as the same event: the
    /// phone's events (Kotlin's and Swift's are in these shapes) reach the
    /// call state whole.
    #[test]
    fn the_bridges_events_read_back() {
        let g = GroupId([4; 32]);
        let (ada, me) = (Aci("ada".into()), Aci("me".into()));
        let events = vec![
            CallEvent::Phase { peer: ada.clone(), call: 12345678901234567, phase: CallPhase::Incoming { video: true } },
            CallEvent::Phase { peer: ada.clone(), call: 7, phase: CallPhase::Ended("Timeout".into()) },
            CallEvent::Phase { peer: ada.clone(), call: u64::MAX - 3, phase: CallPhase::Connected },
            CallEvent::RemoteAudio { peer: ada.clone(), on: false },
            CallEvent::RemoteVideo { peer: ada.clone(), on: true },
            CallEvent::RemoteSharingScreen { peer: ada.clone(), on: true },
            CallEvent::Group { group: g, phase: GroupCallPhase::Joined },
            CallEvent::Group { group: g, phase: GroupCallPhase::Ended("HasMaxDevices".into()) },
            CallEvent::GroupPeople { group: g, people: vec![CallPerson { who: ada.clone(), muted: true, demux: 9, video: true, presenting: true }] },
            CallEvent::RaisedHands { group: g, hands: vec![ada.clone(), me.clone()] },
            CallEvent::MutedBy { group: g, by: ada.clone() },
            CallEvent::Speaking { group: g, who: vec![ada.clone()] },
        ];
        let rings = [RingUpdate::Requested, RingUpdate::Expired, RingUpdate::AcceptedElsewhere, RingUpdate::DeclinedElsewhere, RingUpdate::Busy, RingUpdate::Cancelled]
            .map(|update| CallEvent::GroupRing { group: g, ring: -42, from: ada.clone(), update });
        for e in events.into_iter().chain(rings) {
            assert_eq!(event_of_json(&event_json(&e), &me).as_ref(), Some(&e), "{}", event_json(&e));
        }
    }

    #[test]
    fn each_has_vectors() {
        let dir = format!("{}/../../../crates/guild-core/tests/vectors", std::env::var("CARGO_MANIFEST_DIR").unwrap());
        for m in METHODS {
            let v: Value = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/{m}.json")).unwrap()).unwrap();
            assert_eq!(v["pure"], m);
        }
    }
}
