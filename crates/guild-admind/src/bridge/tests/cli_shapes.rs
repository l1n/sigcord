//! What the live bridge does and hears, in signal-cli's own JSON: the fake
//! refuses what signal-cli doesn't take and tells only of what it writes
//! (guild-signalcli's `tests/signal_cli_shapes.json`, from its source).
//! Elsewhere on it: posts, edits and files (refused.rs, later.rs, files.rs),
//! roles (roles.rs), linking (links.rs), codes (tests.rs).

use super::cli_files::{file, guild, on_cli, receive, BOB, ME};
use super::files::written;
use super::signal_files::SignalFiles;
use super::support::{until_async, WAIT};
use super::*;
use guild_signalcli::SignalCliBackend;

const CAROL: &str = "00000000-0000-4000-8000-00000000000c";

/// An envelope of somebody's in the channel, whose `dataMessage` has this
/// besides its group.
fn said(who: &str, at: u64, group: &GroupId, data: Value) -> Value {
    json!({"sourceUuid": who, "sourceDevice": 1, "timestamp": at, "dataMessage": in_group(at, group, data)})
}

fn in_group(at: u64, group: &GroupId, mut data: Value) -> Value {
    data["timestamp"] = json!(at);
    data["groupInfo"] = json!({"groupId": group.to_base64(), "groupName": "", "revision": 2, "type": "DELIVER"});
    data
}

/// What signal-cli was told to do, by its method.
async fn told(cli: &SignalCliBackend, method: &str) -> Vec<Value> {
    let all = cli.call("fakeActed", Value::Null, WAIT).await.unwrap();
    all.as_array().unwrap().iter().filter(|a| a["method"] == method).cloned().collect()
}

/// All that members do in a channel, and what of it isn't for Discord.
#[tokio::test]
async fn what_members_do_reaches_discord() {
    let dir = tmp();
    let signal = SignalFiles::start(2, ME).await;
    let (cli, s) = on_cli(&dir, &signal).await;
    let (sid, general) = guild(&s).await;
    // Carol manages the server, so she's an admin of its groups.
    let (c, carol) = (&s.bridge.client, Aci(CAROL.into()));
    let keeper = c.create_role(&sid, "Keeper", 0, Permissions::ADMINISTRATOR, false).await.unwrap();
    c.invite(&sid, &carol, true).await.unwrap();
    c.set_role(&sid, &carol, &keeper, true).await.unwrap();
    until("she is", || c.group_info(&general).is_some_and(|g| g.admins.contains(&carol))).await;
    s.call("emoji_sync", json!({"guild": 1, "stickers": [{"id": 601, "name": "Wave", "emoji": "wave", "path": emoji_png(&dir, 601, 0x123456)}]})).await;
    let pack = c.manifest(&sid).unwrap().sticker_packs[0].pack.pack_id.clone();
    let post = s.call("post", json!({"channel": 20, "id": 100, "author": {"name": "Dee"}, "content": "hello"})).await["sent_at"].as_u64().unwrap();

    let at = now_ms();
    let down = |i: u64| json!({"adminDelete": {"targetAuthor": BOB, "targetAuthorUuid": BOB, "targetTimestamp": at + i, "targetSentTimestamp": at + i}});
    let from = |who: &str, i: u64, data: Value| said(who, at + i, &general, data);
    let long = "owls ".repeat(900);
    let react = |i: u64, remove: bool| from(BOB, i, json!({"reaction": {"emoji": "🔥", "targetAuthorUuid": ME, "targetAuthor": ME, "targetSentTimestamp": post, "isRemove": remove}}));
    let mut words = file("long.txt");
    words["contentType"] = json!("text/x-signal-plain");
    let envelopes = vec![
        from(BOB, 0, json!({"message": "**so** \u{FFFC} is here",
            "quote": {"id": post, "author": ME, "authorUuid": ME, "text": "Dee\nhello", "attachments": [], "textStyles": [{"style": "BOLD", "start": 0, "length": 3}]},
            "mentions": [{"name": "Bob", "uuid": BOB, "start": 7, "length": 1}], "textStyles": [{"style": "ITALIC", "start": 7, "length": 1}]})),
        from(BOB, 1, json!({"sticker": {"packId": "ab".repeat(16), "stickerId": 3}})),
        from(BOB, 2, json!({"sticker": {"packId": pack, "stickerId": 0}})),
        from(BOB, 3, json!({"pollCreate": {"question": "Owls?", "allowMultiple": false, "options": ["yes", "no"]}})),
        from(BOB, 4, json!({"message": long, "attachments": [words]})),
        json!({"sourceUuid": BOB, "timestamp": at + 5, "editMessage": {"targetSentTimestamp": at, "dataMessage": in_group(at + 5, &general, json!({"message": "Carol is here"}))}}),
        react(6, false),
        react(7, true),
        from(BOB, 8, json!({"remoteDelete": {"targetTimestamp": at, "timestamp": at}})),
        from(CAROL, 9, down(1)),
        // And nothing for Discord: what Bob may not take down, our account's
        // other device, a contact's card, what's typed and read, a vote, a
        // pin, a call, a new timer.
        from(BOB, 9, down(3)),
        json!({"sourceUuid": ME, "timestamp": at + 10, "syncMessage": {"sentMessage": in_group(at + 10, &general, json!({"message": "from my phone"}))}}),
        from(BOB, 11, json!({"contacts": [{"name": {"given": "Dan"}, "phone": [{"value": "+15550000009", "type": "HOME"}]}]})),
        json!({"sourceUuid": BOB, "timestamp": at + 12, "typingMessage": {"action": "STARTED", "timestamp": at + 12, "groupId": general.to_base64()}}),
        json!({"sourceUuid": BOB, "timestamp": at + 13, "receiptMessage": {"when": at + 13, "isRead": true, "timestamps": [post]}}),
        from(BOB, 14, json!({"pollVote": {"author": BOB, "authorUuid": BOB, "targetSentTimestamp": at + 3, "optionIndexes": [0], "voteCount": 1}})),
        from(BOB, 15, json!({"pinMessage": {"targetAuthor": BOB, "targetAuthorUuid": BOB, "targetSentTimestamp": at + 3, "pinDurationSeconds": 60}})),
        from(BOB, 16, json!({"groupCallUpdate": {"eraId": "1"}})),
        from(BOB, 17, json!({"isExpirationUpdate": true, "expiresInSeconds": 60})),
        from(BOB, 18, json!({"message": "that's all"})),
    ];
    receive(&cli, envelopes, &["long.txt"]).await;
    until("all has been passed on", || s.said("message").last().is_some_and(|m| m["content"] == "that's all")).await;
    let out = s.said("message");
    let text = |i: usize| out[i]["content"].as_str().unwrap();
    assert_eq!((0..out.len()).map(text).collect::<Vec<_>>(), ["**so** @Bob is here", "[sticker]", "[sticker Wave]", "📊 Owls?\n• yes\n• no", &long, "that's all"]);
    assert_eq!((&out[0]["reply_to"], &out[0]["author"]), (&json!("100"), &json!({"aci": BOB, "name": "Bob"})));
    assert_eq!(out[2]["sticker"], json!({"id": "601", "name": "Wave"}));
    assert!(out.iter().all(|m| m["files"] == json!([]) && m["missing"].is_null()), "a long text is no file");
    assert_eq!(s.said("edit").iter().map(|e| (e["id"].clone(), e["content"].clone())).collect::<Vec<_>>(), [(json!("9001"), json!("Carol is here"))]);
    assert_eq!(s.said("reaction").iter().map(|e| (e["id"].clone(), e["emoji"].clone(), e["remove"].clone())).collect::<Vec<_>>(), [(json!("100"), json!("🔥"), json!(false)), (json!("100"), json!("🔥"), json!(true))]);
    assert_eq!(s.said("delete").iter().map(|e| e["id"].clone()).collect::<Vec<_>>(), ["9001", "9002"], "his own, and the one Carol took down");
    c.set_role(&sid, &carol, &keeper, false).await.unwrap();
    until_async("she's an admin no more", || async { told(&cli, "updateGroup").await.iter().any(|u| u["groupId"] == general.to_base64() && u["removeAdmins"] == json!([CAROL])) }).await;
    until("no file is left", || std::fs::read_dir(dir.join("signal-cli/attachments")).unwrap().next().is_none()).await;
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// What Fletcher asks for, as signal-cli is told to do it. After a restart
/// it's told of a sticker's pack again, before the first sticker.
#[tokio::test]
async fn what_discord_does_reaches_signal_cli() {
    let dir = tmp();
    let signal = SignalFiles::start(2, ME).await;
    let (cli, s) = on_cli(&dir, &signal).await;
    let (_, general) = guild(&s).await;
    let post = |id: u64, text: &str, more: Value| {
        let mut p = json!({"channel": 20, "id": id, "author": {"name": "Dee"}, "content": text});
        p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        p
    };
    let at = s.call("post", post(100, "hello", json!({}))).await["sent_at"].as_u64().unwrap();
    // Two people's, which is one of ours.
    for (user, remove) in [(7, false), (8, false), (7, true), (8, true)] {
        s.call("react", json!({"id": 100, "emoji": "👍", "user": user, "remove": remove})).await;
    }
    let g = general.to_base64();
    let ours: Vec<Value> = told(&cli, "sendReaction").await;
    let to = |remove: bool| json!({"method": "sendReaction", "groupId": g, "emoji": "👍", "targetAuthor": ME, "targetTimestamp": at, "remove": remove});
    assert_eq!(ours, [to(false), to(true)]);

    // An embed's video, which comes after it.
    let link = "https://fixupx.com/owl_county_parks/status/1000000000000000021";
    let card = json!({"url": link, "title": "Owl County Parks", "description": "The box, last night."});
    let carded = s.call("post", post(101, link, json!({"card": card}))).await["sent_at"].as_u64().unwrap();
    let video = written(&dir, "owl.mp4", guild_core::demo::clips::BLINK);
    assert_eq!(s.call("card_video", json!({"id": 101, "url": link, "path": video, "gif": false})).await["sent_at"], carded + 1);

    s.call("delete", json!({"id": 100})).await;
    until_async("it's deleted", || async { told(&cli, "remoteDelete").await == [json!({"method": "remoteDelete", "groupId": g, "targetTimestamp": at})] }).await;

    let stickers = json!([{"id": "601", "name": "Wave"}]);
    s.call("emoji_sync", json!({"guild": 1, "stickers": [{"id": 601, "name": "Wave", "emoji": "wave", "path": emoji_png(&dir, 601, 0x123456)}]})).await;
    let pack = s.bridge.client.manifest(&s.bridge.state().guilds[&1].server).unwrap().sticker_packs[0].pack.clone();
    s.call("post", post(102, "[sticker: Wave]", json!({"stickers": stickers}))).await;
    assert!(told(&cli, "addStickerPack").await.is_empty(), "it has what it made");
    s.stop().await;
    drop(cli);

    let (cli, s) = on_cli(&dir, &signal).await;
    until("the bridge is back", || s.bridge.client.group_info(&general).is_some()).await;
    s.call("post", post(103, "[sticker: Wave]", json!({"stickers": stickers}))).await;
    assert_eq!(told(&cli, "addStickerPack").await, [json!({"method": "addStickerPack", "uri": format!("https://signal.art/addstickers/#pack_id={}&pack_key={}", pack.pack_id, pack.pack_key)})]);
    let sent = cli.call("fakeSent", Value::Null, WAIT).await.unwrap();
    assert!(sent.as_array().unwrap().iter().any(|m| m["to"] == g.as_str() && m["sticker"] == format!("{}:0", pack.pack_id)));

    // Not bridged any more: it says so there, and hears no more of it.
    s.call("unmirror", json!({"guild": 1})).await;
    let sent = cli.call("fakeSent", Value::Null, WAIT).await.unwrap();
    assert!(sent.as_array().unwrap().iter().any(|m| m["to"] == g.as_str() && m["message"].as_str().unwrap().contains("no longer bridged to Discord")));
    receive(&cli, vec![said(BOB, now_ms(), &general, json!({"message": "anyone?", "attachments": [file("late.jpg")]}))], &["late.jpg"]).await;
    until("its file is gone", || std::fs::read_dir(dir.join("signal-cli/attachments")).unwrap().next().is_none()).await;
    assert!(s.said("message").is_empty());
    s.stop().await;
    drop(cli);
    let _ = std::fs::remove_dir_all(&dir);
}
