//! What a file arrives as (file_types::sent_type). The demo's network kept
//! a short list of types beside core's, so a .mov, as iPhones record them,
//! came as a document in the demo while a real one plays.

use guild_core::client::{Client, ClientOptions};
use guild_core::file_types::{self, TYPES};
use guild_core::media::{kind, Kind};
use guild_core::mock::MockNetwork;
use std::sync::Arc;

mod support;
use support::*;

#[tokio::test]
async fn every_type_we_know_arrives_as_itself() {
    let net = MockNetwork::new();
    let you = Client::start(Arc::new(net.account("You")), ClientOptions::default()).await;
    let ada = Client::start(Arc::new(net.account("Ada")), ClientOptions::default()).await;
    let sid = you.create_server("Night Owls", None).await.unwrap();
    you.invite(&sid, &ada.me(), true).await.unwrap();
    let g = you.manifest(&sid).unwrap().channels[0].group.id;
    until("Ada is in", || ada.group_info(&g).is_some()).await;
    let dir = std::env::temp_dir().join(format!("sg-sent-types-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    let unknown = ("xyz", file_types::UNKNOWN);
    for (ext, known) in TYPES.into_iter().chain([unknown]) {
        let file = dir.join(format!("owl.{ext}"));
        std::fs::write(&file, b"owls at dusk").unwrap();
        let at = you.send_attachment(&g, &file.to_string_lossy(), "").await.unwrap();
        let theirs = || ada.messages(&g, 100, None).into_iter().find(|m| m.sent_at == at);
        until(&format!("Ada has the .{ext}"), || theirs().is_some()).await;
        let a = theirs().unwrap().attachments.remove(0);
        // Our voice messages' type, whoever's .m4a it is.
        assert_eq!(a.content_type, if ext == "m4a" { "audio/aac" } else { known }, ".{ext}");
        assert_eq!(kind(&a) == Kind::Video, known.starts_with("video/"), ".{ext}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
