//! Property tests for the FFI surface: whatever a caller sends, every call
//! returns well-formed `{"ok":..}` / `{"err":..}` JSON and nothing panics.
//! (A panic across the C ABI would abort the app.)
//!
//! Requests go through `call` directly (not the C entry points), so a panic
//! fails the test instead of being swallowed by the `catch_unwind` backstop.
//! The raw-bytes tests go through `sg_call` itself.

use guild_ffi::{call, next_change, sg_call, sg_free, sg_start, sg_stop, start_session};
use proptest::prelude::*;
use serde_json::{json, Map, Value};
use std::ffi::{CStr, CString};
use std::sync::OnceLock;
use std::time::Duration;

/// One demo session shared by all cases (starting one takes a moment).
fn session() -> (u64, &'static Fixture) {
    static S: OnceLock<(u64, Fixture)> = OnceLock::new();
    let (h, f) = S.get_or_init(|| {
        let h = start_session(r#"{"mode":"demo","live":false}"#).expect("demo starts");
        let servers: Value = ok(h, &json!({"method": "servers"}));
        let server = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let tree = ok(h, &json!({"method": "channels", "server": server}));
        let group = tree["categories"][0]["channels"][0]["group"].as_str().unwrap().to_string();
        let me = ok(h, &json!({"method": "me"}))["aci"].as_str().unwrap().to_string();
        (h, Fixture { server, group, me })
    });
    (*h, f)
}

struct Fixture {
    server: String,
    group: String,
    me: String,
}

fn ok(h: u64, req: &Value) -> Value {
    let out: Value = serde_json::from_str(&call(h, &req.to_string())).unwrap();
    assert!(out.get("err").is_none(), "{req} -> {out}");
    out["ok"].clone()
}

/// What an "err" can have beside it: core's words for the person, and what
/// the app needs to act on it (src/refusal.rs).
const BESIDE_ERR: &[&str] = &["text", "code", "until", "wait", "reason"];

/// The contract: a JSON object with "ok" (any value) and nothing else, or
/// "err" (a string) with what belongs to it.
fn assert_well_formed(out: &str) -> Value {
    let v: Value = serde_json::from_str(out).unwrap_or_else(|e| panic!("not JSON ({e}): {out:.200}"));
    let obj = v.as_object().unwrap_or_else(|| panic!("not an object: {out:.200}"));
    if obj.contains_key("ok") {
        assert_eq!(obj.len(), 1, "expected nothing beside ok: {out:.200}");
    } else {
        assert!(obj.get("err").is_some_and(Value::is_string), "neither ok nor an err that's a string: {out:.200}");
        let other = obj.keys().find(|k| *k != "err" && !BESIDE_ERR.contains(&k.as_str()));
        assert!(other.is_none(), "unexpected key {other:?}: {out:.200}");
        assert!(obj.get("text").is_none_or(Value::is_string), "text must be a string: {out:.200}");
    }
    v
}

/// The random requests below get one of these only now and then.
#[test]
fn a_refusal_brings_its_words() {
    let (h, _) = session();
    let v = assert_well_formed(&call(h, &json!({"method": "delete_server", "server": "nope"}).to_string()));
    assert!(v["err"].is_string() && v["text"].is_string(), "{v}");
}

const METHODS: &[&str] = &[
    "status", "me", "capabilities", "servers", "channels", "members", "messages", "typing", "emoji", "contacts",
    "manifest", "server_of_group", "sticker_image", "attachment", "send_text", "react", "send_sticker", "edit",
    "delete", "mark_read", "typing_started", "create_server", "edit_server", "create_channel", "edit_channel",
    "delete_channel", "create_category", "create_role", "delete_role", "set_role", "invite", "kick", "ban", "unban",
    "set_nickname", "upload_emoji", "remove_emoji", "request_sync", "reconcile", "pending_plan", "retry_removals", "retry_unfinished", "link",
    "emoji.catalog", "emoji.segment", "send_attachment", "edit_role", "follow_channel", "leave_server",
    "transfer_ownership", "server_settings", "channel_settings", "demo.attachments", "demo.extras", "search",
    "send_poll", "vote", "end_poll", "pin", "pinned", "can_delete", "delete_for_everyone", "open_dm",
    "answer_request", "set_blocked", "blocked", "delete_chat", "set_dm_timer", "notify_setting", "set_notify",
    "set_member_nickname", "sticker_pack", "send_voice", "timeout_member",
    "events", "create_event", "edit_event", "cancel_event", "set_interested", "safety_number", "ack_safety",
    "create_thread", "threads", "thread_messages", "send_in_thread", "edit_thread", "delete_thread",
    "audit_log", "create_post", "set_thread_tags", "create_media_post", "confirm_age",
    "onboarding", "answer_onboarding", "onboarding_settings", "set_onboarding", "demo.onboarding",
    "follow_targets", "follow_into", "remove_channel_follow", "channel_follows", "demo.announce",
    "super_react", "set_automod_actions", "commands", "register_commands", "demo.commands", "send_view_once", "move_channel", "move_category", "add_sticker_pack", "demo.stickers", "above", "reached_top", "set_automod_filters", "automod_presets", "press_button", "modals", "submit_modal", "gifs", "save_gif", "remove_gif", "send_gif", "set_vanity", "resolve_vanity", "set_listing", "set_directory", "directories", "post_listing", "discover", "gif_search_on", "set_gif_search_key", "search_gifs", "gif_bytes", "send_found_gif", "save_found_gif", "export_backup", "restore_backup", "skip_restore", "find_by_username", "webhooks", "webhook_hosts", "create_webhook", "delete_webhook", "demo.webhooks",
    "set_invite_limits", "set_automod", "set_rules", "agree_to_rules",
    "set_invites", "reset_invite_link", "join_requests", "approve_join", "deny_join", "preview_invite", "join_by_link",
    "demo.invites", "demo.welcome", "channel_overrides", "set_channel_override", "group_mention_names", "export_template", "create_server_from_template",
    "profile", "avatar", "set_share_presence", "set_presence", "set_custom_status", "my_presence", "own_username", "go_offline", "animated_emoji",
    "start_sticker", "sticker_shelf", "recent_stickers", "search_stickers", "set_sticker_order", "remove_sticker_pack", "move_sticker_pack",
];

const KEYS: &[&str] = &[
    "server", "group", "text", "member", "role", "name", "emoji", "sent_at", "author", "limit", "before", "pack_id",
    "pack_key", "sticker_id", "image", "fallback", "category", "kind", "roles", "color", "permissions", "hoist", "on",
    "sync", "reply_to", "icon", "topic", "channel", "nickname", "add", "started", "id", "device_name", "description",
    "path", "caption", "follow", "opt_in", "position", "dir", "query", "scope", "question", "options",
    "allow_multiple", "pinned", "answer", "blocked", "seconds", "target", "level", "muted_until", "forever",
    "slowmode", "until", "start", "end", "location", "delete", "interested", "archived",
    "forum", "tags", "media", "age_restricted", "expires_at", "max_uses", "answers", "questions", "host", "token", "content", "username", "key", "mention_limit", "alert_channel", "timeout_secs", "responder", "prefix", "bot", "commands", "before", "index", "category", "pack_id", "pack_key", "title", "presets", "allow", "spam", "id", "values", "index", "name", "description", "tags", "on", "query", "key", "offset", "url", "gif", "preview_url", "width", "height", "size", "title", "body", "words", "exempt_roles", "rules", "mode", "url", "sync", "target_kind", "target_id", "allow", "deny", "mentionable", "template", "share", "state", "emoji", "packs", "to",
];

fn arb_string() -> impl Strategy<Value = String> {
    prop_oneof![
        8 => any::<String>(),
        2 => "[a-zA-Z0-9+/=]{0,60}",              // base64-ish
        1 => ".{2000,20000}",                     // big
        1 => Just("A".repeat(300_000)),           // huge
        1 => Just(String::new()),
        1 => "[\\u{80}-\\u{10FFFF}]{1,12}",        // non-ASCII only
    ]
}

fn arb_json() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(|n| json!(n)),
        any::<u64>().prop_map(|n| json!(n)),
        any::<f64>().prop_filter("finite", |f| f.is_finite()).prop_map(|f| json!(f)),
        arb_string().prop_map(Value::String),
    ];
    leaf.prop_recursive(3, 24, 6, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..6).prop_map(Value::Array),
            prop::collection::vec(("[a-z_]{0,10}", inner), 0..6)
                .prop_map(|kv| Value::Object(kv.into_iter().collect::<Map<String, Value>>())),
        ]
    })
}

fn arb_method() -> impl Strategy<Value = Value> {
    prop_oneof![
        6 => prop::sample::select(METHODS).prop_map(|m| json!(m)),
        1 => "[a-z_]{0,24}".prop_map(|m| json!(m)),
        1 => arb_json(),
    ]
}

fn arb_key() -> impl Strategy<Value = String> {
    prop_oneof![4 => prop::sample::select(KEYS).prop_map(String::from), 1 => any::<String>()]
}

/// Values for a key: sometimes plausible (a real group/server/aci), mostly not.
fn arb_value() -> impl Strategy<Value = Value> {
    prop_oneof![
        4 => arb_json(),
        1 => Just(json!("@GROUP")),
        1 => Just(json!("@SERVER")),
        1 => Just(json!("@ME")),
        1 => "[A-Za-z0-9+/]{43}=".prop_map(|s| json!(s)),   // valid-looking base64 of 32 bytes
        1 => Just(json!({"t": "custom", "v": "party_parrot"})),
        1 => Just(json!({"t": "unicode", "v": "👍"})),
    ]
}

fn materialize(v: Value, f: &Fixture) -> Value {
    match v {
        Value::String(s) if s == "@GROUP" => json!(f.group),
        Value::String(s) if s == "@SERVER" => json!(f.server),
        Value::String(s) if s == "@ME" => json!(f.me),
        other => other,
    }
}

fn arb_request() -> impl Strategy<Value = (Value, Vec<(String, Value)>)> {
    (arb_method(), prop::collection::vec((arb_key(), arb_value()), 0..8))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]

    /// Random method names with missing, extra and wrongly typed params.
    #[test]
    fn arbitrary_requests_are_answered_without_panicking((method, params) in arb_request()) {
        let (h, f) = session();
        let mut obj = Map::new();
        obj.insert("method".into(), method);
        for (k, v) in params {
            obj.insert(k, materialize(v, f));
        }
        assert_well_formed(&call(h, &Value::Object(obj).to_string()));
    }

    /// Anything at all as the request text, JSON or not.
    #[test]
    fn arbitrary_request_text(s in any::<String>()) {
        let (h, _) = session();
        assert_well_formed(&call(h, &s));
    }

    /// Group-taking methods with bad group ids (invalid base64, wrong
    /// length, or a 32-byte id of a group we're not in) and huge text.
    #[test]
    fn bad_group_ids_and_huge_text(
        method in prop::sample::select(&["messages", "typing", "send_text", "edit", "delete", "mark_read", "typing_started", "server_of_group", "react"][..]),
        group in prop_oneof!["[^A-Za-z0-9+/=]{1,20}", "[A-Za-z0-9+/]{1,40}", "[A-Za-z0-9+/]{43}=", Just(String::new())],
        text in arb_string(),
        sent_at in any::<u64>(),
    ) {
        let (h, f) = session();
        let req = json!({"method": method, "group": group, "text": text, "sent_at": sent_at, "author": f.me,
                          "emoji": {"t": "unicode", "v": "👍"}, "started": true});
        let v = assert_well_formed(&call(h, &req.to_string()));
        // A group that isn't ours can never succeed for writes.
        if matches!(method, "send_text" | "edit" | "delete" | "react") {
            prop_assert!(v.get("err").is_some(), "{method} on {group:?} unexpectedly succeeded");
        }
    }

    /// Member ids from callers are untrusted: non-ASCII or garbage ACIs must
    /// be rejected, not passed down to code that slices them.
    #[test]
    fn garbage_member_ids(
        method in prop::sample::select(&["invite", "kick", "ban", "unban", "set_role", "react", "send_text", "transfer_ownership",
                                             "open_dm", "set_blocked", "set_member_nickname", "pin", "vote",
                                             "can_delete", "delete_for_everyone", "timeout_member",
                                             "safety_number", "ack_safety", "create_thread", "approve_join", "deny_join", "profile", "avatar"][..]),
        member in arb_string(),
    ) {
        let (h, f) = session();
        let req = json!({"method": method, "server": f.server, "member": member, "role": "x", "on": true,
                          "group": f.group, "author": member, "sent_at": 1, "emoji": {"t": "unicode", "v": "👍"},
                          "text": "hi", "reply_to": {"author": member, "sent_at": 1}});
        assert_well_formed(&call(h, &req.to_string()));
    }

    /// Raw bytes (including invalid UTF-8) straight into the C entry point.
    #[test]
    fn raw_bytes_into_sg_call(bytes in prop::collection::vec(1u8..=255, 0..2048)) {
        let (h, _) = session();
        let c = CString::new(bytes).unwrap();
        let out = unsafe { sg_call(h, c.as_ptr()) };
        prop_assert!(!out.is_null());
        let s = unsafe { CStr::from_ptr(out) }.to_str().expect("responses are UTF-8").to_string();
        unsafe { sg_free(out) };
        assert_well_formed(&s);
    }

    /// Unknown handles never crash any entry point.
    #[test]
    fn unknown_handles(h in 1_000_000u64.., req in arb_string()) {
        let c = CString::new(req.replace('\0', "")).unwrap();
        let out = unsafe { sg_call(h, c.as_ptr()) };
        let s = unsafe { CStr::from_ptr(out) }.to_str().unwrap().to_string();
        unsafe { sg_free(out) };
        let v = assert_well_formed(&s);
        prop_assert!(v.get("err").is_some());
        prop_assert!(next_change(h, Duration::from_millis(1)).is_none());
        sg_stop(h);
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]

    /// sg_start with arbitrary config bytes returns 0 (with an error) or a
    /// working handle; it never panics.
    #[test]
    fn arbitrary_start_configs(bytes in prop::collection::vec(1u8..=255, 0..256)) {
        let c = CString::new(bytes).unwrap();
        let h = unsafe { sg_start(c.as_ptr()) };
        if h != 0 {
            sg_stop(h);
        }
    }
}

#[test]
fn null_pointers_are_handled() {
    let (h, _) = session();
    let out = unsafe { sg_call(h, std::ptr::null()) };
    let s = unsafe { CStr::from_ptr(out) }.to_str().unwrap().to_string();
    unsafe { sg_free(out) };
    assert!(assert_well_formed(&s).get("err").is_some());
    assert_eq!(unsafe { sg_start(std::ptr::null()) }, 0);
    unsafe { sg_free(std::ptr::null_mut()) };
}

/// After everything above, the shared session still works: no poisoned
/// locks or dead runtime.
#[test]
fn session_survives_fuzzing() {
    let (h, f) = session();
    for i in 0..200 {
        let req = json!({"method": METHODS[i % METHODS.len()], "server": f.server, "group": f.group, "text": "x"});
        assert_well_formed(&call(h, &req.to_string()));
    }
    let servers = ok(h, &json!({"method": "servers"}));
    assert!(servers.as_array().unwrap().iter().any(|s| s["name"] == "Night Owls"));
    ok(h, &json!({"method": "messages", "group": f.group, "limit": 5}));
}
