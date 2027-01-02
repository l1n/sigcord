//! Discord's markdown the whole way (docs/design/bridges-markdown.md): from
//! the bridge to a member's app, sent live and copied; and that whatever
//! reads a message's text reads plain words.

use super::*;
use guild_core::engine::copy_ids::CopyTarget;
use guild_core::discord::Shape;
use guild_core::manifest::{ChannelKind, Visibility};
use guild_core::views::MessageView;

const POST: &str = "# Night *owls*\nsee [the plan](https://example.org/plan) and ||the __end__||\n- one\n  - **two**\n> said `a * b`\n```rust\nlet x = a * b;\n```\n-# sent at night";

const WORDS: &str = "Night owls\nsee the plan and the end\n• one\n  ◦ two\nsaid a * b\nlet x = a * b;\nsent at night";

/// Where they stand for the post somewhere else.
const COVERED: &str = "Night owls\nsee the plan and ■■■■\n• one\n  ◦ two\nsaid a * b\nlet x = a * b;\nsent at night";

/// Quoted or forwarded, where nothing says it's from Discord.
const IN_SIGNAL: &str = "Night owls\nsee the plan (https://example.org/plan) and the end\n• one\n  • two\n▎ said a * b\nlet x = a * b;\nsent at night";

fn find(c: &Client, g: &GroupId, at: u64) -> Option<MessageView> {
    c.messages(g, 50, None).into_iter().find(|m| m.sent_at == at)
}

async fn posted(w: &World, text: &str, reply_to: Option<&MessageRef>) -> MessageView {
    let at = w.bot.bridge_post(&w.general, "Dee", text, vec![], reply_to).await.unwrap();
    until("Ada has it", || find(&w.ada, &w.general, at).is_some()).await;
    find(&w.ada, &w.general, at).unwrap()
}

fn at(m: &MessageView) -> MessageRef {
    MessageRef { group: GroupId::from_base64(&m.group).unwrap(), author: Aci(m.author.clone()), sent_at: m.sent_at }
}

fn copied_text(c: &Client, m: &MessageView) -> String {
    c.copy_items(&CopyTarget::Message { group: m.group.clone(), author: m.author.clone(), sent_at: m.sent_at }).remove(0).text
}

/// The replies Linus's Signal gets: each with how many styles are on what
/// it quotes, and that.
fn signal(w: &World) -> Vec<(String, usize, String)> {
    let all = w.linus.drain().into_iter().filter_map(|e| match e {
        BackendEvent::Message { body, quote, .. } => quote.map(|q| (body, q.ranges.len(), q.text)),
        _ => None,
    });
    all.collect()
}

/// One post sent live and the same copied look the same to a member.
#[tokio::test]
async fn live_and_copied_posts_look_as_on_discord() {
    let w = world().await;
    let live = posted(&w, POST, None).await;
    let old = live.sent_at - 1000;
    w.bot.bridge_import(&w.general, vec![item(old, "Dee", POST)]).unwrap();
    w.bot.announce_history(&w.sid, vec![w.general]).await.unwrap();
    until("Ada has the copy", || find(&w.ada, &w.general, old).is_some()).await;
    let copied = find(&w.ada, &w.general, old).unwrap();

    for m in [&live, &copied] {
        assert_eq!(m.body, WORDS);
        assert!(!m.spoken.said.contains("the end") && m.spoken.shown.as_ref().unwrap().contains("the end"), "spoilers are kept: {:?}", m.spoken);
        let shapes: Vec<_> = m.blocks.iter().map(|b| (b.shape, b.quote, b.depth)).collect();
        assert_eq!(
            shapes,
            [(Shape::H1, false, 0), (Shape::Text, false, 0), (Shape::Text, false, 1), (Shape::Text, false, 2), (Shape::Text, true, 0), (Shape::Code, false, 0), (Shape::Small, false, 0)]
        );
        assert_eq!(copied_text(&w.ada, m), POST, "Copy Text takes it as it was typed");
    }
    assert_eq!((&live.spans, &live.blocks), (&copied.spans, &copied.blocks));
}

/// A reply, a forward, a search, a notification and a thread's preview
/// have the words, and no marker.
#[tokio::test]
async fn whatever_reads_a_post_reads_its_words() {
    let w = world().await;
    let notes = std::sync::Mutex::new(w.ada.notifications());
    let m = posted(&w, POST, None).await;
    let first = COVERED.to_string();
    until("it notifies", || notes.lock().unwrap().try_recv().is_ok_and(|n| n.body == first)).await;
    w.linus.drain();

    // Quoted by Ada, and by someone on Discord.
    let mine = w.ada.send_text(&w.general, "nice", Some(&at(&m))).await.unwrap();
    assert_eq!(find(&w.ada, &w.general, mine).unwrap().quote.unwrap().text, COVERED);
    let back = posted(&w, "**yes**", Some(&at(&m))).await;
    assert_eq!(back.quote.unwrap().text, COVERED);
    // Forwarded, to where there's no bridge.
    let other = w.ada.create_server("Elsewhere", None).await.unwrap();
    let there = w.ada.manifest(&other).unwrap().channels[0].group.id;
    w.ada.forward(&at(&m), &[there], "", "").await.unwrap();
    until("it's there", || w.ada.messages(&there, 10, None).iter().any(|m| m.body == IN_SIGNAL)).await;
    let passed = w.ada.messages(&there, 10, None).into_iter().find(|m| m.body == IN_SIGNAL).unwrap();
    assert!(passed.blocks.is_empty() && passed.spans.iter().any(|s| s.style.bold), "{:?}", passed.spans);
    let got = std::sync::Mutex::new(vec![]);
    until("Linus has both", || {
        got.lock().unwrap().extend(signal(&w));
        got.lock().unwrap().len() == 2
    })
    .await;
    for (body, styles, quote) in got.into_inner().unwrap() {
        assert_eq!((quote, styles), (format!("🪝 Dee\n{IN_SIGNAL}"), 6), "what {body:?} quotes in Signal's app");
    }

    // Found by its words, not its markers, and by where its links go.
    let found = |q: &'static str| {
        let ada = w.ada.clone();
        async move { ada.search(q, None, 10).await.iter().filter(|h| h.message.sent_at == m.sent_at).count() }
    };
    for (q, n) in [("\"night owls\"", 1), ("\"and the end\"", 1), ("example.org/plan", 1), ("dee", 1), ("\"see [the\"", 0), ("**two**", 0), ("__end__", 0)] {
        assert_eq!(found(q).await, n, "{q}");
    }

    // A thread on one.
    w.ada.create_thread(&at(&posted(&w, "**Plans** for *June* ||or not||", None).await), "June").await.unwrap();
    assert_eq!(w.ada.threads(&w.general)[0].preview, "Plans for June ■■■■");
}

/// An edit is a post too.
#[tokio::test]
async fn edits_and_plain_posts() {
    let w = world().await;
    let m = posted(&w, "plain words, 2 * 3 and snake_case", None).await;
    assert!(m.blocks.is_empty() && m.body == "plain words, 2 * 3 and snake_case", "{m:?}");
    w.bot.bridge_edit(&w.general, m.sent_at, "Dee", "## now\n*styled*").await.unwrap();
    until("the edit lands", || find(&w.ada, &w.general, m.sent_at).is_some_and(|m| m.body == "now\nstyled" && m.blocks.len() == 2 && m.edited)).await;
}

/// A followed channel's posts go on, by the follower's own account, to where
/// nothing says they're from Discord; and the copy is found again by them.
#[tokio::test]
async fn a_followed_channels_copy_has_no_marker() {
    let w = world().await;
    let news = w.bot.create_channel(&w.sid, "news", None, ChannelKind::Announcement, Visibility::Everyone).await.unwrap();
    let ng = w.bot.manifest(&w.sid).unwrap().channel(&news).unwrap().group.id;
    let place = w.ada.create_server("Ada's Place", None).await.unwrap();
    let to = w.ada.manifest(&place).unwrap().channels[0].clone();
    until("Ada can follow #news into it", || !w.ada.follow_targets(&ng).is_empty()).await;
    w.ada.follow_into(&ng, &place, &to.id).await.unwrap();
    let copy = |body: &'static str| {
        let (ada, g) = (w.ada.clone(), to.group.id);
        move || ada.messages(&g, 10, None).iter().any(|m| m.body == body && m.crosspost.is_some())
    };
    let at = w.bot.bridge_post(&ng, "Dee", "## Big\n- **news**", vec![], None).await.unwrap();
    until("it's passed on", copy("🪝 Dee\nBig\n• news")).await;
    w.bot.bridge_edit(&ng, at, "Dee", "## Bigger\n- __news__").await.unwrap();
    until("its edit too", copy("🪝 Dee\nBigger\n• news")).await;
}

/// From anyone but a bridge named Discord, markers are what someone typed.
#[tokio::test]
async fn only_what_discords_bridge_brings_is_read() {
    let w = world().await;
    let text = guild_core::bridge::body("Dee", "# Head");
    let fake = w.ada.send_text(&w.general, &text, None).await.unwrap();
    until("the bot has it", || find(&w.bot, &w.general, fake).is_some()).await;
    let m = find(&w.bot, &w.general, fake).unwrap();
    assert!(m.blocks.is_empty() && m.webhook.is_none() && m.body == text, "{m:?}");
    for typed in ["# 1", "> so", "- a\n- b", "-# small"] {
        let at = w.ada.send_text(&w.general, typed, None).await.unwrap();
        let m = find(&w.ada, &w.general, at).unwrap();
        assert!(m.blocks.is_empty() && m.body == typed, "{m:?}");
    }

    // Another service's bridge.
    let net = MockNetwork::new();
    let bot = Client::start(Arc::new(net.account("Other bridge")), opts()).await;
    let sid = bot.create_server("Elsewhere", None).await.unwrap();
    bot.ensure_bridge(&sid, "Irc").await.unwrap();
    let g = bot.manifest(&sid).unwrap().channels[0].group.id;
    bot.bridge_import(&g, vec![item(1_000, "Dee", "# not **markdown**")]).unwrap();
    let m = find(&bot, &g, 1_000).unwrap();
    assert!(m.blocks.is_empty() && m.webhook.as_deref() == Some("Dee") && m.body == "# not **markdown**", "{m:?}");
}
