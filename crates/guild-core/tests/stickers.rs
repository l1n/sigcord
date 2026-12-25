//! Stickers (see DESIGN.md, Stickers): one sent from the picker shows at
//! once through the outbox and reaches the others; Recents keeps the last
//! ones, across a restart; the picker's shelf puts the server's packs
//! first and our installed ones after, in our order; search by emoji, its
//! name or a pack's title; admins remove and reorder a server's packs; and
//! an animated sticker's bytes come back as sent.

use guild_core::backend::*;
use guild_core::client::{Client, ClientOptions, NewEmoji, ShelfSource};
use guild_core::ids::*;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::png::{bouncing_emoji, draw_emoji, Face};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

mod support;
use support::*;

fn opts(dir: Option<&Path>) -> ClientOptions {
    ClientOptions { data_dir: dir.map(Path::to_path_buf), admin_reconcile_delay: Duration::from_millis(50), ..Default::default() }
}

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("sg-stickers-{name}-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct World {
    net: MockNetwork,
    you_b: MockBackend,
    you: Client,
    ada: Client,
    sid: ServerId,
    general: GroupId,
}

/// You own a server with custom emoji; Ada is in it.
async fn world(dir: &Path) -> World {
    let net = MockNetwork::new();
    let you_b = net.account("You");
    let ada_b = net.account("Ada");
    let you = Client::start(Arc::new(you_b.clone()), opts(Some(dir))).await;
    let ada = Client::start(Arc::new(ada_b), opts(None)).await;
    let sid = you.create_server("Night Owls", Some("🦉")).await.unwrap();
    you.invite(&sid, &ada.me(), true).await.unwrap();
    you.upload_emoji(&sid, vec![NewEmoji { name: "owl_eyes".into(), image: draw_emoji(64, 0x8E6E53, Face::Eyes), fallback: "🦉".into() }])
        .await
        .unwrap();
    let v = you.manifest(&sid).unwrap().version;
    until("Ada has the manifest", || ada.manifest(&sid).is_some_and(|m| m.version == v)).await;
    let general = you.manifest(&sid).unwrap().channels[0].group.id;
    World { net, you_b, you, ada, sid, general }
}

async fn pack(by: &Client, title: &str, stickers: &[(Face, &str)]) -> PackRef {
    let stickers = stickers.iter().map(|(f, e)| (draw_emoji(32, 0x3D5AFE, *f), e.to_string())).collect();
    by.backend().upload_sticker_pack(StickerUpload { title: title.into(), author: "Grace".into(), stickers, cover: None }).await.unwrap()
}

fn st(p: &PackRef, id: u32, emoji: &str) -> Sticker {
    Sticker { pack: p.clone(), sticker_id: id, emoji: emoji.into() }
}

#[tokio::test]
async fn a_sticker_shows_at_once_goes_out_and_tops_recents() {
    let dir = Dir::new("send");
    let w = world(&dir.0).await;
    let p = pack(&w.ada, "Birds", &[(Face::Eyes, "🦉"), (Face::Star, "⭐")]).await;
    // The network takes a while over it: the row is there before.
    w.net.trouble_sends(&w.you.me(), &[(Duration::from_millis(400), false)]);
    let at = w.you.start_sticker(&w.general, st(&p, 1, "⭐")).await.unwrap();
    let row = w.you.messages(&w.general, 20, None).into_iter().find(|m| m.is_me && m.sent_at == at).expect("shown at once");
    assert_eq!(row.sticker.as_ref().map(|s| s.sticker_id), Some(1), "with its sticker");
    assert!(row.sending.is_some(), "marked as sending");
    until("it's sent", || w.you.messages(&w.general, 20, None).iter().any(|m| m.sent_at == at && m.sending.is_none())).await;
    until("Ada has it", || w.ada.messages(&w.general, 20, None).iter().any(|m| m.sticker.as_ref().is_some_and(|s| s.sticker_id == 1 && s.pack == p)))
        .await;
    assert_eq!(w.you.recent_stickers(), vec![st(&p, 1, "⭐")]);

    // Sending one again moves it to the front, once.
    w.you.start_sticker(&w.general, st(&p, 0, "🦉")).await.unwrap();
    w.you.start_sticker(&w.general, st(&p, 1, "⭐")).await.unwrap();
    assert_eq!(w.you.recent_stickers(), vec![st(&p, 1, "⭐"), st(&p, 0, "🦉")]);

    // Recents outlive a restart.
    w.you.shutdown();
    let again = Client::start(Arc::new(w.net.link_device(&w.you_b)), opts(Some(&dir.0))).await;
    assert_eq!(again.recent_stickers(), vec![st(&p, 1, "⭐"), st(&p, 0, "🦉")]);
}

#[tokio::test]
async fn recents_keep_the_last_twenty() {
    let dir = Dir::new("recents");
    let w = world(&dir.0).await;
    let faces: Vec<(Face, &str)> = (0..25).map(|_| (Face::Smile, "😊")).collect();
    let p = pack(&w.ada, "Many", &faces).await;
    for i in 0..25 {
        w.you.start_sticker(&w.general, st(&p, i, "😊")).await.unwrap();
    }
    let r = w.you.recent_stickers();
    assert_eq!(r.len(), guild_core::client::RECENT_STICKERS);
    assert_eq!(r[0].sticker_id, 24, "newest first");
}

#[tokio::test]
async fn the_shelf_has_the_servers_packs_then_ours_in_our_order() {
    let dir = Dir::new("shelf");
    let w = world(&dir.0).await;
    let added = pack(&w.ada, "Owl Pack", &[(Face::Eyes, "🦉")]).await;
    w.you.add_sticker_pack(&w.sid, added.clone(), "Owl Pack").await.unwrap();
    let a = pack(&w.ada, "Alpha", &[(Face::Heart, "💜")]).await;
    let b = pack(&w.ada, "Beta", &[(Face::Rocket, "🚀"), (Face::Star, "⭐")]).await;
    w.you.install_sticker_pack(&a, true).await.unwrap();
    w.you.install_sticker_pack(&b, true).await.unwrap();
    // Also installed, and already the server's: shown once, as the server's.
    w.you.install_sticker_pack(&added, true).await.unwrap();

    let shelf = w.you.sticker_shelf(Some(&w.sid)).await;
    let names: Vec<(&str, ShelfSource, bool)> = shelf.iter().map(|p| (p.title.as_str(), p.source, p.installed)).collect();
    let emoji_pack = w.you.manifest(&w.sid).unwrap().emoji[0].pack.clone();
    assert_eq!(shelf[0].pack, emoji_pack);
    assert!(shelf[0].emoji && !shelf[1].emoji);
    assert_eq!(
        names[1..],
        [("Owl Pack", ShelfSource::Server, true), ("Beta", ShelfSource::Mine, true), ("Alpha", ShelfSource::Mine, true)],
        "the server's first, then ours newest first"
    );
    // Home (and 1:1 chats) have ours alone.
    let home: Vec<String> = w.you.sticker_shelf(None).await.into_iter().map(|p| p.title).collect();
    assert_eq!(home, ["Owl Pack", "Beta", "Alpha"]);

    // Arranged by hand; one installed later comes first, newest first.
    w.you.set_sticker_order(vec![a.pack_id.clone(), added.pack_id.clone(), b.pack_id.clone()]).unwrap();
    let c = pack(&w.ada, "Gamma", &[(Face::Smile, "😊")]).await;
    w.you.install_sticker_pack(&c, true).await.unwrap();
    let home: Vec<String> = w.you.sticker_shelf(None).await.into_iter().map(|p| p.title).collect();
    assert_eq!(home, ["Gamma", "Alpha", "Owl Pack", "Beta"]);

    // Taken out of our Signal: gone from the shelf.
    w.you.install_sticker_pack(&c, false).await.unwrap();
    assert!(!w.you.sticker_shelf(None).await.iter().any(|p| p.pack == c));
}

#[tokio::test]
async fn search_finds_stickers_by_emoji_name_or_pack() {
    let dir = Dir::new("search");
    let w = world(&dir.0).await;
    let birds = pack(&w.ada, "Night Birds", &[(Face::Eyes, "🦉"), (Face::Star, "⭐"), (Face::Heart, "💜")]).await;
    let moods = pack(&w.ada, "Moods", &[(Face::Smile, "😊"), (Face::Heart, "❤️")]).await;
    w.you.install_sticker_pack(&birds, true).await.unwrap();
    w.you.install_sticker_pack(&moods, true).await.unwrap();
    let ids = |v: Vec<Sticker>| v.into_iter().map(|s| (s.pack.pack_id, s.sticker_id)).collect::<Vec<_>>();
    assert_eq!(ids(w.you.search_stickers(None, "🦉").await), [(birds.pack_id.clone(), 0)]);
    assert_eq!(ids(w.you.search_stickers(None, "owl").await), [(birds.pack_id.clone(), 0)]);
    let hearts = ids(w.you.search_stickers(None, "heart").await);
    assert!(hearts.contains(&(birds.pack_id.clone(), 2)) && hearts.contains(&(moods.pack_id.clone(), 1)), "{hearts:?}");
    // A pack's title finds all of it.
    assert_eq!(ids(w.you.search_stickers(None, "moods").await).len(), 2);
    // In the server, its emoji pack too.
    assert_eq!(ids(w.you.search_stickers(Some(&w.sid), "🦉").await).len(), 2);
    assert!(w.you.search_stickers(None, "cat").await.is_empty());
}

#[tokio::test]
async fn admins_remove_and_reorder_a_servers_packs() {
    let dir = Dir::new("manage");
    let w = world(&dir.0).await;
    let one = pack(&w.ada, "One", &[(Face::Eyes, "🦉")]).await;
    let two = pack(&w.ada, "Two", &[(Face::Star, "⭐")]).await;
    w.you.add_sticker_pack(&w.sid, one.clone(), "One").await.unwrap();
    w.you.add_sticker_pack(&w.sid, two.clone(), "Two").await.unwrap();
    let titles = |c: &Client| c.manifest(&w.sid).unwrap().sticker_packs.iter().map(|p| p.title.clone()).collect::<Vec<_>>();
    let emoji_title = titles(&w.you)[0].clone();
    w.you.move_sticker_pack(&w.sid, &two.pack_id, 0).await.unwrap();
    assert_eq!(titles(&w.you), ["Two".to_string(), emoji_title.clone(), "One".into()]);
    w.you.remove_sticker_pack(&w.sid, &one.pack_id).await.unwrap();
    assert_eq!(titles(&w.you), ["Two".to_string(), emoji_title]);
    let v = w.you.manifest(&w.sid).unwrap().version;
    until("Ada sees it", || w.ada.manifest(&w.sid).is_some_and(|m| m.version == v)).await;
    assert!(w.ada.sticker_shelf(Some(&w.sid)).await.iter().all(|p| p.pack != one));
    // The emoji's pack goes with them, not alone.
    let emoji_pack = w.you.manifest(&w.sid).unwrap().emoji[0].pack.pack_id.clone();
    assert!(w.you.remove_sticker_pack(&w.sid, &emoji_pack).await.is_err());
    // Members without Manage Emoji can't.
    assert!(w.ada.remove_sticker_pack(&w.sid, &two.pack_id).await.is_err());
}

#[tokio::test]
async fn sticker_images_are_kept_after_the_first_look() {
    let dir = Dir::new("images");
    let w = world(&dir.0).await;
    let apng = bouncing_emoji(64, 0xFF6B6B, Face::Smile, 4);
    assert_eq!(guild_core::emoji::image_format(&apng), Some(guild_core::emoji::ImageFormat::Apng));
    let p = w
        .ada
        .backend()
        .upload_sticker_pack(StickerUpload { title: "Bouncy".into(), author: "Ada".into(), stickers: vec![(apng.clone(), "😊".into())], cover: None })
        .await
        .unwrap();
    assert_eq!(w.you.sticker_image(&p, 0).await.unwrap(), apng);
    // The pack's manifest says its cover once read.
    w.you.install_sticker_pack(&p, true).await.unwrap();
    w.you.sticker_pack(&p).await.unwrap();
    assert_eq!(w.you.sticker_shelf(None).await[0].cover, 0);
    // A restart's memory is empty; the store on disk still has it (offline
    // too: stages.rs, offline_after_restart_shows_everything_seen).
    w.you.shutdown();
    let again = Client::start(Arc::new(w.net.link_device(&w.you_b)), opts(Some(&dir.0))).await;
    assert_eq!(again.sticker_image(&p, 0).await.unwrap(), apng);
}

/// The phone's one scroll: recents, the server's packs, ours, and last the
/// server's emoji; a pack this device hasn't read is there without a list;
/// and what's typed offers stickers, the ones sent lately first.
#[tokio::test]
async fn the_scroll_is_in_order_and_typing_offers_stickers() {
    let dir = Dir::new("sections");
    let w = world(&dir.0).await;
    let theirs = pack(&w.ada, "Owl Pack", &[(Face::Eyes, "🦉")]).await;
    w.you.add_sticker_pack(&w.sid, theirs.clone(), "Owl Pack").await.unwrap();
    let mine = pack(&w.ada, "Moods", &[(Face::Smile, "😊"), (Face::Eyes, "🦉")]).await;
    w.you.install_sticker_pack(&mine, true).await.unwrap();
    for p in [&theirs, &mine] {
        w.you.sticker_pack(p).await.unwrap();
    }
    w.you.start_sticker(&w.general, st(&mine, 1, "🦉")).await.unwrap();

    let s = w.you.sticker_sections(Some(&w.sid)).await;
    let titles: Vec<&str> = s.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, ["Recent", "Owl Pack", "Moods", "Night Owls emoji, sent big"]);
    assert_eq!(s[2].stickers.as_ref().map(Vec::len), Some(2));
    // At home there's no server's.
    let home: Vec<String> = w.you.sticker_sections(None).await.into_iter().map(|s| s.title).collect();
    assert_eq!(home, ["Recent", "Moods"]);

    let offered = |v: Vec<Sticker>| v.into_iter().map(|s| (s.pack.pack_id, s.sticker_id)).collect::<Vec<_>>();
    let both = vec![(mine.pack_id.clone(), 1), (theirs.pack_id.clone(), 0)];
    assert_eq!(offered(w.you.suggest_stickers(Some(&w.sid), "🦉").await), both, "each once, the last sent first");
    assert_eq!(offered(w.you.suggest_stickers(Some(&w.sid), ":owl").await), both);
    assert!(w.you.suggest_stickers(Some(&w.sid), "an owl 🦉").await.is_empty());

    // Never read here: in its place, with no list, and nothing fetched.
    let far = pack(&w.ada, "Far", &[(Face::Star, "⭐")]).await;
    w.you.install_sticker_pack(&far, true).await.unwrap();
    let s = w.you.sticker_sections(None).await;
    assert!(s.iter().any(|s| s.title == "Far"), "{s:?}");

    // What the panel opens on outlives a restart.
    use guild_core::picker::{Choice, PanelPrefs};
    assert_eq!(w.you.panel_prefs(), PanelPrefs::default());
    let prefs = PanelPrefs { choice: Choice::Stickers, keyboard: 301.5, keyboard_wide: 0.0 };
    w.you.set_panel_prefs(prefs).unwrap();
    w.you.shutdown();
    let again = Client::start(Arc::new(w.net.link_device(&w.you_b)), opts(Some(&dir.0))).await;
    assert_eq!(again.panel_prefs(), prefs);
}
