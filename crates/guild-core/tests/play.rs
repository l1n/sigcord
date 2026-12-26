//! Videos and GIFs played in the chat (see DESIGN.md, Videos and GIFs), on
//! the mock network: a GIF sent as video keeps Signal's flag, and the
//! player's copy is named by its type in our private data, whatever the
//! sender called it, and gone at the next start.

use guild_core::backend::{Backend, OutgoingMessage, RequestAnswer};
use guild_core::client::{Client, ClientOptions};
use guild_core::ids::dm_group;
use guild_core::media::{play_kind, Play};
use guild_core::mock::MockNetwork;
use std::sync::Arc;

mod support;
use support::*;

#[tokio::test]
async fn a_gif_and_a_video_arrive_and_play_from_our_private_copies() {
    let root = std::env::temp_dir().join(format!("sg-play-test-{}", guild_core::now_ms()));
    let data = root.join("data");
    let net = MockNetwork::new();
    let you_b = net.account("You");
    let grace = net.account("Grace").sending_as_is();
    let you = Client::start(Arc::new(you_b.clone()), ClientOptions { data_dir: Some(data.clone()), ..Default::default() }).await;
    let (to_you, chat) = (dm_group(&you.me()).unwrap(), dm_group(&grace.me()).unwrap());
    you.answer_request(&chat, RequestAnswer::Accept).await.unwrap();

    // Grace's files, as her phone would send them: the GIF flagged, and a
    // video under a name meant to make a Mac run it.
    std::fs::create_dir_all(&root).unwrap();
    let (gif, video) = (root.join("owl-blink.mp4"), root.join("x.command.mp4"));
    std::fs::write(&gif, guild_core::demo::clips::BLINK).unwrap();
    std::fs::write(&video, guild_core::demo::clips::FLIGHT).unwrap();
    grace.send(&to_you, OutgoingMessage { attachments: vec![gif.to_string_lossy().into()], gif: true, ..Default::default() }).await.unwrap();
    grace.send(&to_you, OutgoingMessage { attachments: vec![video.to_string_lossy().into()], ..Default::default() }).await.unwrap();
    until("both files", || you.messages(&chat, 10, None).iter().filter(|m| !m.attachments.is_empty()).count() == 2).await;
    let msgs = you.messages(&chat, 10, None);
    let files: Vec<_> = msgs.iter().flat_map(|m| m.attachments.clone()).collect();
    assert!(files[0].gif && files[0].content_type == "video/mp4", "{:?}", files[0]);
    assert_eq!(play_kind(&files[0]), Some(Play::Gif));
    assert_eq!(play_kind(&files[1]), Some(Play::Video));

    // The player's copies: in the data folder, named by type, ours alone.
    let mut paths = vec![];
    for (a, bytes) in files.iter().zip([guild_core::demo::clips::BLINK, guild_core::demo::clips::FLIGHT]) {
        let p = you.play_file(a).await.unwrap();
        assert!(p.starts_with(data.join("play")), "{}", p.display());
        assert_eq!(p.extension().and_then(|e| e.to_str()), Some("mp4"));
        assert!(!p.to_string_lossy().contains("command"), "{}", p.display());
        assert_eq!(std::fs::read(&p).unwrap(), bytes);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // Asked again: the same copy.
        assert_eq!(you.play_file(a).await.unwrap(), p);
        paths.push(p);
    }

    // Not a video: no copy.
    let pic = net.put_attachment(vec![0x89, b'P', b'N', b'G'], "image/png");
    assert!(you.play_file(&pic).await.is_err());
    let script = net.put_attachment(b"#!/bin/sh".to_vec(), "application/x-sh");
    assert!(you.play_file(&script).await.is_err());

    // The next start empties the folder.
    drop(you);
    let _again = Client::start(Arc::new(you_b.clone()), ClientOptions { data_dir: Some(data.clone()), ..Default::default() }).await;
    assert!(paths.iter().all(|p| !p.exists()));
    let _ = std::fs::remove_dir_all(&root);
}
