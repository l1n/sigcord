//! Calls for the apps.
//!
//! Under real Signal the phone's own RingRTC runs the call (Signal's
//! ringrtc-android / SignalRingRTC, from Kotlin and Swift). Core carries the
//! signaling: incoming call messages come to the app as `call_signal` events,
//! and the app sends RingRTC's with `call_signal_send`. `call_keys`,
//! `call_relays`, `group_call_auth`, and for call links `call_link_auth
//! {root_key b64}` → {presentation, endorsement_public_key} and
//! `call_link_create_auth {root_key, room_id}` → {presentation,
//! public_params} (all b64) are what RingRTC asks for; `call_log`
//! writes the chat's call line when a call ends.
//!
//! Core keeps the admin passkeys of links we made: `call_link_keep {room_id,
//! admin}` before the link is made, `call_link_admin {room_id}` → admin or
//! null to join it, and `call_links_move_in {keys: {room_id: admin}}` →
//! [room_id] for those an earlier build kept in the phone's preferences: the
//! rooms core has read back, which may go from there (call_link_keys.dart).
//!
//! The links we made are `call_links {ask}` (core's `client::LinkAsk`: list,
//! to_read, read, made, start, done, remove). Core never asks the call
//! server itself on a phone: between `start` and `done` (and `to_read` and
//! `read`) the phone's RingRTC does, answering `{info}`, `{deleted: true}`
//! or `{fail: {status} | "offline" | {other: words}}`. In the demo that's
//! `call_link_ask {link, admin?, change?}`.
//!
//! In the demo, core's `DemoCalls` acts calls out (`call_place`, `call_accept`,
//! `call_busy {peer, call}` (turned away: core's call state says), …; `demo_call_video_by {who, video, presenting}` and `demo_call_remote_video
//! {on, screen}` turn make-believe cameras and screens on, whose pictures the
//! apps draw), sending `call` events in the shape the native side should use too:
//!
//! ```text
//! {"type":"call","event":"phase","peer":aci,"call":"<id>","phase":"incoming"|"outgoing"|
//!   "ringing"|"connecting"|"connected"|"ended"|"rejected"|"concluded","video":bool,"reason":str}
//! {"type":"call","event":"group","group":b64,"phase":"connecting"|"joining"|"waiting"|"joined"|
//!   "reconnecting"|"left"|"ended","reason":str}
//! {"type":"call","event":"group_people","group":b64,"people":[{"aci":aci,"muted":bool,"demux":u32,"video":bool,"presenting":bool}]}
//! {"type":"call","event":"reactions","group":b64,"reactions":[{"aci":aci,"value":"🎉"}]}
//! {"type":"call","event":"remote_audio"|"remote_video"|"remote_sharing_screen","peer":aci,"on":bool}
//! {"type":"call","event":"raised_hands","group":b64,"hands":[aci]}
//! {"type":"call","event":"join_requests","group":b64,"who":[aci]}   (only to the link's admin)
//! {"type":"call","event":"muted_by","group":b64,"by":aci}
//! {"type":"call","event":"speaking","group":b64,"who":[aci]}   (who's talking now; sent on change)
//! {"type":"call","event":"group_ring","group":b64,"ring":"<id>","from":aci,
//!   "update":"requested"|"expired"|"acceptedelsewhere"|"declinedelsewhere"|"busy"|"cancelled"}
//! ```
//!
//! Call ids are strings: they're random 64-bit numbers, past what a JSON
//! number keeps whole in every language.

use super::{Req, Session, B64};
use base64::Engine as _;
use guild_core::backend::{CallSignal, HangupKind};
use guild_core::calls::{CallControl, CallEvent, CallPhase, DemoCalls, GroupCallPhase};
use guild_core::client::{group_id, CallSignalEvent};
use guild_core::{Aci, Client};
use serde_json::{json, Value};
use std::sync::Arc;

fn hangup_name(k: HangupKind) -> &'static str {
    match k {
        HangupKind::Normal => "normal",
        HangupKind::Accepted => "accepted",
        HangupKind::Declined => "declined",
        HangupKind::Busy => "busy",
        HangupKind::NeedPermission => "need_permission",
    }
}

// Not translated: the app's own mistake.
fn hangup_of(s: &str) -> anyhow::Result<HangupKind> {
    Ok(match s {
        "normal" => HangupKind::Normal,
        "accepted" => HangupKind::Accepted,
        "declined" => HangupKind::Declined,
        "busy" => HangupKind::Busy,
        "need_permission" => HangupKind::NeedPermission,
        other => anyhow::bail!("unknown hangup kind {other:?}"),
    })
}

pub(crate) fn signal_json(s: &CallSignal) -> Value {
    match s {
        CallSignal::Offer { id, video, opaque } => {
            json!({"kind": "offer", "id": id.to_string(), "video": video, "opaque": B64.encode(opaque)})
        }
        CallSignal::Answer { id, opaque } => json!({"kind": "answer", "id": id.to_string(), "opaque": B64.encode(opaque)}),
        CallSignal::Ice { id, candidates } => {
            json!({"kind": "ice", "id": id.to_string(), "candidates": candidates.iter().map(|c| B64.encode(c)).collect::<Vec<_>>()})
        }
        CallSignal::Busy { id } => json!({"kind": "busy", "id": id.to_string()}),
        CallSignal::Hangup { id, kind, device } => {
            json!({"kind": "hangup", "id": id.to_string(), "hangup": hangup_name(*kind), "device": device})
        }
        CallSignal::Opaque { data, urgent } => json!({"kind": "opaque", "data": B64.encode(data), "urgent": urgent}),
    }
}

// Not translated: the app's own mistake.
pub(crate) fn signal_of(v: &Value) -> anyhow::Result<CallSignal> {
    let s = |k: &str| v[k].as_str().ok_or_else(|| anyhow::anyhow!("call signal needs {k:?}"));
    let id = || -> anyhow::Result<u64> { Ok(s("id")?.parse()?) };
    let bytes = |k: &str| -> anyhow::Result<Vec<u8>> { Ok(B64.decode(s(k)?)?) };
    Ok(match s("kind")? {
        "offer" => CallSignal::Offer { id: id()?, video: v["video"].as_bool().unwrap_or(false), opaque: bytes("opaque")? },
        "answer" => CallSignal::Answer { id: id()?, opaque: bytes("opaque")? },
        "ice" => CallSignal::Ice {
            id: id()?,
            candidates: v["candidates"]
                .as_array()
                .ok_or_else(|| anyhow::anyhow!("ice needs candidates"))?
                .iter()
                .map(|c| Ok(B64.decode(c.as_str().unwrap_or_default())?))
                .collect::<anyhow::Result<_>>()?,
        },
        "busy" => CallSignal::Busy { id: id()? },
        "hangup" => CallSignal::Hangup {
            id: id()?,
            kind: hangup_of(v["hangup"].as_str().unwrap_or("normal"))?,
            device: v["device"].as_u64().unwrap_or(0) as u32,
        },
        "opaque" => CallSignal::Opaque { data: bytes("data")?, urgent: v["urgent"].as_bool().unwrap_or(false) },
        other => anyhow::bail!("unknown call signal {other:?}"),
    })
}

pub(crate) fn signal_event_json(e: &CallSignalEvent) -> Value {
    json!({
        "type": "call_signal",
        "peer": e.peer.0,
        "device": e.device,
        "at": e.at,
        "to_device": e.to_device,
        "signal": signal_json(&e.signal),
    })
}

fn phase_json(p: &CallPhase) -> (&'static str, Option<bool>, Option<&str>) {
    match p {
        CallPhase::Incoming { video } => ("incoming", Some(*video), None),
        CallPhase::Outgoing { video } => ("outgoing", Some(*video), None),
        CallPhase::Ringing => ("ringing", None, None),
        CallPhase::Connecting => ("connecting", None, None),
        CallPhase::Connected => ("connected", None, None),
        CallPhase::Ended(r) => ("ended", None, Some(r)),
        CallPhase::Rejected(r) => ("rejected", None, Some(r)),
        CallPhase::Concluded => ("concluded", None, None),
    }
}

fn group_phase_json(p: &GroupCallPhase) -> (&'static str, Option<&str>) {
    match p {
        GroupCallPhase::Connecting => ("connecting", None),
        GroupCallPhase::Joining => ("joining", None),
        GroupCallPhase::Waiting => ("waiting", None),
        GroupCallPhase::Joined => ("joined", None),
        GroupCallPhase::Reconnecting => ("reconnecting", None),
        GroupCallPhase::Left => ("left", None),
        GroupCallPhase::Ended(r) => ("ended", Some(r)),
    }
}

pub(crate) fn event_json(e: &CallEvent) -> Value {
    let mut v = match e {
        CallEvent::Phase { peer, call, phase } => {
            let (name, video, reason) = phase_json(phase);
            let mut v = json!({"event": "phase", "peer": peer.0, "call": call.to_string(), "phase": name});
            if let Some(video) = video {
                v["video"] = json!(video);
            }
            if let Some(r) = reason {
                v["reason"] = json!(r);
            }
            v
        }
        CallEvent::Group { group, phase } => {
            let (name, reason) = group_phase_json(phase);
            let mut v = json!({"event": "group", "group": group.to_base64(), "phase": name});
            if let Some(r) = reason {
                v["reason"] = json!(r);
            }
            v
        }
        CallEvent::GroupPeople { group, people } => json!({
            "event": "group_people",
            "group": group.to_base64(),
            "people": people.iter().map(|p| json!({"aci": p.who.0, "muted": p.muted, "demux": p.demux, "video": p.video, "presenting": p.presenting})).collect::<Vec<_>>(),
        }),
        CallEvent::Reactions { group, reactions } => json!({
            "event": "reactions",
            "group": group.to_base64(),
            "reactions": reactions.iter().map(|(a, v)| json!({"aci": a.0, "value": v})).collect::<Vec<_>>(),
        }),
        CallEvent::RemoteAudio { peer, on } => json!({"event": "remote_audio", "peer": peer.0, "on": on}),
        CallEvent::RemoteVideo { peer, on } => json!({"event": "remote_video", "peer": peer.0, "on": on}),
        CallEvent::RemoteSharingScreen { peer, on } => json!({"event": "remote_sharing_screen", "peer": peer.0, "on": on}),
        CallEvent::RaisedHands { group, hands } => json!({
            "event": "raised_hands",
            "group": group.to_base64(),
            "hands": hands.iter().map(|a| a.0.clone()).collect::<Vec<_>>(),
        }),
        CallEvent::MutedBy { group, by } => json!({"event": "muted_by", "group": group.to_base64(), "by": by.0}),
        CallEvent::GroupRing { group, ring, from, update } => json!({
            "event": "group_ring",
            "group": group.to_base64(),
            "ring": ring.to_string(),
            "from": from.0,
            "update": format!("{update:?}").to_lowercase(),
        }),
        CallEvent::JoinRequests { group, who } => json!({
            "event": "join_requests",
            "group": group.to_base64(),
            "who": who.iter().map(|a| a.0.clone()).collect::<Vec<_>>(),
        }),
        CallEvent::Speaking { group, who } => json!({
            "event": "speaking",
            "group": group.to_base64(),
            "who": who.iter().map(|a| a.0.clone()).collect::<Vec<_>>(),
        }),
    };
    v["type"] = json!("call");
    v
}

/// Forward core's incoming call messages to the app.
pub(crate) fn forward_signals(s: &Session, client: &Client) {
    let tx = s.tx.clone();
    let mut sub = client.call_signals();
    s.rt.spawn(async move {
        while let Some(e) = sub.recv().await {
            if tx.send(signal_event_json(&e).to_string()).is_err() {
                break;
            }
        }
    });
}

/// The demo's calls, started (and their events forwarded) on first use.
// Not translated: the app's own mistake.
fn demo_calls(s: &Arc<Session>, c: &Client) -> anyhow::Result<Arc<DemoCalls>> {
    anyhow::ensure!(s.demo.lock().unwrap().is_some(), "calls run in the phone's RingRTC under Signal: use call_signal_send");
    let mut slot = s.calls.lock().unwrap();
    if let Some(d) = slot.as_ref() {
        return Ok(d.clone());
    }
    let d = {
        let _rt = s.rt.enter();
        Arc::new(DemoCalls::new(c.clone()))
    };
    // Voice channels in use, as the demo's people would have them. The
    // stores' pictures seat their own.
    if !s.for_pictures() {
        d.seat_regulars();
    }
    d.seed_links();
    let tx = s.tx.clone();
    let mut ev = d.events();
    s.rt.spawn(async move {
        while let Some(e) = ev.recv().await {
            if tx.send(event_json(&e).to_string()).is_err() {
                break;
            }
        }
    });
    *slot = Some(d.clone());
    Ok(d)
}

// Not translated: the app's own mistake.
fn call_id(s: &str) -> anyhow::Result<u64> {
    s.parse().map_err(|_| anyhow::anyhow!("bad call id {s:?}"))
}

/// The call requests (see the module docs).
pub(crate) fn handle(s: &Arc<Session>, c: &Client, req: Req) -> anyhow::Result<Value> {
    let rt = &s.rt;
    Ok(match req {
        Req::CallSignalSend { peer, to_device, signal } => {
            rt.block_on(c.send_call_signal(&Aci(peer), to_device, signal_of(&signal)?))?;
            Value::Null
        }
        Req::CallKeys { peer } => {
            let k = rt.block_on(c.call_keys(&Aci(peer)))?;
            json!({"ours": B64.encode(&k.ours), "theirs": B64.encode(&k.theirs), "device": k.device})
        }
        Req::CallRelays => {
            let relays = rt.block_on(c.call_relays())?;
            json!(relays
                .iter()
                .map(|r| json!({
                    "username": r.username,
                    "password": r.password,
                    "urls": r.urls,
                    "urls_with_ips": r.urls_with_ips,
                    "hostname": r.hostname,
                }))
                .collect::<Vec<_>>())
        }
        Req::GroupCallAuth { group } => {
            let a = rt.block_on(c.group_call_auth(&group_id(&group)?))?;
            json!({
                "proof": B64.encode(&a.proof),
                "members": a.members.iter().map(|(aci, id)| json!({"aci": aci.0, "id": B64.encode(id)})).collect::<Vec<_>>(),
                "device": a.device,
                "sfu_url": guild_core::calls::SIGNAL_SFU,
            })
        }
        Req::CallLinkAuth { root_key } => {
            let a = rt.block_on(c.call_link_auth(&B64.decode(root_key)?))?;
            json!({
                "presentation": B64.encode(&a.presentation),
                "endorsement_public_key": B64.encode(&a.endorsement_public_key),
                "sfu_url": guild_core::calls::SIGNAL_SFU,
            })
        }
        Req::CallLinkCreateAuth { root_key, room_id } => {
            let a = rt.block_on(c.call_link_create_auth(&B64.decode(root_key)?, &B64.decode(room_id)?))?;
            json!({"presentation": B64.encode(&a.presentation), "public_params": B64.encode(&a.public_params)})
        }
        Req::CallLinkKeep { room_id, admin } => {
            c.keep_link_passkey(&group_id(&room_id)?, &B64.decode(admin)?).map_err(|e| {
                tracing::warn!("a new call link's passkey: {e}");
                anyhow::anyhow!(guild_core::calls::words::LINK_NOT_KEPT)
            })?;
            Value::Null
        }
        Req::CallLinkAdmin { room_id } => json!(c.link_passkey(&group_id(&room_id)?)?.map(|p| B64.encode(p))),
        Req::CallLinksMoveIn { keys } => {
            // One that can't be read isn't answered, so it stays where it is.
            let (rooms, found): (Vec<_>, Vec<_>) = keys
                .into_iter()
                .filter_map(|(room, admin)| {
                    let key = (group_id(&room).ok()?, B64.decode(admin).ok().filter(|p| !p.is_empty())?);
                    Some((room, key))
                })
                .unzip();
            let kept = c.keep_link_passkeys(&found)?;
            json!(rooms.iter().zip(kept).filter(|(_, k)| *k).map(|(r, _)| r).collect::<Vec<_>>())
        }
        Req::CallLog { peer, call, at, outgoing, accepted, reason } => {
            rt.block_on(guild_core::calls::log_call(c, &Aci(peer), call_id(&call)?, at, outgoing, accepted, &reason));
            Value::Null
        }
        Req::CallPlace { peer } => {
            let d = demo_calls(s, c)?;
            d.begin(false);
            let id = rt.block_on(d.place(&Aci(peer))).map_err(anyhow::Error::msg)?;
            json!(id.to_string())
        }
        Req::CallAccept { call } => {
            let d = demo_calls(s, c)?;
            d.begin(false);
            d.accept(call_id(&call)?);
            Value::Null
        }
        Req::CallHangup => {
            demo_calls(s, c)?.hangup();
            Value::Null
        }
        Req::CallBusy { peer, call } => {
            demo_calls(s, c)?.busy(&Aci(peer), call_id(&call)?);
            Value::Null
        }
        Req::CallMute { muted } => {
            demo_calls(s, c)?.set_muted(muted);
            Value::Null
        }
        Req::CallJoinGroup { group, muted } => {
            let d = demo_calls(s, c)?;
            d.begin(muted);
            rt.block_on(d.join_group(&group_id(&group)?)).map_err(anyhow::Error::msg)?;
            Value::Null
        }
        Req::CallLeaveGroup => {
            demo_calls(s, c)?.leave_group();
            Value::Null
        }
        Req::CallPeekGroup { group } => {
            let d = demo_calls(s, c)?;
            let people = rt.block_on(d.peek_group(&group_id(&group)?)).map_err(anyhow::Error::msg)?;
            json!(people.iter().map(|a| a.0.clone()).collect::<Vec<_>>())
        }
        Req::CallReact { value } => {
            demo_calls(s, c)?.react(&value);
            Value::Null
        }
        Req::CallRaiseHand { raise } => {
            demo_calls(s, c)?.raise_hand(raise);
            Value::Null
        }
        Req::CallRemoteMute { aci } => {
            demo_calls(s, c)?.remote_mute(&Aci(aci));
            Value::Null
        }
        Req::CallLinkCreate { name } => {
            link_json(&rt.block_on(demo_calls(s, c)?.create_call_link(&name)).map_err(anyhow::Error::msg)?)
        }
        // The demo's call server: look a link up, or change it. As the
        // phones' engines answer (`client::LinkAnswer`).
        Req::CallLinkAsk { link, admin, change } => {
            let d = demo_calls(s, c)?;
            let answer = match change {
                Some(change) => rt.block_on(d.change_call_link(&link, &B64.decode(admin.unwrap_or_default())?, &change)),
                None => rt.block_on(d.read_call_link(&link)).map(Some),
            };
            match answer {
                Ok(Some(info)) => json!({"info": link_json(&info)}),
                Ok(None) => json!({"deleted": true}),
                Err(fail) => json!({"fail": fail}),
            }
        }
        Req::CallLinks { ask } => {
            // The demo's links are there from the first look.
            if s.demo.lock().unwrap().is_some() {
                demo_calls(s, c)?;
            }
            let _rt = rt.enter();
            c.link_ask(ask).map_err(anyhow::Error::msg)?
        }
        Req::CallAnswerRequest { aci, let_in } => {
            demo_calls(s, c)?.answer_request(&Aci(aci), let_in);
            Value::Null
        }
        Req::CallRemove { aci, block } => {
            demo_calls(s, c)?.remove_from_call(&Aci(aci), block);
            Value::Null
        }
        Req::CallLinkJoin { link } => {
            let d = demo_calls(s, c)?;
            d.begin(false);
            json!(rt.block_on(d.join_call_link(&link)).map_err(anyhow::Error::msg)?.to_base64())
        }
        Req::Soundboard => json!(guild_core::soundboard::SOUNDS.iter().map(|s| json!({"emoji": s.emoji, "name": s.name})).collect::<Vec<_>>()),
        Req::SoundWav { emoji } => {
            // Not translated: the app's own mistake.
            json!(B64.encode(guild_core::soundboard::wav(&emoji).ok_or_else(|| anyhow::anyhow!("no such sound"))?))
        }
        Req::DemoCallHandBy { who, raised } => {
            demo_calls(s, c)?.group_hand_by(&Aci(who), raised);
            Value::Null
        }
        Req::CallRingGroup => {
            demo_calls(s, c)?.ring_group();
            Value::Null
        }
        Req::CallDeclineRing { group, ring } => {
            demo_calls(s, c)?.decline_ring(&group_id(&group)?, ring.parse()?);
            Value::Null
        }
        Req::DemoCallGroupRing { group, who } => json!(demo_calls(s, c)?.ring_from(&group_id(&group)?, &Aci(who)).to_string()),
        Req::DemoCallSpeaking { who, on } => {
            demo_calls(s, c)?.group_speaking_by(&Aci(who), on);
            Value::Null
        }
        Req::DemoCallMuteMeBy { who } => {
            demo_calls(s, c)?.group_mute_me_by(&Aci(who));
            Value::Null
        }
        Req::DemoCallReactBy { who, value } => {
            demo_calls(s, c)?.group_react_by(&Aci(who), &value);
            Value::Null
        }
        Req::DemoCallRing { peer } => json!(demo_calls(s, c)?.ring(&Aci(peer)).to_string()),
        Req::DemoCallRemoteMuted { muted } => {
            demo_calls(s, c)?.remote_muted(muted);
            Value::Null
        }
        Req::DemoCallSeat { group, who } => {
            demo_calls(s, c)?.seat(&group_id(&group)?, &Aci(who));
            Value::Null
        }
        Req::DemoCallJoinBy { who, muted } => {
            demo_calls(s, c)?.group_join_by(&Aci(who), muted);
            Value::Null
        }
        Req::DemoCallRemoteEnd { reason } => {
            demo_calls(s, c)?.remote_end(&reason);
            Value::Null
        }
        // Make-believe video: only the flags (and events) change here; the
        // apps draw their own test patterns for it.
        Req::DemoCallVideoBy { who, video, presenting } => {
            demo_calls(s, c)?.group_video_by(&Aci(who), video, presenting);
            Value::Null
        }
        Req::DemoCallRemoteVideo { on, screen } => {
            demo_calls(s, c)?.remote_video(on, screen);
            Value::Null
        }
        // Not translated: the app's own mistake.
        other => anyhow::bail!("not a call request: {other:?}"),
    })
}

/// A call link, for Dart: its room as a group id (its call's events).
fn link_json(l: &guild_core::calls::CallLinkInfo) -> Value {
    json!({
        "link": l.link,
        "name": l.name,
        "approval": l.approval,
        "revoked": l.revoked,
        "expires_at": l.expires_at,
        "room": l.room.to_base64(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signals_round_trip() {
        for sig in [
            CallSignal::Offer { id: u64::MAX, video: true, opaque: vec![1, 2, 3] },
            CallSignal::Answer { id: 7, opaque: vec![] },
            CallSignal::Ice { id: 8, candidates: vec![vec![9], vec![10, 11]] },
            CallSignal::Busy { id: 9 },
            CallSignal::Hangup { id: 10, kind: HangupKind::NeedPermission, device: 3 },
            CallSignal::Opaque { data: vec![0xff; 40], urgent: true },
        ] {
            assert_eq!(signal_of(&signal_json(&sig)).unwrap(), sig);
        }
        assert!(signal_of(&json!({"kind": "offer", "id": "1"})).is_err());
        assert!(signal_of(&json!({"kind": "wave", "id": "1"})).is_err());
    }

    /// A busy the phone's RingRTC sends (`call_signal_send`) turns the
    /// call away, and core writes its line as missed at once, as the
    /// desktop's guild-calls gets (docs/design/calls.md, One call at a
    /// time).
    #[test]
    fn a_busy_sent_is_missed_at_once() {
        use crate::{call, next_change, start_session, stop};
        let ok = |h: u64, req: Value| -> Value {
            let out: Value = serde_json::from_str(&call(h, &req.to_string())).unwrap();
            assert!(out.get("err").is_none(), "{req} -> {out}");
            out["ok"].clone()
        };
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, std::time::Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let servers = ok(h, json!({"method": "servers"}));
        let sid = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].clone();
        let members = ok(h, json!({"method": "members", "server": sid}));
        let ada = members["sections"].as_array().unwrap().iter().flat_map(|s| s["members"].as_array().unwrap().iter()).find(|m| m["name"] == "Ada").unwrap()["aci"].clone();
        let dm = ok(h, json!({"method": "open_dm", "member": ada}));
        let lines = || -> Vec<Value> { ok(h, json!({"method": "messages", "group": dm, "limit": 20})).as_array().unwrap().iter().filter(|m| !m["call"].is_null()).cloned().collect() };
        assert!(lines().is_empty());
        ok(h, json!({"method": "call_signal_send", "peer": ada, "signal": {"kind": "busy", "id": "18446744073709551610"}}));
        let l = lines();
        assert_eq!(l.len(), 1, "{l:?}");
        assert_eq!((l[0]["call"]["state"].as_str(), l[0]["call"]["outgoing"].as_bool()), (Some("missed"), Some(false)), "{l:?}");
        // Anything else sent writes nothing.
        ok(h, json!({"method": "call_signal_send", "peer": ada, "signal": {"kind": "hangup", "id": "5", "hangup": "normal"}}));
        assert_eq!(lines().len(), 1);
        stop(h);
    }
}
