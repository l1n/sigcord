//! A client on encrypted files (docs/design/encryption-at-rest.md): what
//! was said, sent and saved is nowhere in its folder in the clear, comes
//! back after a restart, and moves both ways in a backup.

use guild_core::at_rest::Vault;
use guild_core::backend::Backend;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::{Client, ClientOptions};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const SECRET: &str = "the owls meet at the lighthouse";

fn root(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sg-rest-{name}-{}-{}", std::process::id(), guild_core::ids::now_ms()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

async fn start(b: &MockBackend, dir: &Path, vault: &Vault) -> Client {
    Client::start(Arc::new(b.clone()), ClientOptions { data_dir: Some(dir.into()), vault: vault.clone(), save_interval: Duration::from_millis(20), ..Default::default() }).await
}

fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.path().is_dir() {
            out.extend(files(&e.path()));
        } else {
            out.push(e.path());
        }
    }
    out
}

/// The files with any of these in their bytes.
fn with_any(dir: &Path, what: &[&[u8]]) -> Vec<PathBuf> {
    files(dir).into_iter().filter(|f| std::fs::read(f).is_ok_and(|b| what.iter().any(|w| b.windows(w.len()).any(|x| x == *w)))).collect()
}

#[tokio::test]
async fn nothing_said_is_readable_and_all_of_it_comes_back() {
    let root = root("client");
    let (dir, v) = (root.join("a"), Vault::made_up());
    let net = MockNetwork::new();
    let me = net.account("Owner");
    let c = start(&me, &dir, &v).await;
    let sid = c.create_server("Night Owls of the North", None).await.unwrap();
    let g = c.manifest(&sid).unwrap().channels[0].group.id;
    for i in 0..400 {
        c.send_text(&g, &format!("{SECRET} {i}"), None).await.unwrap();
    }
    // A picture that goes, and one that can't: its copy waits in outbox/.
    let png = guild_core::png::draw_emoji(64, 0x3D5AFE, guild_core::png::Face::Star);
    let pic = root.join("owl-at-night.png");
    std::fs::write(&pic, &png).unwrap();
    c.send_attachment(&g, pic.to_str().unwrap(), SECRET).await.unwrap();
    net.fail_uploads(99);
    assert!(c.send_attachment(&g, pic.to_str().unwrap(), "stuck").await.is_err());
    let draft = c.new_sticker_draft().unwrap();
    c.sticker_drafts().add_picture(&draft.id, &png).unwrap();
    c.shutdown();

    assert!(files(&dir.join("outbox")).len() == 1, "the stuck one's copy");
    assert!(files(&dir.join("sticker_drafts")).len() >= 2);
    let clear = with_any(&dir, &[SECRET.as_bytes(), b"lighthouse", b"Night Owls", &png[..60], b"IHDR", b"redb", b"\"author\""]);
    assert_eq!(clear, Vec::<PathBuf>::new(), "readable without the key");

    // Again, with the key: every message, the picture, the stuck one.
    let again = start(&net.link_device(&me), &dir, &v).await;
    let all = again.messages(&g, 1000, None);
    assert_eq!(all.iter().filter(|m| m.body.starts_with(SECRET)).count(), 401);
    let sent = all.iter().flat_map(|m| &m.attachments).next().expect("the picture");
    assert_eq!(again.attachment(&sent.id).await.unwrap(), png);
    assert_eq!((sent.width, sent.height), (64, 64));
    assert_eq!(again.search("lighthouse", None, 1000).await.len(), 401);
    assert_eq!(again.sticker_drafts().list().len(), 1);
    // Retried, the copy goes out as it was, not as it's kept.
    net.fail_uploads(0);
    let stuck = all.iter().find(|m| m.body == "stuck").expect("still there");
    again.retry_send(&g, stuck.sent_at).unwrap();
    again.send_outcome(&g, stuck.sent_at).await.unwrap();
    let id = again.messages(&g, 5, None).iter().find(|m| m.body == "stuck").unwrap().attachments[0].id.clone();
    assert_eq!(net.link_device(&me).attachment(&id).await.unwrap(), png);
    again.shutdown();
    let _ = std::fs::remove_dir_all(&root);
}

/// A backup is the same file whoever makes it: plain to encrypted, and
/// back, and with another install's key (the move between Android's
/// packages, whose key stores are apart).
#[tokio::test]
async fn backups_go_both_ways() {
    let root = root("both");
    let net = MockNetwork::new();
    let me = net.account("Owner");
    let vaults = [Vault::plain(), Vault::made_up(), Vault::made_up(), Vault::plain()];
    let mut c = start(&me, &root.join("0"), &vaults[0]).await;
    let sid = c.create_server("Night Owls", None).await.unwrap();
    let g = c.manifest(&sid).unwrap().channels[0].group.id;
    for i in 0..5 {
        c.send_text(&g, &format!("{SECRET} {i}"), None).await.unwrap();
    }
    for (i, v) in vaults.iter().enumerate().skip(1) {
        let file = root.join(format!("{i}.sgbackup"));
        let key = c.export_backup(&file).await.unwrap();
        c.shutdown();
        assert!(files(&root.join((i - 1).to_string())).iter().all(|f| !f.to_string_lossy().contains("backup-")), "nothing of it left behind");
        let dir = root.join(i.to_string());
        std::fs::create_dir_all(&dir).unwrap();
        Client::restore_backup(&file, &key, &dir, &me.me(), v).unwrap();
        assert_eq!(with_any(&dir, &[SECRET.as_bytes()]).is_empty(), v.encrypts());
        c = start(&net.link_device(&me), &dir, v).await;
        assert!(c.manifest(&sid).is_some());
        let bodies: Vec<String> = c.messages(&g, 10, None).into_iter().map(|m| m.body).collect();
        assert_eq!(bodies, (0..5).map(|i| format!("{SECRET} {i}")).collect::<Vec<_>>());
    }
    c.shutdown();
    let _ = std::fs::remove_dir_all(&root);
}
