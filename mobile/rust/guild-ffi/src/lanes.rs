//! Which calls may wait on the network, so the app keeps them off the
//! worker its quick local calls share (see DESIGN.md, Slow networks, and
//! mobile/app/lib/native.dart). One download stalled on a blocked file
//! server would otherwise hold up opening a chat, paging and sending.
//!
//! - `files`: Signal's file servers, and other hosts a messaging-only
//!   network (an airplane's) blocks, such as GIPHY.
//! - `net`: Signal's messages and services, which such a network lets
//!   through, but which still take a round trip, or wait out a dropped
//!   connection; and the few local calls slow enough to stall the rest.
//!
//! Every other method is local and quick. The test below reads this crate's
//! handlers and fails if one that blocks on the client is in neither list
//! (nor in `LOCAL`, the reviewed exceptions).

use crate::Session;
use guild_core::mock::FilesMode;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

pub(crate) const FILES: &[&str] = &[
    "attachment",
    // fetches the message's files first (forward.rs)
    "forward_message",
    // looks for their profile photo (share_contact.rs)
    "contact_draft",
    // downloads the view-once media to show
    "open_view_once",
    // downloads a video for the player
    "play_file",
    // data_settings.rs
    "fetch_ahead",
    "sticker_image",
    "sticker_pack",
    // looks through packs' lists, which may need fetching
    "search_stickers",
    // the same, for the friend map
    "map_sticker_shelf",
    "avatar",
    "profile",
    "add_sticker_pack",
    "install_sticker_pack",
    // the pack view and its buttons read the pack's list
    "sticker_pack_view",
    "sticker_pack_act",
    "save_gif",
    "search_gifs",
    "gif_bytes",
    "save_found_gif",
    "send_found_gif",
    "upload_emoji",
    "create_media_post",
    "set_my_profile",
    // a plain group's photo (plain_group.rs)
    "group_photo",
    // the update watcher's download (updates.rs)
    "update_fetch",
    // the demo's bots post four files at each start, each taking the demo's
    // upload time: on the local worker, every call waited behind them
    "demo_attachments",
    "demo_photos",
    // reads a Signal backup's messages through to check them
    "import_backup",
];

pub(crate) const NET: &[&str] = &[
    // local, but as long as the list is that's read again (chat_media.rs)
    "chat_media_again",
    // unlinks from Signal first
    "link_again",
    // local, but as long as its files take to copy (scheduled.rs)
    "schedule",
    // local, but decodes a photo and makes our copies of it (chat_style.rs)
    "set_wallpaper_photo",
    // local, but reads and writes the store through (data_settings.rs)
    "storage_use",
    "delete_files",
    // calls
    "call_signal_send",
    "call_keys",
    "call_relays",
    "group_call_auth",
    "call_link_auth",
    "call_link_create_auth",
    "call_log",
    "call_place",
    "call_join_group",
    "call_peek_group",
    "call_link_create",
    "call_link_ask",
    "call_link_join",
    // messages
    "send_text",
    // waits for the read to reach our other devices and the senders
    "mark_read_reported",
    "send_sticker",
    "send_in_thread",
    "send_poll",
    "send_outcome",
    "react",
    "super_react",
    "edit",
    "delete",
    "delete_for_everyone",
    "pin",
    "vote",
    "end_poll",
    "press_button",
    "use_on_message",
    "submit_modal",
    "answer_request",
    "set_blocked",
    "set_dm_timer",
    "answer_challenge",
    "debug_log_send",
    // servers
    "create_server",
    "create_server_from_template",
    "edit_server",
    "create_channel",
    "edit_channel",
    "delete_channel",
    "move_channel",
    "move_category",
    "set_speaker",
    "end_stage",
    "create_category",
    "rename_category",
    "delete_category",
    "create_role",
    "edit_role",
    "delete_role",
    "set_role",
    "invite",
    "kick",
    "ban",
    "unban",
    "set_nickname",
    "set_member_nickname",
    "timeout_member",
    "follow_channel",
    "follow_into",
    "remove_channel_follow",
    "leave_server",
    "transfer_ownership",
    "delete_server",
    "remove_emoji",
    "request_sync",
    "reconcile",
    "set_automod",
    "set_automod_filters",
    "set_automod_actions",
    "set_rules",
    "agree_to_rules",
    "set_channel_override",
    "set_invites",
    "create_invite_code",
    "delete_invite_code",
    "set_invite_limits",
    "reset_invite_link",
    "approve_join",
    "deny_join",
    "preview_invite",
    "join_by_link",
    "set_vanity",
    "resolve_vanity",
    "set_listing",
    "set_directory",
    "post_listing",
    "add_app",
    "start_activity",
    "create_thread",
    "create_post",
    "edit_thread",
    "delete_thread",
    "set_thread_tags",
    "answer_onboarding",
    "set_onboarding",
    "create_webhook",
    "delete_webhook",
    "set_command_access",
    "register_commands",
    "create_event",
    "edit_event",
    "cancel_event",
    "set_interested",
    // plain groups' settings, and built-in slash commands (plain_group.rs)
    "plain_group_candidates",
    "add_to_group",
    "remove_from_group",
    "set_group_admin",
    "set_group_link",
    "set_group_link_approval",
    "reset_group_link",
    "answer_group_request",
    "edit_group_details",
    "set_group_photo",
    "set_group_permission",
    "leave_plain_group",
    "run_command",
    // New Group and Introduce (new_group.rs)
    "find_group_person",
    "introduce_form",
    "create_plain_group",
    // may read their profile photo again (share_contact.rs)
    "share_contact",
    // people
    "my_profile",
    "find_by_username",
    "safety_number",
    "set_share_presence",
    "set_presence",
    "set_custom_status",
    "go_offline",
    // the friend map's sends to friends
    "map_enable",
    "map_share",
    "map_close",
    "map_area",
    "map_city",
    "map_fix",
    "map_source",
    "map_watch",
    "map_buzz",
    "map_burst",
    "map_burst_end",
    "map_ask",
    "map_answer",
    "map_shake",
    "map_start_trip",
    "map_end_trip",
    "map_place_sticker",
    "map_move_sticker",
    "map_size_sticker",
    "map_remove_sticker",
    // reporting: to the moderators, or Signal's spam report
    "report_message",
    "report_member",
    "act_on_report",
    "spam_target",
    "report_spam",
    // local, but slow enough to stall the calls behind them
    "installed_sticker_packs",
    // the installed packs, as installed_sticker_packs
    "sticker_shelf",
    "map_burst_quick",
    // told to each friend picked
    "map_compare",
    "map_listen_with",
    "map_playing",
    // over the same list
    "sticker_sections",
    "suggest_stickers",
    // edit the server's manifest, sent to the group
    "remove_sticker_pack",
    "move_sticker_pack",
    "export_backup",
    // the move: waits for Signal to say nothing's left (scheduled.rs)
    "catch_up",
];

/// Block on the client, but stay local and quick (reviewed).
#[cfg(test)]
const LOCAL: &[(&str, &str)] = &[
    ("contacts", "the store's list"),
    ("new_message_people", "the store's list (contacts), named"),
    ("search", "the local index"),
    ("inbox", "the local store"),
    ("mark_inbox_read", "the local store; receipts go in the background"),
    ("typing_started", "the backend answers at once and sends in the background"),
    ("start_text", "queued in the outbox; only an installed app's command waits"),
    ("start_in_thread", "queued in the outbox"),
    ("start_attachment_in_thread", "queued in the outbox (start_attachment)"),
    ("start_post", "queued in the outbox"),
    ("start_media_post", "queued in the outbox"),
    ("send_attachment", "queued in the outbox (start_attachment)"),
    ("send_attachments", "queued in the outbox (start_attachments)"),
    ("start_attachments_in_thread", "queued in the outbox (start_attachments)"),
    ("send_view_once", "queued in the outbox"),
    ("send_voice", "queued in the outbox"),
    ("send_gif", "a saved GIF, queued in the outbox"),
    ("skip_restore", "starts the client, which nothing can run before"),
    ("restore_backup", "starts the client, which nothing can run before"),
    ("demo_webhooks", "the demo's in-process network"),
    ("demo_announce", "the demo's in-process network"),
    ("demo_commands", "the demo's in-process network"),
    ("demo_stickers", "the demo's in-process network"),
    ("demo_sticker_chat", "the demo's in-process network"),
    ("demo_invites", "the demo's in-process network"),
    ("demo_welcome", "the demo's in-process network"),
    ("demo_onboarding", "the demo's in-process network"),
    ("demo_extras", "the demo's in-process network; the app's call doesn't wait for it"),
    ("demo_post", "the demo's in-process network"),
    ("demo_discord_posts", "the demo's in-process network"),
    ("demo_past", "the demo's in-process network"),
    ("demo_react", "the demo's in-process network"),
    ("demo_ours", "the demo's in-process network"),
    ("start_sticker", "queued in the outbox"),
];

/// Methods answered outside the request enums, by name.
#[cfg(test)]
const BY_NAME: &[&str] = &[
    // chat_media.rs
    "chat_media_again",
    // scheduled.rs
    "schedule",
    "catch_up",
    // data_settings.rs
    "fetch_ahead",
    "storage_use",
    "delete_files",
    // chat_style.rs
    "set_wallpaper_photo",
    // reaction_notes.rs
    "demo_react",
    "demo_ours",
    "import_backup",
    "link_again",
    "answer_challenge",
    "debug_log_send",
    "challenge",
    "demo_demand_challenge",
    "lanes",
    "files_retry",
    "demo_block_files",
    "demo_post",
    "demo_discord_posts",
    "demo_past",
    "update_fetch",
    // plain_group.rs
    "plain_group_candidates",
    "add_to_group",
    "remove_from_group",
    "set_group_admin",
    "set_group_link",
    "set_group_link_approval",
    "reset_group_link",
    "answer_group_request",
    "edit_group_details",
    "set_group_photo",
    "set_group_permission",
    "leave_plain_group",
    "run_command",
    "group_photo",
    // new_group.rs
    "find_group_person",
    "introduce_form",
    "create_plain_group",
    // forward.rs
    "forward_message",
    // share_contact.rs
    "contact_draft",
    "share_contact",
];

/// `lanes`, `files_retry` and the demo's `demo_block_files`; None for
/// every other method.
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    let head: Value = serde_json::from_str(request).ok()?;
    let out = match head.get("method")?.as_str()? {
        "lanes" => Ok(json!({"files": FILES, "net": NET})),
        // Someone tapped retry on a picture that couldn't load.
        "files_retry" => s.client().map(|c| {
            c.retry_files();
            Value::Null
        }),
        "demo_block_files" => block_files(s, head.get("mode").and_then(Value::as_str).unwrap_or("open")),
        _ => return None,
    };
    Some(match out {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => json!({"err": e.to_string()}).to_string(),
    })
}

/// The demo on a messaging-only network: Signal's file servers `hang`,
/// `fail` after a few seconds (as timeouts do), or are `open` again.
// Not translated: the demo.
fn block_files(s: &Arc<Session>, mode: &str) -> anyhow::Result<Value> {
    let d = s.demo.lock().unwrap();
    let d = d.as_ref().ok_or_else(|| anyhow::anyhow!("only the demo can block its file servers"))?;
    let mode = match mode {
        "hang" => FilesMode::Hang,
        "fail" => FilesMode::FailAfter(Duration::from_secs(3)),
        "open" => FilesMode::Open,
        other => anyhow::bail!("no such mode: {other}"),
    };
    d.network.block_files(&d.you.me(), mode);
    if mode == FilesMode::Open {
        d.you.retry_files();
    }
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    /// A request enum's variants, as their methods' names.
    fn variants(src: &str, name: &str) -> Vec<String> {
        let start = src.find(&format!("\nenum {name} {{\n")).unwrap_or_else(|| panic!("enum {name}"));
        let body = &src[start..];
        let body = &body[..body.find("\n}\n").unwrap()];
        body.lines()
            .filter(|l| l.starts_with("    ") && l[4..].starts_with(|c: char| c.is_ascii_uppercase()))
            .map(|l| snake(&l[4..].chars().take_while(|c| c.is_alphanumeric()).collect::<String>()))
            .collect()
    }

    fn snake(s: &str) -> String {
        let mut out = String::new();
        for (i, c) in s.chars().enumerate() {
            if c.is_ascii_uppercase() && i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        }
        out
    }

    /// The top-level functions in `src` that block on the client, as the
    /// handlers that hand their work to one do (`return demo_attachments(..)`).
    fn blocking_fns(src: &str, out: &mut BTreeSet<String>) {
        let mut f: Option<(String, String)> = None;
        for l in src.lines() {
            let head = ["fn ", "pub fn ", "pub(crate) fn "].iter().find_map(|p| l.strip_prefix(p));
            if let Some(rest) = head {
                f = Some((rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect(), String::new()));
            }
            if let Some((_, body)) = &mut f {
                body.push_str(l);
                body.push('\n');
            }
            if l == "}" {
                if let Some((name, body)) = f.take() {
                    if body.contains("block_on(") {
                        out.insert(name);
                    }
                }
            }
        }
    }

    /// Whether `body` calls `f`.
    fn calls(body: &str, f: &str) -> bool {
        body.match_indices(&format!("{f}(")).any(|(i, _)| !body[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '.' || c == ':'))
    }

    /// Each `ty::Variant` arm (or `if let ty::Variant`) in `src`: whether
    /// its body blocks on the client, itself or in one of `helpers`, by
    /// method name.
    fn arms(src: &str, ty: &str, helpers: &BTreeSet<String>, out: &mut BTreeMap<String, bool>) {
        let lines: Vec<&str> = src.lines().collect();
        let pat = format!("{ty}::");
        let starts = |t: &str| t.starts_with(&pat) || t.starts_with(&format!("r @ ({pat}")) || t.starts_with(&format!("if let {pat}"));
        let indent = |l: &str| l.len() - l.trim_start().len();
        let mut i = 0;
        while i < lines.len() {
            let t = lines[i].trim();
            if !starts(t) {
                i += 1;
                continue;
            }
            let at = indent(lines[i]);
            let mut j = i + 1;
            while j < lines.len() {
                let t2 = lines[j].trim();
                if !t2.is_empty() && (indent(lines[j]) < at || (indent(lines[j]) == at && (starts(t2) || t2.starts_with("_ =>")))) {
                    break;
                }
                j += 1;
            }
            let arm = lines[i..j].join("\n");
            let if_let = t.starts_with("if let");
            let cut = if if_let { arm.find('{') } else { arm.find("=>") }.unwrap_or(arm.len());
            let (head, body) = arm.split_at(cut);
            let blocks = body.contains("block_on(") || helpers.iter().any(|f| calls(body, f));
            for v in head.split(&pat).skip(1) {
                let v: String = v.chars().take_while(|c| c.is_alphanumeric()).collect();
                *out.entry(snake(&v)).or_default() |= blocks;
            }
            i = if if_let { i + 1 } else { j };
        }
    }

    #[test]
    fn every_method_that_waits_has_a_lane() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        let mut sources = vec![];
        for f in std::fs::read_dir(dir).unwrap() {
            let p = f.unwrap().path();
            if p.extension().is_some_and(|e| e == "rs") && !p.ends_with("lanes.rs") {
                sources.push(std::fs::read_to_string(&p).unwrap());
            }
        }
        let lib = std::fs::read_to_string(format!("{dir}/lib.rs")).unwrap();
        let map = std::fs::read_to_string(format!("{dir}/map.rs")).unwrap();
        let extras = std::fs::read_to_string(format!("{dir}/map_extras.rs")).unwrap();
        let mut methods: BTreeSet<String> = variants(&lib, "Req").into_iter().chain(variants(&map, "MapReq")).chain(variants(&extras, "Req")).collect();
        let mut helpers = BTreeSet::new();
        for src in &sources {
            blocking_fns(src, &mut helpers);
        }
        let mut blocking = BTreeMap::new();
        for src in &sources {
            arms(src, "Req", &helpers, &mut blocking);
            arms(src, "MapReq", &helpers, &mut blocking);
        }
        let unseen: Vec<_> = methods.iter().filter(|m| !blocking.contains_key(*m)).collect();
        assert!(unseen.is_empty(), "the scan found no handler for {unseen:?}");
        assert!(blocking["attachment"] && blocking["map_fix"] && !blocking["messages"], "the scan reads arms right");
        assert!(blocking["demo_attachments"], "the scan follows a handler into its helper");

        let files: BTreeSet<&str> = FILES.iter().copied().collect();
        let net: BTreeSet<&str> = NET.iter().copied().collect();
        let local: BTreeSet<&str> = LOCAL.iter().map(|(m, _)| *m).collect();
        assert!(files.is_disjoint(&net) && local.is_disjoint(&files) && local.is_disjoint(&net), "a method in two lists");
        let missing: Vec<_> = blocking.iter().filter(|(m, b)| **b && ![&files, &net, &local].iter().any(|l| l.contains(m.as_str()))).map(|(m, _)| m).collect();
        assert!(missing.is_empty(), "these wait on the client: put each in FILES or NET (or, if local and quick, LOCAL): {missing:?}");
        methods.extend(BY_NAME.iter().map(|m| m.to_string()));
        let stale: Vec<_> = files.iter().chain(&net).chain(&local).filter(|m| !methods.contains(**m)).collect();
        assert!(stale.is_empty(), "no such method: {stale:?}");
    }

    fn ok(h: u64, req: Value) -> Value {
        let out: Value = serde_json::from_str(&crate::call(h, &req.to_string())).unwrap();
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    /// How long loading #general's messages takes.
    fn load_messages(h: u64) -> Duration {
        let t = std::time::Instant::now();
        let servers = ok(h, json!({"method": "servers"}));
        let sid = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].as_str().unwrap().to_string();
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        let general = tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).find(|c| c["name"] == "general").unwrap();
        ok(h, json!({"method": "messages", "group": general["group"], "limit": 50}));
        t.elapsed()
    }

    /// The Rust side takes calls at once from many threads: a download
    /// stalled on a blocked file server holds up only its own caller.
    /// The app's single worker, before lanes, put a local call behind it
    /// for as long as the download took (here, a 3 s timeout).
    #[test]
    fn a_local_call_returns_while_a_download_hangs() {
        let h = crate::start(&json!({"mode": "demo", "live": false}).to_string()).unwrap();
        load_messages(h);

        // As one worker did: the download first, then the messages.
        ok(h, json!({"method": "demo_block_files", "mode": "fail"}));
        let t = std::time::Instant::now();
        let failed: Value = serde_json::from_str(&crate::call(h, r#"{"method":"attachment","id":"a-photo"}"#)).unwrap();
        let one_worker = t.elapsed() + load_messages(h);
        assert_eq!(failed["code"], "unreachable", "{failed}");

        // In lanes: the download hangs on a thread of its own.
        ok(h, json!({"method": "demo_block_files", "mode": "hang"}));
        let stuck = std::thread::spawn(move || crate::call(h, r#"{"method":"attachment","id":"another-photo"}"#));
        std::thread::sleep(Duration::from_millis(100));
        let lanes = load_messages(h);
        eprintln!("loading messages behind a stalled download: one worker {one_worker:?}, lanes {lanes:?}");
        assert!(one_worker >= Duration::from_secs(3));
        assert!(lanes < Duration::from_millis(500), "{lanes:?}");
        assert!(!stuck.is_finished(), "still hanging");
        crate::sg_stop(h);
    }

    #[test]
    fn lanes_and_retry_answer_by_name() {
        let h = crate::start(&json!({"mode": "demo", "live": false}).to_string()).unwrap();
        let out: Value = serde_json::from_str(&crate::call(h, r#"{"method":"lanes"}"#)).unwrap();
        assert!(out["ok"]["files"].as_array().unwrap().iter().any(|m| m == "attachment"));
        assert!(out["ok"]["net"].as_array().unwrap().iter().any(|m| m == "send_text"));
        let out: Value = serde_json::from_str(&crate::call(h, r#"{"method":"files_retry"}"#)).unwrap();
        assert!(out.get("err").is_none(), "{out}");
        crate::sg_stop(h);
    }
}
