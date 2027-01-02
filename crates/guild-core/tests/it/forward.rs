//! Forwarding a message (crate::forward), on the mock network: what the
//! people there get, read off the wire; what stops it, before anything has
//! gone; and its files, fetched first.

use guild_core::backend::{Backend, BackendEvent, LinkPreview, MessageMeta, OutgoingMessage, PollSpec, Quote};
use guild_core::client::{ChannelEdit, Client, ClientOptions};
use guild_core::ids::{dm_group, Aci, GroupId, MessageRef, ServerId};
use guild_core::mock::{FilesMode, MockBackend, MockNetwork};
use guild_core::rich::{BodyRange, RangeKind};
use guild_core::special::{ContactCard, ContactField, Special};
use guild_core::Change;
use std::sync::Arc;
use std::time::Duration;

use crate::support::*;

struct World {
    net: MockNetwork,
    you: Client,
    ada: Client,
    ada_b: MockBackend,
    /// On official Signal: what reaches him is read off the wire.
    cy: MockBackend,
    sid: ServerId,
    general: GroupId,
    /// You and Cy.
    friends: GroupId,
}

/// Ada's server, with you in it, and a plain group with Cy. `dir`: your
/// data folder.
async fn world(dir: Option<std::path::PathBuf>) -> World {
    let net = MockNetwork::new();
    let (you_b, ada_b, cy) = (net.account("You"), net.account("Ada"), net.account("Cy"));
    let client = |b: &MockBackend, data_dir| Client::start(Arc::new(b.clone()), ClientOptions { data_dir, ..Default::default() });
    let you = client(&you_b, dir).await;
    let ada = client(&ada_b, None).await;
    let friends = you_b.create_group("Friends", "", &[cy.me()]).await.unwrap().id;
    let sid = ada.create_server("Night Owls", None).await.unwrap();
    let general = ada.manifest(&sid).unwrap().channels[0].group.id;
    ada.invite(&sid, &you.me(), true).await.unwrap();
    until("you're in #general", || you.group_info(&general).is_some_and(|i| i.members.contains(&you.me())) && you.manifest(&sid).is_some()).await;
    until("and Friends", || you.group_info(&friends).is_some()).await;
    // And a chat with him alone.
    you.send_text(&dm_group(&cy.me()).unwrap(), "hi", None).await.unwrap();
    until("Cy hears you", || cy.drain().iter().any(|e| matches!(e, BackendEvent::Message { .. }))).await;
    World { net, you, ada, ada_b, cy, sid, general, friends }
}

/// `msg` from Ada in `g`, once you have it.
async fn from_ada(w: &World, g: &GroupId, msg: OutgoingMessage) -> MessageRef {
    let at = w.ada_b.send(g, msg).await.unwrap();
    let r = MessageRef { group: *g, author: w.ada.me(), sent_at: at };
    until("Ada's message", || shown(w, &r).is_some()).await;
    r
}

fn shown(w: &World, r: &MessageRef) -> Option<guild_core::views::MessageView> {
    w.you.messages(&r.group, 100, None).into_iter().find(|m| m.sent_at == r.sent_at && m.author == r.author.0)
}

/// Cy's next `n` messages, as they came.
async fn cys(w: &World, n: usize) -> Vec<BackendEvent> {
    let got = std::cell::RefCell::new(vec![]);
    until("what Cy gets", || {
        got.borrow_mut().extend(w.cy.drain().into_iter().filter(|e| matches!(e, BackendEvent::Message { .. })));
        got.borrow().len() >= n
    })
    .await;
    got.into_inner()
}

fn body(e: &BackendEvent) -> &str {
    let BackendEvent::Message { body, .. } = e else { panic!("{e:?}") };
    body
}

fn meta(e: &BackendEvent) -> &MessageMeta {
    let BackendEvent::Message { meta, .. } = e else { panic!("{e:?}") };
    meta
}

fn text(body: &str) -> OutgoingMessage {
    OutgoingMessage { body: body.into(), ..Default::default() }
}

/// A file to send, in a folder of its own.
fn file(name: &str, bytes: &[u8]) -> String {
    let dir = std::env::temp_dir().join(format!("sg-forward-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p.to_string_lossy().into_owned()
}

/// A reply in a server, with everything a message can carry: what Cy gets
/// has it all, with nothing of where, whose or when.
#[tokio::test]
async fn it_says_nothing_of_where_it_came_from() {
    let w = world(None).await;
    let stranger = Aci("0f0f0f0f-1111-4222-8333-444444444444".into());
    let first = from_ada(&w, &w.general, text("the plan")).await;
    let link = "https://example.org/owls";
    let long_ago = first.sent_at - 90 * 24 * 3600 * 1000;
    let mention = |start, aci: &Aci| BodyRange { start, length: 1, kind: RangeKind::Mention { aci: aci.clone() } };
    let picture = w.net.put_attachment(vec![7; 40], "image/png");
    let photo = file("signal-2026-09-01-101112.png", &[1; 30]);
    let source = OutgoingMessage {
        attachments: vec![photo.clone(), file("Minutes.pdf", &[2; 50])],
        quote: Some(Quote { author: w.you.me(), sent_at: long_ago, text: "quoted words".into(), ranges: vec![], group: None }),
        ranges: vec![mention(3, &w.ada.me()), mention(9, &stranger), BodyRange { start: 0, length: 4, kind: RangeKind::Bold }],
        previews: vec![LinkPreview { url: link.into(), title: "Owls".into(), description: "Of the night".into(), image: Some(picture.clone()) }],
        sent_at: Some(long_ago + 1),
        ..text(&format!("by \u{FFFC} and \u{FFFC}: {link}"))
    };
    let r = from_ada(&w, &w.general, source).await;
    let m = shown(&w, &r).unwrap();
    assert!(m.actions.can_forward);

    let said = w.you.forward(&r, &[w.friends, dm_group(&w.cy.me()).unwrap()], "  see :owl:  ", "").await.unwrap();
    assert_eq!(said, "Forwarded to Friends and Cy");
    let got = cys(&w, 4).await;
    // In each chat the note comes after, by its time too.
    for g in [w.friends, dm_group(&w.you.me()).unwrap()] {
        let here: Vec<&BackendEvent> = got.iter().filter(|e| matches!(e, BackendEvent::Message { group, .. } if *group == g)).collect();
        assert_eq!(here.len(), 2, "{got:?}");
        assert_eq!(body(here[0]), format!("by @Ada and @someone: {link}"));
        assert_eq!(body(here[1]), "  see 🦉");
        let (BackendEvent::Message { sent_at: a, attachments, quote, author, .. }, BackendEvent::Message { sent_at: b, .. }) = (here[0], here[1]) else { unreachable!() };
        assert!(a < b && *a > r.sent_at && *author == w.you.me() && quote.is_none());
        assert_eq!(meta(here[0]).ranges, [BodyRange { start: 0, length: 7, kind: RangeKind::Bold }]);
        let names: Vec<_> = attachments.iter().map(|a| (a.file_name.clone().unwrap(), a.content_type.clone(), a.size)).collect();
        assert_eq!(names, [("photo.png".into(), "image/png".to_string(), 30), ("Minutes.pdf".to_string(), m.attachments[1].content_type.clone(), 50)]);
        let card = &meta(here[0]).previews[0];
        assert_eq!((card.url.as_str(), card.title.as_str(), card.description.as_str()), (link, "Owls", "Of the night"));
        assert_eq!(w.cy.attachment(&card.image.as_ref().unwrap().id).await.unwrap(), [7; 40]);
    }
    // Every id and time of the source's, looked for in all of it.
    let wire = serde_json::to_string(&got).unwrap();
    let manifest = w.you.manifest(&w.sid).unwrap();
    let mut secrets = vec![w.ada.me().0, stranger.0, w.sid.0.clone(), w.general.to_base64(), manifest.control_group.id.to_base64(), "Night Owls".into(), "general".into(), "quoted words".into(), picture.id.clone(), "signal-2026".into()];
    secrets.extend([r.sent_at, first.sent_at, long_ago].map(|t| t.to_string()));
    secrets.extend(m.attachments.iter().map(|a| a.id.clone()));
    for s in secrets {
        assert!(!wire.contains(&s), "{s} in {wire}");
    }

    // Ours, in our own copy too.
    let ours = w.you.messages(&w.friends, 10, None);
    assert!(ours.iter().all(|m| m.is_me && m.sending.is_none()), "{ours:?}");
    let _ = std::fs::remove_file(photo);
}

/// Stickers, contacts, voice messages, webhook posts and story replies.
#[tokio::test]
async fn every_kind_that_goes() {
    let w = world(None).await;
    let dm = dm_group(&w.ada.me()).unwrap();
    let to_you = dm_group(&w.you.me()).unwrap();
    w.you.answer_request(&dm, guild_core::backend::RequestAnswer::Accept).await.unwrap();
    let at = guild_core::now_ms();
    let in_dm = |sent_at| MessageRef { group: dm, author: w.ada.me(), sent_at };

    let photo = w.net.put_attachment(vec![9; 20], "image/jpeg");
    let card = ContactCard { name: "Bo".into(), numbers: vec![ContactField { value: "555-0100".into(), label: "Work".into() }], avatar: Some(photo.clone()), ..Default::default() };
    w.net.signal_only(&w.ada_b, &to_you, at, "", Special::Contact { cards: vec![card.clone()] });
    w.net.signal_only(&w.ada_b, &to_you, at + 1, "love it", Special::StoryReply { author: Some(w.you.me()), sent_at: Some(at - 5) });
    until("both", || shown(&w, &in_dm(at + 1)).is_some()).await;
    // One at a time: a message with files to put up can be overtaken.
    w.you.forward(&in_dm(at), &[w.friends], "", "").await.unwrap();
    let mut got = cys(&w, 1).await;
    w.you.forward(&in_dm(at + 1), &[w.friends], "", "").await.unwrap();
    got.extend(cys(&w, 1).await);
    let Some(Special::Contact { cards }) = &meta(&got[0]).special else { panic!("{got:?}") };
    let avatar = cards[0].avatar.clone().unwrap();
    assert_eq!(ContactCard { avatar: None, ..cards[0].clone() }, ContactCard { avatar: None, ..card });
    assert_ne!(avatar.id, photo.id);
    assert_eq!(w.cy.attachment(&avatar.id).await.unwrap(), [9; 20]);
    assert_eq!((body(&got[1]), &meta(&got[1]).special), ("love it", &None), "its words, not whose story");
    let mine = w.you.messages(&w.friends, 10, None);
    assert_eq!(mine[0].special.as_ref().unwrap().contacts[0].name, "Bo");

    let voice = OutgoingMessage { voice: true, attachments: vec![file("Ada's phone 2026-09-01.m4a", &[3; 10])], ..Default::default() };
    let voice = from_ada(&w, &w.general, voice).await;
    w.you.forward(&voice, &[w.friends], "", "").await.unwrap();
    let mut got = cys(&w, 1).await;
    let sticker = guild_core::backend::Sticker { pack: guild_core::ids::PackRef { pack_id: "ab".repeat(16), pack_key: "cd".repeat(32) }, sticker_id: 3, emoji: "🦉".into() };
    let stuck = from_ada(&w, &w.general, OutgoingMessage { sticker: Some(sticker.clone()), ..Default::default() }).await;
    w.you.forward(&stuck, &[w.friends], "", "").await.unwrap();
    got.extend(cys(&w, 1).await);
    let (BackendEvent::Message { attachments, .. }, BackendEvent::Message { sticker: s, .. }) = (&got[0], &got[1]) else { unreachable!() };
    assert!(attachments[0].voice && attachments[0].file_name.as_deref() == Some("voice-message.aac"), "{attachments:?}");
    assert_eq!(s.as_ref(), Some(&sticker));

    // A webhook's post: its text, without the name it was posted as.
    let channel = w.ada.manifest(&w.sid).unwrap().channels[0].id.clone();
    w.ada.host_webhooks("https://hooks.example.org/").await.unwrap();
    until("Ada hosts", || !w.ada.webhook_hosts(&w.sid).is_empty()).await;
    let (id, token) = w.ada.create_webhook(&w.sid, &channel, "Builds", &w.ada.me()).await.unwrap();
    until("you have it", || w.you.webhooks(&w.sid).iter().any(|h| h.id == id)).await;
    let post = |s: &str| guild_core::webhook::WebhookPayload { content: Some(s.into()), username: Some("Secret CI".into()), ..Default::default() };
    // One made to become a control message of ours, once its head is off.
    let trap = format!("{}x", guild_core::control::PREFIX);
    for p in ["Build passed", &trap] {
        let sent_at = w.ada.webhook_post(&id, &token, &post(p)).await.unwrap();
        let r = MessageRef { group: w.general, author: w.ada.me(), sent_at };
        until("the post", || shown(&w, &r).is_some_and(|m| m.webhook.is_some())).await;
        assert_eq!(w.you.forward(&r, &[w.friends], "", "").await.is_ok(), p != trap);
    }
    assert_eq!(cys(&w, 1).await.iter().map(body).collect::<Vec<_>>(), ["Build passed"]);
}

/// Into a server where you may mention everyone, and a bot takes commands:
/// it pings nobody and runs nothing.
#[tokio::test]
async fn it_pings_nobody_and_runs_nothing() {
    let w = world(None).await;
    let code = |body: &str, start, length| OutgoingMessage { ranges: vec![BodyRange { start, length, kind: RangeKind::Monospace }], ..text(body) };
    let sid = w.you.create_server("Mine", None).await.unwrap();
    let mine = w.you.manifest(&sid).unwrap().channels[0].group.id;
    w.you.register_commands(&sid, &w.you.me(), vec![("roll".into(), "Dice".into(), String::new())]).await.unwrap();
    until("the command", || !w.you.commands_in(&mine, "").is_empty()).await;
    let everyone = "hey @everyone and @here, @everyone";
    for (msg, hidden) in [(code(everyone, 25, 9), "hey @\u{200B}everyone and @\u{200B}here, @everyone"), (text("/roll 6"), "\u{200B}/roll 6"), (text("/rolls 6"), "/rolls 6")] {
        let from = msg.body.clone();
        let r = from_ada(&w, &w.general, msg).await;
        w.you.forward(&r, &[mine, w.friends], "", "").await.unwrap();
        until("sent", || w.you.messages(&mine, 5, None).last().is_some_and(|m| m.body == hidden && m.sending.is_none())).await;
        assert!(w.you.messages(&mine, 5, None).last().unwrap().group_mentions.is_empty());
        assert_eq!(body(&cys(&w, 1).await[0]), from, "as it was, where it means nothing");
    }
}

/// Each reason not to, said before anything has gone anywhere.
#[tokio::test]
async fn a_refusal_sends_nothing_anywhere() {
    let w = world(None).await;
    let r = from_ada(&w, &w.general, text("hello there")).await;
    let refused = |to: Vec<GroupId>, note: &'static str| {
        let (you, r) = (w.you.clone(), r.clone());
        async move { you.forward(&r, &to, note, "").await.unwrap_err().user_text(0) }
    };
    assert_eq!(refused(vec![], "").await, "Pick up to 5 chats");
    assert_eq!(w.you.forward(&r, &[w.friends; 6], "", "").await.unwrap(), "Forwarded to Friends", "one chat, picked six times");
    cys(&w, 1).await;
    assert!(!refused(vec![w.friends, GroupId([9; 32])], "").await.is_empty(), "a chat we don't have");

    // Slowmode, AutoMod and an announcement channel, in the second chat.
    let cid = w.ada.manifest(&w.sid).unwrap().channels[0].id.clone();
    let view = || w.you.channels(&w.sid.0).categories.into_iter().flat_map(|c| c.channels).find(|c| c.group == w.general.to_base64()).unwrap();
    w.ada.set_automod(&w.sid, vec!["hello".into(), "there".into()], Default::default()).await.unwrap();
    until("the filter", || w.you.manifest(&w.sid).is_some_and(|m| !m.automod.is_off())).await;
    let why = refused(vec![w.friends, w.general], "").await;
    assert!(why.starts_with("#general: "), "{why}");
    w.ada.set_automod(&w.sid, vec!["gosh".into()], Default::default()).await.unwrap();
    until("another", || w.you.manifest(&w.sid).is_some_and(|m| m.automod.words.iter().any(|x| x == "gosh"))).await;
    assert!(refused(vec![w.friends, w.general], "gosh").await.starts_with("#general: "), "your own words too");
    w.ada.edit_channel(&w.sid, &cid, ChannelEdit { slowmode: Some(600), ..Default::default() }).await.unwrap();
    until("slowmode", || view().slowmode == 600).await;
    assert_eq!(w.you.forward(&r, &[w.general], "and mine", "").await.unwrap(), "Forwarded to #general", "the two go as one");
    until("both gone", || view().slowmode_wait > 0 && w.you.messages(&w.general, 9, None).iter().filter(|m| m.is_me && m.sending.is_none()).count() == 2).await;
    assert!(refused(vec![w.friends, w.general], "").await.starts_with("#general: "));

    // What isn't a message's content.
    let once = file("a.png", &[1; 9]);
    let poll = PollSpec { question: "?".into(), options: vec!["a".into(), "b".into()], allow_multiple: false };
    for m in [OutgoingMessage { view_once: true, attachments: vec![once.clone()], ..Default::default() }, OutgoingMessage { poll: Some(poll), ..Default::default() }] {
        let r = from_ada(&w, &w.general, m).await;
        assert!(!shown(&w, &r).unwrap().actions.can_forward);
        assert_eq!(w.you.forward(&r, &[w.friends], "", "").await.unwrap_err().user_text(0), "That message can't be forwarded.");
    }
    w.ada.delete_message(&w.general, r.sent_at).await.unwrap();
    until("deleted", || shown(&w, &r).is_some_and(|m| m.deleted && !m.actions.can_forward)).await;
    assert_eq!(refused(vec![w.friends], "").await, "That message can't be forwarded.");
    // Not one word of any of it went to Cy.
    w.you.send_text(&w.friends, "last", None).await.unwrap();
    assert_eq!(cys(&w, 1).await.iter().map(body).collect::<Vec<_>>(), ["last"]);
    let _ = std::fs::remove_file(once);
}

/// Files not here yet are fetched first, and told; one that's gone says so
/// and closing the picker stops it, with nothing sent and nothing left.
#[tokio::test]
async fn its_files_are_fetched_first() {
    let dir = std::env::temp_dir().join(format!("sg-forward-data-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    let w = world(Some(dir.clone())).await;
    let left = || std::fs::read_dir(dir.join("outbox")).map(|d| d.count()).unwrap_or(0);
    let two = OutgoingMessage { attachments: vec![file("a.png", &[1; 9]), file("b.zip", &[2; 9])], ..text("both") };
    let r = from_ada(&w, &w.general, two).await;
    let me = w.you.me();
    let mut heard = w.you.subscribe();

    w.net.block_files(&me, FilesMode::Hang);
    let going = {
        let (you, r, to) = (w.you.clone(), r.clone(), [w.friends]);
        tokio::spawn(async move { you.forward(&r, &to, "", "picker").await })
    };
    within("its first file", async {
        loop {
            if let Change::Forwarding { done, total, text } = heard.recv().await.unwrap() {
                assert_eq!((done, total, text.as_str()), (0, 2, "Getting its files: 1 of 2…"));
                break;
            }
        }
    })
    .await;
    w.you.cancel_forward("picker");
    assert!(within("it to stop", going).await.unwrap().is_err());
    // Closed before the call for it began: it doesn't go either.
    w.you.cancel_forward("early");
    assert!(within("that one too", w.you.forward(&r, &[w.friends], "", "early")).await.is_err());
    assert_eq!(left(), 0);

    // Never fetched here, and gone there.
    w.net.block_files(&me, FilesMode::Open);
    let gone = OutgoingMessage { attachments: vec![file("c.png", &[1; 9])], ..Default::default() };
    let g = from_ada(&w, &w.general, gone).await;
    w.net.forget_attachment(&shown(&w, &g).unwrap().attachments[0].id);
    let why = w.you.forward(&g, &[w.friends], "", "").await.unwrap_err().user_text(0);
    assert_eq!(why, "That photo isn't on Signal's servers any more, and it isn't on this device, so it can't be forwarded.");
    assert_eq!(left(), 0);

    // To two chats, slowly up, with a note: that waits for it.
    w.net.set_upload_delay(Duration::from_millis(80));
    w.net.set_disappearing_timer(&w.friends, Some(60));
    until("the timer", || w.you.group_info(&w.friends).is_some_and(|i| i.disappearing_timer == Some(60))).await;
    w.you.forward(&r, &[w.friends, dm_group(&w.cy.me()).unwrap()], "after", "").await.unwrap();
    assert!(left() > 0);
    let got = cys(&w, 4).await;
    let here: Vec<&BackendEvent> = got.iter().filter(|e| matches!(e, BackendEvent::Message { group, .. } if *group == w.friends)).collect();
    assert_eq!(here.iter().map(|e| (body(e), meta(e).expire_timer)).collect::<Vec<_>>(), [("both", Some(60)), ("after", Some(60))]);
    until("its copies gone", || left() == 0).await;
    let _ = std::fs::remove_dir_all(dir);
}

/// One that can't be sent stays in its chat, to retry, and goes whole.
#[tokio::test]
async fn one_that_fails_is_there_to_retry() {
    let w = world(None).await;
    let r = from_ada(&w, &w.general, OutgoingMessage { attachments: vec![file("a.png", &[1; 9])], ..text("look") }).await;
    w.net.fail_uploads(1);
    w.you.forward(&r, &[w.friends], "", "").await.unwrap();
    let failed = || w.you.messages(&w.friends, 5, None).into_iter().find(|m| m.sending.as_ref().is_some_and(|s| s.failed()));
    until("failed", || failed().is_some()).await;
    let m = failed().unwrap();
    assert!(!m.actions.can_forward, "not one that hasn't gone");
    let own = MessageRef { group: w.friends, author: w.you.me(), sent_at: m.sent_at };
    assert!(w.you.forward(&own, &[w.general], "", "").await.is_err());
    w.you.retry_send(&w.friends, m.sent_at).unwrap();
    let got = cys(&w, 1).await;
    let BackendEvent::Message { attachments, .. } = &got[0] else { unreachable!() };
    assert_eq!((body(&got[0]), attachments.len()), ("look", 1));
}
