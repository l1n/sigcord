//! Who on sigcord reacted, as Fletcher's List Reactions asks
//! (`reactions.rs`).

use super::*;
use guild_core::client::NewEmoji;
use guild_core::png::{draw_emoji, Face};

/// By emoji, the first one first and each as Discord has it, with the names
/// people go by in the server. Nothing for what isn't on sigcord.
#[tokio::test]
async fn who_reacted_on_sigcord() {
    let dir = tmp();
    std::fs::create_dir_all(&dir).unwrap();
    let net = MockNetwork::new();
    let account = net.account("Bridge");
    let s = start(account.clone(), &dir).await;
    let r = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})).await;
    let sid = ServerId(r["server"].as_str().unwrap().into());
    let general = group_of(&r, "20");
    // The guild's own, and two of the server's that look alike to Discord.
    let owl = |name: &str| NewEmoji { name: name.into(), image: draw_emoji(32, 0x8E6E53, Face::Eyes), fallback: "🦉".into() };
    s.bridge.client.upload_emoji(&sid, vec![owl("owl"), owl("barn_owl")]).await.unwrap();
    s.call("emoji_sync", json!({"guild": 1, "emoji": [{"id": "501", "name": "PogChamp", "path": emoji_png(&dir, 501, 0x3D5AFE)}]})).await;
    let ada = Client::start(Arc::new(net.account("Ada")), opts()).await;
    let linus = net.account("Linus");
    s.bridge.client.invite(&sid, &ada.me(), true).await.unwrap();
    s.bridge.client.invite(&sid, &linus.me(), false).await.unwrap();
    until("both are in, and Ada has the emoji", || {
        net.group(&general).is_some_and(|g| g.members.contains(&ada.me()) && g.members.contains(&linus.me())) && ada.manifest(&sid).is_some_and(|m| m.emoji.len() == 3)
    })
    .await;
    let at = s.call("post", json!({"channel": 20, "id": "100", "author": {"name": "Dee"}, "content": "hello"})).await["sent_at"].as_u64().unwrap();
    until("Ada has the post", || ada.messages(&general, 50, None).iter().any(|m| m.sent_at == at)).await;

    assert_eq!(s.call("reactions", json!({"id": "100"})).await, json!({"reactions": []}), "nobody yet");
    assert_eq!(s.call("reactions", json!({"id": 999})).await, json!({"skipped": "not bridged"}));

    // Dee's own, from Discord: that's for Discord to say.
    s.call("react", json!({"id": 100, "emoji": "🎉", "user": 5})).await;
    let dee = MessageRef { group: general, author: s.bridge.client.me(), sent_at: at };
    let all = || s.bridge.reactions(Target { id: 100, ..Default::default() }).unwrap()["reactions"].clone();
    let names = |e: &str| {
        let mut n: Vec<String> = all().as_array().unwrap().iter().filter(|r| r["emoji"] == e).flat_map(|r| r["names"].as_array().unwrap().iter().map(|n| n.as_str().unwrap().to_string())).collect();
        n.sort();
        n
    };
    linus.react(&general, &dee, "👍", false).await.unwrap();
    until("his is there", || names("👍") == ["Linus"]).await;
    for (ours, theirs) in [(ReactionEmoji::Custom("pogchamp".into()), "<:PogChamp:501>"), (ReactionEmoji::Unicode("👍".into()), "👍"), (ReactionEmoji::Custom("owl".into()), "🦉")] {
        ada.react(&dee, ours, true).await.unwrap();
        until("and hers", || names(theirs).contains(&"Ada".to_string())).await;
    }
    ada.react(&dee, ReactionEmoji::Custom("barn_owl".into()), true).await.unwrap();
    until("and her second owl", || s.bridge.store.sig_reactions(100).unwrap().state.overlay_of(&ada.me()).len() == 4).await;
    ada.set_nickname(&sid, Some("Ada of the Owls".into())).await.unwrap();
    until("by the name she has there", || names("👍") == ["Ada of the Owls", "Linus"]).await;
    assert_eq!(all().as_array().unwrap().iter().map(|r| r["emoji"].as_str().unwrap()).collect::<Vec<_>>(), ["👍", "<:PogChamp:501>", "🦉"]);
    assert_eq!(names("🦉"), ["Ada of the Owls"], "once, for both owls");

    // Any words can come as a reaction from another app; and one taken back
    // is gone, over a restart too.
    s.bridge.member_reacted(&s.bridge.state(), &dee, &linus.me(), Layer::Signal { emoji: "buy my owls".into(), remove: false }).unwrap();
    assert_eq!(names("👍"), ["Ada of the Owls"]);
    ada.react(&dee, ReactionEmoji::Custom("pogchamp".into()), false).await.unwrap();
    until("and that's gone", || names("<:PogChamp:501>").is_empty()).await;
    s.stop().await;
    let s = start(net.link_device(&account), &dir).await;
    until("the bridge is back", || s.bridge.client.manifest(&sid).is_some()).await;
    assert_eq!(s.call("reactions", json!({"id": "100"})).await["reactions"], json!([{"emoji": "👍", "names": ["Ada of the Owls"]}, {"emoji": "🦉", "names": ["Ada of the Owls"]}]));
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}
