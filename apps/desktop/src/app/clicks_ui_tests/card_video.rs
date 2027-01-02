//! The video of a link's card (docs/design/card-videos.md): in the card, by
//! the same rules as a video sent by itself, and where a jump to it goes.

use super::data_storage::{click, until_drawn, Kept};
use super::*;
use guild_core::auto_download::{Connection, Kind as Media};
use guild_core::backend::Backend;
use guild_core::demo::clips;

#[gpui_kit::test]
fn a_cards_video_waits_plays_and_is_found_in_its_card(cx: &mut TestAppContext) {
    let mut k = Kept::new(cx, "card-video");
    k.s.open(Scene::General);
    let (s, linus) = (&k.s, k.s.demo.vanilla.clone());
    s.demo.you.set_auto_download(Connection::Wifi, Media::Videos, false);
    let group = s.see(|a| a.selected_gid()).unwrap();
    let rows = s.see(|a| a.messages.len());
    let at = s.runtime.block_on(clips::share_post(&linus, &group, false, &k.dir)).unwrap();
    let card = |a: &GuildApp| a.messages.iter().find(|m| m.sent_at == at).and_then(|m| m.card_video.clone());
    s.until("its video is in the card", |a| card(a).is_some());
    assert_eq!(s.see(|a| a.messages.len()), rows + 1, "one row for the two");

    // It waits, over the still, until it's asked for.
    let file = s.see(|a| card(a).unwrap().attachments[0].clone());
    until_drawn(s, "att-download", true);
    assert!(s.demo.network.fetch_log().iter().all(|(_, id)| *id != file.id), "nothing was fetched");
    click(s, "att-download");
    until_drawn(s, "att-download", false);
    s.until("it's fetched", |_| s.demo.network.fetch_log().iter().any(|(_, id)| *id == file.id));

    // It's among the chat's pictures in the viewer, by its own name.
    s.update(|a, window, cx| a.view_attachment(AttSrc::Remote(file.clone()), window, cx));
    assert!(s.see(|a| a.viewing.open.is_some()));
    s.update(|a, _, cx| a.close_viewer(cx));

    // A search, a quote or a notification that means the video goes to the
    // card's row.
    let video = MessageRef { group, author: linus.me(), sent_at: at + 1 };
    s.update(|a, _, cx| {
        assert!(a.reveal(&video));
        cx.notify();
    });
    assert!(s.see(|a| a.messages.iter().any(|m| m.sent_at == at && a.is_flashing(m))));
}

/// One that Signal has deleted (docs/design/files-again.md) says so over the
/// still, and offers to ask, instead of a download that can't come.
#[gpui_kit::test]
fn a_cards_video_that_is_gone_is_asked_for_in_its_card(cx: &mut TestAppContext) {
    let mut k = Kept::new(cx, "card-gone");
    k.s.open(Scene::General);
    let (s, linus) = (&k.s, k.s.demo.vanilla.clone());
    s.demo.you.set_auto_download(Connection::Wifi, Media::Videos, false);
    s.demo.you.set_file_limits(guild_core::files_again::Limits { gather: 1, between: 1, nobody: 1_000, ..Default::default() });
    let group = s.see(|a| a.selected_gid()).unwrap();
    let at = s.runtime.block_on(clips::share_post(&linus, &group, false, &k.dir)).unwrap();
    let card = |a: &GuildApp| a.messages.iter().find(|m| m.sent_at == at).and_then(|m| m.card_video.clone());
    s.until("its video is in the card", |a| card(a).is_some());
    let file = s.see(|a| card(a).unwrap().attachments[0].clone());
    s.demo.network.forget_attachment(&file.id);
    s.update(|a, _, cx| {
        assert!(a.reveal(&MessageRef { group, author: linus.me(), sent_at: at }));
        cx.notify();
    });
    until_drawn(s, "att-download", true);
    click(s, "att-download");
    until_drawn(s, "card-gone", true);
    until_drawn(s, "att-download", false);
    until_drawn(s, "card-ask", true);
    click(s, "card-ask");
    until_drawn(s, "card-ask", false);
    assert!(s.demo.you.file_again(&file.id).unwrap().asking);
}

/// Ours, on its way: the state is the card's, and follows the upload.
#[gpui_kit::test]
fn our_cards_video_says_how_far_it_is(cx: &mut TestAppContext) {
    let mut k = Kept::new(cx, "card-sending");
    k.s.open(Scene::General);
    let s = &k.s;
    s.demo.network.set_upload_delay(Duration::from_secs(600));
    let group = s.see(|a| a.selected_gid()).unwrap();
    let at = s.runtime.block_on(s.demo.you.start_text(&group, &clips::post_link(false), None)).unwrap();
    let going = |a: &GuildApp| a.messages.iter().find(|m| m.sent_at == at).and_then(|m| m.card_video.as_ref()?.sending.clone());
    s.until("it's uploading", |a| going(a).is_some_and(|v| v.stage == guild_core::outbox::SendStage::Uploading));
    assert!(s.see(|a| a.messages.iter().find(|m| m.sent_at == at).is_some_and(|m| m.sending.is_none())), "the words have gone");
    s.demo.you.discard_send(&group, at + 1).unwrap();
    s.until("let go", |a| a.messages.iter().any(|m| m.sent_at == at && m.card_video.is_none()));
}
