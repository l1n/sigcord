//! The admin passkeys of call links we made (client/link_passkeys.rs): kept
//! over a restart, a backup and encryption, and never swapped for another.

use guild_core::at_rest::Vault;
use guild_core::backend::Backend;
use guild_core::client::{Client, ClientOptions};
use guild_core::ids::GroupId;
use guild_core::mock::{MockBackend, MockNetwork};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn root(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sg-link-passkeys-{name}-{}-{}", std::process::id(), guild_core::now_ms()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

async fn start(me: &MockBackend, dir: &Path, vault: &Vault) -> Client {
    let opts = ClientOptions { data_dir: Some(dir.to_path_buf()), vault: vault.clone(), ..Default::default() };
    Client::start(Arc::new(me.clone()), opts).await
}

const PASSKEY: &[u8] = b"a made-up admin passkey, 32 long";

#[tokio::test]
async fn kept_over_a_restart_a_backup_and_encryption() {
    let root = root("kept");
    let net = MockNetwork::new();
    let me = net.account("Owner");
    let room = GroupId([7; 32]);
    let vaults = [Vault::plain(), Vault::made_up(), Vault::plain()];
    let c = start(&me, &root.join("0"), &vaults[0]).await;
    c.keep_link_passkey(&room, PASSKEY).unwrap();
    // Killed at once: it was on the disk when keep_link_passkey returned.
    let killed = root.join("killed");
    std::fs::create_dir_all(&killed).unwrap();
    std::fs::copy(root.join("0/messages.redb"), killed.join("messages.redb")).unwrap();
    c.shutdown();
    let c = start(&net.link_device(&me), &killed, &vaults[0]).await;
    assert_eq!(c.link_passkey(&room).unwrap().as_deref(), Some(PASSKEY));
    c.shutdown();

    let mut c = start(&me, &root.join("0"), &vaults[0]).await;
    for (i, v) in vaults.iter().enumerate().skip(1) {
        let (file, dir) = (root.join(format!("{i}.sgbackup")), root.join(i.to_string()));
        let key = c.export_backup(&file).await.unwrap();
        c.shutdown();
        std::fs::create_dir_all(&dir).unwrap();
        Client::restore_backup(&file, &key, &dir, &me.me(), v).unwrap();
        c = start(&net.link_device(&me), &dir, v).await;
        assert_eq!(c.link_passkey(&room).unwrap().as_deref(), Some(PASSKEY), "restored, {i}");
        assert_eq!(c.link_passkey(&GroupId([8; 32])).unwrap(), None, "someone else's link");
        let bytes = std::fs::read(dir.join("messages.redb")).unwrap();
        assert_eq!(bytes.windows(PASSKEY.len()).any(|w| w == PASSKEY), !v.encrypts(), "written as the store is, {i}");
    }
    c.shutdown();
    assert!(c.keep_link_passkey(&room, PASSKEY).is_err(), "closed: it says it kept nothing");
    let _ = std::fs::remove_dir_all(&root);
}

/// Moving an earlier build's in: again and again is fine, and one core has
/// another passkey for isn't said to be kept, so it stays where it was.
#[tokio::test]
async fn moved_in_only_as_read_back() {
    let root = root("moved");
    let me = MockNetwork::new().account("Owner");
    let c = start(&me, &root, &Vault::plain()).await;
    let (one, two) = (GroupId([1; 32]), GroupId([2; 32]));
    c.keep_link_passkey(&two, b"core's own").unwrap();
    let old = [(one.clone(), PASSKEY.to_vec()), (two.clone(), b"another".to_vec())];
    for _ in 0..2 {
        assert_eq!(c.keep_link_passkeys(&old).unwrap(), [true, false]);
        assert_eq!(c.link_passkey(&one).unwrap().as_deref(), Some(PASSKEY));
        assert_eq!(c.link_passkey(&two).unwrap().as_deref(), Some(&b"core's own"[..]));
    }
    assert!(c.keep_link_passkey(&two, b"another").is_err());
    c.shutdown();
    let _ = std::fs::remove_dir_all(&root);
}
