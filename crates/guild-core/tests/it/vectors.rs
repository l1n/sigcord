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
    PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/vectors")
}

/// A paste case's chat and composer: the chat's, or the thread's when the
/// case has one (as the phone's thread screen sends it).
fn paste_place(i: &Value) -> (Option<guild_core::paste::Chat>, guild_core::paste::Composer) {
    let chat = serde_json::from_value(i["chat"].clone()).unwrap();
    let thread: Option<guild_core::paste::Thread> = serde_json::from_value(i.get("thread").cloned().unwrap_or(Value::Null)).unwrap();
    (chat, thread.map_or(guild_core::paste::Composer::Chat, |t| guild_core::paste::Composer::Thread(Some(t))))
}

/// A case's `probes` (`when::midnight_probes`' moments with their
/// offsets), or none.
fn probes(i: &Value) -> Vec<when::Local> {
    serde_json::from_value(i.get("probes").cloned().unwrap_or(json!([]))).unwrap()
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
        "gif_label_fits" => {
            let f = |k: &str| i[k].as_f64().unwrap_or_else(|| panic!("{name}: {k} in {i}")) as f32;
            json!(guild_core::media::gif_label_fits(f("w"), f("h"), f("text")))
        }
        "short_duration" => json!(fmt::short_duration(u("secs"))),
        "long_duration" => json!(fmt::long_duration(u("secs"))),
        "countdown" => json!(fmt::countdown(u("secs"))),
        "call_end_words" => json!(guild_core::calls::words::end_words_named(s("phase"), i["reason"].as_str().unwrap_or(""), b("incoming"), b("answered"), s("name"))),
        "group_end_words" => json!(guild_core::calls::words::group_end_words(s("reason"))),
        "peek_wait" => json!(guild_core::calls::peek_wait_ms(u("failures") as u32)),
        "call_link_title" => json!(guild_core::calls::words::link_title(s("name"))),
        "parse_call_link" => json!(guild_core::calls::words::parse_call_link(s("text"))),
        "discord_post" => {
            let look = guild_core::discord::look(&guild_core::discord::read(s("source"), &[]), None, &mut |_| vec![]);
            json!({"blocks": look.blocks, "right_to_left": guild_core::rich::right_to_left(&look.spans), "spans": look.spans})
        }
        "from_right" => json!(guild_core::bidi::from_right(s("text"))),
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
        "month_label" => json!(when::month_label(at("at"), at("now"))),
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
            let offers = json!(guild_core::send_offers::offers(&v));
            assert_eq!(j["offers"], offers);
            json!({"percent": v.percent(), "label": v.label(), "bytes_label": v.bytes_label(), "offers": offers})
        }
        "typing_line" => json!(guild_core::views::message::typing_line(&serde_json::from_value::<Vec<String>>(i["names"].clone()).unwrap())),
        "poll_form" => json!(guild_core::poll_words::form(u("answers") as usize, s("kind"), s("name"))),
        "attach_menu" => json!(guild_core::attach_menu::menu(b("thread"), b("now"), b("photos"))),
        "no_reply" => json!(guild_core::attach_menu::no_reply(serde_json::from_value(i["what"].clone()).unwrap(), s("who"))),
        "picker_choices" => json!(guild_core::picker::choices(b("editing"), b("now"))),
        "search_options" => json!({"options": guild_core::search::options(), "filters": guild_core::search::FILTERS}),
        "debug_log_not_sent" => json!(guild_core::debug_log_words::not_sent(s("why"))),
        "thread_create_form" => json!(guild_core::thread_words::create_form(s("body"))),
        "thread_name" => json!(guild_core::thread_words::name_of(s("typed")).ok()),
        "thread_rename_form" => json!(guild_core::thread_words::rename_form(s("name"))),
        "thread_count" => json!(guild_core::thread_words::count_label(u("count") as u32)),
        "thread_line" => {
            let last: Option<when::Local> = serde_json::from_value(i["at"].clone()).unwrap();
            json!(guild_core::thread_words::list_line(u("count") as u32, last, at("now"), b("clock24"), s("by")))
        }
        "thread_words" => json!(guild_core::thread_words::words()),
        "thread_panel_line" => json!(guild_core::thread_words::panel_line(u("count") as u32)),
        "thread_sections" => json!(guild_core::thread_words::sections(&serde_json::from_value::<Vec<bool>>(i["archived"].clone()).unwrap())),
        "thread_gate" => json!(guild_core::thread_words::gate(b("archived"), i["sending"].as_bool(), b("must_agree"), b("can_manage"))),
        // A forum's, the rules gate's, a stage's and a chat's call button's
        // words, and AutoMod's saved notice.
        "forum_words" => json!(guild_core::forum_words::words()),
        "forum_post_words" => {
            let last: Option<when::Local> = serde_json::from_value(i["at"].clone()).unwrap();
            json!(guild_core::forum_words::post_words(u("count") as u32, s("by"), last, at("now"), b("clock24")))
        }
        "forum_shown" => {
            let posts: Vec<Vec<String>> = serde_json::from_value(i["posts"].clone()).unwrap();
            json!(guild_core::forum_words::shown(&posts, &strings(&i["forum_tags"]), &strings(&i["picked"])))
        }
        "forum_empty" => json!(guild_core::forum_words::empty(b("any"), b("media"))),
        "forum_post_form" => json!(guild_core::forum_words::post_form(s("channel"), b("media"))),
        "forum_post_problem" => json!(guild_core::forum_words::post_problem(s("title"), b("media"), b("has_file"))),
        "forum_title_from_file" => json!(guild_core::forum_words::title_from_file(s("name"))),
        "rules_words" => json!(guild_core::rules_words::for_server(s("server"))),
        "stage_words" => json!(guild_core::stage_words::words()),
        "stage_lines" => json!(guild_core::stage_words::lines(u("speakers") as usize, u("audience") as usize, u("hands") as usize, b("moderator"))),
        "stage_person" => json!(guild_core::stage_words::person(b("speaking"), b("hand"), b("me"))),
        "call_button" => json!(guild_core::stage_words::call_button(s("kind"), s("name"), b("here"), u("people") as usize, b("busy"))),
        "automod_saved" => json!(guild_core::automod_notice::saved(u("lists") as usize, u("words") as usize, b("spam"), i["mention_limit"].as_u64().map(|n| n as u32))),
        "automod_mention_limit" => json!(guild_core::automod_mentions::mention_limit(i["limit"].as_u64().map(|n| n as u32))),
        "automod_mention_clamp" => json!(guild_core::automod_mentions::clamp(i["n"].as_i64().unwrap())),
        "story_compose_words" => json!(guild_core::story_compose::words()),
        "story_video" => json!({"length": guild_core::story_compose::video_length(u("ms")), "too_long": guild_core::story_compose::too_long(u("ms"))}),
        "story_text_count" => json!(guild_core::story_compose::text_count(u("chars") as usize)),
        "story_file_label" => json!(guild_core::story_compose::file_label(b("video"), i["ms"].as_u64())),
        "present_label" => json!(guild_core::present::present_label(i["from_newest"].as_f64().unwrap() as f32, i["view"].as_f64().unwrap() as f32, u("unseen") as usize)),
        "jump_limit" => json!(guild_core::present::limit_for(u("depth") as usize, u("limit") as usize)),
        "held" => json!(guild_core::present::held(u("count") as usize, u("read") as usize)),
        "app_confirms_copy" => json!(guild_core::copied::app_confirms(serde_json::from_value(i.clone()).unwrap())),
        "copy_handling" => json!(guild_core::copied::handling(serde_json::from_value(i["what"].clone()).unwrap())),
        "notice_bottom" => json!(guild_core::present::notice_bottom(i["rest"].as_f64().unwrap() as f32, i["composer_top"].as_f64().map(|t| t as f32), i["bar_top"].as_f64().map(|t| t as f32))),
        "map_together" => {
            let names: Vec<String> = serde_json::from_value(i["names"].clone()).unwrap();
            json!(guild_core::map_stage::look::together(&names.iter().map(String::as_str).collect::<Vec<_>>()))
        }
        "map_message_words" => json!({"hint": guild_core::map_stage::look::message_hint(s("name")), "sent": guild_core::map_stage::look::messaged(s("name"))}),
        "map_share_editor" => {
            let e = guild_core::friend_map::share_editor::editor(s("mode"), i["until"].as_u64(), at("now"), b("located"), &probes(i));
            json!(match i["name"].as_str() {
                Some(n) => e.named(n),
                None => e,
            })
        }
        "map_waiting" => json!(guild_core::friend_map::waiting::waiting(u("n"))),
        "midnight_probes" => json!(when::midnight_probes(at("now"))),
        "composer_placeholder" => json!(guild_core::app_words::placeholder(s("kind"), s("name"), b("note_to_self"))),
        "app_words" => json!(guild_core::app_words::words()),
        "chat_page" => json!(guild_core::chat_pages::page(s("page"))),
        "chat_line" => serde_json::from_value::<guild_core::chat_pages::Line>(i.clone()).expect("a line of a chat's pages").said(),
        "button_words" => json!(guild_core::button_words::WORDS),
        "settings_words" => json!(guild_core::settings_words::words()),
        "theme_line" => json!(guild_core::settings_words::theme_line(s("theme"))),
        "notify_channels" => json!(guild_core::notify_buttons::channels()),
        "independence" => json!(guild_core::independence::words()),
        "flavour" => json!(guild_core::flavour::Flavour::parse(s("name")).shows(b("release"))),
        "spoken_message" => json!(guild_core::spoken::message_line(s("who"), at("at"), at("now"), b("clock24"), s("said"))),
        "spoken_reaction" => json!(guild_core::spoken::reaction(s("label"), u("count") as u32, b("mine"))),
        "spoken_emoji" => json!(guild_core::spoken::emoji_name(s("name"))),
        "spoken_unread" => json!(guild_core::spoken::unread(s("name"), u("n") as u32)),
        "spoken_color" => json!(guild_core::spoken::color(u("rgb") as u32)),
        "spoken_in_call" => json!(guild_core::spoken::in_call(&serde_json::from_value(i["person"].clone()).unwrap())),
        "spoken_does" => json!(guild_core::spoken::does(serde_json::from_value(i["what"].clone()).unwrap(), s("to"))),
        "spoken_words" => json!(guild_core::spoken::words()),
        "spoken_news" => json!(guild_core::spoken::news(s("was"), &serde_json::from_value::<Vec<_>>(i["now"].clone()).unwrap())),
        "in_a_row" => json!(guild_core::lang::in_a_row(serde_json::from_value(i["way"].clone()).unwrap(), serde_json::from_value(i["parts"].clone()).unwrap())),
        "headed" => json!(guild_core::lang::headed(s("heading"), u("n") as usize)),
        "map_spot" => {
            let (names, friends): (Vec<&str>, Vec<(&str, &str)>) = (serde::Deserialize::deserialize(&i["names"]).unwrap(), serde::Deserialize::deserialize(&i["friends"]).unwrap());
            json!(guild_core::map_stage::look::spot(&names, &friends))
        }
        "picture_line" => json!(guild_core::chat_media::picture_line(serde_json::from_value(i["size"].clone()).unwrap(), u("bytes"), u("at") as usize, u("of") as usize)),
        "invite_line" => json!(admin_view::invite_line(s("line"), serde_json::from_value(i["expires"].clone()).unwrap(), at("now"), b("clock24"))),
        "chat_media_line" => json!(guild_core::chat_media::line(i["size"].as_u64(), s("author"), at("at"), at("now"), b("clock24"))),
        "chat_media_words" => json!(guild_core::chat_media::words()),
        "chat_words" => json!(guild_core::chat_words::words()),
        "data_words" => json!(guild_core::data_settings::words()),
        "share_contact_words" => json!(guild_core::share_contact::words()),
        "share_contact_view" => json!(guild_core::share_contact::view(&serde_json::from_value(i["draft"].clone()).unwrap())),
        "share_contact_picked" => json!(guild_core::share_contact::Draft::of_picked(&serde_json::from_value(i["card"].clone()).unwrap())),
        "chat_style_words" => json!(guild_core::chat_style::page::words()),
        "color_editor" => json!(guild_core::chat_style::custom::editor(&serde_json::from_value(i["draft"].clone()).unwrap())),
        "mark_ink" => {
            use guild_core::chat_style::ink::{mark_ink, plain_ground};
            let ground = i.get("theme").map_or_else(|| serde_json::from_value(i["ground"].clone()).unwrap(), |t| plain_ground(&serde_json::from_value(t.clone()).unwrap()));
            json!(mark_ink(u("ink") as u32, ground))
        }
        "readable_ink" => json!(guild_core::chat_style::ink::readable(u("ink") as u32, serde_json::from_value(i["ground"].clone()).unwrap())),
        "download_label" => json!(guild_core::auto_download::download_label(u("size"))),
        "quality_choice" => json!(guild_core::data_settings::quality_choice(&serde_json::from_value::<Vec<guild_core::staging::File>>(i["files"].clone()).unwrap(), serde_json::from_value(i["picked"].clone()).unwrap())),
        "mention_header" => json!(guild_core::chat_words::mention_header(s("query"))),
        "chat_welcome" => json!(guild_core::chat_words::welcome(s("kind"), s("name"), b("note_to_self"), b("locked"))),
        "reaction_tip" => {
            let names = |k: &str| -> Vec<String> { serde_json::from_value(i[k].clone()).unwrap() };
            json!(guild_core::chat_words::reaction_tip(&names("users"), &names("burst_users"), s("label"), i["fallback"].as_str()))
        }
        "people_list" => json!(guild_core::views::people::list(&serde_json::from_value(i["of"].clone()).unwrap())),
        "waiting_placeholder" => json!(guild_core::chat_words::waiting_placeholder(b("view_once"))),
        "open_waiting" => json!(guild_core::chat_words::open_waiting(s("name"))),
        "waiting_line" => json!(guild_core::chat_words::waiting_line(&serde_json::from_value::<Vec<u64>>(i["sizes"].clone()).unwrap(), b("view_once"), b("caption"))),
        "search_placeholder" => json!(guild_core::search::placeholder(i["server"].as_str())),
        "search_scope_note" => json!(guild_core::search::scope_note(i["server"].as_str())),
        "gif_save_label" => json!(guild_core::gif_words::save_label(u("n") as usize, u("of") as usize)),
        "gifs_none_yet_note" => json!(guild_core::gif_words::none_yet_note(b("touch"))),
        "menu_words" => json!(guild_core::menu_words::words()),
        "audit_until" => json!(admin_view::audit_until(at("until"), at("now"), b("clock24"))),
        "timed_out_line" => json!(guild_core::menu_words::timed_out_line(at("until"), at("now"), b("clock24"))),
        "member_apps" => json!(guild_core::menu_words::apps_shown(b("in_server"), b("can_send"))),
        "report_words" => json!(guild_core::report_words::words()),
        "server_pages" => json!(guild_core::server_pages::pages()),
        "server_words" => json!(guild_core::server_words::page(s("page"))),
        "server_line" => serde_json::from_value::<guild_core::server_words::Line>(i.clone()).expect("a line").said(),
        "audit_log_words" => json!(guild_core::server_pages::audit_words()),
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
            let cats: Vec<admin_view::Shelf> = serde_json::from_value(i["categories"].clone()).unwrap();
            json!(admin_view::default_category(&cats, admin_view::channel_kind(i["kind"].as_str().unwrap())))
        }
        "invite_choices" => json!(admin_view::invite_choices(i["max_uses"].as_u64().map(|n| n as u32))),
        // Invites', events' and the channel editor's (invite_words, event_rules, channel_editor).
        "invite_words" => json!(guild_core::invite_words::WORDS),
        "invite_facts" => json!(guild_core::invite_words::preview_facts(u("member_count") as u32, b("server"), b("approval"))),
        "invite_resolving" => json!(guild_core::invite_words::resolving(s("name"))),
        "invite_joined" => json!(guild_core::invite_words::joined(b("server"))),
        "invite_spent_advice" => json!(guild_core::invite_words::spent_advice(b("can_set"))),
        "event_limits" => {
            use guild_core::event_rules as e;
            json!({"name": e::NAME_MAX, "description": e::DESCRIPTION_MAX, "location": e::LOCATION_MAX})
        }
        "event_problem" => json!(guild_core::event_rules::problem(s("name"), s("description"), u("start"), i["end"].as_u64(), i["channel"].as_str(), s("location"))),
        "event_default_start" => json!(guild_core::event_rules::default_start(at("now"))),
        "event_status_line" => {
            let end: Option<when::Local> = serde_json::from_value(i["end"].clone()).unwrap();
            json!(guild_core::event_rules::status_line(s("status"), at("start"), end, at("now"), b("clock24")))
        }
        "events_summary" => json!(guild_core::event_rules::summary(&i["statuses"].as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect::<Vec<_>>())),
        "event_channels" => json!(guild_core::event_rules::channels(&serde_json::from_value::<Vec<_>>(i["channels"].clone()).unwrap())),
        "event_words" => json!(guild_core::event_rules::words()),
        "event_list_lines" => json!(guild_core::event_rules::list_lines(u("upcoming") as usize, b("can_create"))),
        "event_card_lines" => {
            let end: Option<when::Local> = serde_json::from_value(i["end"].clone()).unwrap();
            json!(guild_core::event_rules::card_lines(u("interested") as u32, s("creator"), s("place"), end, b("over"), at("now"), b("clock24")))
        }
        "channel_kind_choices" => json!(guild_core::channel_editor::kind_choices(s("current"))),
        "channel_kind_key" => json!(guild_core::channel_editor::kind_key(s("kind"), b("forum"), b("media"))),
        "channel_kind_parts" => json!(guild_core::channel_editor::kind_parts(s("key"))),
        "directory_ok" => json!(guild_core::channel_editor::directory_ok(s("key"))),
        "override_choices" => json!(guild_core::channel_editor::override_choices()),
        "webhook_channels" => json!(guild_core::channel_editor::webhook_channels(&serde_json::from_value::<Vec<_>>(i["channels"].clone()).unwrap())),
        "webhook_origin" => json!(guild_core::webhook::origin_line(s("host"), i["bridged_from"].as_str())),
        "timeout_choices" => json!(guild_core::choices::timeout_choices()),
        "automod_timeout_choices" => json!(guild_core::choices::automod_timeout_choices(i["current"].as_u64())),
        "mute_choices" => json!(guild_core::choices::mute_choices()),
        "slowmode_choices" => json!(guild_core::choices::slowmode_choices(u("current"))),
        "disappearing_choices" => json!(guild_core::choices::disappearing_choices(i["current"].as_u64())),
        "limits" => json!(guild_core::limits::limits()),
        "timeout_gate" => json!(guild_core::composer_note::timeout_gate(at("until"), at("now"), b("clock24"), s("server"))),
        "slowmode_note" => json!(guild_core::composer_note::slowmode_note(u("slowmode") as u32, u("left") as u32, b("exempt"))),
        "notify_menu" => {
            let until: Option<when::Local> = serde_json::from_value(i["until"].clone()).unwrap();
            let place: guild_core::notify_menu::Place = serde_json::from_value(i["place"].clone()).unwrap();
            let level = serde_json::from_value(i["level"].clone()).unwrap();
            json!(guild_core::notify_menu::entries(&place, level, b("muted"), until, at("now"), b("clock24")))
        }
        "schedule_probes" => json!(guild_core::scheduled::probes(at("now"))),
        "schedule_offers" => json!(guild_core::scheduled::offers(at("now"), &probes(i), b("clock24"))),
        "schedule_label" => json!(guild_core::scheduled::label(at("at"), at("now"), b("clock24"))),
        "schedule_first_pick" => json!(guild_core::scheduled::first_pick(u("now"))),
        "schedule_refusal" => json!(guild_core::scheduled::time_refusal(u("now"), u("due"))),
        "schedule_reminder" => json!(guild_core::scheduled::plain_reminder()),
        "schedule_words" => json!(guild_core::scheduled::words(serde_json::from_value(i["runs"].clone()).unwrap())),
        "rail_menu" | "drop_side" => {
            use guild_core::server_folders::{menu, side, Item, RailItem};
            let rail: Vec<RailItem> = serde_json::from_value(i["rail"].clone()).unwrap();
            let item = |k: &str| -> Item { serde_json::from_value(i[k].clone()).unwrap() };
            if name == "rail_menu" { json!(menu(&rail, &item("item"))) } else { json!(side(&rail, &item("item"), &item("target"), i["y"].as_f64().unwrap() as f32)) }
        }
        "category_target" => json!(guild_core::notify_menu::category_target(s("server"), s("category"))),
        "type_of_name" => json!(guild_core::file_types::type_of_name(s("name"))),
        "ext_of_type" => json!(guild_core::file_types::ext_of_type(s("mime"))),
        "media_post_ext" => json!(guild_core::file_types::media_post_ext(s("path"), s("mime"))),
        "view_once_failed" => json!(guild_core::engine::view_once::open_failed(i["code"].as_str(), s("why"))),
        "rings_members" => json!(guild_core::calls::rings_members(u("members") as usize)),
        "verify_words" => json!(guild_core::challenge::WORDS),
        "verify_answered" => json!(guild_core::challenge::answered(u("sent") as usize)),
        "verify_failed" => json!(guild_core::challenge::not_verified(s("why"))),
        "reply_failed" => json!(guild_core::notify_fold::reply_failed(s("group"), i["server"].as_str().map(String::from), s("why").to_string())),
        "unopened" => json!({"reply": guild_core::notify_fold::reply_unopened(s("group"), i["text"].as_str()), "buzz": guild_core::notify_fold::BUZZ_UNOPENED, "away": guild_core::notify_fold::unopened()}),
        "notify_buttons" => json!(guild_core::notify_buttons::buttons()),
        "dm_words" => json!(guild_core::dm_words::words()),
        "request_gate" => json!(guild_core::dm_words::request_gate(s("name"))),
        "blocked_gate" => json!(guild_core::dm_words::blocked_gate(s("name"))),
        "safety_compare" => json!(guild_core::dm_words::safety_compare(s("name"))),
        "safety_changed" => json!(guild_core::dm_words::safety_changed(s("name"))),
        "new_message_words" => json!(guild_core::new_message::words()),
        "username_lookup" => json!(guild_core::new_message::lookup_notice(s("query"), &serde_json::from_value(i["outcome"].clone()).unwrap())),
        "plain_group_words" => json!(guild_core::plain_group::words()),
        "new_group_words" => json!(guild_core::new_group::words()),
        "introduce_title" => json!(guild_core::new_group::introduce_title(s("name"), None)),
        "channel_icon" => json!(guild_core::channel_icon::icon(s("kind"), b("locked"))),
        "audit_groups" => json!(admin_view::AUDIT_GROUPS.iter().map(|(key, label)| json!({"key": key, "label": label})).collect::<Vec<_>>()),
        "update_post" => json!(updates::line(serde_json::from_value(i["platform"].clone()).unwrap(), s("body"))),
        "update_config" => json!(updates::config_view(s("text"))),
        "notify_fold" => {
            let mut state: guild_core::notify_fold::FoldState = serde_json::from_value(i.get("state").cloned().unwrap_or(json!({}))).unwrap();
            state.lock(i["locked"] == true);
            let f = guild_core::notify_fold::fold(&mut state, serde_json::from_value(i["batch"].clone()).unwrap(), i["open"].as_str(), u("now"));
            json!({"gone": f.gone, "shown": f.shown, "wake_at": f.wake_at, "state": state})
        }
        "presence_line" => {
            let p: guild_core::presence::MyPresence = serde_json::from_value(i["presence"].clone()).unwrap();
            let v = guild_core::presence::my_view(&p, u("now"), b("connected"), i["demo"].as_bool().unwrap_or(false));
            json!({"line": v.line, "line_kind": v.line_kind, "dot": v.dot, "status_line": v.status_line, "dnd": v.dnd})
        }
        "status_line" => json!(guild_core::presence::status_line(i["text"].as_str(), i["emoji"].as_str())),
        "status_clear_at" => json!(guild_core::presence::clear_at(u("choice") as usize, at("now"), &probes(i))),
        "search_count" => json!(guild_core::search::count_label(u("hits") as usize)),
        "account_here" => json!(guild_core::at_rest::account_here(std::path::Path::new(s("db")))),
        "switch_empty" => json!(guild_core::switcher::empty_words(s("query"))),
        "call_state" => guild_core::calls::door::step_json(i).unwrap_or_else(|e| panic!("call_state: {e}")),
        "call_log_track" => guild_core::calls::door::log_json(i).unwrap_or_else(|e| panic!("call_log_track: {e}")),
        "call_screen" => guild_core::calls::door::screen_json(i).unwrap_or_else(|e| panic!("call_screen: {e}")),
        "ring_words" => json!(guild_core::calls::words::ring_words(&serde_json::from_value(i["ring"].clone()).unwrap_or_else(|e| panic!("ring_words: {e}")))),
        "call_place_label" => json!(guild_core::calls::words::place_label(s("channel"), i["server"].as_str())),
        "call_status" => json!(guild_core::calls::words::direct_status(s("phase"), b("video"), i["elapsed"].as_u64().unwrap_or(0))),
        "video_react" => json!(guild_core::calls::words::video_react(b("connected"), b("can_video"), b("sending"))),
        "hidden_line" => json!(guild_core::chats::hidden_line(u("count") as u32)),
        "story_text_colors" => json!(guild_core::stories::text_colors(serde_json::from_value(i["mode"].clone()).unwrap(), u("color") as u32)),
        "view_once_ext" => json!(guild_core::outbox::view_once_ext(s("path"), i["name"].as_str().unwrap_or(""), i["mime"].as_str().unwrap_or(""))),
        "stage_files" => {
            let files = |k: &str| -> Vec<guild_core::staging::File> { serde_json::from_value(i[k].clone()).unwrap_or_default() };
            json!(guild_core::staging::stage(&files("waiting"), &files("adding")))
        }
        "view_once_ok" => {
            let waiting: Vec<guild_core::staging::File> = serde_json::from_value(i["waiting"].clone()).unwrap();
            let at = if i["thread"].as_bool().unwrap_or(false) { guild_core::paste::Composer::Thread(None) } else { guild_core::paste::Composer::Chat };
            json!(guild_core::staging::view_once_ok(&waiting, at))
        }
        "files_unread" => json!(guild_core::staging::unread_notice(u("failed") as usize)),
        "edit_paste" => {
            let (chat, at) = paste_place(i);
            json!(guild_core::paste::edit_paste(serde_json::from_value(i["pasted"].clone()).unwrap(), chat.as_ref(), at))
        }
        "upload_refusal" => {
            let (chat, at) = paste_place(i);
            json!(guild_core::paste::upload_refusal(chat.as_ref(), at))
        }
        "voice_refusal" => {
            let (chat, at) = paste_place(i);
            json!(guild_core::voice_note::refusal(chat.as_ref(), at, i["waiting"].as_u64().unwrap_or(0) as usize))
        }
        "paste_refusal" => {
            let (chat, at) = paste_place(i);
            json!(guild_core::paste::refusal(chat.as_ref(), at, i["editing"].as_bool().unwrap_or(false)))
        }
        "sticker_link" => json!(guild_core::ids::PackRef::from_link(s("text"))),
        "emoji_query_at" => {
            use guild_core::emoji::complete::{header, query_at_utf16};
            let picked: Vec<(usize, usize)> = i["picked"].as_array().unwrap().iter().map(|p| (p["start"].as_u64().unwrap() as usize, p["len"].as_u64().unwrap() as usize)).collect();
            json!(query_at_utf16(s("text"), u("cursor") as usize, &picked).map(|(at, query)| json!({"at": at, "query": query, "header": header(&query)})))
        }
        "typed_runs" => json!(guild_core::typed_shortcut::runs(s("text"), b("reply"))),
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
        "delete_server_confirm" => json!(guild_core::asks::delete_server_confirm(s("name"))),
        "typed_matches" => json!(guild_core::asks::typed_matches(s("expect"), s("typed"))),
        "end_poll_confirm" => json!(guild_core::asks::end_poll_confirm()),
        "stories_off_confirm" => json!(guild_core::asks::stories_off_confirm()),
        "hide_story_confirm" => json!(guild_core::asks::hide_story_confirm(s("name"))),
        "delete_story_confirm" => json!(guild_core::asks::delete_story_confirm()),
        "unban_confirm" => json!(guild_core::asks::unban_confirm(s("name"))),
        "delete_thread_confirm" => json!(guild_core::asks::delete_thread_confirm(s("name"))),
        "cancel_event_confirm" => json!(guild_core::asks::cancel_event_confirm(s("name"))),
        "delete_event_confirm" => json!(guild_core::asks::delete_event_confirm(s("name"))),
        "delete_call_link_confirm" => json!(guild_core::calls::links::delete_confirm(s("name"))),
        "call_link_words" => json!(guild_core::calls::links::WORDS),
        "remove_from_call_ask" => json!(guild_core::calls::links::remove_ask(s("name"))),
        "join_requests_line" => json!(guild_core::calls::links::requests_line(&serde_json::from_value::<Vec<String>>(i["names"].clone()).unwrap())),
        "end_stage_confirm" => json!(guild_core::asks::end_stage_confirm()),
        "reset_invite_link_confirm" => json!(guild_core::asks::reset_invite_link_confirm()),
        "delete_invite_confirm" => json!(guild_core::asks::delete_invite_confirm(s("code"))),
        "delete_webhook_confirm" => json!(guild_core::asks::delete_webhook_confirm(s("name"))),
        "remove_commands_confirm" => json!(guild_core::asks::remove_commands_confirm(s("name"), u("commands") as usize)),
        "stop_following_confirm" => json!(guild_core::asks::stop_following_confirm(s("source"), s("target"))),
        "unfollow_channel_confirm" => json!(guild_core::asks::unfollow_channel_confirm(s("name"))),
        "forward_picked" => json!(guild_core::forward::picked_line(u("n") as usize)),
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
    use guild_core::manifest::Rejection;
    match e["code"].as_str().unwrap() {
        "timed_out" => ClientError::TimedOut { until: e["until"].as_u64().unwrap() },
        "slowmode" => ClientError::Slowmode { wait: e["wait"].as_u64().unwrap() as u32 },
        "automod" => ClientError::AutoMod { reason: serde_json::from_value(e["reason"].clone()).unwrap() },
        "rules_first" => ClientError::RulesFirst,
        "onboard_first" => ClientError::OnboardFirst,
        "no_send" => ClientError::NoSend,
        "not_joined" => ClientError::NotJoined { server: e["server"].as_bool().unwrap() },
        "group_ended" => ClientError::GroupEnded { server: e["server"].as_bool().unwrap() },
        "admins_only" => ClientError::AdminsOnly { server: e["server"].as_bool().unwrap() },
        "age_gate" => ClientError::AgeGate,
        "thread_archived" => ClientError::ThreadArchived,
        "posts_only" => ClientError::PostsOnly { files: e["files"].as_bool().unwrap() },
        "no_react" => ClientError::NoReact,
        // A change to a server that isn't made.
        "rejected" => ClientError::Rejected(match e["why"].as_str().unwrap() {
            "missing_permission" => Rejection::MissingPermission(Box::leak(e["permission"].as_str().unwrap().to_string().into_boxed_str())),
            "not_member" => Rejection::NotMember,
            "owner_only" => Rejection::OwnerOnly,
            "hierarchy" => Rejection::Hierarchy,
            other => panic!("user_text.json: no such rejection {other}"),
        }),
        "send_refused" => {
            use guild_core::client::Attempt;
            // What was refused: a message unless the case names another.
            let what = match e["what"].as_str().unwrap_or("send") {
                "send" => Attempt::Send,
                "edit" => Attempt::Edit,
                "delete" => Attempt::Delete,
                "pin" => Attempt::Pin,
                "unpin" => Attempt::Unpin,
                "vote" => Attempt::Vote,
                "end_poll" => Attempt::EndPoll,
                "react" => Attempt::React,
                other => panic!("user_text.json: no such attempt {other}"),
            };
            ClientError::SendRefused { what, cause: guild_core::backend::BackendError::Forbidden("whatever the backend said".into()) }
        }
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
