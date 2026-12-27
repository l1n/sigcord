//! Stories on the mock network (see DESIGN.md, Stories): receiving and
//! viewing them, the viewed sync and receipts, expiry, replies and
//! reactions, posting and views, delete for everyone, and the settings.

use guild_core::backend::*;
use guild_core::chats::ChatOrganisation;
use guild_core::client::{Client, ClientOptions};
use guild_core::ids::*;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::stories::*;
use std::sync::Arc;

mod support;
use support::*;

async fn client(b: &MockBackend) -> Client {
    Client::start(Arc::new(b.clone()), ClientOptions { data_dir: None, ..Default::default() }).await
}

/// You, Ada and Bo, who know each other's numbers (so are each other's
/// connections), and Friends, a plain group of the three.
struct World {
    net: MockNetwork,
    you_b: MockBackend,
    you: Client,
    ada_b: MockBackend,
    ada: Client,
    bo_b: MockBackend,
    bo: Client,
    g: GroupId,
}

async fn world() -> World {
    world_in(None).await
}

/// [`world`], with your client's data kept in a folder.
async fn world_in(data_dir: Option<std::path::PathBuf>) -> World {
    let net = MockNetwork::new();
    let (you_b, ada_b, bo_b) = (net.account("You"), net.account("Ada"), net.account("Bo"));
    // Made-up numbers (555-01xx is fictional).
    for (b, n) in [(&you_b, "+15550100100"), (&ada_b, "+15550100101"), (&bo_b, "+15550100102")] {
        net.set_number(b, n);
    }
    let o = ClientOptions { data_dir, save_interval: std::time::Duration::from_millis(50), ..Default::default() };
    let (you, ada, bo) = (Client::start(Arc::new(you_b.clone()), o).await, client(&ada_b).await, client(&bo_b).await);
    let g = you_b.create_group("Friends", "", &[ada.me(), bo.me()]).await.unwrap().id;
    let sees = |c: &Client| c.channels(guild_core::HOME).categories[0].channels.iter().any(|c| c.name == "Friends");
    until("everyone sees the group", || sees(&ada) && sees(&bo)).await;
    World { net, you_b, you, ada_b, ada, bo_b, bo, g }
}

fn text(t: &str) -> StoryContent {
    StoryContent { body: StoryBody::Text(TextStory { text: t.into(), ..Default::default() }), allows_replies: true }
}

fn draft(t: &str) -> Draft {
    Draft::Text(TextStory { text: t.into(), style: TextStyle::Bold, background: backgrounds()[5].clone(), ..Default::default() })
}

fn all(v: &StoriesView) -> Vec<&StoryView> {
    v.rows.iter().chain(v.hidden.iter()).flat_map(|r| r.stories.iter()).collect()
}

fn has(c: &Client, author: &Aci, sent_at: u64) -> bool {
    all(&c.stories()).iter().any(|s| &s.author == author && s.sent_at == sent_at)
}

fn mine(c: &Client, sent_at: u64) -> Option<StoryView> {
    c.stories().mine.into_iter().find(|s| s.sent_at == sent_at)
}

#[tokio::test]
async fn a_friends_story_shows_and_viewing_it_tells_our_devices_and_them() {
    let w = world().await;
    let at = w.ada.post_story(draft("2am build party 🦉"), &[MY_STORY.into()]).await.unwrap()[0];
    // Ada's My Story went to her connections, flagged as stories.
    let log = w.net.story_log();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].3.len(), 2, "to You and Bo");
    until("it reaches You", || has(&w.you, &w.ada.me(), at)).await;

    let v = w.you.stories();
    assert_eq!(v.unviewed, 1, "the tab's badge");
    let row = &v.rows[0];
    assert_eq!((row.name.as_str(), row.is_group, row.unviewed, row.start), ("Ada", false, true, 0));
    let s = &row.stories[0];
    assert_eq!((s.title.as_str(), s.time.as_str(), s.reply_hint.as_str()), ("Ada", "Now", "Reply to Ada"));
    assert!(s.can_reply && !s.viewed && s.views.is_none());
    assert_eq!(s.text.as_ref().map(|t| (t.font_px, t.bold, t.family.as_str())), Some((59., true, "sans")));

    // Opening it: viewed here, the sync to our devices, a receipt to Ada.
    let r = StoryRef { author: w.ada.me(), sent_at: at };
    w.you.view_story(&r);
    assert!(w.you.stories().rows[0].stories[0].viewed);
    assert_eq!(w.you.stories().unviewed, 0);
    until("the sync", || w.net.viewed_syncs().iter().any(|(by, v)| by == &w.you.me() && v.contains(&(w.ada.me(), at)))).await;
    until("Ada's views", || mine(&w.ada, at).and_then(|s| s.views).is_some_and(|v| v.count == 1)).await;
    let views = mine(&w.ada, at).unwrap().views.unwrap();
    assert_eq!((views.label.as_str(), views.by[0].name.as_str()), ("1 view", "You"));
    // Again is nothing new: no second receipt.
    w.you.view_story(&r);
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert_eq!(w.net.viewed_receipts().iter().filter(|(by, _, _)| by == &w.you.me()).count(), 1);
}

#[tokio::test]
async fn what_signal_would_not_show_is_dropped() {
    let w = world().await;
    let now = guild_core::now_ms();
    let stranger = w.net.account("Stranger");
    let outsider = w.net.account("Outsider");
    // Someone we've never talked with: their 1:1 story isn't shown.
    w.net.story(&stranger, &[w.you.me()], None, now, text("hi"));
    // Not a member of Friends: their story to it isn't shown.
    w.net.story(&outsider, &[], Some(w.g), now, text("hey"));
    // From a day ago.
    w.net.story(&w.ada_b, &[w.you.me()], None, now - LIFESPAN_MS - 1, text("old"));
    // From someone we blocked.
    w.you.set_blocked(&w.bo.me(), true).await.unwrap();
    w.net.story(&w.bo_b, &[w.you.me()], None, now + 1, text("blocked"));
    // And one that is shown, to know the others were handled first.
    w.net.story(&w.ada_b, &[w.you.me()], None, now + 2, text("shown"));
    until("Ada's", || has(&w.you, &w.ada.me(), now + 2)).await;
    assert_eq!(all(&w.you.stories()).len(), 1);
}

#[tokio::test]
async fn a_story_seen_on_our_phone_is_seen_here_and_stories_expire() {
    let w = world().await;
    let now = guild_core::now_ms();
    w.net.story(&w.ada_b, &[w.you.me()], None, now, text("one"));
    // Signal keeps it 24 hours from when it was sent.
    w.net.story(&w.ada_b, &[w.you.me()], None, now - LIFESPAN_MS + 300, text("nearly gone"));
    until("both", || all(&w.you.stories()).len() == 2).await;
    let row = &w.you.stories().rows[0];
    assert_eq!(row.start, 0, "the oldest unviewed first");
    assert_eq!(row.stories[0].expires_at, now + 300);

    w.net.viewed_sync(&w.you_b, &[(w.ada.me(), now)]);
    until("viewed from the phone", || all(&w.you.stories()).iter().any(|s| s.sent_at == now && s.viewed)).await;
    // No receipt from here: the phone sent its own.
    assert!(w.net.viewed_receipts().is_empty());

    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    w.you.expire_now();
    let left = w.you.stories();
    assert_eq!(all(&left).len(), 1);
    assert_eq!(left.rows[0].stories[0].sent_at, now);
}

#[tokio::test]
async fn replies_go_to_the_dm_or_the_group_and_link_back() {
    let w = world().await;
    let one = w.ada.post_story(draft("dm me"), &[MY_STORY.into()]).await.unwrap()[0];
    let grp = w.ada.post_story(draft("to the group"), &[w.g.to_base64()]).await.unwrap()[0];
    until("both reach You", || has(&w.you, &w.ada.me(), one) && has(&w.you, &w.ada.me(), grp)).await;
    let v = w.you.stories();
    let in_group = all(&v).into_iter().find(|s| s.sent_at == grp).unwrap().clone();
    assert_eq!((in_group.title.as_str(), in_group.reply_hint.as_str()), ("Ada to Friends", "Reply to Group"));

    // A 1:1 story's reply goes to Ada's chat, naming the story.
    let dm = dm_group(&w.ada.me()).unwrap();
    w.you.reply_to_story(&StoryRef { author: w.ada.me(), sent_at: one }, "count me in").await.unwrap();
    w.you.react_to_story(&StoryRef { author: w.ada.me(), sent_at: one }, "❤️").await.unwrap();
    let msgs = w.you.messages(&dm, 10, None);
    assert_eq!(msgs.len(), 2);
    let link = msgs[0].special.as_ref().and_then(|s| s.story.clone()).expect("a link to the story");
    assert_eq!((link.label.as_str(), link.what.as_str(), link.sent_at), ("Ada · Story", "dm me", one));
    assert_eq!(msgs[1].special.as_ref().map(|s| s.text.as_str()), Some("Reacted ❤️ to a story from Ada"));

    // Ada sees both in her chat with You, linked to her story, which
    // counts them.
    let theirs = dm_group(&w.you.me()).unwrap();
    until("Ada has them", || w.ada.messages(&theirs, 10, None).len() == 2).await;
    let at_ada = w.ada.messages(&theirs, 10, None);
    assert_eq!(at_ada[0].body, "count me in");
    assert_eq!(at_ada[0].special.as_ref().and_then(|s| s.story.as_ref()).map(|l| l.label.as_str()), Some("You · Story"));
    until("Ada's count", || mine(&w.ada, one).is_some_and(|s| s.replies == 2)).await;

    // A group story's reply goes to the group.
    w.you.reply_to_story(&StoryRef { author: w.ada.me(), sent_at: grp }, "same").await.unwrap();
    assert!(w.you.messages(&w.g, 10, None).iter().any(|m| m.body == "same" && m.special.as_ref().and_then(|s| s.story.as_ref()).is_some_and(|l| l.sent_at == grp)));
    until("Bo has it", || w.bo.messages(&w.g, 10, None).iter().any(|m| m.body == "same")).await;
}

#[tokio::test]
async fn no_replies_when_the_story_takes_none() {
    let w = world().await;
    let now = guild_core::now_ms();
    w.net.story(&w.ada_b, &[w.you.me()], None, now, StoryContent { allows_replies: false, ..text("quiet") });
    until("it comes", || has(&w.you, &w.ada.me(), now)).await;
    let r = StoryRef { author: w.ada.me(), sent_at: now };
    assert!(!all(&w.you.stories())[0].can_reply);
    assert!(w.you.reply_to_story(&r, "hi").await.is_err());
    assert!(w.you.react_to_story(&r, "👍").await.is_err());
    // A group story always takes them.
    w.net.story(&w.ada_b, &[], Some(w.g), now + 1, StoryContent { allows_replies: false, ..text("group") });
    until("the group's", || has(&w.you, &w.ada.me(), now + 1)).await;
    assert!(w.you.reply_to_story(&StoryRef { author: w.ada.me(), sent_at: now + 1 }, "hi").await.is_ok());
}

#[tokio::test]
async fn posting_to_my_story_and_a_group_and_counting_views() {
    let w = world().await;
    let dest = w.you.story_destinations();
    assert_eq!(dest.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["My Story", "Friends"]);
    let times = w.you.post_story(draft("hello"), &[MY_STORY.into(), w.g.to_base64()]).await.unwrap();
    assert_eq!(times.len(), 2, "one story each");
    let ours = w.you.stories().mine;
    assert_eq!(ours.iter().map(|s| s.audience.clone().unwrap()).collect::<Vec<_>>(), ["My Story", "Friends"]);
    assert_eq!(ours[0].views.as_ref().map(|v| v.label.as_str()), Some("No views yet"));
    until("Ada and Bo have both", || times.iter().all(|t| has(&w.ada, &w.you.me(), *t) && has(&w.bo, &w.you.me(), *t))).await;

    w.ada.view_story(&StoryRef { author: w.you.me(), sent_at: times[0] });
    w.bo.view_story(&StoryRef { author: w.you.me(), sent_at: times[1] });
    until("the views", || mine(&w.you, times[0]).unwrap().views.unwrap().count == 1 && mine(&w.you, times[1]).unwrap().views.unwrap().count == 1).await;

    // A photo story; a file that's not a photo or video is refused.
    let dir = std::env::temp_dir().join(format!("sg-stories-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    let photo = dir.join("roof.png");
    std::fs::write(&photo, guild_core::demo::stories::sky_picture(true)).unwrap();
    let doc = dir.join("notes.txt");
    std::fs::write(&doc, "notes").unwrap();
    let p = w.you.post_story(Draft::File { path: photo.to_string_lossy().into(), caption: "sunrise".into() }, &[MY_STORY.into()]).await.unwrap()[0];
    assert!(w.you.post_story(Draft::File { path: doc.to_string_lossy().into(), caption: String::new() }, &[MY_STORY.into()]).await.is_err());
    until("Ada has the photo", || has(&w.ada, &w.you.me(), p)).await;
    let s = all(&w.ada.stories()).into_iter().find(|s| s.sent_at == p).unwrap().clone();
    assert_eq!(s.what, "Photo");
    let StoryBody::File { attachment, caption, .. } = &s.body else { panic!("a file story") };
    assert_eq!((caption.as_str(), attachment.width, attachment.height), ("sunrise", 360, 640));
    assert!(w.ada.attachment(&attachment.id).await.is_ok());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn views_off_with_story_view_receipts_off() {
    let w = world().await;
    w.net.set_chat_organisation(&w.you_b, ChatOrganisation { story_view_receipts: Some(false), ..Default::default() });
    until("the setting", || !w.you.stories().view_receipts).await;
    let at = w.you.post_story(draft("quiet"), &[MY_STORY.into()]).await.unwrap()[0];
    until("Ada has it", || has(&w.ada, &w.you.me(), at)).await;
    w.ada.view_story(&StoryRef { author: w.you.me(), sent_at: at });
    until("Ada's receipt", || w.net.viewed_receipts().iter().any(|(by, _, _)| by == &w.ada.me())).await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let v = mine(&w.you, at).unwrap().views.unwrap();
    assert_eq!((v.count, v.label.as_str(), v.receipts_on), (0, "Views off", false));

    // And we send none.
    let back = w.ada.post_story(draft("hi"), &[MY_STORY.into()]).await.unwrap()[0];
    until("You has it", || has(&w.you, &w.ada.me(), back)).await;
    w.you.view_story(&StoryRef { author: w.ada.me(), sent_at: back });
    until("the sync", || w.net.viewed_syncs().iter().any(|(by, _)| by == &w.you.me())).await;
    assert!(!w.net.viewed_receipts().iter().any(|(by, _, _)| by == &w.you.me()));
}

#[tokio::test]
async fn delete_for_everyone_takes_it_from_everyone() {
    let w = world().await;
    let phone = w.net.link_device(&w.you_b);
    let times = w.you.post_story(draft("oops"), &[MY_STORY.into(), w.g.to_base64()]).await.unwrap();
    until("Ada has both", || times.iter().all(|t| has(&w.ada, &w.you.me(), *t))).await;
    w.you.delete_story(times[0]).await.unwrap();
    w.you.delete_story(times[1]).await.unwrap();
    assert!(w.you.stories().mine.is_empty());
    until("gone at Ada's", || !times.iter().any(|t| has(&w.ada, &w.you.me(), *t))).await;
    until("gone at Bo's", || !times.iter().any(|t| has(&w.bo, &w.you.me(), *t))).await;
    let deletes = w.net.story_deletes();
    assert_eq!(deletes.len(), 2);
    assert_eq!(deletes[0].2.len(), 2, "each of My Story's people");
    // Our phone heard: the transcripts, then a recipient update with no
    // one left for the list story, and the group's delete.
    let heard = phone.drain();
    assert_eq!(heard.iter().filter(|e| matches!(e, BackendEvent::StorySent { .. })).count(), 2);
    assert!(heard.iter().any(|e| matches!(e, BackendEvent::StoryRecipients { sent_at, recipients } if *sent_at == times[0] && recipients.iter().all(|r| r.lists.is_empty()))));
    assert!(heard.iter().any(|e| matches!(e, BackendEvent::Delete { target_sent_at, .. } if *target_sent_at == times[1])));
    assert!(w.you.delete_story(times[0]).await.is_err(), "no longer ours to delete");
}

/// A story's photo goes from the disk with it: taken back, or a day old.
#[tokio::test]
async fn a_storys_photo_goes_with_it() {
    let dir = std::env::temp_dir().join(format!("sg-story-files-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    let w = world_in(Some(dir.join("data"))).await;
    let mut ids = vec![];
    for name in ["one.png", "two.png"] {
        let p = dir.join(name);
        image::RgbImage::new(8, 8).save(&p).unwrap();
        let at = w.ada.post_story(Draft::File { path: p.to_string_lossy().into(), caption: String::new() }, &[MY_STORY.into()]).await.unwrap()[0];
        until("it reaches You", || has(&w.you, &w.ada.me(), at)).await;
        let v = w.you.stories();
        let StoryBody::File { attachment, .. } = &all(&v).into_iter().find(|s| s.sent_at == at).unwrap().body else { panic!("a photo") };
        w.you.attachment(&attachment.id).await.unwrap();
        assert!(w.you.is_here(&attachment.id));
        ids.push((at, attachment.id.clone()));
    }
    w.ada.delete_story(ids[0].0).await.unwrap();
    until("the one she took back is gone", || !w.you.is_here(&ids[0].1)).await;
    assert!(w.you.is_here(&ids[1].1), "the other stays");
    w.you.set_stories_on(false);
    until("and with stories off, all of them", || !w.you.is_here(&ids[1].1)).await;
    w.you.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn ours_from_our_phone_show_with_their_views() {
    let w = world().await;
    let now = guild_core::now_ms();
    w.net.story(&w.you_b, &[w.ada.me(), w.bo.me()], None, now, text("from the phone"));
    until("ours here", || mine(&w.you, now).is_some()).await;
    until("Ada has it", || has(&w.ada, &w.you.me(), now)).await;
    w.ada.view_story(&StoryRef { author: w.you.me(), sent_at: now });
    until("Ada's view", || mine(&w.you, now).unwrap().views.unwrap().count == 1).await;
    // Our phone then deletes it: a recipient update with no one left.
    w.net.story_recipients(&w.you_b, now, vec![]);
    until("gone here", || mine(&w.you, now).is_none()).await;
}

#[tokio::test]
async fn turning_stories_off_hides_them_and_sends_nothing() {
    let w = world().await;
    let at = w.ada.post_story(draft("one"), &[MY_STORY.into()]).await.unwrap()[0];
    let ours = w.you.post_story(draft("mine"), &[MY_STORY.into()]).await.unwrap()[0];
    until("You has Ada's", || has(&w.you, &w.ada.me(), at)).await;
    until("Ada has ours", || has(&w.ada, &w.you.me(), ours)).await;
    w.you.set_stories_on(false);
    let v = w.you.stories();
    assert!(!v.on && v.rows.is_empty() && v.mine.is_empty());
    // Ours are deleted for everyone, as Signal's apps do.
    until("ours gone at Ada's", || !has(&w.ada, &w.you.me(), ours)).await;
    // Nothing is taken or sent now.
    let later = w.ada.post_story(draft("two"), &[MY_STORY.into()]).await.unwrap()[0];
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    w.you.view_story(&StoryRef { author: w.ada.me(), sent_at: later });
    assert!(w.you.post_story(draft("no"), &[MY_STORY.into()]).await.is_err());
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(!w.net.viewed_syncs().iter().any(|(by, _)| by == &w.you.me()));
    // On again: new ones come.
    w.you.set_stories_on(true);
    assert!(w.you.stories().on);
    let third = w.ada.post_story(draft("three"), &[MY_STORY.into()]).await.unwrap()[0];
    until("the new one", || has(&w.you, &w.ada.me(), third)).await;
    assert!(!has(&w.you, &w.ada.me(), later));
}

#[tokio::test]
async fn hiding_someones_stories_moves_them_aside() {
    let w = world().await;
    let at = w.ada.post_story(draft("one"), &[MY_STORY.into()]).await.unwrap()[0];
    until("it comes", || has(&w.you, &w.ada.me(), at)).await;
    let ada_chat = dm_group(&w.ada.me()).unwrap();
    w.you.hide_stories(&ada_chat, true);
    let v = w.you.stories();
    assert!(v.rows.is_empty());
    assert_eq!((v.hidden.len(), v.unviewed), (1, 0), "hidden ones don't count");
    // Signal's own setting comes from the phone; ours here wins.
    w.net.set_chat_organisation(&w.you_b, ChatOrganisation { hidden_stories: vec![ada_chat], ..Default::default() });
    w.you.hide_stories(&ada_chat, false);
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert_eq!(w.you.stories().rows.len(), 1);
}

#[tokio::test]
async fn stories_survive_a_restart() {
    let dir = std::env::temp_dir().join(format!("sg-stories-store-{}", uuid::Uuid::new_v4().simple()));
    let net = MockNetwork::new();
    let (you_b, ada_b) = (net.account("You"), net.account("Ada"));
    net.set_number(&ada_b, "+15550100101");
    let opts = || ClientOptions { data_dir: Some(dir.clone()), ..Default::default() };
    let you = Client::start(Arc::new(you_b.clone()), opts()).await;
    let now = guild_core::now_ms();
    net.story(&ada_b, &[you.me()], None, now, text("kept"));
    until("it comes", || has(&you, &ada_b.me(), now)).await;
    you.view_story(&StoryRef { author: ada_b.me(), sent_at: now });
    you.hide_stories(&dm_group(&ada_b.me()).unwrap(), true);
    you.shutdown();
    let again = Client::start(Arc::new(you_b.clone()), opts()).await;
    let v = again.stories();
    assert_eq!(v.hidden.len(), 1);
    assert!(v.hidden[0].stories[0].viewed);
    again.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The phone's path: a client on a data folder (messages in the store, the
/// rest in the state file), killed by Android with no shutdown, then
/// started cold. Every kind of story comes back as it was (viewed, hidden,
/// ours with their views), and each keeps its day from when it was sent,
/// not from when it reached us.
#[test]
fn stories_survive_the_app_being_killed_and_last_a_day_from_sending() {
    use guild_core::rich::{BodyRange, RangeKind};
    let dir = std::env::temp_dir().join(format!("sg-stories-kill-{}", uuid::Uuid::new_v4().simple()));
    let net = MockNetwork::new();
    let (you_b, ada_b, bo_b) = (net.account("You"), net.account("Ada"), net.account("Bo"));
    for (b, n) in [(&ada_b, "+15550100101"), (&bo_b, "+15550100102")] {
        net.set_number(b, n);
    }
    // Saves come every `save_interval` (the phone's is 1.5 s; shorter here
    // only to keep the test quick).
    let save = std::time::Duration::from_millis(300);
    let opts = || ClientOptions { data_dir: Some(dir.clone()), save_interval: save, ..Default::default() };
    let rt = || tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let first = rt();
    let g = first.block_on(you_b.create_group("Friends", "", &[ada_b.me(), bo_b.me()])).unwrap().id;
    let now = guild_core::now_ms();
    let hour = 60 * 60 * 1000;
    let gradient = StoryContent {
        body: StoryBody::Text(TextStory {
            text: "from yesterday evening".into(),
            style: TextStyle::Serif,
            color: Some(0xFF00_0000),
            text_background: Some(0xFFFF_FFFF),
            background: backgrounds()[6].clone(),
            preview: Some(LinkPreview { url: "https://example.org/".into(), title: "Example".into(), ..Default::default() }),
        }),
        allows_replies: true,
    };
    let photo = StoryContent {
        body: StoryBody::File {
            attachment: Attachment { id: "photo-1".into(), content_type: "image/jpeg".into(), size: 1234, width: 720, height: 1280, ..Default::default() },
            caption: "roof at dawn".into(),
            ranges: vec![BodyRange { start: 0, length: 4, kind: RangeKind::Bold }],
        },
        allows_replies: false,
    };
    let video = StoryContent {
        body: StoryBody::File { attachment: Attachment { id: "video-1".into(), content_type: "video/mp4".into(), ..Default::default() }, caption: String::new(), ranges: vec![] },
        allows_replies: true,
    };
    // (author, sent_at): Ada's from 23 h ago, reaching us only now (the
    // phone was off); Ada's photo; Bo's video to Friends; Bo's own, viewed
    // on our phone; ours from our phone; and one with seconds left.
    let late = (ada_b.me(), now - 23 * hour);
    let pic = (ada_b.me(), now - hour);
    let grp = (bo_b.me(), now - 2 * hour);
    let seen = (bo_b.me(), now - 3 * hour);
    let ours = now - 4 * hour;
    let ending = (ada_b.me(), now - LIFESPAN_MS + 5000);
    let dm_msg = first.block_on(async {
        let you = Client::start(Arc::new(you_b.clone()), opts()).await;
        net.story(&ada_b, &[you.me()], None, late.1, gradient.clone());
        net.story(&ada_b, &[you.me()], None, pic.1, photo.clone());
        net.story(&bo_b, &[], Some(g), grp.1, video.clone());
        net.story(&bo_b, &[you.me()], None, seen.1, text("viewed on the phone"));
        net.story(&you_b, &[ada_b.me(), bo_b.me()], None, ours, text("ours"));
        net.story(&ada_b, &[you.me()], None, ending.1, text("nearly a day old"));
        until("all six", || all(&you.stories()).len() == 5 && you.stories().mine.len() == 1).await;
        net.viewed_sync(&you_b, &[seen.clone()]);
        until("viewed on the phone", || all(&you.stories()).iter().any(|s| s.sent_at == seen.1 && s.viewed)).await;
        you.hide_stories(&dm_group(&bo_b.me()).unwrap(), true);
        // A plain message too: it lives in the store, not the state file,
        // so it coming back shows the store opened again after the kill.
        let dm = dm_group(&ada_b.me()).unwrap();
        let sent = you.send_text(&dm, "see you there", None).await.unwrap();
        let v = you.stories();
        let late_v = all(&v).into_iter().find(|s| s.sent_at == late.1).unwrap().clone();
        assert_eq!(late_v.expires_at, late.1 + LIFESPAN_MS, "a day from sending, not from reaching us");
        // Past one save, then Android kills the process: no shutdown, no
        // last flush; only what the save loop wrote is left.
        tokio::time::sleep(3 * save).await;
        drop(you);
        sent
    });
    first.shutdown_timeout(std::time::Duration::from_secs(5));

    let second = rt();
    second.block_on(async {
        let you = Client::start(Arc::new(you_b.clone()), opts()).await;
        let dm = dm_group(&ada_b.me()).unwrap();
        assert!(you.messages(&dm, 10, None).iter().any(|m| m.sent_at == dm_msg), "the store opened again");
        let v = you.stories();
        assert!(v.on);
        let got = |r: &(Aci, u64)| all(&v).into_iter().find(|s| s.author == r.0 && s.sent_at == r.1).cloned();
        let l = got(&late).expect("Ada's late one");
        assert_eq!((l.body, l.expires_at, l.viewed), (gradient.body.clone(), late.1 + LIFESPAN_MS, false));
        let p = got(&pic).expect("Ada's photo");
        assert_eq!((p.body, p.what.as_str(), p.allows_replies), (photo.body.clone(), "Photo", false));
        let gv = got(&grp).expect("Bo's to Friends");
        assert_eq!((gv.body, gv.group, gv.video), (video.body.clone(), Some(g), true));
        let s = got(&seen).expect("Bo's, viewed");
        assert!(s.viewed);
        assert_eq!(v.hidden.iter().map(|r| r.chat).collect::<Vec<_>>(), [dm_group(&bo_b.me()).unwrap()], "Bo's still hidden");
        assert_eq!(v.mine.iter().map(|s| s.sent_at).collect::<Vec<_>>(), [ours]);
        assert_eq!(v.mine[0].audience.as_deref(), Some("My Story"));
        // Ada's row: oldest first, starting at the first unviewed.
        let ada_row = v.rows.iter().find(|r| r.aci.as_ref() == Some(&ada_b.me())).unwrap();
        assert_eq!(ada_row.stories.iter().map(|s| s.sent_at).collect::<Vec<_>>(), [ending.1, late.1, pic.1]);

        // The nearly-a-day-old one goes when its 24 hours are up, by the
        // save loop's sweep, and stays gone after another kill; the rest stay.
        until("its day is up", || got_now(&you, &ending).is_none()).await;
        assert!(got_now(&you, &late).is_some() && got_now(&you, &pic).is_some());
        tokio::time::sleep(3 * save).await;
        drop(you);
    });
    second.shutdown_timeout(std::time::Duration::from_secs(5));

    let third = rt();
    third.block_on(async {
        let you = Client::start(Arc::new(you_b.clone()), opts()).await;
        assert!(got_now(&you, &ending).is_none());
        assert_eq!(all(&you.stories()).len(), 4);
        you.shutdown();
    });
    drop(third);
    let _ = std::fs::remove_dir_all(&dir);
}

fn got_now(c: &Client, r: &(Aci, u64)) -> Option<StoryView> {
    all(&c.stories()).into_iter().find(|s| s.author == r.0 && s.sent_at == r.1).cloned()
}

/// What a linked device hears later about the people and groups a story
/// came from: a new storage reading (here without them as accepted, and no
/// "Turn off stories"), a contact refresh without their number, the groups
/// and contacts read again, someone else's delete naming the same time,
/// the expiry sweep. A story is checked once, when it comes; none of these
/// takes it away.
#[tokio::test]
async fn later_readings_of_people_and_settings_keep_a_story() {
    let w = world().await;
    let cy = w.net.account("Cy");
    let cy_chat = dm_group(&cy.me()).unwrap();
    // Cy is a connection only through Signal's storage (shared profile).
    w.net.set_chat_organisation(&w.you_b, ChatOrganisation { accepted: vec![cy_chat], ..Default::default() });
    w.you.refresh_chat_organisation().await.unwrap();
    let now = guild_core::now_ms();
    w.net.story(&cy, &[w.you.me()], None, now, text("from Cy"));
    w.net.story(&w.bo_b, &[], Some(w.g), now, text("from Bo to Friends"));
    until("both", || has(&w.you, &cy.me(), now) && has(&w.you, &w.bo.me(), now)).await;

    w.net.set_chat_organisation(&w.you_b, ChatOrganisation { read_receipts: Some(true), ..Default::default() });
    w.you.refresh_chat_organisation().await.unwrap();
    assert!(w.you.chat_organisation().accepted.is_empty());
    w.you.apply(BackendEvent::Contact { contact: Contact { aci: cy.me(), name: "Cy".into(), number: None } }).await;
    w.you.refresh().await;
    w.bo.send_text(&w.g, "unrelated", None).await.unwrap();
    w.you.apply(BackendEvent::Delete { group: w.g, author: w.ada.me(), target_sent_at: now }).await;
    w.you.expire_now();
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;

    let v = w.you.stories();
    assert!(v.on, "no account record saying off is not off");
    assert!(has(&w.you, &cy.me(), now) && has(&w.you, &w.bo.me(), now));
    assert!(v.hidden.is_empty());
}
