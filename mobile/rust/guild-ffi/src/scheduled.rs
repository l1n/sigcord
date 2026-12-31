//! Messages to go later (`guild_core::scheduled`), for the phone.
//! `{"type":"scheduled"}` says to read the lists again.
//!
//! ```text
//! schedule {group, text?, files?, reply_to?: {group, author, sent_at}, thread?, view_once?, photos?, due} → id
//!   (as start_text / send_attachments take them; files: absolute paths,
//!   copied before this returns. A refusal is start_text's.)
//! scheduled {chat?, thread?} → {items: [View], bar, alert}
//!   (a chat's, a thread's, or everything; bar "" with none. Everything's has
//!   unreadable?: [line] too, what couldn't be read back)
//! unreadable_seen → null           (everything's list, closed: those lines were seen)
//! open_scheduled {id} → null       (before it's changed: it doesn't go meanwhile)
//! close_scheduled {id} → what to say, or null   (left as it was)
//! edit_scheduled {id, text} → what to say, or null
//! reschedule {id, due} → null
//! send_scheduled_now {id} → [the messages' timestamps]
//! delete_scheduled {id} → null
//! scheduled_leaving {leaving: "backup" | "move" | "moved" | "relink"} → Confirm, or null: nothing to ask
//! catch_up {seconds} → null once all that waited at Signal is in, or if it isn't by
//!   then, the Confirm the move asks before going on without it
//! delete_chat_ask {group, name} → Confirm: pure.rs's delete_chat_confirm, and what's
//!   scheduled in it going too
//! scheduled_reminders → [{id, at, remind_at, shown}]  (soonest first: when it's due, and
//!   the alarm's time, or for the system to show then where the app can't run; ask
//!   again as the app is left. shown: as notify_fold's)
//! ```
//!
//! and through `sg_pure` (times are {ms, offset}, as pure.rs's):
//!
//! ```text
//! schedule_probes {now} → [ms]     (whose offsets schedule_offers wants)
//! schedule_offers {now, probes?, clock24?} → [{at, label, night}]
//! schedule_label {at, now, clock24?} → "Tonight at 9:00 PM"
//! schedule_first_pick {now} → ms   (now: ms; where the picker opens)
//! schedule_refusal {now, due} → why it can't be then, or null   (both ms)
//! schedule_reminder → {title, body} (a reminder that can't say which chat)
//! schedule_words {runs: "computer" | "phone" | "open" | "unreminded"} → {schedule, pick, title, see_all,
//!   schedule_send, editing, reschedule, save, none, delete: Confirm, note}
//! ```

use crate::Session;
use guild_core::client::group_id;
use guild_core::ids::MessageRef;
use guild_core::scheduled::{self, Draft, Leaving, Runs};
use guild_core::when::Local;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum LaterReq {
    Schedule {
        group: String,
        #[serde(default)]
        text: String,
        #[serde(default)]
        files: Vec<String>,
        #[serde(default)]
        reply_to: Option<ReplyTo>,
        #[serde(default)]
        thread: Option<String>,
        #[serde(default)]
        view_once: bool,
        #[serde(default)]
        photos: Option<guild_core::photo_quality::Quality>,
        due: u64,
    },
    Scheduled {
        #[serde(default)]
        chat: Option<String>,
        #[serde(default)]
        thread: Option<String>,
    },
    OpenScheduled { id: u64 },
    CloseScheduled { id: u64 },
    EditScheduled { id: u64, text: String },
    Reschedule { id: u64, due: u64 },
    SendScheduledNow { id: u64 },
    DeleteScheduled { id: u64 },
    UnreadableSeen,
    ScheduledLeaving { leaving: Leaving },
    CatchUp { seconds: u64 },
    DeleteChatAsk { group: String, name: String },
    ScheduledReminders,
}

/// A message in the chat itself, or (a forum post's) where `group` says.
#[derive(Deserialize)]
struct ReplyTo {
    #[serde(default)]
    group: Option<String>,
    author: String,
    sent_at: u64,
}

const SESSION: [&str; 13] = [
    "schedule",
    "scheduled",
    "open_scheduled",
    "close_scheduled",
    "edit_scheduled",
    "reschedule",
    "send_scheduled_now",
    "delete_scheduled",
    "unreadable_seen",
    "scheduled_leaving",
    "catch_up",
    "delete_chat_ask",
    "scheduled_reminders",
];

/// One of these requests, answered; None for every other method.
pub(crate) fn session_route(s: &Arc<Session>, request: &str) -> Option<String> {
    let head: Value = serde_json::from_str(request).ok()?;
    if !SESSION.contains(&head.get("method")?.as_str()?) {
        return None;
    }
    Some(match serde_json::from_str(request).map_err(anyhow::Error::from).and_then(|r| handle(s, r)) {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => crate::refusal::err_json(&e),
    })
}

fn handle(s: &Arc<Session>, req: LaterReq) -> anyhow::Result<Value> {
    let c = s.client()?;
    Ok(match req {
        LaterReq::Schedule { group, text, files, reply_to, thread, view_once, photos, due } => {
            let group = group_id(&group)?;
            let reply_to = match reply_to {
                Some(r) => Some(MessageRef { group: r.group.as_deref().map(group_id).transpose()?.unwrap_or(group), author: crate::parse_aci(&r.author)?, sent_at: r.sent_at }),
                None => None,
            };
            json!(s.rt.block_on(c.schedule(&group, Draft { text, files, reply_to, thread, view_once, photos }, due))?)
        }
        LaterReq::Scheduled { chat, thread } => {
            let chat = chat.as_deref().map(group_id).transpose()?;
            json!(c.scheduled(chat.as_ref(), thread.as_deref()))
        }
        LaterReq::OpenScheduled { id } => json!(c.open_scheduled(id)?),
        LaterReq::CloseScheduled { id } => json!(c.close_scheduled(id)),
        LaterReq::EditScheduled { id, text } => json!(c.edit_scheduled(id, &text)?),
        LaterReq::Reschedule { id, due } => json!(c.reschedule(id, due)?),
        LaterReq::SendScheduledNow { id } => json!(c.send_scheduled_now(id)?),
        LaterReq::DeleteScheduled { id } => json!(c.delete_scheduled(id)?),
        LaterReq::UnreadableSeen => json!(c.unreadable_seen()),
        LaterReq::ScheduledLeaving { leaving } => json!(c.scheduled_leaving(leaving)),
        LaterReq::CatchUp { seconds } => {
            let through = s.rt.block_on(c.catch_up(std::time::Duration::from_secs(seconds.min(300))));
            json!((!through).then(guild_core::scheduled::leaving_behind))
        }
        LaterReq::DeleteChatAsk { group, name } => json!(c.delete_chat_ask(&group_id(&group)?, &name)),
        LaterReq::ScheduledReminders => json!(c.scheduled_reminders()),
    })
}

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    ScheduleProbes { now: Local },
    ScheduleOffers { now: Local, #[serde(default)] probes: Vec<Local>, #[serde(default)] clock24: bool },
    ScheduleLabel { at: Local, now: Local, #[serde(default)] clock24: bool },
    ScheduleFirstPick { now: u64 },
    ScheduleRefusal { now: u64, due: u64 },
    ScheduleReminder,
    ScheduleWords { runs: Runs },
}

pub(crate) const METHODS: [&str; 7] = ["schedule_probes", "schedule_offers", "schedule_label", "schedule_first_pick", "schedule_refusal", "schedule_reminder", "schedule_words"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::ScheduleProbes { now } => json!(scheduled::probes(now)),
        Req::ScheduleOffers { now, probes, clock24 } => json!(scheduled::offers(now, &probes, clock24)),
        Req::ScheduleLabel { at, now, clock24 } => json!(scheduled::label(at, now, clock24)),
        Req::ScheduleFirstPick { now } => json!(scheduled::first_pick(now)),
        Req::ScheduleRefusal { now, due } => json!(scheduled::time_refusal(now, due)),
        Req::ScheduleReminder => json!(scheduled::plain_reminder()),
        Req::ScheduleWords { runs } => json!(scheduled::words(runs)),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    /// Schedule, look, change and send one from the phone, on the demo.
    #[test]
    fn one_from_the_phone() {
        let h = crate::start(&json!({"mode": "demo", "live": false}).to_string()).unwrap();
        let ask = |req: Value| -> Value { serde_json::from_str(&crate::call(h, &req.to_string())).unwrap() };
        let ok = |req: Value| {
            let out = ask(req.clone());
            assert!(out.get("err").is_none(), "{req} -> {out}");
            out["ok"].clone()
        };
        let sid = ok(json!({"method": "servers"}))[1]["id"].clone();
        let tree = ok(json!({"method": "channels", "server": sid}));
        let g = tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap()).find(|c| c["can_send"] == true && c["kind"] == "text").expect("a channel")["group"].clone();
        let due = guild_core::ids::now_ms() + 3_600_000;
        let id = ok(json!({"method": "schedule", "group": g, "text": "**good** morning", "due": due}));
        let list = ok(json!({"method": "scheduled", "chat": g}));
        assert_eq!((&list["bar"], &list["alert"], &list["items"][0]["source"]), (&json!("1 message scheduled"), &json!(false), &json!("**good** morning")));
        assert_eq!(ok(json!({"method": "scheduled"}))["items"].as_array().unwrap().len(), 1);
        let first = ok(json!({"method": "scheduled_reminders"}))[0].clone();
        assert_eq!((&first["at"], &first["remind_at"]), (&json!(due), &json!(due)));
        assert!(ok(json!({"method": "delete_chat_ask", "group": g, "name": "Ada"}))["body"].as_str().unwrap().ends_with("The message scheduled in it goes too, without being sent."));
        assert!(!ok(json!({"method": "scheduled_reminders"})).to_string().contains("morning"), "nothing of what it says");
        assert_eq!(ok(json!({"method": "scheduled_leaving", "leaving": "backup"}))["title"], "1 scheduled message isn't in the backup");
        ok(json!({"method": "open_scheduled", "id": id}));
        assert_eq!(ok(json!({"method": "edit_scheduled", "id": id, "text": "good evening"})), Value::Null);
        ok(json!({"method": "reschedule", "id": id, "due": due + 60_000}));
        assert_eq!(ok(json!({"method": "scheduled", "chat": g}))["items"][0]["due"], due + 60_000);
        assert_eq!(ok(json!({"method": "send_scheduled_now", "id": id})).as_array().unwrap().len(), 1);
        assert_eq!(ok(json!({"method": "scheduled", "chat": g}))["bar"], "");
        // Refused as a send is, in core's words.
        let no = ask(json!({"method": "schedule", "group": g, "text": "late", "due": 5}));
        assert!(no["err"].as_str().unwrap().contains("That time has passed"), "{no}");
        assert!(ask(json!({"method": "delete_scheduled", "id": id}))["err"].is_string());
        assert_eq!(ok(json!({"method": "scheduled_leaving", "leaving": "backup"})), Value::Null);
        assert_eq!(ok(json!({"method": "unreadable_seen"})), Value::Null);
        crate::sg_stop(h);
    }
}
