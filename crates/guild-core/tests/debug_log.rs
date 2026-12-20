//! Debug log › Send to developer (docs/design/debug-log.md), on the mock
//! Signal network: the tester's log arrives as an attachment in a plain 1:1
//! message to the developer's account, and nowhere else.

use guild_core::client::{Client, ClientOptions};
use guild_core::ids::dm_group;
use guild_core::mock::MockNetwork;
use std::sync::Arc;

mod support;
use support::*;

fn opts() -> ClientOptions {
    ClientOptions { data_dir: None, ..Default::default() }
}

#[tokio::test]
async fn the_log_goes_to_the_developer_as_a_1to1_attachment() {
    let net = MockNetwork::new();
    let tester_b = net.account("Tester");
    let dev_b = net.account("Developer");
    let other_b = net.account("Someone else");
    let tester = Client::start(Arc::new(tester_b.clone()), opts()).await;
    let dev = Client::start(Arc::new(dev_b.clone()), opts()).await;
    let other = Client::start(Arc::new(other_b.clone()), opts()).await;

    let dir = std::env::temp_dir().join(format!("sg-debug-log-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("sigcord-debug-2026-12-15.txt");
    let text = "sigcord debug log\nApp:     sigcord 1.0.0 (1001)\n----\n2026-12-15T10:20:30.123456Z  INFO guild_ffi: started\n";
    std::fs::write(&file, text).unwrap();

    let line = "sigcord debug log 1.0.0 (1001) Android";
    tester.send_debug_log(&dev.me(), file.to_str().unwrap(), line).await.unwrap();
    // Sent, the file is gone (the outbox's, as a searched GIF's).
    assert!(!file.exists());

    // The developer has it in their 1:1 chat with the tester.
    let chat = dm_group(&tester.me()).unwrap();
    until("the developer has the log", || !dev.messages(&chat, 10, None).is_empty()).await;
    let m = dev.messages(&chat, 10, None).pop().unwrap();
    assert_eq!(m.author, tester.me().0);
    assert_eq!(m.body, line);
    assert_eq!(m.attachments.len(), 1);
    let a = &m.attachments[0];
    assert_eq!(a.file_name.as_deref(), Some("sigcord-debug-2026-12-15.txt"));
    assert_eq!(dev.attachment(&a.id).await.unwrap(), text.as_bytes());

    // The tester sees what went, in their chat with the developer.
    let mine = tester.messages(&dm_group(&dev.me()).unwrap(), 10, None);
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].body, line);

    // Nobody else got anything.
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(other.messages(&dm_group(&tester.me()).unwrap(), 10, None).is_empty());

    // Not to ourselves; the file goes all the same.
    std::fs::write(&file, text).unwrap();
    assert!(tester.send_debug_log(&tester.me(), file.to_str().unwrap(), line).await.is_err());
    assert!(!file.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Logged ACIs (`{sender:?}`) say no more than the scrubber leaves of one.
#[test]
fn acis_print_only_their_last_three() {
    let a = guild_core::Aci::new("1b9e4a2c-3d4f-4a5b-8c6d-7e8f9a0b1c2d");
    assert_eq!(format!("{a:?}"), "Aci(…c2d)");
    assert_eq!(format!("{:?}", guild_core::Aci::new("ab")), "Aci(…ab)");
    // Display is the whole id, for the protocol.
    assert_eq!(a.to_string(), "1b9e4a2c-3d4f-4a5b-8c6d-7e8f9a0b1c2d");
}
