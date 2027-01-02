//! How much a history copy says: members' apps and official Signal hear of
//! every control message, so a copy makes few (docs/design/bridges.md,
//! Copied history).

use super::*;

/// 1,000 messages by 20 people, 60 of them each the start of an old thread:
/// nothing in the channel, and in the server's control group the threads in
/// two changes, each author's picture, and a word that it's done. A copy that
/// stops and starts again loses no thread and doubles none.
#[tokio::test]
async fn a_copy_says_little() {
    let dir = tmp();
    let net = MockNetwork::new();
    let account = net.account("Bridge");
    let s = start(account.clone(), &dir).await;
    let r = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})).await;
    let (sid, general) = (ServerId(r["server"].as_str().unwrap().into()), group_of(&r, "20"));
    let control = s.bridge.client.manifest(&sid).unwrap().control_group.id;
    let said = |g: GroupId| net.log().iter().filter(|(to, from, _)| *to == g && *from == account.me()).count();
    until("it has settled", || said(control) > 0).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let (before, in_channel) = (said(control), said(general));

    let words = ["owl", "barn", "night", "feather", "moss", "river", "lantern", "harbour", "gravel", "thistle", "copper", "meadow"];
    // Discord's ids, as they are: each holds its time.
    let id = |i: u64| (1_200_000_000_000_000_000u64) + i * 7_919_000_000_000;
    let item = |i: u64| json!({"id": id(i), "author": {"id": i % 20, "name": format!("Author {}", i % 20), "avatar": "h1"}, "content": format!("old {i}")});
    for at in (0..940).step_by(50) {
        s.call("history", json!({"channel": 20, "items": (at..(at + 50).min(940)).map(item).collect::<Vec<_>>()})).await;
    }
    let thread = |t: u64| {
        let w = |n: u64| words[(t * 7 + n * 5) as usize % words.len()];
        json!({"channel": 20, "thread": {"id": id(t * 3), "name": format!("{} {} and the {} {t}", w(1), w(2), w(3))}, "items": [item(940 + t)]})
    };
    for t in 0..40 {
        s.call("history", thread(t)).await;
    }
    assert_eq!(said(control), before, "nothing yet");
    // It stops here, and goes on from a thread back.
    s.stop().await;
    let s = start(net.link_device(&account), &dir).await;
    until("the bridge is back", || s.bridge.client.manifest(&sid).is_some()).await;
    let pic = dir.join("dee.png");
    std::fs::write(&pic, guild_core::png::draw_emoji(32, 0x3D5AFE, guild_core::png::Face::Smile)).unwrap();
    for t in 39..60 {
        let r = s.call("history", thread(t)).await;
        for name in r["need_avatar"].as_array().unwrap() {
            s.call("persona", json!({"guild": 1, "author": {"name": name, "avatar": "h1"}, "path": pic})).await;
        }
    }
    for _ in 0..2 {
        s.call("history", json!({"channel": 20, "items": [], "done": true})).await;
    }
    let st = s.bridge.state().guilds[&1].clone();
    assert_eq!((st.threads.len(), st.unnamed.len()), (60, 0));
    let m = s.bridge.client.manifest(&sid).unwrap();
    assert_eq!(m.threads.len(), 60, "each once");
    assert!(st.threads.values().all(|t| m.threads[&t.id].root_sent_at == t.root));
    assert_eq!(s.bridge.store.count().unwrap(), 1000, "all there");
    let n = said(control) - before;
    assert_eq!(said(general), in_channel, "nothing in the channel");
    assert_eq!(n, 24, "3 for the 60 threads, 20 pictures, and that it's done");
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// A copy that's run once more: apps hear of it only if it brought anything,
/// as each then asks, and each answer is a file for Signal's servers. What it
/// brought before it was cut off counts.
#[tokio::test]
async fn a_second_copy_speaks_only_of_whats_new() {
    let dir = tmp();
    let net = MockNetwork::new();
    let account = net.account("Bridge");
    let s = start(account.clone(), &dir).await;
    let r = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})).await;
    let sid = ServerId(r["server"].as_str().unwrap().into());
    let control = s.bridge.client.manifest(&sid).unwrap().control_group.id;
    let said = || net.log().iter().filter(|(to, from, _)| *to == control && *from == account.me()).count();
    until("it has settled", || said() > 0).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let before = said();
    let old = |ids: &[u64], done: bool| {
        let items: Vec<Value> = ids.iter().map(|i| json!({"id": i, "author": {"name": "Dee"}, "content": format!("old {i}")})).collect();
        json!({"channel": 20, "items": items, "done": done})
    };
    // Those who asked have it: whoever watches over that says so.
    let heard = |b: Arc<Bridge>| async move {
        let task = tokio::spawn({
            let b = b.clone();
            async move { b.tell_again().await }
        });
        until("nobody needs to hear it again", || b.state().guilds[&1].channels[&20].told).await;
        task.abort();
        let _ = task.await;
    };
    assert_eq!(s.call("history", old(&[1001, 1003], true)).await["added"], 2);
    assert_eq!(said() - before, 1);
    heard(s.bridge.clone()).await;

    let r = s.call("history", old(&[1001, 1003], false)).await;
    assert_eq!((r["added"].as_u64(), r["skipped"].as_u64()), (Some(0), Some(2)));
    s.call("history", old(&[], true)).await;
    assert_eq!(said() - before, 1, "nothing new, and nothing said");

    // And again, with one that was left out the first time.
    assert_eq!(s.call("history", old(&[1001, 1002], false)).await["added"], 1);
    s.stop().await;
    let s = start(net.link_device(&account), &dir).await;
    until("the bridge is back", || s.bridge.client.manifest(&sid).is_some()).await;
    assert_eq!(s.call("history", old(&[1002, 1003], false)).await["added"], 0);
    s.call("history", old(&[], true)).await;
    assert_eq!(said() - before, 2, "what came before the restart is news");
    heard(s.bridge.clone()).await;
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}
