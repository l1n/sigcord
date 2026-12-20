//! The phone's way into [`GroupCallState`] (the calls we're in: a group's,
//! the rings, and a 1:1 call) and [`CallLog`]: JSON in, JSON out, with no
//! session (guild-ffi's `call_state` and `call_log_track`; the vectors in
//! tests/vectors run the same). The phone's call events come from Kotlin
//! and Swift in the bridge's shapes (guild-ffi's `calls::event_json`), so
//! they're read here.

use serde_json::{json, Value};

use super::call_log::CallLog;
use super::session::{people_of, Around, CallInput, GroupCallState};
use super::{CallEvent, CallPerson, CallPhase, GroupCallPhase, RingUpdate};
use crate::ids::{Aci, GroupId};

fn group_of(v: &Value) -> Option<GroupId> {
    GroupId::from_base64(v["group"].as_str()?).ok()
}

fn acis(v: &Value) -> Vec<Aci> {
    v.as_array().into_iter().flatten().filter_map(|a| a.as_str()).map(|a| Aci(a.into())).collect()
}

/// A number the bridge may send as a string (64-bit ids).
fn big(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_str()?.parse().ok())
}

/// A 1:1 call's id: unsigned 64-bit, as text (Kotlin's and Swift's
/// engines write them so), so past i64's range too.
fn call_id(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}

/// A call event as the bridge sends it (`{"event": "group", …}`), or None
/// for one the call state doesn't use. `me` is left out of `group_people`
/// (a phone's list has a line for each device, ours too).
pub fn event_of_json(v: &Value, me: &Aci) -> Option<CallEvent> {
    let s = |k: &str| v[k].as_str().unwrap_or("");
    Some(match s("event") {
        "phase" => {
            let reason = || s("reason").to_string();
            let video = v["video"].as_bool().unwrap_or(false);
            let phase = match s("phase") {
                "incoming" => CallPhase::Incoming { video },
                "outgoing" => CallPhase::Outgoing { video },
                "ringing" => CallPhase::Ringing,
                "connecting" => CallPhase::Connecting,
                "connected" => CallPhase::Connected,
                "ended" => CallPhase::Ended(reason()),
                "rejected" => CallPhase::Rejected(reason()),
                "concluded" => CallPhase::Concluded,
                _ => return None,
            };
            CallEvent::Phase { peer: Aci(s("peer").into()), call: call_id(&v["call"]).unwrap_or(0), phase }
        }
        "group" => {
            let phase = match s("phase") {
                "connecting" => GroupCallPhase::Connecting,
                "joining" => GroupCallPhase::Joining,
                "joined" => GroupCallPhase::Joined,
                "reconnecting" => GroupCallPhase::Reconnecting,
                "left" => GroupCallPhase::Left,
                "ended" => GroupCallPhase::Ended(s("reason").into()),
                _ => return None,
            };
            CallEvent::Group { group: group_of(v)?, phase }
        }
        "group_people" => {
            let devices: Vec<CallPerson> = v["people"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|p| CallPerson {
                    who: Aci(p["aci"].as_str().unwrap_or("").into()),
                    muted: p["muted"].as_bool().unwrap_or(false),
                    demux: p["demux"].as_u64().unwrap_or(0) as u32,
                    video: p["video"].as_bool().unwrap_or(false),
                    presenting: p["presenting"].as_bool().unwrap_or(false),
                })
                .collect();
            CallEvent::GroupPeople { group: group_of(v)?, people: people_of(&devices, me) }
        }
        "remote_audio" => CallEvent::RemoteAudio { peer: Aci(s("peer").into()), on: v["on"].as_bool()? },
        "remote_video" => CallEvent::RemoteVideo { peer: Aci(s("peer").into()), on: v["on"].as_bool()? },
        "remote_sharing_screen" => CallEvent::RemoteSharingScreen { peer: Aci(s("peer").into()), on: v["on"].as_bool()? },
        "raised_hands" => CallEvent::RaisedHands { group: group_of(v)?, hands: acis(&v["hands"]) },
        // `by` may be missing while the asker isn't known yet.
        "muted_by" => CallEvent::MutedBy { group: group_of(v)?, by: Aci(s("by").into()) },
        "speaking" => CallEvent::Speaking { group: group_of(v)?, who: acis(&v["who"]) },
        "group_ring" => {
            let update = match s("update") {
                "requested" => RingUpdate::Requested,
                "expired" => RingUpdate::Expired,
                "acceptedelsewhere" | "accepted_elsewhere" => RingUpdate::AcceptedElsewhere,
                "declinedelsewhere" | "declined_elsewhere" => RingUpdate::DeclinedElsewhere,
                "busy" | "busylocally" | "busyonanotherdevice" => RingUpdate::Busy,
                "cancelled" => RingUpdate::Cancelled,
                _ => return None,
            };
            CallEvent::GroupRing { group: group_of(v)?, ring: big(&v["ring"])?, from: Aci(s("from").into()), update }
        }
        _ => return None,
    })
}

/// What the phone draws besides the state: the call state's answers, at
/// `now` (ms).
pub fn view_json(s: &GroupCallState, now: u64) -> Value {
    let (speakers, audience) = s.stage_order();
    let phase = s.live.as_ref().map(|l| match &l.phase {
        GroupCallPhase::Connecting => "connecting",
        GroupCallPhase::Joining => "joining",
        GroupCallPhase::Joined => "joined",
        GroupCallPhase::Reconnecting => "reconnecting",
        GroupCallPhase::Left => "left",
        GroupCallPhase::Ended(_) => "ended",
    });
    json!({
        "group": s.live.as_ref().map(|l| l.group),
        "phase": phase.unwrap_or(""),
        "listener": s.listener(),
        "moderator": s.moderator(),
        "can_send_video": s.can_send_video(),
        "camera_refusal": s.video_refusal(false),
        "screen_refusal": s.video_refusal(true),
        "speaking": s.speaking_now(),
        "speakers": speakers,
        "audience": audience,
        "ring": s.ring_card().map(|r| json!({"group": r.group, "ring": r.ring.to_string(), "from": r.from})),
        "alerting": s.alerting,
        "direct": s.direct.live.as_ref().map(|l| json!({
            "peer": l.peer,
            "call": l.call.to_string(),
            "incoming": l.incoming,
            "video": l.video,
            "phase": l.phase.name(),
            "ringing_us": l.ringing_us(),
            "ours": l.ours(),
            "connected_at": l.connected_at,
            "muted": l.mute.mic_off(),
            "deafened": l.mute.deafened(),
            "remote_muted": l.remote_muted,
            "remote_video": l.remote_video,
            "remote_screen": l.remote_screen,
            "status": l.status(now),
        })),
        "ended": s.direct.ended.as_ref().map(|e| json!({"peer": e.peer, "phase": e.phase, "reason": e.reason, "incoming": e.incoming, "answered": e.answered, "bad": e.bad})),
        "card": s.card(),
        "notice": s.notice(),
        "busy": s.busy(),
        "tick": s.wants_tick(),
    })
}

/// `{state, me, input | event, around, now}` → `{state, actions, view}`.
/// `state` null (or missing) starts afresh, as `me`.
pub fn step_json(req: &Value) -> Result<Value, String> {
    let mut state: GroupCallState = match &req["state"] {
        Value::Null => GroupCallState::new(Aci(req["me"].as_str().ok_or("call_state: me or state")?.into())),
        v => serde_json::from_value(v.clone()).map_err(|e| format!("call_state: state: {e}"))?,
    };
    let around: Around = match &req["around"] {
        Value::Null => Around::default(),
        v => serde_json::from_value(v.clone()).map_err(|e| format!("call_state: around: {e}"))?,
    };
    let now = req["now"].as_u64().ok_or("call_state: now")?;
    let actions = if req["input"].is_object() {
        let input: CallInput = serde_json::from_value(req["input"].clone()).map_err(|e| format!("call_state: input: {e}"))?;
        state.on_input(input, &around, now)
    } else if req["event"].is_object() {
        match event_of_json(&req["event"], &state.me) {
            Some(e) => state.on_event(&e, &around, now),
            None => vec![],
        }
    } else {
        vec![]
    };
    Ok(json!({"state": state, "actions": actions, "view": view_json(&state, now)}))
}

/// `{log, event, now}` → `{log, line}`: a 1:1 call's phase (as the bridge
/// sends it) into the tracker; `line` is what to write, once it's over.
pub fn log_json(req: &Value) -> Result<Value, String> {
    let mut log: CallLog = match &req["log"] {
        Value::Null => CallLog::default(),
        v => serde_json::from_value(v.clone()).map_err(|e| format!("call_log_track: log: {e}"))?,
    };
    let now = req["now"].as_u64().ok_or("call_log_track: now")?;
    let line = match event_of_json(&req["event"], &Aci(String::new())) {
        Some(CallEvent::Phase { peer, call, phase }) => log.on_phase(&peer, call, &phase, now),
        _ => None,
    };
    // Ids as strings, as the bridge has them (Dart's ints are 64-bit, but
    // JSON elsewhere may not be).
    let line = line.map(|l| json!({"peer": l.call.peer, "call": l.call.call.to_string(), "at": l.call.at, "outgoing": l.call.outgoing, "accepted": l.call.accepted, "reason": l.reason}));
    Ok(json!({"log": log, "line": line}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_through_json() {
        let g = GroupId([1; 32]).to_base64();
        let r = step_json(&json!({"me": "me", "input": {"input": "join", "group": g, "stage": {"speakers": ["ada"]}}, "now": 5})).unwrap();
        assert_eq!(r["actions"], json!([{"do": "join", "group": g, "muted": true}]));
        assert_eq!(r["view"]["listener"], json!(true));
        assert_eq!(r["view"]["can_send_video"], json!(false));
        let r = step_json(&json!({"state": r["state"], "event": {"event": "group", "group": g, "phase": "joined"}, "now": 6})).unwrap();
        assert_eq!(r["view"]["phase"], json!("joined"));
        let r = step_json(&json!({"state": r["state"], "event": {"event": "group_ring", "group": GroupId([2; 32]).to_base64(), "ring": "12345678901234", "from": "ada", "update": "requested"}, "now": 7})).unwrap();
        assert_eq!(r["view"]["ring"]["ring"], json!("12345678901234"));
        assert_eq!(r["actions"][0]["do"], json!("ringing"));
        // Unknown events change nothing.
        let r2 = step_json(&json!({"state": r["state"], "event": {"event": "reactions"}, "now": 8})).unwrap();
        assert_eq!(r2["state"], r["state"]);
        assert!(step_json(&json!({"now": 1})).is_err());
    }

    #[test]
    fn a_phones_devices_are_people() {
        let g = GroupId([1; 32]).to_base64();
        let e = event_of_json(&json!({"event": "group_people", "group": g, "people": [{"aci": "me", "demux": 1}, {"aci": "ada", "muted": true, "demux": 2}, {"aci": "ada", "muted": true, "demux": 3, "video": true}]}), &Aci("me".into()));
        let Some(CallEvent::GroupPeople { people, .. }) = e else { panic!("{e:?}") };
        assert_eq!(people, vec![CallPerson { who: Aci("ada".into()), muted: true, demux: 3, video: true, presenting: false }]);
    }

    #[test]
    fn the_log_through_json() {
        let r = log_json(&json!({"event": {"event": "phase", "peer": "ada", "call": "77", "phase": "incoming"}, "now": 10})).unwrap();
        assert_eq!(r["line"], Value::Null);
        let r = log_json(&json!({"log": r["log"], "event": {"event": "phase", "peer": "ada", "call": "0", "phase": "ended", "reason": "Timeout"}, "now": 20})).unwrap();
        assert_eq!(r["line"], json!({"peer": "ada", "call": "77", "at": 10, "outgoing": false, "accepted": false, "reason": "Timeout"}));
    }
}
