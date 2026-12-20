//! Golden vectors: core's answers for logic an app also has a copy of, or
//! that the phone reaches through `sg_pure` (see
//! docs/design/shared-logic.md). Each file in tests/vectors/ is
//!
//! ```text
//! {"about": what it is,
//!  "core": the function here, or null with a "todo" saying where it's going,
//!  "pure": its sg_pure method, if any (guild-ffi's tests run the cases through it),
//!  "dart": the Dart copy (mobile/app/test/vectors_test.dart checks it), or null,
//!  "cases": [{"in": {...}, "out": ..., "skip": {"core"|"dart"|"desktop": why}}]}
//! ```
//!
//! `out` is core's answer. A case an app gets wrong today is skipped for
//! that app, saying which batch of docs/design/shared-logic.md fixes it.

use guild_core::admin_view;
use guild_core::calls::MuteState;
use guild_core::{fmt, when, ClientError};
use guild_core::engine::in_common;
use guild_core::outbox::SendingView;
use guild_core::updates;
use serde_json::{json, Value};
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/vectors")
}

/// Core's answer for a case of `name`, or None for a file whose function
/// isn't in core yet.
fn run(name: &str, i: &Value) -> Option<Value> {
    let u = |k: &str| i[k].as_u64().unwrap_or_else(|| panic!("{name}: {k} in {i}"));
    let s = |k: &str| i[k].as_str().unwrap_or_else(|| panic!("{name}: {k} in {i}"));
    let b = |k: &str| i[k].as_bool().unwrap_or_else(|| panic!("{name}: {k} in {i}"));
    let at = |k: &str| -> when::Local { serde_json::from_value(i[k].clone()).unwrap_or_else(|e| panic!("{name}: {k} in {i}: {e}")) };
    Some(match name {
        "size_text" => json!(fmt::size_text(u("bytes"))),
        "clock" => json!(fmt::clock(u("ms"))),
        "short_duration" => json!(fmt::short_duration(u("secs"))),
        "long_duration" => json!(fmt::long_duration(u("secs"))),
        "countdown" => json!(fmt::countdown(u("secs"))),
        "call_end_words" => json!(guild_core::calls::words::end_words_named(s("phase"), i["reason"].as_str().unwrap_or(""), b("incoming"), b("answered"), s("name"))),
        "group_end_words" => json!(guild_core::calls::words::group_end_words(s("reason"))),
        "call_link_title" => json!(guild_core::calls::words::link_title(s("name"))),
        "parse_call_link" => json!(guild_core::calls::words::parse_call_link(s("text"))),
        "map_distance" => json!(guild_core::friend_map::words::distance(i["m"].as_f64().unwrap())),
        "map_eta" => json!(guild_core::friend_map::words::eta(u("secs") as u32)),
        "map_ago" => json!(guild_core::friend_map::words::ago(u("ms"), u("now"))),
        "map_share_label" => json!(guild_core::friend_map::words::share_label(s("mode"), i["until"].as_u64(), u("now"))),
        "expiry_tip" => json!(fmt::expiry_tip(i["expires_at"].as_u64(), i["expires_in"].as_u64().map(|s| s as u32), u("now"))),
        "avatar_index" => json!(fmt::avatar_index(s("seed"))),
        "initials" => json!(fmt::initials(s("name"))),
        "presence_label" => json!(fmt::presence_label(s("state"), b("me"))),
        "when_label" => json!(when::when_label(at("at"), at("now"), b("clock24"))),
        "when_short" => json!(when::when_short(at("at"), at("now"), b("clock24"))),
        "since_label" => json!(when::since_label(at("at"), at("now"), b("clock24"))),
        "unread_bar" => json!(when::unread_bar(u("count") as usize, b("more"), at("at"), at("now"), b("clock24"))),
        "file_stamp" => json!(when::file_stamp(at("at"))),
        "user_text" => json!(refusal(&i["error"]).user_text(u("now"))),
        "in_common_summary" => json!(in_common::summary(u("servers") as usize, u("groups") as usize)),
        "member_of" => {
            let names: Vec<&str> = i["names"].as_array().unwrap().iter().map(|n| n.as_str().unwrap()).collect();
            json!(in_common::member_of(&names))
        }
        "story_text_layout" => json!(guild_core::stories::text_layout(&serde_json::from_value(i["story"].clone()).unwrap())),
        "story_backgrounds" => json!(guild_core::stories::backgrounds()),
        "automod_presets" => json!(guild_core::Client::automod_presets()
            .into_iter()
            .map(|(id, label, words)| json!({"id": id, "label": label, "words": words}))
            .collect::<Vec<_>>()),
        "mute_state" => {
            let mut s = MuteState::new(i["muted"].as_bool().unwrap());
            let steps: Vec<Value> = i["ops"]
                .as_array()
                .unwrap()
                .iter()
                .map(|op| {
                    let before = s;
                    match op.as_str().unwrap() {
                        "toggle_mute" => s.toggle_mute(),
                        "toggle_deafen" => s.toggle_deafen(),
                        "mute" => s.set_muted(true),
                        "unmute" => s.set_muted(false),
                        "deafen" => s.set_deafened(true),
                        "undeafen" => s.set_deafened(false),
                        other => panic!("mute_state: no such op {other}"),
                    }
                    let (mic, ears) = before.changes(&s);
                    json!({"mic_off": s.mic_off(), "muted": s.muted(), "deafened": s.deafened(), "changes": [mic, ears]})
                })
                .collect();
            json!(steps)
        }
        "sending_view" => {
            let v: SendingView = serde_json::from_value(i["sending"].clone()).unwrap();
            // What the phone reads is the view's JSON: the same words.
            let j = serde_json::to_value(&v).unwrap();
            assert_eq!((&j["percent"], &j["label"], &j["bytes_label"]), (&json!(v.percent()), &json!(v.label()), &json!(v.bytes_label())));
            json!({"percent": v.percent(), "label": v.label(), "bytes_label": v.bytes_label()})
        }
        "typing_line" => json!(guild_core::views::message::typing_line(&serde_json::from_value::<Vec<String>>(i["names"].clone()).unwrap())),
        "find_links" => {
            let t = i["text"].as_str().unwrap();
            json!(guild_core::rich::find_links(t).into_iter().map(|r| &t[r]).collect::<Vec<_>>())
        }
        "attachment_kind" => {
            let a: guild_core::backend::Attachment = serde_json::from_value(json!({"id": "x", "content_type": i["content_type"], "file_name": i["file_name"], "voice": i["voice"].as_bool().unwrap_or(false), "gif": i["gif"].as_bool().unwrap_or(false)})).unwrap();
            json!(guild_core::media::kind(&a))
        }
        "select_rule" => {
            let n = i["options"].as_u64().unwrap();
            let options: Vec<serde_json::Value> = (0..n).map(|k| json!({"value": k.to_string(), "label": k.to_string()})).collect();
            let menu: guild_core::control::Button = serde_json::from_value(json!({"id": "m", "label": "Pick", "options": options, "min": i["min"], "max": i["max"]})).unwrap();
            json!(guild_core::views::message::select_rule(&menu))
        }
        "link_preview" => {
            let p: guild_core::backend::LinkPreview = serde_json::from_value(i.clone()).unwrap();
            json!({"host": p.host(), "display_title": p.display_title()})
        }
        "new_emoji" => json!({"name": admin_view::emoji_name_for_file(i["file"].as_str().unwrap()), "fallback": admin_view::EMOJI_FALLBACK}),
        "animated_emoji_too_big" => json!(admin_view::animated_emoji_too_big(i["size"].as_u64().unwrap() as usize)),
        "listing_tags" => json!(admin_view::listing_tags(&strings(&i["tags"]), i["text"].as_str().unwrap())),
        "automod_words" => json!(admin_view::automod_words(&strings(&i["words"]), i["text"].as_str().unwrap())),
        "join_input" => json!(admin_view::join_input(i["text"].as_str().unwrap())),
        "template_preview" => json!(admin_view::template_preview(i["text"].as_str().unwrap())),
        "default_category" => {
            let cats: Vec<(String, String)> =
                i["categories"].as_array().unwrap().iter().map(|c| (c["id"].as_str().unwrap().to_string(), c["name"].as_str().unwrap().to_string())).collect();
            json!(admin_view::default_category(&cats, admin_view::channel_kind(i["kind"].as_str().unwrap())))
        }
        "invite_choices" => json!(admin_view::invite_choices(i["max_uses"].as_u64().map(|n| n as u32))),
        "audit_groups" => json!(admin_view::AUDIT_GROUPS.iter().map(|(key, label)| json!({"key": key, "label": label})).collect::<Vec<_>>()),
        "update_post" => json!(updates::line(serde_json::from_value(i["platform"].clone()).unwrap(), s("body"))),
        "update_config" => json!(updates::config_view(s("text"))),
        "notify_fold" => {
            let mut state: guild_core::notify_fold::FoldState = serde_json::from_value(i.get("state").cloned().unwrap_or(json!({}))).unwrap();
            let f = guild_core::notify_fold::fold(&mut state, serde_json::from_value(i["batch"].clone()).unwrap(), i["open"].as_str(), u("now"));
            json!({"shown": f.shown, "wake_at": f.wake_at, "state": state})
        }
        "presence_line" => {
            let p: guild_core::presence::MyPresence = serde_json::from_value(i["presence"].clone()).unwrap();
            let v = guild_core::presence::my_view(&p, u("now"), b("connected"));
            json!({"line": v.line, "line_kind": v.line_kind, "dot": v.dot, "status_line": v.status_line, "dnd": v.dnd})
        }
        "status_line" => json!(guild_core::presence::status_line(i["text"].as_str(), i["emoji"].as_str())),
        "status_clear_at" => json!(guild_core::presence::clear_at(u("choice") as usize, at("now"))),
        "search_count" => json!(guild_core::search::count_label(u("hits") as usize)),
        "switch_empty" => json!(guild_core::switcher::empty_words(s("query"))),
        "call_state" => guild_core::calls::door::step_json(i).unwrap_or_else(|e| panic!("call_state: {e}")),
        "call_log_track" => guild_core::calls::door::log_json(i).unwrap_or_else(|e| panic!("call_log_track: {e}")),
        "ring_words" => json!(guild_core::calls::words::ring_words(&serde_json::from_value(i["ring"].clone()).unwrap_or_else(|e| panic!("ring_words: {e}")))),
        "call_place_label" => json!(guild_core::calls::words::place_label(s("channel"), i["server"].as_str())),
        "call_status" => json!(guild_core::calls::words::direct_status(s("phase"), b("video"), i["elapsed"].as_u64().unwrap_or(0))),
        "video_react" => json!(guild_core::calls::words::video_react(b("connected"), b("can_video"), b("sending"))),
        "hidden_line" => json!(guild_core::chats::hidden_line(u("count") as u32)),
        "story_text_colors" => json!(guild_core::stories::text_colors(serde_json::from_value(i["mode"].clone()).unwrap(), u("color") as u32)),
        "view_once_ext" => json!(guild_core::outbox::view_once_ext(s("path"), i["name"].as_str().unwrap_or(""), i["mime"].as_str().unwrap_or(""))),
        "sticker_link" => json!(guild_core::ids::PackRef::from_link(s("text"))),
        "mention_query_at" => {
            let picked: Vec<(usize, usize)> = i["picked"].as_array().unwrap().iter().map(|p| (p["start"].as_u64().unwrap() as usize, p["len"].as_u64().unwrap() as usize)).collect();
            json!(guild_core::mention::query_at_utf16(s("text"), u("cursor") as usize, &picked).map(|(at, query)| json!({"at": at, "query": query})))
        }
        "new_message_matching" => {
            let people: Vec<guild_core::new_message::NewMessagePerson> = serde_json::from_value(i["people"].clone()).unwrap();
            json!(guild_core::new_message::matching(&people, s("query")))
        }
        "twemoji_files" => json!(guild_core::emoji::twemoji_files(s("emoji"))),
        "block_confirm" => json!(guild_core::asks::block_confirm(s("name"))),
        "request_confirm" => json!(guild_core::asks::request_confirm(serde_json::from_value(i["answer"].clone()).unwrap(), s("name"))),
        "delete_chat_confirm" => json!(guild_core::asks::delete_chat_confirm(s("name"))),
        "leave_server_confirm" => json!(guild_core::asks::leave_server_confirm(s("name"))),
        "report_spam_confirm" => json!(guild_core::asks::report_spam_confirm(&serde_json::from_value(i["target"].clone()).unwrap())),
        "delete_message_confirm" => json!(guild_core::asks::delete_message_confirm(s("author"), b("ours"))),
        "delete_channel_confirm" => json!(guild_core::asks::delete_channel_confirm(s("name"))),
        "delete_category_confirm" => json!(guild_core::asks::delete_category_confirm(s("name"), u("channels") as usize)),
        "delete_role_confirm" => {
            let orphaned: Vec<String> = serde_json::from_value(i["orphaned"].clone()).unwrap();
            json!(guild_core::asks::delete_role_confirm(s("name"), u("holders") as u32, &orphaned))
        }
        "remove_emoji_confirm" => json!(guild_core::asks::remove_emoji_confirm(s("name"))),
        "transfer_ownership_confirm" => json!(guild_core::asks::transfer_ownership_confirm(s("name"), s("server"))),
        "end_poll_confirm" => json!(guild_core::asks::end_poll_confirm()),
        "stories_off_confirm" => json!(guild_core::asks::stories_off_confirm()),
        "hide_story_confirm" => json!(guild_core::asks::hide_story_confirm(s("name"))),
        "delete_story_confirm" => json!(guild_core::asks::delete_story_confirm()),
        "share_matching" => {
            let targets: Vec<guild_core::share::ShareTarget> = serde_json::from_value(i["targets"].clone()).unwrap();
            json!(guild_core::share::matching(&targets, s("query")))
        }
        // A copy in the apps with no core function yet ("core": null and a
        // "todo"): the desktop's tests check its copy, vectors_test.dart
        // the phone's. None today.
        other => panic!("tests/vectors/{other}.json: add it to vectors.rs's run()"),
    })
}

/// A refusal as user_text.json writes it: its code and fields.
fn refusal(e: &Value) -> ClientError {
    match e["code"].as_str().unwrap() {
        "timed_out" => ClientError::TimedOut { until: e["until"].as_u64().unwrap() },
        "slowmode" => ClientError::Slowmode { wait: e["wait"].as_u64().unwrap() as u32 },
        "automod" => ClientError::AutoMod { reason: serde_json::from_value(e["reason"].clone()).unwrap() },
        "rules_first" => ClientError::RulesFirst,
        "onboard_first" => ClientError::OnboardFirst,
        "no_send" => ClientError::NoSend,
        other => panic!("user_text.json: no such code {other}"),
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().map(|s| s.as_str().unwrap().to_string()).collect()).unwrap_or_default()
}

#[test]
fn core_gives_every_vectors_answer() {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir()).unwrap().map(|f| f.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    files.sort();
    assert!(files.len() >= 30, "{files:?}");
    let (mut ran, mut skipped) = (0, vec![]);
    for path in files {
        let name = path.file_stem().unwrap().to_str().unwrap().to_string();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap_or_else(|e| panic!("{name}.json: {e}"));
        let cases = v["cases"].as_array().unwrap_or_else(|| panic!("{name}.json: no cases"));
        assert!(!cases.is_empty() && v["about"].is_string(), "{name}.json: needs about and cases");
        assert!(v["core"].is_string() || v["todo"].is_string(), "{name}.json: name its core function, or say in todo where it's going");
        for case in cases {
            assert!(case["in"].is_object(), "{name}.json: in is an object of named parameters: {case}");
            if let Some(why) = case["skip"]["core"].as_str() {
                skipped.push(format!("{name} {}: {why}", case["in"]));
                continue;
            }
            match run(&name, &case["in"]) {
                Some(out) => {
                    assert_eq!(out, case["out"], "{name}.json: {}", case["in"]);
                    ran += 1;
                }
                None => assert!(v["core"].is_null(), "{name}.json names a core function run() doesn't call"),
            }
        }
    }
    eprintln!("{ran} cases checked against core; skipped: {skipped:#?}");
}
