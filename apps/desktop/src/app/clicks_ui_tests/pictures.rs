//! A picture that couldn't be fetched is asked for again while it's shown,
//! not only after a reconnect (`picture_wait`; docs/design/slow-networks.md).

use super::*;
use guild_core::mock::FilesMode;

#[gpui_kit::test]
fn a_picture_that_failed_is_asked_for_again(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let app = s.app();
    let g = s.cx.read(|cx| app.read(cx).selected_gid()).unwrap();
    let file = std::env::temp_dir().join(format!("sigcord-pictures-{}.png", std::process::id()));
    std::fs::write(&file, guild_core::png::draw_emoji(64, 0x8E6E53, guild_core::png::Face::Eyes)).unwrap();
    let you = s.demo.you.me();
    s.demo.network.block_files(&you, FilesMode::FailAfter(Duration::ZERO));
    s.runtime.block_on(s.demo.bots[0].send_attachment(&g, file.to_str().unwrap(), "owl")).unwrap();
    let _ = std::fs::remove_file(&file);
    let state = |a: &GuildApp| {
        let id = a.messages.last()?.attachments.first()?.id.clone();
        a.attachments.get(&id).cloned()
    };
    s.until("it fails", |a| matches!(state(a), Some(Loaded::Failed { times: 1, .. })));
    s.demo.network.block_files(&you, FilesMode::Open);
    s.draw();
    assert!(s.cx.read(|cx| matches!(state(app.read(cx)), Some(Loaded::Failed { .. }))), "a redraw doesn't ask");
    s.cx.executor().advance_clock(picture_wait(1));
    s.until("it's there", |a| matches!(state(a), Some(Loaded::Image(..))));
}

#[test]
fn the_wait_doubles_to_ten_minutes() {
    let secs: Vec<u64> = [1, 2, 3, 6, 7, 40].map(|n| picture_wait(n).as_secs()).to_vec();
    assert_eq!(secs, [10, 20, 40, 320, 600, 600]);
}
