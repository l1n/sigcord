//! Bridges to Discord on the mock Signal network: a bridge account mirrors
//! a server, posts as Discord authors, and copies a channel's past in as
//! history that members get in place, with no flood and no duplicates.
//!
//! Cast: `bot` is the bridge's own account (it owns the server), `ada`
//! runs sigcord, `linus` has only Signal's app (we read his raw events).

use guild_core::above::Above;
use guild_core::backend::*;
use guild_core::client::{Client, ClientOptions, LayoutCategory, LayoutChannel, LayoutThread};
use guild_core::control::ReactionEmoji;
use guild_core::history::HistoryItem;
use guild_core::ids::*;
use guild_core::manifest::Visibility;
use guild_core::mock::{FilesMode, MockBackend, MockNetwork};
use std::sync::Arc;
use std::time::Duration;

use crate::support::*;

mod files;
mod guests;
mod markdown;
mod marks;

fn opts() -> ClientOptions {
    ClientOptions { data_dir: None, admin_reconcile_delay: Duration::from_millis(50), history_spread: Duration::ZERO, ..Default::default() }
}

struct World {
    net: MockNetwork,
    bot_b: MockBackend,
    bot: Client,
    ada: Client,
    linus: MockBackend,
    sid: ServerId,
    general: GroupId,
    staff: GroupId,
}

/// The bot mirrors a guild: a category with #general and a private
/// #staff, then lets Ada (sigcord) and Linus (Signal's app) in.
async fn world() -> World {
    let net = MockNetwork::new();
    let bot_b = net.account("Fletcher bridge");
    let bot = Client::start(Arc::new(bot_b.clone()), opts()).await;
    let ada = Client::start(Arc::new(net.account("Ada")), opts()).await;
    let linus = net.account("Linus");
    let sid = bot.create_server("Mirrored Guild", None).await.unwrap();
    bot.ensure_bridge(&sid, "Discord").await.unwrap();
    let cats = vec![LayoutCategory { id: None, name: "Text Channels".into(), position: 0, ..Default::default() }];
    let chans = vec![
        LayoutChannel { name: "general".into(), topic: "chat".into(), category: Some(0), position: 0, ..Default::default() },
        LayoutChannel { name: "staff".into(), category: Some(0), position: 1, visibility: Visibility::Roles(Default::default()), ..Default::default() },
    ];
    let (_, ids) = bot.bridge_layout(&sid, cats, chans).await.unwrap();
    let m = bot.manifest(&sid).unwrap();
    let (general, staff) = (m.channel(&ids[0]).unwrap().group.id, m.channel(&ids[1]).unwrap().group.id);
    bot.invite(&sid, &ada.me(), true).await.unwrap();
    bot.invite(&sid, &linus.me(), false).await.unwrap();
    let v = bot.manifest(&sid).unwrap().version;
    until("Ada has the server", || ada.manifest(&sid).is_some_and(|m| m.version == v)).await;
    until("both are in #general", || net.group(&general).is_some_and(|g| g.members.contains(&ada.me()) && g.members.contains(&linus.me()))).await;
    World { net, bot_b, bot, ada, linus, sid, general, staff }
}

fn item(at: u64, name: &str, text: &str) -> HistoryItem {
    HistoryItem { author: Aci::new("ignored"), sent_at: at, body: guild_core::bridge::body(name, text), ..Default::default() }
}

/// Posts show as their Discord authors in our apps; Signal's app gets the
/// header line. Replies, edits, deletes and reactions follow them. A
/// private Discord channel is for the server's administrators only, and
/// only the bridge's account gets a name from its header.
#[tokio::test]
async fn mirrors_a_guild_and_posts_as_its_authors() {
    let w = world().await;
    let m = w.bot.manifest(&w.sid).unwrap();
    assert!(m.categories.iter().any(|c| c.name == "Text Channels"));
    assert_eq!(m.channels.iter().find(|c| c.group.id == w.general).unwrap().topic, "chat");
    assert!(!w.net.group(&w.staff).unwrap().members.contains(&w.ada.me()), "a private channel stays with the admins");

    let at = w.bot.bridge_post(&w.general, "Dee", "hello from Discord", vec![], None).await.unwrap();
    until("Ada sees it as Dee", || {
        w.ada.messages(&w.general, 10, None).iter().any(|m| m.sent_at == at && m.webhook.as_deref() == Some("Dee") && m.body == "hello from Discord" && !m.imported)
    })
    .await;
    let raw = w.linus.drain();
    assert!(
        raw.iter().any(|e| matches!(e, BackendEvent::Message { body, .. } if body == "🪝 Dee\nhello from Discord")),
        "Signal's app shows the header line"
    );

    // Ada answers; the bridge replies to her as another Discord author.
    let hers = w.ada.send_text(&w.general, "hi Dee", None).await.unwrap();
    let her = MessageRef { group: w.general, author: w.ada.me(), sent_at: hers };
    until("the bot has Ada's message", || w.bot.messages(&w.general, 10, None).iter().any(|m| m.sent_at == hers)).await;
    let reply = w.bot.bridge_post(&w.general, "Eve", "hi Ada", vec![], Some(&her)).await.unwrap();
    until("Ada sees the reply quoting her", || {
        w.ada.messages(&w.general, 10, None).iter().any(|m| m.sent_at == reply && m.quote.as_ref().is_some_and(|q| q.sent_at == hers && q.text == "hi Dee"))
    })
    .await;

    w.bot.bridge_edit(&w.general, at, "Dee", "hello, edited").await.unwrap();
    until("the edit lands", || w.ada.messages(&w.general, 10, None).iter().any(|m| m.sent_at == at && m.body == "hello, edited" && m.edited && m.webhook.as_deref() == Some("Dee"))).await;
    let target = MessageRef { group: w.general, author: w.bot.me(), sent_at: at };
    w.bot.react(&target, ReactionEmoji::Unicode("👍".into()), true).await.unwrap();
    until("the reaction lands", || w.ada.messages(&w.general, 10, None).iter().any(|m| m.sent_at == at && m.reactions.iter().any(|r| r.label == "👍")))
        .await;
    w.bot.delete_message(&w.general, reply).await.unwrap();
    until("the delete lands", || w.ada.messages(&w.general, 10, None).iter().any(|m| m.sent_at == reply && m.deleted)).await;

    // Anyone else's 🪝 header is just text.
    let fake = w.ada.send_text(&w.general, "🪝 Dee\nnot really", None).await.unwrap();
    until("the bot has it", || w.bot.messages(&w.general, 20, None).iter().any(|m| m.sent_at == fake)).await;
    assert!(w.bot.messages(&w.general, 20, None).iter().find(|m| m.sent_at == fake).unwrap().webhook.is_none());

    // Only someone who manages webhooks adds a bridge.
    assert!(w.ada.ensure_bridge(&w.sid, "Mine").await.is_err());
    assert!(w.ada.bridge_post(&w.general, "Dee", "x", vec![], None).await.is_err(), "Ada hosts no bridge");
}

/// A reply quoting a bridged post reads "@Dee …" in our apps, as on
/// Discord, not "@Fletcher bridge 🪝 Dee …"; and a reply from Discord to
/// one does too. Signal's app gets what it always did: a quote of the
/// bridge account's message, header line and all. A quote of anyone
/// else's 🪝 header stays as it was written.
#[tokio::test]
async fn quotes_of_bridged_posts_read_as_their_authors() {
    let w = world().await;
    let at = w.bot.bridge_post(&w.general, "Dee", "look at this", vec![], None).await.unwrap();
    until("Ada has Dee's post", || w.ada.messages(&w.general, 10, None).iter().any(|m| m.sent_at == at)).await;
    let dee = MessageRef { group: w.general, author: w.bot.me(), sent_at: at };
    let post = w.ada.messages(&w.general, 10, None).into_iter().find(|m| m.sent_at == at).unwrap();
    assert_eq!(post.bridged_from.as_deref(), Some("Discord"), "its card says where it came from");
    w.linus.drain();

    let mine = w.ada.send_text(&w.general, "nice", Some(&dee)).await.unwrap();
    let quote = |c: &Client, at: u64| c.messages(&w.general, 20, None).into_iter().find(|m| m.sent_at == at).and_then(|m| m.quote);
    let q = quote(&w.ada, mine).expect("our reply quotes Dee");
    assert_eq!((q.author_name.as_str(), q.text.as_str(), q.sent_at), ("Dee", "look at this", at));
    assert_eq!(q.author, w.bot.me().0, "a tap still finds the bridge account's message");
    until("the bot has Ada's reply", || quote(&w.bot, mine).is_some()).await;
    assert_eq!(quote(&w.bot, mine).unwrap().author_name, "Dee");

    // Signal's app: the quote is the bridge account's, header line and all.
    let raw = std::sync::Mutex::new(vec![]);
    until("Linus gets Ada's reply", || {
        let mut raw = raw.lock().unwrap();
        raw.extend(w.linus.drain());
        raw.iter().any(|e| matches!(e, BackendEvent::Message { body, .. } if body == "nice"))
    })
    .await;
    let raw = raw.into_inner().unwrap();
    let sent = raw.iter().find_map(|e| match e {
        BackendEvent::Message { body, quote, .. } if body == "nice" => quote.clone(),
        _ => None,
    });
    let sent = sent.expect("it quotes");
    assert_eq!((sent.author.clone(), sent.sent_at), (w.bot.me(), at));
    assert!(sent.text.starts_with("🪝 Dee\n"), "unchanged for Signal's app: {:?}", sent.text);

    // A Discord reply to Dee, through the bridge, reads the same.
    let back = w.bot.bridge_post(&w.general, "Eve", "agreed", vec![], Some(&dee)).await.unwrap();
    until("Ada sees Eve answer Dee", || quote(&w.ada, back).is_some_and(|q| q.author_name == "Dee" && q.text == "look at this")).await;

    // Someone else's 🪝 header is just text, quoted or not.
    let fake = w.ada.send_text(&w.general, "🪝 Dee\nnot really", None).await.unwrap();
    let theirs = MessageRef { group: w.general, author: w.ada.me(), sent_at: fake };
    let r = w.ada.send_text(&w.general, "huh", Some(&theirs)).await.unwrap();
    let q = quote(&w.ada, r).unwrap();
    assert_eq!(q.author_name, "Ada");
    assert!(q.text.starts_with("🪝 Dee"), "{:?}", q.text);
}

/// A copy of a channel's past: kept by the bot without a single Signal
/// message, shared with members in place and in order, with original
/// times, and never twice, even after the bot restarts.
#[tokio::test]
async fn copied_history_reaches_members_in_place() {
    let dir = std::env::temp_dir().join(format!("sg-bridge-{}", uuid::Uuid::new_v4().simple()));
    let net = MockNetwork::new();
    let bot_b = net.account("Fletcher bridge");
    let stored = ClientOptions { data_dir: Some(dir.clone()), save_interval: Duration::from_millis(50), ..opts() };
    let bot = Client::start(Arc::new(bot_b.clone()), stored.clone()).await;
    let ada = Client::start(Arc::new(net.account("Ada")), opts()).await;
    let linus = net.account("Linus");
    let sid = bot.create_server("Mirrored Guild", None).await.unwrap();
    bot.ensure_bridge(&sid, "Discord").await.unwrap();
    let general = bot.manifest(&sid).unwrap().channels[0].group.id;
    bot.invite(&sid, &ada.me(), true).await.unwrap();
    bot.invite(&sid, &linus.me(), false).await.unwrap();
    until("both are in", || net.group(&general).is_some_and(|g| g.members.contains(&ada.me()) && g.members.contains(&linus.me()))).await;
    let live = bot.bridge_post(&general, "Dee", "live", vec![], None).await.unwrap();
    until("Ada has the live post", || ada.messages(&general, 10, None).iter().any(|m| m.sent_at == live)).await;
    linus.drain();

    // 250 messages from a year ago, sent oldest first in batches, one
    // batch twice (a retry), with a reply in the middle.
    let start = live - 365 * 86_400_000;
    let mut all: Vec<HistoryItem> = (0..250).map(|i| item(start + i * 60_000, if i % 2 == 0 { "Dee" } else { "Eve" }, &format!("old {i}"))).collect();
    all[100].quote = Some(Quote { author: bot.me(), sent_at: all[99].sent_at, text: all[99].body.clone(), ranges: vec![], group: None });
    let mut added = 0;
    for chunk in all.chunks(100) {
        added += bot.bridge_import(&general, chunk.to_vec()).unwrap();
    }
    assert_eq!(added, 250);
    assert_eq!(bot.bridge_import(&general, all[100..200].to_vec()).unwrap(), 0, "a batch sent again adds nothing");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(linus.drain().iter().all(|e| !matches!(e, BackendEvent::Message { .. })), "no Signal message for the copy");

    // Zed joins: the latest 200 by time (the live post and 199 of the
    // copy), shown as their authors.
    let zed = Client::start(Arc::new(net.account("Zed")), opts()).await;
    bot.invite(&sid, &zed.me(), true).await.unwrap();
    let old = |c: &Client| c.messages(&general, 500, None).into_iter().filter(|m| m.body.starts_with("old ")).collect::<Vec<_>>();
    until("Zed gets the latest 200", || old(&zed).len() == 199).await;
    let got = old(&zed);
    assert!(got.windows(2).all(|p| p[0].sent_at < p[1].sent_at), "in order");
    assert_eq!((got[0].body.as_str(), got[0].sent_at), ("old 51", start + 51 * 60_000), "original times");
    assert!(got.iter().all(|m| m.imported && m.webhook.is_some()));
    assert_eq!(got.iter().find(|m| m.body == "old 100").unwrap().quote.as_ref().unwrap().sent_at, start + 99 * 60_000);
    assert_eq!(zed.above(&general), Above::More);
    assert_eq!(zed.reached_top(&general), Above::Asking);
    until("and the 50 before", || old(&zed).len() == 250).await;
    until("which are the first", || zed.above(&general) == Above::Start).await;

    // Ada, a member all along, is told of it, and reads up for the rest.
    bot.announce_history(&sid, vec![general]).await.unwrap();
    until("Ada gets the copy", || old(&ada).len() == 199).await;
    assert_eq!(ada.reached_top(&general), Above::Asking);
    until("and what's before", || old(&ada).len() == 250).await;

    // The bot restarts on its data folder: a resent copy is still known.
    bot.save_now();
    bot.shutdown();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let bot2 = Client::start(Arc::new(net.link_device(&bot_b)), stored).await;
    until("the bot is back", || bot2.manifest(&sid).is_some()).await;
    assert_eq!(bot2.bridge_import(&general, all.clone()).unwrap(), 0, "nothing twice after a restart");
    assert_eq!(old(&bot2).len(), 250);
    let _ = std::fs::remove_dir_all(&dir);
}

/// While a copy is on its way (oldest first), it isn't shared: a member
/// who joins then gets only the live messages, so no gap is left. When
/// it's done, the bot lets it go and says so, and members ask again.
#[tokio::test]
async fn held_history_waits_for_the_copy() {
    let w = world().await;
    let live_from = guild_core::now_ms();
    w.bot.set_history_hold(&w.general, Some(live_from));
    let live = w.bot.bridge_post(&w.general, "Dee", "live", vec![], None).await.unwrap();
    w.bot.bridge_import(&w.general, (0..30).map(|i| item(live_from - 10_000_000 + i, "Eve", &format!("old {i}"))).collect()).unwrap();

    let zed = Client::start(Arc::new(w.net.account("Zed")), opts()).await;
    w.bot.invite(&w.sid, &zed.me(), true).await.unwrap();
    until("Zed gets the live post", || zed.messages(&w.general, 100, None).iter().any(|m| m.sent_at == live)).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(zed.messages(&w.general, 100, None).iter().all(|m| !m.body.starts_with("old ")), "nothing from the unfinished copy");

    w.bot.bridge_import(&w.general, (30..40).map(|i| item(live_from - 10_000_000 + i, "Eve", &format!("old {i}"))).collect()).unwrap();
    w.bot.set_history_hold(&w.general, None);
    w.bot.announce_history(&w.sid, vec![w.general]).await.unwrap();
    let old = |c: &Client| c.messages(&w.general, 100, None).iter().filter(|m| m.body.starts_with("old ")).count();
    until("Zed asks again and gets it all", || old(&zed) == 40).await;
    until("so does Ada", || old(&w.ada) == 40).await;
}

/// Ben was there before the copy, and has more than a page of newer posts:
/// so none of the past came with what he was told of, and no message of his
/// is from a share. Opening the channel gets him the page before the first
/// post he saw, and reading up the rest, to where it begins.
#[tokio::test]
async fn the_past_comes_under_a_page_of_newer_posts() {
    let w = world().await;
    let quick = ClientOptions { history_retry: Duration::from_millis(1500), save_interval: Duration::from_millis(20), ..opts() };
    let ben = Client::start(Arc::new(w.net.account("Ben")), quick).await;
    w.bot.invite(&w.sid, &ben.me(), true).await.unwrap();
    until("Ben is in", || ben.group_info(&w.general).is_some_and(|i| i.members.contains(&ben.me()))).await;
    until("where it begins", || ben.above(&w.general) == Above::Start).await;
    for i in 0..210 {
        w.bot.bridge_post(&w.general, "Dee", &format!("new {i}"), vec![], None).await.unwrap();
    }
    let count = |what: &str| ben.messages(&w.general, 1000, None).iter().filter(|m| m.body.starts_with(what)).count();
    until("Ben has them", || count("new ") == 210).await;
    w.bot.bridge_import(&w.general, (0..350).map(|i| item(1_700_000_000_000 + i, "Eve", &format!("old {i}"))).collect()).unwrap();
    w.bot.announce_history(&w.sid, vec![w.general]).await.unwrap();
    until("there's more", || ben.above(&w.general) == Above::More).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(count("old "), 0);

    ben.open_chat(&w.general);
    until("the page before", || count("old ") == 200).await;
    assert_eq!(ben.above(&w.general), Above::More);
    assert_eq!(ben.reached_top(&w.general), Above::Asking);
    until("and the rest", || count("old ") == 350).await;
    until("which begins there", || ben.above(&w.general) == Above::Start).await;
}

/// An app asks for all channels of a server at once. The answer that names
/// sixty of them doesn't fit in one message.
#[tokio::test]
async fn one_answer_covers_a_server_of_sixty_channels() {
    let w = world().await;
    let chans = (0..60).map(|i| LayoutChannel { name: format!("c{i}"), position: 2 + i, ..Default::default() }).collect();
    let (_, ids) = w.bot.bridge_layout(&w.sid, vec![], chans).await.unwrap();
    let m = w.bot.manifest(&w.sid).unwrap();
    let groups: Vec<GroupId> = ids.iter().map(|id| m.channel(id).unwrap().group.id).collect();
    until("Ada is in them all", || groups.iter().all(|g| w.ada.group_info(g).is_some_and(|i| i.members.contains(&w.ada.me())))).await;
    for (i, g) in groups.iter().enumerate() {
        w.bot.set_history_hold(g, Some(guild_core::now_ms()));
        w.bot.bridge_import(g, vec![item(1_700_000_000_000 + i as u64, "Dee", &format!("old {i}"))]).unwrap();
    }
    // What she asked for channel by channel as she was let in is answered.
    tokio::time::sleep(Duration::from_millis(300)).await;
    groups.iter().for_each(|g| w.bot.set_history_hold(g, None));
    w.bot.announce_history(&w.sid, groups.clone()).await.unwrap();
    until("Ada has every channel's past", || groups.iter().enumerate().all(|(i, g)| w.ada.messages(g, 10, None).iter().any(|m| m.body == format!("old {i}")))).await;
}

/// The bot's answers are lost, as when Signal has no room for their files.
/// Zed's app asks again by itself. Yan's was closed meanwhile, and asks when
/// the channel is opened and there's nothing in it (engine/history_again.rs).
#[tokio::test]
async fn history_that_never_came_is_asked_for_again() {
    let w = world().await;
    let began = guild_core::now_ms() - 10_000_000;
    w.bot.bridge_import(&w.general, (0..30).map(|i| item(began + i, "Eve", &format!("old {i}"))).collect()).unwrap();
    let old = |c: &Client| c.messages(&w.general, 100, None).iter().filter(|m| m.body.starts_with("old ")).count();
    w.net.block_files(&w.bot.me(), FilesMode::FailAfter(Duration::ZERO));

    let dir = std::env::temp_dir().join(format!("sg-ask-again-{}", uuid::Uuid::new_v4().simple()));
    let yan_b = w.net.account("Yan");
    let kept = || ClientOptions { data_dir: Some(dir.clone()), ..opts() };
    let yan = Client::start(Arc::new(yan_b.clone()), kept()).await;
    w.bot.invite(&w.sid, &yan.me(), true).await.unwrap();
    until("Yan's answer is lost", || w.bot.history_lost().contains(&w.general)).await;
    until("Yan's app knows it's in", || yan.group_info(&w.general).is_some_and(|i| i.members.contains(&yan.me()))).await;
    yan.shutdown();

    let quick = ClientOptions { history_retry: Duration::from_millis(500), save_interval: Duration::from_millis(20), ..opts() };
    let zed = Client::start(Arc::new(w.net.account("Zed")), quick).await;
    w.bot.invite(&w.sid, &zed.me(), true).await.unwrap();
    until("Zed's answer is lost", || w.bot.history_lost().contains(&w.general)).await;
    w.net.block_files(&w.bot.me(), FilesMode::Open);
    until("Zed gets it all", || old(&zed) == 30).await;

    let yan = Client::start(Arc::new(yan_b), kept()).await;
    assert_eq!(old(&yan), 0);
    yan.open_chat(&w.general);
    until("Yan gets it all", || old(&yan) == 30).await;
    yan.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Someone writes in an old Discord thread before the channel's past is
/// copied, so the thread hangs off a line newer than most of what was said in
/// it. What's copied into it then shows in it, and counts.
#[tokio::test]
async fn a_thread_older_than_its_root_shows_it_all() {
    let w = world().await;
    let line = w.bot.bridge_post(&w.general, "Discord", "🧵 Plans", vec![], None).await.unwrap();
    let root = MessageRef { group: w.general, author: w.bot.me(), sent_at: line };
    let began = line - 86_400_000;
    let id = w.bot.bridge_threads(&w.sid, vec![LayoutThread { root: root.clone(), name: "Plans".into(), created_at: began }]).await.unwrap().remove(0);
    let now = w.bot.bridge_post(&w.general, "Dee", "still on?", vec![], Some(&root)).await.unwrap();
    let quote = Quote { author: w.bot.me(), sent_at: line, text: String::new(), ranges: vec![], group: None };
    let old = |i: u64| HistoryItem { quote: Some(quote.clone()), ..item(began + i * 1000, "Eve", &format!("old {i}")) };
    w.bot.bridge_import(&w.general, vec![old(1), old(2)]).unwrap();
    w.bot.announce_history(&w.sid, vec![w.general]).await.unwrap();
    for c in [&w.bot, &w.ada] {
        until("the thread has it all", || c.thread_messages(&w.sid, &id).iter().map(|m| m.sent_at).eq([line, began + 1000, began + 2000, now])).await;
        assert_eq!(c.threads(&w.general)[0].count, 3);
    }
}

/// Discord threads become threads on bridged posts, dated as on Discord,
/// so copied replies count as in them. A persona's picture shows beside
/// its posts, but only from the bridge's account.
#[tokio::test]
async fn threads_and_pictures() {
    let w = world().await;
    let t0 = guild_core::now_ms() - 86_400_000;
    w.bot.set_history_hold(&w.general, Some(guild_core::now_ms()));
    let root = item(t0, "Dee", "thread starter");
    let mut reply = item(t0 + 5_000, "Eve", "in the thread");
    reply.quote = Some(Quote { author: w.bot.me(), sent_at: t0, text: root.body.clone(), ranges: vec![], group: None });
    w.bot.bridge_import(&w.general, vec![root, reply]).unwrap();
    let ids = w
        .bot
        .bridge_threads(&w.sid, vec![LayoutThread { root: MessageRef { group: w.general, author: w.bot.me(), sent_at: t0 }, name: "Plans".into(), created_at: t0 + 1_000 }])
        .await
        .unwrap();
    let again = w.bot.bridge_threads(&w.sid, vec![LayoutThread { root: MessageRef { group: w.general, author: w.bot.me(), sent_at: t0 }, name: "Plans".into(), created_at: t0 }]).await.unwrap();
    assert_eq!(ids, again, "one thread per root");
    w.bot.set_history_hold(&w.general, None);
    w.bot.announce_history(&w.sid, vec![w.general]).await.unwrap();
    until("Ada has the thread", || w.ada.manifest(&w.sid).is_some_and(|m| m.threads.contains_key(&ids[0]))).await;
    until("with the copied reply in it", || w.ada.thread_messages(&w.sid, &ids[0]).iter().any(|m| m.body == "in the thread")).await;

    let pic = std::env::temp_dir().join(format!("sg-persona-{}.png", uuid::Uuid::new_v4().simple()));
    std::fs::write(&pic, guild_core::png::encode_rgba(2, 2, &[255; 16])).unwrap();
    let mut notes = w.ada.notifications();
    w.bot.send_persona(&w.sid, "Dee", pic.to_str().unwrap()).await.unwrap();
    let at = w.bot.bridge_post(&w.general, "Dee", "with a face", vec![], None).await.unwrap();
    until("Ada sees Dee's picture", || w.ada.messages(&w.general, 10, None).iter().any(|m| m.sent_at == at && m.webhook_avatar.is_some())).await;
    let att = w.ada.messages(&w.general, 10, None).into_iter().find(|m| m.sent_at == at).unwrap().webhook_avatar.unwrap();
    assert_eq!(w.ada.attachment(&att.id).await.unwrap(), std::fs::read(&pic).unwrap());
    let other = w.bot.bridge_post(&w.general, "Eve", "no face", vec![], None).await.unwrap();
    until("Eve's post arrives", || w.ada.messages(&w.general, 10, None).iter().any(|m| m.sent_at == other)).await;
    assert!(w.ada.messages(&w.general, 10, None).iter().find(|m| m.sent_at == other).unwrap().webhook_avatar.is_none());
    // Their notifications too: under their names, with Dee's picture, and
    // without the header line Signal's apps show.
    let mut got = vec![];
    while let Ok(n) = notes.try_recv() {
        got.push(n);
    }
    let dee = got.iter().find(|n| n.sent_at == at).expect("Dee's post notifies");
    assert_eq!((dee.author_name.as_str(), dee.body.as_str(), dee.webhook.as_deref()), ("Dee", "with a face", Some("Dee")));
    assert_eq!(dee.webhook_avatar.as_ref(), Some(&att));
    assert_eq!(dee.author, w.bot.me().0, "still the bridge's account underneath");
    let eve = got.iter().find(|n| n.sent_at == other).expect("Eve's post notifies");
    assert_eq!((eve.author_name.as_str(), eve.body.as_str(), eve.webhook.as_deref()), ("Eve", "no face", Some("Eve")));
    assert!(eve.webhook_avatar.is_none(), "no picture sent: the apps draw her initial");
    let _ = std::fs::remove_file(&pic);
    let _ = &w.bot_b;
}

/// The demo (both apps' demo mode) has a bridged Discord author with a
/// picture of their own, made up locally: Dee in #general, posted by Ada's
/// account as the server's bridge.
#[tokio::test]
async fn the_demo_has_a_bridged_author_with_a_picture() {
    let demo = guild_core::demo::start(None, false).await.unwrap();
    let m = demo.you.manifest(&demo.server).unwrap();
    assert!(m.bridges.iter().any(|b| b.host == demo.bots[0].me()), "Ada's account is the bridge");
    let marked: Vec<String> = demo.you.channels(demo.server.as_str()).categories.into_iter().flat_map(|c| c.channels).filter(|c| c.bridged.is_some()).map(|c| c.name).collect();
    assert_eq!(marked, ["general"], "and says which channel it carries");
    let general = m.channels.iter().find(|c| c.name == "general").unwrap().group.id;
    let dee = || demo.you.messages(&general, 50, None).into_iter().find(|m| m.webhook.as_deref() == Some(guild_core::demo::DEMO_BRIDGED));
    until("You see Dee's picture", || dee().is_some_and(|m| m.webhook_avatar.is_some())).await;
    let att = dee().unwrap().webhook_avatar.unwrap();
    assert_eq!(att.content_type, "image/png");
    assert_eq!(demo.you.attachment(&att.id).await.unwrap(), guild_core::demo::bridged_picture(), "fetched like any attachment");
    assert!(!dee().unwrap().body.contains('🪝'), "shown without its header");
    let last = demo.you.messages(&general, 1, None).pop().unwrap();
    assert!(last.webhook.is_none(), "Dee's post sits among the others, not last (the screenshots react to the last)");
    // Our reply to her quotes her by name; hers to us is in our inbox as hers.
    let ours = demo.you.messages(&general, 50, None).into_iter().find(|m| m.is_me && m.quote.is_some() && m.body.contains("Dee")).unwrap();
    assert_eq!(ours.quote.unwrap().author_name, "Dee");
    let mut in_inbox = false;
    for _ in 0..200 {
        in_inbox = demo.you.inbox(20).await.iter().any(|i| i.message.webhook.as_deref() == Some("Dee") && i.message.webhook_avatar.is_some());
        if in_inbox {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(in_inbox, "Dee's reply is in the inbox, with her picture");
}

/// A kept category (a server the bridge was let into, not its own) takes
/// new channels and stays as its admins left it; one that isn't there is
/// refused rather than made.
#[tokio::test]
async fn kept_categories_stay_as_they_are() {
    let w = world().await;
    let before = w.bot.manifest(&w.sid).unwrap().categories.iter().find(|c| c.name == "Text Channels").cloned().unwrap();
    let cats = vec![LayoutCategory { id: Some(before.id.clone()), name: "Renamed".into(), position: 9, keep: true }];
    let chans = vec![LayoutChannel { name: "new-one".into(), category: Some(0), position: 5, ..Default::default() }];
    let (cat_ids, ids) = w.bot.bridge_layout(&w.sid, cats, chans).await.unwrap();
    let m = w.bot.manifest(&w.sid).unwrap();
    assert_eq!(cat_ids, [before.id.clone()]);
    assert_eq!(m.categories.iter().find(|c| c.id == before.id), Some(&before), "neither renamed nor moved");
    assert_eq!(m.channel(&ids[0]).unwrap().category.as_ref(), Some(&before.id), "the new channel is in it");
    let gone = vec![LayoutCategory { id: Some(CategoryId("nope".into())), name: "x".into(), keep: true, ..Default::default() }];
    assert!(w.bot.bridge_layout(&w.sid, gone, vec![]).await.is_err());
    assert!(w.bot.manifest(&w.sid).unwrap().categories.iter().all(|c| c.id.0 != "nope"));
}
