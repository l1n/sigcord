//! What goes at one press, with nothing typed (a sticker, a favourite GIF,
//! one found by search), carries the reply the composer shows, as a text or
//! a file does; refused, nothing goes.

use guild_core::backend::*;
use guild_core::client::{Client, ClientError, ClientOptions};
use guild_core::gifsearch::FoundGif;
use guild_core::ids::*;
use guild_core::mock::MockNetwork;
use guild_core::png::{draw_emoji, Face};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

mod support;
use support::*;

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Each of them, in reply to `to`: (which, what core said).
async fn every_one(c: &Client, g: &GroupId, sticker: &Sticker, saved: &str, found: &FoundGif, to: Option<&MessageRef>) -> Vec<(&'static str, Result<u64, ClientError>)> {
    vec![
        ("sticker", c.start_sticker_reply(g, sticker.clone(), to).await),
        ("saved GIF", c.start_gif_reply(g, saved, to).await),
        ("found GIF", c.start_found_gif_reply(g, found, to).await),
    ]
}

#[tokio::test]
async fn stickers_and_gifs_carry_the_reply() {
    let dir = Dir(std::env::temp_dir().join(format!("sg-reply-sends-{}-{}", std::process::id(), now_ms())));
    std::fs::create_dir_all(&dir.0).unwrap();
    let net = MockNetwork::new();
    let opts = |data_dir| ClientOptions { data_dir, admin_reconcile_delay: Duration::from_millis(50), ..Default::default() };
    let owner = Client::start(Arc::new(net.account("Owner")), opts(None)).await;
    let ada = Client::start(Arc::new(net.account("Ada")), opts(Some(dir.0.clone()))).await;
    let sid = owner.create_server("Night Owls", None).await.unwrap();
    owner.invite(&sid, &ada.me(), true).await.unwrap();
    until("Ada is in", || ada.manifest(&sid).is_some()).await;
    let g = owner.manifest(&sid).unwrap().channels[0].group.id;
    let asked = owner.send_text(&g, "owl or moth?", None).await.unwrap();
    until("Ada has the question", || ada.messages(&g, 20, None).iter().any(|m| m.sent_at == asked)).await;
    let to = MessageRef { group: g, author: owner.me(), sent_at: asked };

    let stickers = vec![(draw_emoji(32, 0x3D5AFE, Face::Eyes), "🦉".to_string())];
    let pack = owner.backend().upload_sticker_pack(StickerUpload { title: "Birds".into(), author: "Owner".into(), stickers, cover: None }).await.unwrap();
    let sticker = Sticker { pack, sticker_id: 0, emoji: "🦉".into() };
    net.set_http("https://media.giphy.com/media/owl1/", guild_core::demo::blinking_owl_gif());
    let found = FoundGif { id: "owl".into(), url: "https://media.giphy.com/media/owl1/200w.gif".into(), ..Default::default() };
    let saved = ada.save_found_gif(&found).await.unwrap().id;

    for reply in [Some(&to), None] {
        for (what, at) in every_one(&ada, &g, &sticker, &saved, &found, reply).await {
            let at = at.unwrap_or_else(|e| panic!("{what}: {e}"));
            let theirs = || owner.messages(&g, 50, None).into_iter().find(|m| m.sent_at == at && m.author == ada.me().0);
            until("the owner has it", || theirs().is_some()).await;
            let m = theirs().unwrap();
            assert_eq!(m.quote.as_ref().map(|q| (q.sent_at, q.text.as_str())), reply.map(|_| (asked, "owl or moth?")), "{what}");
            assert!(if what == "sticker" { m.sticker.is_some() } else { m.attachments[0].gif }, "{what}: {m:?}");
        }
    }

    // Timed out: refused in core's words, and nothing's queued.
    owner.timeout_member(&sid, &ada.me(), Some(now_ms() + 3_600_000)).await.unwrap();
    until("Ada is timed out", || ada.channels(sid.as_str()).timed_out_until.is_some()).await;
    let before = net.chat_attempts(&ada.me(), &g).len();
    for (what, r) in every_one(&ada, &g, &sticker, &saved, &found, Some(&to)).await {
        assert!(matches!(r, Err(ClientError::TimedOut { .. })), "{what}: {r:?}");
    }
    assert!(ada.sending(&g).is_empty());
    assert_eq!(net.chat_attempts(&ada.me(), &g).len(), before);
}

/// A forum's own chat takes none, but a post's thread does: the reply is
/// what puts it there, as a file's is.
#[tokio::test]
async fn in_a_forum_the_reply_places_it() {
    let net = MockNetwork::new();
    let you = Client::start(Arc::new(net.account("You")), ClientOptions::default()).await;
    let sid = you.create_server("Night Owls", None).await.unwrap();
    let ideas = you.create_channel(&sid, "ideas", None, guild_core::manifest::ChannelKind::Text, guild_core::manifest::Visibility::Everyone).await.unwrap();
    you.edit_channel(&sid, &ideas, guild_core::client::ChannelEdit { forum: Some(true), ..Default::default() }).await.unwrap();
    let g = you.manifest(&sid).unwrap().channel(&ideas).unwrap().group.id;
    let id = you.create_post(&g, "An idea", "owls at noon", &[]).await.unwrap();
    let post = you.threads(&g).into_iter().find(|t| t.id == id).unwrap();
    let to = MessageRef { group: g, author: you.me(), sent_at: post.root_sent_at };
    let stickers = vec![(draw_emoji(32, 0x3D5AFE, Face::Eyes), "🦉".to_string())];
    let pack = you.backend().upload_sticker_pack(StickerUpload { title: "Birds".into(), author: "You".into(), stickers, cover: None }).await.unwrap();
    let sticker = Sticker { pack, sticker_id: 0, emoji: "🦉".into() };
    let loose = you.start_sticker(&g, sticker.clone()).await;
    assert!(matches!(loose, Err(ClientError::PostsOnly { .. })), "{loose:?}");
    let at = you.start_sticker_reply(&g, sticker, Some(&to)).await.unwrap();
    until("it's in the post", || you.thread_messages(&sid, &id).iter().any(|m| m.sent_at == at && m.sticker.is_some())).await;
}
