//! What's written here goes to Discord as it looks here: `markdown` has its
//! styles as Discord's markers, and `content`, which a Fletcher that knows
//! no `markdown` posts, never what it hides
//! (docs/design/bridges-markdown.md).

use super::*;

#[tokio::test]
async fn styles_go_out_as_discords() {
    let dir = tmp();
    let net = MockNetwork::new();
    let s = start(net.account("Bridge"), &dir).await;
    let r = s.call("mirror", json!({"guild": {"id": "1", "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})).await;
    let sid = ServerId(r["server"].as_str().unwrap().into());
    let general = group_of(&r, "20");
    let ada = Client::start(Arc::new(net.account("Ada")), opts()).await;
    s.bridge.client.invite(&sid, &ada.me(), true).await.unwrap();
    until("Ada is in #general", || net.group(&general).is_some_and(|g| g.members.contains(&ada.me()))).await;
    let went = |op: &str, content: &str, markdown: Value| s.said(op).iter().any(|m| m["content"] == content && m["markdown"] == markdown);

    let at = ada.send_text(&general, "it was **||the butler||**, *not* `me` * you", None).await.unwrap();
    until("her message, with what's hidden only where it's marked", || went("message", "it was ■■■■, not me * you", json!(["it was ||**the butler**||, *not* `me` * you"]))).await;
    until("its Discord id is kept", || s.bridge.store.discord_of(&general, at, Some(&ada.me())).unwrap().is_some()).await;
    ada.edit_message(&general, at, "it was ||the gardener||").await.unwrap();
    until("its edit", || went("edit", "it was ■■■■", json!(["it was ||the gardener||"]))).await;
    ada.edit_message(&general, at, "it was *me*").await.unwrap();
    until("and another", || went("edit", "it was me", json!(["it was *me*"]))).await;

    // Without styles it's Fletcher's to show as it is, and commands' too.
    ada.send_text(&general, "!roll 2 * 3", None).await.unwrap();
    until("plain words", || went("message", "!roll 2 * 3", Value::Null)).await;
    // Too long for one: each post has its own markers.
    ada.send_text(&general, &format!("||{}||", "word ".repeat(500).trim()), None).await.unwrap();
    until("two posts", || s.said("message").iter().any(|m| m["content"] == "■■■■" && m["markdown"].as_array().is_some_and(|p| p.len() == 2))).await;
    for post in s.said("message").last().unwrap()["markdown"].as_array().unwrap() {
        let post = post.as_str().unwrap();
        assert!(post.len() <= 1990 && post.starts_with("||word") && post.ends_with("word||"), "{post}");
    }
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}
