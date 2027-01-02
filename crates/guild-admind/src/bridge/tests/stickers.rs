//! A Discord post's stickers, once their guild's are the server's
//! (docs/design/bridges.md, Custom emoji on a bridge).

use super::refused::on_cli;
use super::support::WAIT;
use super::*;
use guild_core::views::MessageView;

fn sync(dir: &std::path::Path) -> Value {
    json!({"guild": 1, "stickers": [
        {"id": 601, "name": "Wave", "emoji": "wave", "path": emoji_png(dir, 601, 0x123456)},
        {"id": 602, "name": "Two words", "emoji": "owl", "path": emoji_png(dir, 602, 0x654321)},
    ]})
}

fn post(id: u64, content: &str, stickers: Value) -> Value {
    json!({"channel": 20, "id": id, "author": {"name": "Dee"}, "content": content, "stickers": stickers})
}

/// A sticker is one on sigcord, as its author's, and a message of its own.
/// Signal's apps, which don't show one with words, get its name as well.
/// One that isn't the guild's is its name everywhere.
#[tokio::test]
async fn a_posts_stickers_are_stickers() {
    let dir = tmp();
    std::fs::create_dir_all(&dir).unwrap();
    let net = MockNetwork::new();
    let s = start(net.account("Bridge"), &dir).await;
    let r = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})).await;
    let (sid, general) = (ServerId(r["server"].as_str().unwrap().into()), group_of(&r, "20"));
    let (ada, linus) = (Client::start(Arc::new(net.account("Ada")), opts()).await, net.account("Linus"));
    s.bridge.client.invite(&sid, &ada.me(), true).await.unwrap();
    s.bridge.client.invite(&sid, &linus.me(), false).await.unwrap();
    until("both are in", || net.group(&general).is_some_and(|g| g.members.contains(&ada.me()) && g.members.contains(&linus.me()))).await;
    let wave = json!([{"id": "601", "name": "Wave"}]);

    // Not there yet: its name.
    s.call("post", post(100, "[sticker: Wave]", wave.clone())).await;
    s.call("emoji_sync", sync(&dir)).await;
    // (words, the emoji of the sticker, deleted) of Dee's posts as Ada sees them
    let sees = || -> Vec<MessageView> { ada.messages(&general, 50, None).into_iter().filter(|m| m.webhook.as_deref() == Some("Dee") && !m.deleted).collect() };
    let shown = || sees().into_iter().map(|m| (m.body, m.sticker.map(|s| s.emoji))).collect::<Vec<_>>();
    let want = |l: &[(&str, Option<&str>)]| l.iter().map(|(b, s)| (b.to_string(), s.map(String::from))).collect::<Vec<_>>();
    until("its name", || shown() == want(&[("[sticker: Wave]", None)])).await;
    linus.drain();

    s.call("post", post(101, "[sticker: Wave]", wave.clone())).await;
    let both = json!([{"id": 601, "name": "Wave"}, {"id": 602, "name": "Two  words"}, {"id": 999, "name": "Elsewhere"}]);
    s.call("post", post(102, "look\n[sticker: Wave]\n[sticker: Two  words]\n[sticker: Elsewhere]", both.clone())).await;
    let now = want(&[("[sticker: Wave]", None), ("", Some("👋")), ("look\n[sticker: Elsewhere]", None), ("", Some("👋")), ("", Some("🦉"))]);
    until("Ada sees them", || shown() == now).await;
    let official: Vec<(String, bool)> = linus.drain().into_iter().filter_map(|e| if let BackendEvent::Message { body, sticker, .. } = e { Some((body, sticker.is_some())) } else { None }).collect();
    let words = |w: &str, s: bool| (format!("🪝 Dee\n{w}"), s);
    assert_eq!(
        official,
        [words("[sticker: Wave]", true), words("look\n[sticker: Elsewhere]", false), words("[sticker: Wave]", true), words("[sticker: Two words]", true)],
        "Signal's own apps can show one or the other"
    );

    // What's said to it is said to the post on Discord.
    let owl = sees().pop().unwrap();
    let owl = MessageRef { group: general, author: s.bridge.client.me(), sent_at: owl.sent_at };
    ada.react(&owl, guild_core::control::ReactionEmoji::Unicode("🎉".into()), true).await.unwrap();
    until("a reaction to a sticker", || s.said("reaction").iter().any(|e| e["id"] == "102" && e["emoji"] == "🎉")).await;

    // An edit is the words'; a delete takes them all.
    let edit = |id: u64, content: &str, stickers: &Value| json!({"id": id, "author": {"name": "Dee"}, "content": content, "stickers": stickers});
    s.call("edit", edit(102, "look!\n[sticker: Wave]\n[sticker: Two  words]\n[sticker: Elsewhere]", &both)).await;
    s.call("edit", edit(100, "hm\n[sticker: Wave]", &wave)).await;
    let now = want(&[("hm\n[sticker: Wave]", None), ("", Some("👋")), ("look!\n[sticker: Elsewhere]", None), ("", Some("👋")), ("", Some("🦉"))]);
    until("the edits", || shown() == now).await;
    s.call("delete", json!({"id": 102})).await;
    s.call("delete", json!({"id": 101})).await;
    until("they're gone", || shown() == want(&[("hm\n[sticker: Wave]", None)])).await;

    // In a thread, they're in it.
    let mut in_thread = post(201, "first\n[sticker: Wave]", wave.clone());
    in_thread["thread"] = json!({"id": 201, "name": "Plans"});
    s.call("post", in_thread).await;
    let mut more = post(202, "more\n[sticker: Wave]", wave);
    more["thread"] = json!({"id": 201, "name": "Plans"});
    s.call("post", more).await;
    let tid = s.bridge.state().guilds[&1].threads[&201].id.clone();
    until("the thread has it all", || {
        let all: Vec<(String, bool)> = ada.thread_messages(&sid, &tid).into_iter().map(|m| (m.body, m.sticker.is_some())).collect();
        all == [("first".to_string(), false), (String::new(), true), ("more".to_string(), false), (String::new(), true)]
    })
    .await;
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// Discord says "edited" of a post that's only a sticker too. Signal's iPhone
/// app takes no edit of one, so nothing is sent for that; and if it has words
/// now, they're an answer to it, which is then edited or taken back as the
/// post is.
#[tokio::test]
async fn words_that_come_to_a_sticker_answer_it() {
    let dir = tmp();
    std::fs::create_dir_all(&dir).unwrap();
    let net = MockNetwork::new();
    let s = start(net.account("Bridge").without_cards(), &dir).await;
    let r = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})).await;
    let (sid, general) = (ServerId(r["server"].as_str().unwrap().into()), group_of(&r, "20"));
    let (ada, linus) = (Client::start(Arc::new(net.account("Ada")), opts()).await, net.account("Linus"));
    s.bridge.client.invite(&sid, &ada.me(), true).await.unwrap();
    s.bridge.client.invite(&sid, &linus.me(), false).await.unwrap();
    until("both are in", || net.group(&general).is_some_and(|g| g.members.contains(&ada.me()) && g.members.contains(&linus.me()))).await;
    s.call("emoji_sync", sync(&dir)).await;
    let wave = json!([{"id": 601, "name": "Wave"}]);
    let edit = async |id: u64, content: &str, card: Value| s.call("edit", json!({"id": id, "author": {"name": "Dee"}, "content": content, "stickers": wave, "card": card})).await;
    // What Linus was sent up to a line said now: words, whether a sticker,
    // what it's an edit of, what it answers.
    let n = std::cell::Cell::new(900);
    let sent = async || {
        n.set(n.get() + 1);
        let line = format!("line {}", n.get());
        s.call("post", post(n.get(), &line, json!([]))).await;
        let all = std::cell::RefCell::new(vec![]);
        until("Linus has the line", || {
            all.borrow_mut().extend(linus.drain().into_iter().filter_map(|e| match e {
                BackendEvent::Message { body, sticker, edit_of, quote, .. } => Some((body.trim_start_matches("🪝 Dee").trim().to_string(), sticker.is_some(), edit_of, quote.map(|q| q.sent_at))),
                BackendEvent::Delete { .. } => Some(("gone".to_string(), false, None, None)),
                _ => None,
            }));
            all.borrow().iter().any(|(b, ..)| *b == line)
        })
        .await;
        let mut all = all.into_inner();
        all.retain(|(b, ..)| *b != line);
        all
    };
    let dees = || ada.messages(&general, 50, None).into_iter().filter(|m| m.webhook.as_deref() == Some("Dee") && !m.deleted && !m.body.starts_with("line ")).collect::<Vec<MessageView>>();
    let shown = || dees().into_iter().map(|m| (m.body, m.sticker.is_some())).collect::<Vec<_>>();

    let at = s.call("post", post(101, "[sticker: Wave]", wave.clone())).await["sent_at"].as_u64().unwrap();
    assert_eq!(sent().await, [("[sticker: Wave]".to_string(), true, None, None)]);
    edit(101, "[sticker: Wave]", Value::Null).await;
    assert_eq!(sent().await, [], "nothing it says is new");

    edit(101, "oh\n[sticker: Wave]", Value::Null).await;
    assert_eq!(sent().await, [("oh".to_string(), false, None, Some(at))]);
    until("Ada sees both", || shown() == [(String::new(), true), ("oh".to_string(), false)]).await;
    let words = dees().pop().unwrap();
    assert!(!words.edited && words.quote.is_some());
    edit(101, "oh!\n[sticker: Wave]", Value::Null).await;
    assert_eq!(sent().await, [("oh!".to_string(), false, Some(words.sent_at), None)]);
    until("as edited", || shown() == [(String::new(), true), ("oh!".to_string(), false)]).await;

    // It's the same post on Discord.
    let on = |sent_at: u64| MessageRef { group: general, author: s.bridge.client.me(), sent_at };
    ada.react(&on(words.sent_at), guild_core::control::ReactionEmoji::Unicode("🎉".into()), true).await.unwrap();
    until("a reaction to its words", || s.said("reaction").iter().any(|e| e["id"] == "101" && e["emoji"] == "🎉")).await;

    edit(101, "[sticker: Wave]", Value::Null).await;
    assert_eq!(sent().await, [("gone".to_string(), false, None, None)]);

    // A link's card is on the words, and goes with them. No line is said
    // before the video is there: on a fast disk it would be in the same
    // millisecond as that, which is the one after the words.
    let link = "https://example.org/owl";
    edit(101, &format!("{link}\n[sticker: Wave]"), json!({"url": link, "title": "Owls"})).await;
    until("the card", || dees().last().is_some_and(|m| m.previews.len() == 1)).await;
    let words = dees().pop().unwrap();
    std::fs::write(dir.join("owl.mp4"), guild_core::demo::clips::BLINK).unwrap();
    assert_eq!(s.call("card_video", json!({"id": 101, "url": link, "path": dir.join("owl.mp4")})).await["sent_at"], words.sent_at + 1);
    until("its video", || dees().last().is_some_and(|m| m.card_video.is_some())).await;
    sent().await;
    edit(101, "[sticker: Wave]", Value::Null).await;
    assert_eq!(sent().await.iter().filter(|(b, ..)| b == "gone").count(), 2, "the video and the words");
    until("only the sticker is left", || shown() == [(String::new(), true)]).await;

    // Again, and then all of it goes.
    edit(101, "so\n[sticker: Wave]", Value::Null).await;
    until("they're back", || shown() == [(String::new(), true), ("so".to_string(), false)]).await;
    s.call("delete", json!({"id": 101})).await;
    until("all of it is gone", || shown().is_empty()).await;

    // In a thread they're in it; from a post that heads one they aren't.
    let mut first = post(201, "first", json!([]));
    first["thread"] = json!({"id": 201, "name": "Plans"});
    s.call("post", first).await;
    let mut more = post(202, "[sticker: Wave]", wave.clone());
    more["thread"] = json!({"id": 201, "name": "Plans"});
    s.call("post", more).await;
    edit(202, "in\n[sticker: Wave]", Value::Null).await;
    s.call("post", post(301, "[sticker: Wave]", wave.clone())).await;
    let mut under = post(302, "under it", json!([]));
    under["thread"] = json!({"id": 301, "name": "Waves"});
    s.call("post", under).await;
    edit(301, "above\n[sticker: Wave]", Value::Null).await;
    let threads = s.bridge.state().guilds[&1].threads.clone();
    let says = |t: u64| ada.thread_messages(&sid, &threads[&t].id).into_iter().map(|m| (m.body, m.sticker.is_some())).collect::<Vec<_>>();
    until("the first", || says(201) == [("first".to_string(), false), (String::new(), true), ("in".to_string(), false)]).await;
    until("the channel has the other's", || shown().contains(&("above".to_string(), false))).await;
    assert_eq!(says(301), [(String::new(), true), ("under it".to_string(), false)]);
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// What goes to signal-cli, and a sticker it won't send is words, which an
/// edit changes.
#[tokio::test]
async fn a_sticker_signal_wont_have_is_words() {
    let w = on_cli().await;
    w.s.call("emoji_sync", sync(&w.dir)).await;
    let wave = json!([{"id": 601, "name": "Wave"}]);
    w.s.call("post", post(100, "[sticker: Wave]", wave.clone())).await;
    w.cli.call("fakeFail", json!({"method": "send"}), WAIT).await.unwrap();
    w.s.call("post", post(101, "[sticker: Wave]", wave.clone())).await;
    w.s.call("post", post(102, "hi\n[sticker: Wave]", wave.clone())).await;
    w.s.call("edit", json!({"id": 101, "author": {"name": "Dee"}, "content": "oh\n[sticker: Wave]", "stickers": wave})).await;
    let all = w.cli.call("fakeSent", Value::Null, WAIT).await.unwrap();
    let posts: Vec<(&str, Option<&str>)> = all.as_array().unwrap().iter().filter_map(|m| Some((m["message"].as_str()?.strip_prefix("🪝 Dee\n")?, m["sticker"].as_str()))).collect();
    let first = posts[0].1.unwrap();
    assert!(first.ends_with(":0"), "the pack and the sticker in it: {first}");
    assert_eq!(posts, [("[sticker: Wave]", Some(first)), ("[sticker: Wave]", None), ("hi", None), ("[sticker: Wave]", Some(first)), ("oh\n[sticker: Wave]", None)]);
    assert!(all.as_array().unwrap().last().unwrap()["edit"].is_number(), "{all}");
    let dir = w.dir.clone();
    w.s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}
