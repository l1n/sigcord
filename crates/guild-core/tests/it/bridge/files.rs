//! Files on a bridge's messages: how they're handed on.

use super::*;

/// A handle as guild-presage's: a Signal pointer's bytes, which only Signal's
/// servers and the apps' backend understand.
fn pointer(n: u8) -> Attachment {
    let id = base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, [[n; 80], [n ^ 0x5A; 80]].concat());
    Attachment { id, content_type: "image/jpeg".into(), size: 48_211, width: 4032, height: 3024, ..Default::default() }
}

/// An old photo reaches members with the very pointer the bridge was given,
/// though nobody has opened it. Who passes it on: the bridge alone, for what
/// one member had as history isn't taken from them as history by the next.
/// A file on a live post any of the channel's Signal admins passes on, the
/// same pointer too, without having opened it.
///
/// The bridge here is on the mock, which tells it what it sent. signal-cli
/// doesn't, so there it uploads a live post's file once more
/// (docs/design/bridges.md, Live posts' files; guild-admind's
/// bridge/tests/later.rs). guild-signalcli's tests/old_files.rs has the copy's
/// way on signal-cli.
#[tokio::test]
async fn pointers_are_passed_on_as_they_are() {
    let w = world().await;
    let (live, sid) = (guild_core::now_ms(), &w.sid);
    let old = HistoryItem { attachments: vec![pointer(1), pointer(2)], ..item(live - 86_400_000, "Dee", "two owls") };
    w.bot.bridge_import(&w.general, vec![old.clone()]).unwrap();
    w.bot.announce_history(sid, vec![w.general]).await.unwrap();
    let pic = std::env::temp_dir().join(format!("sg-owl-{}.png", uuid::Uuid::new_v4().simple()));
    std::fs::write(&pic, guild_core::png::draw_emoji(32, 0x3D5AFE, guild_core::png::Face::Eyes)).unwrap();
    let post = w.bot.bridge_post(&w.general, "Eve", "an owl now", vec![pic.to_string_lossy().into_owned()], None).await.unwrap();
    let _ = std::fs::remove_file(&pic);
    let at = |c: &Client, t: u64| c.messages(&w.general, 50, None).into_iter().find(|m| m.sent_at == t);
    until("Ada has both", || at(&w.ada, old.sent_at).is_some() && at(&w.ada, post).is_some()).await;
    assert_eq!(at(&w.ada, old.sent_at).unwrap().attachments, old.attachments);
    let owl = at(&w.ada, post).unwrap().attachments;
    assert_eq!(owl.len(), 1);

    // Zed joins while the bridge is there.
    let zed = Client::start(Arc::new(w.net.account("Zed")), opts()).await;
    w.bot.invite(sid, &zed.me(), true).await.unwrap();
    until("Zed has both", || at(&zed, old.sent_at).is_some() && at(&zed, post).is_some()).await;
    assert_eq!(at(&zed, old.sent_at).unwrap().attachments, old.attachments);
    assert_eq!(at(&zed, post).unwrap().attachments, owl);

    // Ada is made an admin, and the bridge is away when Cleo joins.
    let admins = w.bot.create_role(sid, "Admin", 0, guild_core::manifest::Permissions::ADMINISTRATOR, false).await.unwrap();
    w.bot.set_role(sid, &w.ada.me(), &admins, true).await.unwrap();
    until("Ada is a Signal admin", || w.net.group(&w.general).is_some_and(|g| g.admins.contains(&w.ada.me()))).await;
    w.bot.shutdown();
    let cleo = Client::start(Arc::new(w.net.account("Cleo")), opts()).await;
    w.ada.invite(sid, &cleo.me(), true).await.unwrap();
    until("Cleo has the live post", || at(&cleo, post).is_some()).await;
    assert_eq!(at(&cleo, post).unwrap().attachments, owl, "from Ada, as she had it");
    assert!(at(&cleo, old.sent_at).is_none(), "the copy is the bridge's to give");
    assert!(w.net.fetch_log().iter().all(|(_, id)| owl[0].id != *id && !old.attachments.iter().any(|a| a.id == *id)), "nobody opened any");
}

/// A live post's file that the bridge has uploaded once more is what the next
/// to join gets, in place of what it had. Not on a message that's deleted: it
/// has none, and gets none.
#[tokio::test]
async fn files_uploaded_later_go_to_who_joins() {
    let w = world().await;
    let post = |text: &'static str| w.bot.bridge_post(&w.general, "Eve", text, vec![], None);
    let (owl, barn) = (post("an owl").await.unwrap(), post("a barn").await.unwrap());
    let at = |t: u64| MessageRef { group: w.general, author: w.bot.me(), sent_at: t };
    assert_eq!(w.bot.bridged_files(&at(owl)), Some(vec![]));
    for (t, n) in [(owl, 1), (barn, 2)] {
        w.bot.set_bridged_files(&at(t), vec![pointer(n)]);
    }
    w.bot.delete_message(&w.general, barn).await.unwrap();
    w.bot.set_bridged_files(&at(barn), vec![pointer(3)]);
    assert_eq!((w.bot.bridged_files(&at(barn)), w.bot.bridged_files(&at(owl + 9999))), (None, None));

    let zed = Client::start(Arc::new(w.net.account("Zed")), opts()).await;
    w.bot.invite(&w.sid, &zed.me(), true).await.unwrap();
    let has = || zed.messages(&w.general, 50, None);
    until("Zed has the post", || has().iter().any(|m| m.sent_at == owl)).await;
    assert_eq!(has().iter().find(|m| m.sent_at == owl).unwrap().attachments, [pointer(1)]);
    assert!(has().iter().all(|m| m.sent_at == owl || m.attachments.is_empty()));
    w.bot.set_bridged_files(&at(barn), vec![pointer(3)]);
    assert!(w.bot.messages(&w.general, 50, None).iter().all(|m| m.sent_at != barn || m.attachments.is_empty()));
}

/// A bridged file is cleaned the same way each time, wherever it is and
/// whatever it's called: the same bytes, which is what shows that one fetched
/// from Discord again is the one that was sent.
#[tokio::test]
async fn a_file_is_made_ready_the_same_each_time() {
    let place = b"+00.1234+000.5678+010.000/";
    let dir = std::env::temp_dir().join(format!("sg-bridge-ready-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(dir.join("outbox")).unwrap();
    let bot = Client::start(Arc::new(MockNetwork::new().account("Bridge")), ClientOptions { data_dir: Some(dir.clone()), ..opts() }).await;
    let bx = |kind: &[u8; 4], body: &[u8]| [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat();
    let jpeg = {
        let mut b = std::io::Cursor::new(vec![]);
        image::RgbImage::from_fn(40, 30, |x, y| image::Rgb([x as u8 * 6, y as u8 * 8, 90])).write_to(&mut b, image::ImageFormat::Jpeg).unwrap();
        let (b, note) = (b.into_inner(), [&b"http://ns.adobe.com/xap/1.0/\0"[..], place].concat());
        [&b[..2], &[0xFF, 0xE1], &(note.len() as u16 + 2).to_be_bytes(), &note, &b[2..]].concat()
    };
    let moov = bx(b"moov", &[bx(b"mvhd", &[0; 100]), bx(b"udta", &bx(b"\xA9xyz", place))].concat());
    let video = [bx(b"ftyp", b"isom\0\0\0\0isom"), moov, bx(b"mdat", &[7; 5000])].concat();
    let cases = [
        ("IMG 0001.jpg", jpeg, "image/jpeg", None, Some((40, 30))),
        ("clip.mp4", video, "video/mp4", None, None),
        ("owls.pdf", b"%PDF-1.4 owls".to_vec(), "application/pdf", Some("owls.pdf"), None),
    ];
    for (name, bytes, kind, sent_name, dimensions) in cases {
        let mut all = vec![];
        for path in [dir.join("outbox").join(name), dir.join("outbox/fl-1"), dir.join(name)] {
            std::fs::write(&path, &bytes).unwrap();
            all.push(bot.bridge_file(&path.to_string_lossy(), name).await.unwrap());
        }
        let f = &all[0];
        assert!(all.iter().all(|x| x.bytes == f.bytes), "{name}: the same bytes");
        assert!(!f.bytes.windows(place.len()).any(|w| w == place), "{name}: without the place");
        assert_eq!((f.content_type.as_str(), f.file_name.as_deref(), f.dimensions), (kind, sent_name, dimensions), "{name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
