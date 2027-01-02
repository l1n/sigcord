//! Discord's embeds as links' cards on sigcord, and the videos in them
//! (docs/design/bridges.md, Embeds): what members see, and what goes to
//! signal-cli. The posts are invented.

use super::files::{photo, written};
use super::refused::on_cli;
use super::support::WAIT;
use super::*;
use guild_core::card_video::MAX_BYTES;
use guild_core::demo::clips::BLINK;
use guild_core::views::MessageView;

const LINK: &str = "https://fixupx.com/owl_county_parks/status/1000000000000000021";
/// What that post's site says of it, and its video.
const ASKED: &str = "https://api.fxtwitter.com/owl_county_parks/status/1000000000000000021";
const SAID: &[u8] = include_bytes!("../../../../guild-core-signal/src/card_video/fx.json");
const VIDEO: &str = "https://video.twimg.com/amplify_video/21/vid/avc1/1280x720/good.mp4";

struct World {
    net: MockNetwork,
    s: Side,
    ada: Client,
    general: GroupId,
    dir: PathBuf,
}

async fn world() -> World {
    let (dir, net) = (tmp(), MockNetwork::new());
    let s = start(net.account("Bridge").without_cards(), &dir).await;
    let r = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})).await;
    let (sid, general) = (ServerId(r["server"].as_str().unwrap().into()), group_of(&r, "20"));
    let ada = Client::start(Arc::new(net.account("Ada")), opts()).await;
    s.bridge.client.invite(&sid, &ada.me(), true).await.unwrap();
    until("Ada has the channel", || ada.manifest(&sid).is_some() && net.group(&general).is_some_and(|g| g.members.contains(&ada.me()))).await;
    World { net, s, ada, general, dir }
}

impl World {
    fn video(&self) -> String {
        written(&self.dir, "owl.mp4", BLINK)
    }

    /// What Ada has of it, but for what's copied.
    fn rows(&self) -> Vec<MessageView> {
        self.ada.messages(&self.general, 50, None).into_iter().filter(|m| !m.imported).collect()
    }

    fn row(&self, at: u64) -> Option<MessageView> {
        self.rows().into_iter().find(|m| m.sent_at == at)
    }

    async fn end(self) {
        self.s.stop().await;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn card(url: &str) -> Value {
    json!({"url": url, "title": "Owl County Parks (@owl_county_parks)", "description": "The barn owl box, last night."})
}

fn post(id: u64, text: &str, card: Value) -> Value {
    json!({"channel": 20, "id": id, "author": {"name": "Fletcher"}, "content": text, "card": card})
}

/// An embed is the post's card, whether Discord has it at once or later,
/// with its video in it. Nothing says "edited" for that. What's taken away
/// on Discord goes here too, and leaves no line of its own.
#[tokio::test]
async fn an_embed_is_a_card_with_its_video() {
    let w = world().await;
    let mut first = card(LINK);
    // Under no name that says what it is, as Fletcher gives it.
    first["picture"] = json!(written(&w.dir, "fl-0a1b2c", &photo()));
    let at = w.s.call("post", post(100, &format!("look: {LINK}"), first)).await["sent_at"].as_u64().unwrap();
    until("Ada sees the card", || w.row(at).is_some_and(|m| m.previews.len() == 1)).await;
    let p = w.row(at).unwrap().previews.remove(0);
    assert_eq!((p.url.as_str(), p.title.as_str(), p.description.as_str()), (LINK, "Owl County Parks (@owl_county_parks)", "The barn owl box, last night."));
    assert_eq!(p.image.map(|i| i.width), Some(64));

    let video = |id: u64, url: &str, gif: bool| json!({"id": id, "url": url, "path": w.video(), "gif": gif});
    assert_eq!(w.s.call("card_video", video(100, LINK, false)).await["sent_at"], at + 1);
    until("with its video", || w.row(at).is_some_and(|m| m.card_video.is_some())).await;
    let v = w.row(at).unwrap().card_video.unwrap();
    assert_eq!((v.attachments.len(), v.attachments[0].gif, w.rows().len()), (1, false, 1));
    assert!(w.ada.attachment(&v.attachments[0].id).await.unwrap().len() > 1000);
    assert!(w.s.call("card_video", video(100, LINK, false)).await["skipped"].is_string(), "once is enough");

    // Later, and one that loops.
    let gif = "https://tenor.com/view/owl-21";
    let late = w.s.call("post", post(101, gif, Value::Null)).await["sent_at"].as_u64().unwrap();
    until("the words are there", || w.row(late).is_some()).await;
    assert!(w.s.call("card_video", video(101, gif, true)).await["skipped"].is_string(), "no card yet");
    let edit = |text: &str, card: Value| json!({"id": 101, "author": {"name": "Fletcher"}, "content": text, "card": card});
    w.s.call("edit", edit(gif, card(gif))).await;
    w.s.call("card_video", video(101, gif, true)).await;
    until("it has all of it", || w.row(late).is_some_and(|m| m.card_video.is_some_and(|v| v.attachments[0].gif))).await;
    assert!(!w.row(late).unwrap().edited, "nobody changed a word");
    // Words change, and the card stays; then it's dropped.
    w.s.call("edit", edit(&format!("aw {gif}"), card(gif))).await;
    until("edited", || w.row(late).is_some_and(|m| m.edited && m.card_video.is_some())).await;
    w.s.call("edit", edit(&format!("aw {gif}"), Value::Null)).await;
    until("the card is gone", || w.row(late).is_some_and(|m| m.previews.is_empty() && m.card_video.is_none())).await;
    assert_eq!(w.rows().len(), 2, "and its video");

    // A copied post takes none: its embed is words there.
    let old = json!({"channel": 20, "items": [{"id": 50, "author": {"name": "Dee"}, "content": LINK, "at": 1_600_000_000_000u64}], "done": true});
    assert_eq!(w.s.call("history", old).await["added"], 1);
    w.s.call("edit", json!({"id": 50, "author": {"name": "Dee"}, "content": format!("aw {LINK}"), "in_words": format!("aw {LINK}\n> owls"), "card": card(LINK)})).await;
    let copied = w.s.bridge.client.messages(&w.general, 50, None).into_iter().find(|m| m.body.starts_with("aw https")).unwrap();
    // (The quote is drawn as one.)
    assert_eq!((copied.body, copied.previews.len()), (format!("aw {LINK}\nowls"), 0));

    w.s.call("delete", json!({"id": 100})).await;
    until("the post is gone", || w.row(at).is_some_and(|m| m.deleted)).await;
    assert_eq!(w.rows().len(), 2, "one line for both");
    assert!(w.s.call("card_video", video(100, LINK, false)).await["skipped"].is_string());
    w.end().await;
}

/// What no app would show, or what isn't a video, doesn't go; the words do.
#[tokio::test]
async fn only_what_can_be_shown_goes() {
    let w = world().await;
    let bad = [("another link", card("https://example.org/other")), ("no title", json!({"url": LINK, "title": " "})), ("http", card("http://example.org/a"))];
    for (i, (why, card)) in bad.into_iter().enumerate() {
        let id = 200 + i as u64;
        let at = w.s.call("post", post(id, &format!("{LINK} http://example.org/a"), card)).await["sent_at"].as_u64().unwrap();
        until("the words", || w.row(at).is_some()).await;
        assert!(w.row(at).unwrap().previews.is_empty(), "{why}");
    }
    // With a file there's no card: Signal's Android app would hide the file.
    let mut with_file = post(210, LINK, card(LINK));
    with_file["files"] = json!([{"path": written(&w.dir, "owl.png", &photo())}]);
    let at = w.s.call("post", with_file).await["sent_at"].as_u64().unwrap();
    until("the photo", || w.row(at).is_some_and(|m| m.attachments.len() == 1)).await;
    assert!(w.row(at).unwrap().previews.is_empty());

    let mut broken = card(LINK);
    broken["picture"] = json!(written(&w.dir, "still.png", b"no picture"));
    let at = w.s.call("post", post(211, LINK, broken)).await["sent_at"].as_u64().unwrap();
    until("the card without it", || w.row(at).is_some_and(|m| m.previews.first().is_some_and(|p| p.image.is_none()))).await;
    for bytes in [b"<html>gone</html>".to_vec(), [BLINK, &vec![0; MAX_BYTES][..]].concat()] {
        let r = w.s.call("card_video", json!({"id": 211, "url": LINK, "path": written(&w.dir, "owl.mp4", &bytes)})).await;
        assert!(r["skipped"].is_string(), "{r}");
    }
    assert!(w.row(at).unwrap().card_video.is_none());
    w.end().await;
}

/// A member's card and its video: Discord has the link, and shows the
/// video from that. Another video of hers goes as it did.
#[tokio::test]
async fn a_members_card_video_isnt_sent_to_discord() {
    let w = world().await;
    w.net.set_http(ASKED, SAID.to_vec());
    w.net.set_http(VIDEO, BLINK.to_vec());
    let at = w.ada.start_text(&w.general, &format!("look: {LINK}"), None).await.unwrap();
    until("her card has its video", || w.row(at).is_some_and(|m| m.card_video.is_some_and(|v| v.sending.is_none()))).await;
    let own = w.ada.start_attachment(&w.general, &w.video(), "").await.unwrap();
    until("her own has gone", || w.s.bridge.store.discord_of(&w.general, own, Some(&w.ada.me())).unwrap().is_some()).await;
    let said: Vec<(Value, usize)> = w.s.said("message").into_iter().map(|m| (m["content"].clone(), m["files"].as_array().unwrap().len())).collect();
    assert_eq!(said, [(json!(format!("look: {LINK}")), 0), (json!(""), 1)]);
    w.end().await;
}

/// With no room on Signal's servers, words and card go at once without the
/// picture, and the video when there is. A post deleted while its video
/// waits takes it along.
#[tokio::test]
async fn words_go_at_once_and_the_video_when_it_can() {
    let t = on_cli().await;
    let all = async || t.cli.call("fakeSent", Value::Null, WAIT).await.unwrap().as_array().unwrap().iter().filter(|m| m["card"].is_object() || m["files"].is_array()).cloned().collect::<Vec<_>>();
    let mut with_picture = card(LINK);
    with_picture["picture"] = json!(written(&t.dir, "still.png", &photo()));
    t.room(0, 5.0).await;
    let start = Instant::now();
    let at = t.s.call("post", post(300, LINK, with_picture)).await["sent_at"].as_u64().unwrap();
    assert!(start.elapsed() < Duration::from_secs(4), "the words wait for nothing");
    let video = |id: u64| json!({"id": id, "url": LINK, "path": written(&t.dir, "owl.mp4", BLINK)});
    assert_eq!(t.s.call("card_video", video(300)).await["sent_at"], at + 1);
    let sent = all().await;
    assert_eq!((sent[0]["card"]["url"].as_str(), &sent[0]["card"]["image"]), (Some(LINK), &Value::Null));
    assert_eq!((sent[1]["at"].as_u64(), sent[1]["quote"].as_u64()), (Some(at + 1), Some(at)));
    let name = sent[1]["names"][0].as_str().unwrap();
    assert!(name.starts_with("x-owl_county_parks-") && name.ends_with(".mp4"), "{name}");

    let at = t.s.call("post", post(301, LINK, card(LINK))).await["sent_at"].as_u64().unwrap();
    t.room(0, 2.0).await;
    let (video, ()) = tokio::join!(t.s.call("card_video", video(301)), async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        t.s.call("delete", json!({"id": 301})).await;
    });
    assert!(video["skipped"].is_string(), "{video}");
    let deleted = t.cli.call("fakeDeleted", Value::Null, WAIT).await.unwrap();
    assert_eq!(deleted, json!([at, at + 1]));
    t.end().await;
}
