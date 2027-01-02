//! Runs guild-core's Client on the signal-cli backend against a fake
//! signal-cli process that speaks the same JSON-RPC.

use guild_core::client::{ChannelEdit, Client, ClientOptions, NewEmoji};
use guild_core::*;
use guild_signalcli::{list_accounts, SignalCliBackend, SignalCliOptions};
use std::sync::Arc;
use std::time::Duration;

#[path = "../../guild-core/tests/support/mod.rs"]
mod support;
use support::WAIT;

fn opts() -> SignalCliOptions {
    let script = format!("{}/tests/fake_signal_cli.py", std::env::var("CARGO_MANIFEST_DIR").unwrap());
    SignalCliOptions {
        binary: "python3".into(),
        prefix_args: vec!["-I".into(), script.into()],
        // A request waits as long as a test would (the fake is a Python
        // process, slow to start on a busy machine).
        timeout: WAIT,
        ..Default::default()
    }
}

#[tokio::test]
async fn full_client_over_fake_signal_cli() {
    // The fake ignores signal-cli's own flags, so strip them by wrapping.
    assert_eq!(list_accounts(&opts()).await.unwrap(), vec!["+15550000001".to_string()]);
    let backend = SignalCliBackend::start(opts()).await.unwrap();
    assert_eq!(backend.me().0, "00000000-0000-4000-8000-000000000001");
    let client = Client::start(Arc::new(backend), ClientOptions { data_dir: None, admin_reconcile_delay: Duration::ZERO, ..Default::default() }).await;

    // Stage 2: a server is a control group plus channel groups.
    let sid = client.create_server("Fake Owls", Some("🦉")).await.unwrap();
    let m = client.manifest(&sid).unwrap();
    let general = m.channels[0].group.id;
    let info = client.group_info(&general).unwrap();
    assert_eq!(info.title, "🦉 Fake Owls · #general");

    // Stage 4: inviting Bob makes the reconciler add him through updateGroup.
    let bob = Aci("00000000-0000-4000-8000-00000000000b".into());
    client.invite(&sid, &bob, false).await.unwrap();
    let start = std::time::Instant::now();
    while !client.group_info(&general).map(|g| g.members.contains(&bob)).unwrap_or(false) {
        assert!(start.elapsed() < WAIT, "bob never added");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let control = client.group_info(&m.control_group.id).unwrap();
    assert!(!control.members.contains(&bob), "sync=false members stay out of the control group");

    // Stage 1: send, and receive Bob's quoted reply and reaction.
    let t = client.send_text(&general, "echo:hello from bob", None).await.unwrap();
    let start = std::time::Instant::now();
    loop {
        let msgs = client.messages(&general, 10, None);
        let mine = msgs.iter().find(|x| x.sent_at == t);
        if msgs.iter().any(|x| x.body == "hello from bob" && x.quote.is_some())
            && mine.map(|x| x.reactions.iter().any(|r| r.label == "🔥")).unwrap_or(false)
        {
            break;
        }
        assert!(start.elapsed() < WAIT, "no reply: {msgs:#?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // Stage 3: emoji upload goes through uploadStickerPack; images come back.
    let pack = client
        .upload_emoji(&sid, vec![NewEmoji { name: "owl".into(), image: guild_core::png::draw_emoji(32, 0x8E6E53, guild_core::png::Face::Eyes), fallback: "🦉".into() }])
        .await
        .unwrap();
    let img = client.sticker_image(&pack, 0).await.unwrap();
    assert_eq!(&img[1..4], b"PNG");

    // Invite links: the planner turns the control group's link on; Carol
    // asks; approving her goes through updateGroup's members.
    let carol = Aci("00000000-0000-4000-8000-00000000000c".into());
    let link = |c: &Client| c.channels(sid.as_str()).invite_link;
    client.set_invites(&sid, guild_core::manifest::InviteMode::Approval).await.unwrap();
    let start = std::time::Instant::now();
    while !(link(&client).is_some() && client.join_requests(sid.as_str()).iter().any(|r| r.aci == carol.0)) {
        assert!(start.elapsed() < WAIT, "no link or no request from Carol");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let first = link(&client).unwrap();
    client.approve_join(&sid, &carol, true).await.unwrap();
    let start = std::time::Instant::now();
    while !client.group_info(&m.control_group.id).map(|g| g.members.contains(&carol) && g.requesting.is_empty()).unwrap_or(false) {
        assert!(start.elapsed() < WAIT, "Carol never let in");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    client.reset_invite_link(&sid).await.unwrap();
    client.set_invites(&sid, guild_core::manifest::InviteMode::Off).await.unwrap();
    let start = std::time::Instant::now();
    while client.group_info(&m.control_group.id).map(|g| g.invite_link.is_some()).unwrap_or(true) {
        assert!(start.elapsed() < WAIT, "link never turned off");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(link(&client).is_none() && !first.is_empty());

    // Announcement channel sets signal-cli's send permission.
    let ch = client.create_channel(&sid, "news", None, ChannelKind::Announcement, Visibility::Everyone).await.unwrap();
    let g = client.manifest(&sid).unwrap().channel(&ch).unwrap().group.id;
    let start = std::time::Instant::now();
    while !client.group_info(&g).map(|x| x.announcement_only).unwrap_or(false) {
        assert!(start.elapsed() < WAIT, "announcement flag never set");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// signal-cli stamps each message itself (its `send` takes no timestamp),
/// so a new post there couldn't be retried as the same message:
/// `start_post` waits for it to go, as `create_post` does, and its thread
/// names the timestamp signal-cli gave (see DESIGN.md, Sending files).
#[tokio::test]
async fn a_new_post_waits_for_signal_cli() {
    let backend = SignalCliBackend::start(opts()).await.unwrap();
    assert!(!backend.keeps_sent_at());
    let client = Client::start(Arc::new(backend), ClientOptions { data_dir: None, admin_reconcile_delay: Duration::ZERO, ..Default::default() }).await;
    let sid = client.create_server("Fake Owls", None).await.unwrap();
    let ch = client.manifest(&sid).unwrap().channels[0].clone();
    client.edit_channel(&sid, &ch.id, ChannelEdit { forum: Some(true), ..Default::default() }).await.unwrap();
    let id = client.start_post(&ch.group.id, "Dark mode", "please?", &[]).await.unwrap();
    // Back once it has gone: its thread made, nothing on its way.
    let t = client.threads(&ch.group.id).into_iter().find(|t| t.id == id).expect("its thread");
    assert!(t.sending.is_none());
    assert!(client.sending(&ch.group.id).is_empty());
    let root = client.thread_messages(&sid, &id);
    assert_eq!(root.first().map(|m| m.sent_at), Some(t.root_sent_at));
    assert!(root[0].body.contains("please?"));
}

/// The same for a media post: `start_media_post` waits on signal-cli.
#[tokio::test]
async fn a_new_media_post_waits_for_signal_cli() {
    let backend = SignalCliBackend::start(opts()).await.unwrap();
    let client = Client::start(Arc::new(backend), ClientOptions { data_dir: None, admin_reconcile_delay: Duration::ZERO, ..Default::default() }).await;
    let sid = client.create_server("Fake Owls", None).await.unwrap();
    let ch = client.manifest(&sid).unwrap().channels[0].clone();
    client.edit_channel(&sid, &ch.id, ChannelEdit { media: Some(true), ..Default::default() }).await.unwrap();
    let png = std::env::temp_dir().join(format!("sg-fake-cli-owl-{}.png", std::process::id()));
    std::fs::write(&png, guild_core::png::draw_emoji(32, 0x3D5AFE, guild_core::png::Face::Star)).unwrap();
    let id = client.start_media_post(&ch.group.id, "Owl", "", &[], png.to_str().unwrap()).await.unwrap();
    let t = client.threads(&ch.group.id).into_iter().find(|t| t.id == id).expect("its thread");
    assert!(t.sending.is_none());
    assert!(client.sending(&ch.group.id).is_empty());
    assert_eq!(client.thread_messages(&sid, &id).first().map(|m| m.sent_at), Some(t.root_sent_at));
    let _ = std::fs::remove_file(&png);
}

/// signal-cli tries a change that met another admin's once more itself;
/// when that one meets one too, it reports the 409 and we do as Signal's
/// apps do: fetch the group and send what's left. Nothing left (another
/// admin already added the person) is success.
#[tokio::test]
async fn a_group_change_meeting_another_is_tried_again() {
    use guild_core::backend::{BackendError, GroupChange};
    use serde_json::{json, Value};
    let backend = SignalCliBackend::start(opts()).await.unwrap();
    let call = |m: &'static str, p: Value| backend.call(m, p, WAIT);
    let updates = async || call("fakeCounts", Value::Null).await.unwrap()["updateGroup"].as_u64().unwrap();
    let g = backend.create_group("Owls", "", &[]).await.unwrap().id;
    let (bob, carol, dave) = (Aci("00000000-0000-4000-8000-00000000000b".into()), Aci("00000000-0000-4000-8000-00000000000c".into()), Aci("00000000-0000-4000-8000-00000000000d".into()));
    let before = updates().await;

    // Another admin adds Bob while we do: our change finds nothing left.
    call("fakeConflicts", json!({"n": 1, "member": bob.0})).await.unwrap();
    backend.update_group(&g, GroupChange { add_members: vec![bob.clone()], ..Default::default() }).await.unwrap();
    assert_eq!(updates().await, before + 1, "fetched again, nothing sent again");

    // Carol added meanwhile; Dave and the new name still to do.
    call("fakeConflicts", json!({"n": 1, "member": carol.0})).await.unwrap();
    let change = GroupChange { add_members: vec![carol.clone(), dave.clone()], title: Some("Owls at night".into()), ..Default::default() };
    backend.update_group(&g, change).await.unwrap();
    let info = backend.groups().await.unwrap().into_iter().find(|i| i.group.id == g).unwrap();
    assert!([&bob, &carol, &dave].iter().all(|a| info.members.contains(*a)) && info.title == "Owls at night", "{info:?}");
    assert_eq!(updates().await, before + 3);

    // A group that keeps changing: given up on after guild-core's tries.
    call("fakeConflicts", json!({"n": 50})).await.unwrap();
    let r = backend.update_group(&g, GroupChange { title: Some("Owls".into()), ..Default::default() }).await;
    assert!(matches!(r, Err(BackendError::Conflict)), "{r:?}");
    assert_eq!(updates().await, before + 3 + u64::from(guild_core::group_retry::ATTEMPTS));

    // Leaving meets a change too, and still leaves.
    call("fakeConflicts", json!({"n": 1})).await.unwrap();
    backend.leave_group(&g).await.unwrap();
    assert!(backend.groups().await.unwrap().iter().all(|i| i.group.id != g || !i.members.contains(&backend.me())));
}

/// A link's card goes as Signal's own, with its picture if there's room for
/// that at once. Its video comes after it, under the time that says so.
#[tokio::test]
async fn a_card_and_its_video() {
    use guild_core::backend::{Attachment, LinkPreview, OutgoingMessage, Quote};
    use guild_core::card_video::video_at;
    use guild_core::forward::Picture;
    use serde_json::{json, Value};
    let backend = SignalCliBackend::start(opts()).await.unwrap();
    let call = |m: &'static str, p: Value| backend.call(m, p, WAIT);
    let last = async || call("fakeSent", Value::Null).await.unwrap().as_array().unwrap().last().unwrap().clone();
    let g = backend.create_group("Owls", "", &[]).await.unwrap().id;
    let link = "https://example.org/owls/21";
    let image = Some(Attachment { id: "still".into(), ..Default::default() });
    let card = LinkPreview { url: link.into(), title: "Owls at night".into(), description: "Two of them.".into(), image };
    let still = Picture { id: "still".into(), content_type: "image/png".into(), bytes: b"a picture".to_vec(), width: 9, height: 9 };
    let msg = OutgoingMessage { body: format!("look {link}"), previews: vec![card.clone()], pictures: vec![still], ..Default::default() };
    let words = json!({"url": link, "title": "Owls at night", "words": "Two of them."});
    let mut whole = words.clone();
    whole["image"] = json!("data:image/png;base64,YSBwaWN0dXJl");

    let at = backend.send(&g, msg.clone()).await.unwrap();
    assert_eq!(last().await["card"], whole);
    // No room, now or for a while: the words and the card go all the same.
    call("fakeRoom", json!({"files": 0, "each": 1000})).await.unwrap();
    let start = std::time::Instant::now();
    backend.send(&g, msg.clone()).await.unwrap();
    assert!(start.elapsed() < Duration::from_secs(20));
    assert_eq!(last().await["card"], words);
    call("fakeRoom", json!({"files": null})).await.unwrap();
    // In an edit too.
    backend.send(&g, OutgoingMessage { edit_of: Some(at), pictures: vec![], ..msg.clone() }).await.unwrap();
    let edit = last().await;
    assert_eq!((&edit["card"], edit["edit"].as_u64()), (&words, Some(at)));
    // None that signal-cli would refuse the message for.
    for bad in [LinkPreview { title: String::new(), ..card.clone() }, LinkPreview { url: "https://example.org/other".into(), ..card }] {
        backend.send(&g, OutgoingMessage { previews: vec![bad], ..msg.clone() }).await.unwrap();
        assert_eq!(last().await["card"], Value::Null);
    }

    let file = std::env::temp_dir().join(format!("sg-fake-cli-owl-{}.mp4", std::process::id()));
    std::fs::write(&file, guild_core::clean_media::clean(guild_core::demo::clips::BLINK.to_vec()).unwrap()).unwrap();
    let quote = Some(Quote { author: backend.me(), sent_at: at, ..Default::default() });
    let video = OutgoingMessage { quote, attachments: vec![file.to_string_lossy().into_owned()], sent_at: Some(video_at(at)), ..Default::default() };
    assert_eq!(backend.send(&g, video.clone()).await.unwrap(), at + 1);
    assert_eq!(last().await["quote"].as_u64(), Some(at));
    // Any other message has the time signal-cli gives it, as ever.
    assert_ne!(backend.send(&g, OutgoingMessage { sent_at: Some(at + 2), ..video }).await.unwrap(), at + 2);
    let _ = std::fs::remove_file(&file);
}

/// Everything we can ask of signal-cli about a message or a group has a name
/// and a type that its commands know (the fake refuses any other).
#[tokio::test]
async fn signal_cli_takes_all_we_say() {
    use guild_core::rich::{BodyRange, RangeKind};
    let b = SignalCliBackend::start(opts()).await.unwrap();
    let bob = Aci("00000000-0000-4000-8000-00000000000b".into());
    let g = b.create_group("owls", "", std::slice::from_ref(&bob)).await.unwrap().id;
    let file = std::env::temp_dir().join(format!("sg-owl-{}.txt", uuid::Uuid::new_v4().simple()));
    std::fs::write(&file, b"hoot").unwrap();
    let ranges = vec![BodyRange { start: 0, length: 1, kind: RangeKind::Mention { aci: bob.clone() } }, BodyRange { start: 2, length: 2, kind: RangeKind::Bold }];
    let first = b.send(&g, OutgoingMessage { body: "\u{FFFC} hi".into(), ranges: ranges.clone(), ..Default::default() }).await.unwrap();
    let quote = Quote { author: b.me(), sent_at: first, text: "\u{FFFC} hi".into(), ranges, group: None };
    b.send(&g, OutgoingMessage { body: "hm".into(), quote: Some(quote), ..Default::default() }).await.unwrap();
    for voice in [true, false] {
        b.send(&g, OutgoingMessage { attachments: vec![file.to_string_lossy().into_owned()], voice, view_once: !voice, ..Default::default() }).await.unwrap();
    }
    let on = MessageRef { group: g, author: b.me(), sent_at: first };
    for to in [g, guild_core::ids::dm_group(&bob).unwrap()] {
        b.react(&to, &on, "🔥", false).await.unwrap();
        b.typing(&to, true).await.unwrap();
        b.delete(&to, first).await.unwrap();
    }
    b.set_member_label(&g, Some("🦉"), "Keeper").await.unwrap();
    let all = GroupChange {
        title: Some("owls!".into()),
        description: Some("of the barn".into()),
        make_admin: vec![bob.clone()],
        announcement_only: Some(true),
        invite_link: Some(true),
        reset_invite_link: true,
        members_access: Some(WhoMay::Members),
        details_access: Some(WhoMay::Admins),
        ..Default::default()
    };
    b.update_group(&g, all).await.unwrap();
    b.update_group(&g, GroupChange { revoke_admin: vec![bob.clone()], remove_members: vec![bob], invite_link: Some(false), ..Default::default() }).await.unwrap();
    b.leave_group(&g).await.unwrap();
    // And it does refuse: a name of no command's, a type that isn't its.
    for p in [serde_json::json!({"groupId": g.to_base64(), "targetSentTimestamp": 1}), serde_json::json!({"groupId": g.to_base64(), "targetTimestamp": "1"})] {
        assert!(b.call("remoteDelete", p, WAIT).await.unwrap_err().to_string().contains("doesn't take"));
    }
    std::fs::remove_file(&file).unwrap();
}
