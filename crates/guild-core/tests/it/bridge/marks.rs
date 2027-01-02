//! Discord's mark on what a bridge brings (`guild_core::name_tag`): who
//! gets it, and which channels, by the bridge's own list or, of a bridge
//! that doesn't say, by what it carried here; and what an app from before
//! `Bridge::channels` makes of a change with it in.

use super::*;
use crate::mod_reason_compat::{control_events, old};
use guild_core::control::{self, ControlEvent};
use guild_core::delta;
use guild_core::manifest::*;
use guild_core::name_tag::Mark;
use guild_core::views::ChannelView;

fn channel(c: &Client, sid: &ServerId, g: &GroupId) -> ChannelView {
    c.channels(sid.as_str()).categories.into_iter().flat_map(|c| c.channels).find(|c| c.group == g.to_base64()).expect("a channel we see")
}

fn mark(c: &Client, sid: &ServerId, g: &GroupId) -> Option<Mark> {
    channel(c, sid, g).bridged.map(|t| t.mark)
}

fn id_of(c: &Client, sid: &ServerId, g: &GroupId) -> ChannelId {
    c.manifest(sid).unwrap().channel_by_group(g).unwrap().id.clone()
}

/// Dee is from Discord, on her post and where it's quoted; Ada has nothing.
#[tokio::test]
async fn people_from_discord_have_its_mark() {
    let w = world().await;
    let at = w.bot.bridge_post(&w.general, "Dee", "hello", vec![], None).await.unwrap();
    let find = |at: u64| w.ada.messages(&w.general, 10, None).into_iter().find(|m| m.sent_at == at);
    until("Ada has Dee's post", || find(at).is_some()).await;
    let dee = find(at).unwrap();
    let tag = dee.tag.clone().unwrap();
    assert_eq!((tag.mark, tag.tip.as_deref(), dee.spoken.who.as_str()), (Mark::Discord, Some("From Discord"), "Dee, from Discord"));
    let mine = w.ada.send_text(&w.general, "hi", Some(&MessageRef { group: w.general, author: w.bot.me(), sent_at: at })).await.unwrap();
    let mine = find(mine).unwrap();
    assert_eq!((mine.tag, mine.quote.unwrap().tag), (None, Some(tag)));
}

/// A bridge that doesn't say: a channel has the mark from the first post it
/// carried there, live or copied, and after a restart. Anyone else's header
/// gives none.
#[tokio::test]
async fn a_silent_bridge_is_guessed_at() {
    let w = world().await;
    assert_eq!(w.bot.manifest(&w.sid).unwrap().bridges[0].channels, None);
    assert_eq!((mark(&w.ada, &w.sid, &w.general), mark(&w.bot, &w.sid, &w.staff)), (None, None));
    let fake = w.ada.send_text(&w.general, "🪝 Dee\nnot really", None).await.unwrap();
    until("the bot has it", || w.bot.messages(&w.general, 20, None).iter().any(|m| m.sent_at == fake)).await;
    assert_eq!((mark(&w.ada, &w.sid, &w.general), mark(&w.bot, &w.sid, &w.general)), (None, None));

    let mut told = w.ada.subscribe();
    w.bot.bridge_post(&w.general, "Dee", "hello", vec![], None).await.unwrap();
    until("Ada's #general has the mark", || mark(&w.ada, &w.sid, &w.general) == Some(Mark::Discord)).await;
    assert!(channel(&w.ada, &w.sid, &w.general).spoken.contains("bridged with Discord"));
    let mut lists = 0;
    while let Ok(c) = told.try_recv() {
        lists += usize::from(matches!(c, guild_core::Change::Channels { server } if server == w.sid.0));
    }
    assert!(lists > 0, "the list is drawn again");

    // A copied past counts too, in a channel nobody has posted in since.
    assert_eq!(mark(&w.bot, &w.sid, &w.staff), None);
    w.bot.bridge_import(&w.staff, vec![item(1_700_000_000_000, "Eve", "long ago")]).unwrap();
    assert_eq!(mark(&w.bot, &w.sid, &w.staff), Some(Mark::Discord));
}

/// What was carried before this app kept count: found as the chat is
/// opened, from the disk.
#[tokio::test]
async fn a_chat_from_before_is_marked_once_it_is_opened() {
    let dir = std::env::temp_dir().join(format!("sg-marks-{}", uuid::Uuid::new_v4().simple()));
    let w = world().await;
    let zed_b = w.net.account("Zed");
    let o = || ClientOptions { data_dir: Some(dir.clone()), save_interval: Duration::from_millis(50), ..opts() };
    let zed = Client::start(Arc::new(zed_b.clone()), o()).await;
    w.bot.invite(&w.sid, &zed.me(), true).await.unwrap();
    until("Zed is in #general", || zed.manifest(&w.sid).is_some() && w.net.group(&w.general).is_some_and(|g| g.members.contains(&zed.me()))).await;
    w.bot.bridge_post(&w.general, "Dee", "hello", vec![], None).await.unwrap();
    until("Zed has it", || mark(&zed, &w.sid, &w.general).is_some()).await;
    zed.save_now();
    zed.shutdown();
    drop(zed);
    tokio::time::sleep(Duration::from_millis(200)).await;
    forget_carried(&dir);

    let zed = Client::start(Arc::new(w.net.link_device(&zed_b)), o()).await;
    until("Zed is back", || zed.manifest(&w.sid).is_some()).await;
    assert_eq!(mark(&zed, &w.sid, &w.general), None, "no chat is read for it at the start");
    assert_eq!(zed.messages(&w.general, 20, None).iter().filter(|m| m.tag.is_some()).count(), 1);
    assert_eq!(mark(&zed, &w.sid, &w.general), Some(Mark::Discord));
    zed.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The save as an app from before the guess left it.
fn forget_carried(dir: &std::path::Path) {
    let packed = dir.join("guild-state.json.z");
    let mut s: serde_json::Value = serde_json::from_reader(flate2::read::DeflateDecoder::new(std::fs::File::open(&packed).unwrap())).unwrap();
    assert!(s["bridge"].as_object_mut().unwrap().remove("carried").is_some(), "kept over a restart");
    std::fs::remove_file(packed).unwrap();
    std::fs::write(dir.join("guild-state.json"), s.to_string()).unwrap();
}

/// The bridge's list is what counts once it has one: an edit when it
/// changes and none when it doesn't, nothing guessed any more, and an empty
/// one means no channel, not that it doesn't say.
#[tokio::test]
async fn a_bridges_list_is_taken_over_the_guess() {
    let w = world().await;
    w.bot.bridge_post(&w.general, "Dee", "hello", vec![], None).await.unwrap();
    until("guessed", || mark(&w.ada, &w.sid, &w.general).is_some()).await;
    let (general, staff) = (id_of(&w.bot, &w.sid, &w.general), id_of(&w.bot, &w.sid, &w.staff));
    let version = || w.bot.manifest(&w.sid).unwrap().version;
    let say = async |l: &[&ChannelId]| w.bot.bridge_channels(&w.sid, l.iter().map(|c| (*c).clone()).collect()).await;

    let v = version();
    assert!(say(&[&staff]).await.unwrap());
    assert_eq!(version(), v + 1, "one edit");
    assert_eq!((mark(&w.bot, &w.sid, &w.staff), mark(&w.bot, &w.sid, &w.general)), (Some(Mark::Discord), None));
    until("Ada's guess is dropped", || mark(&w.ada, &w.sid, &w.general).is_none()).await;
    let gone = ChannelId("gone".into());
    assert!(!say(&[&staff, &gone]).await.unwrap(), "the same, but for one the server hasn't got");
    assert_eq!(version(), v + 1, "no edit when nothing changed");

    assert!(say(&[&general, &staff]).await.unwrap());
    until("Ada has the mark back", || mark(&w.ada, &w.sid, &w.general) == Some(Mark::Discord)).await;
    assert!(say(&[]).await.unwrap());
    until("and none once nothing is bridged", || mark(&w.ada, &w.sid, &w.general).is_none()).await;
    assert_eq!(w.ada.manifest(&w.sid).unwrap().bridges[0].channels, Some(Default::default()));

    assert!(w.ada.bridge_channels(&w.sid, [general].into()).await.is_err(), "Ada has no bridge");
}

/// Anywhere that isn't Discord has a link, and its own name.
#[tokio::test]
async fn another_service_has_a_link() {
    let w = world().await;
    w.bot.edit(&w.sid, |m| {
        m.bridges[0].name = "Matrix".into();
        Ok(())
    })
    .await
    .unwrap();
    let at = w.bot.bridge_post(&w.general, "Dee", "hello", vec![], None).await.unwrap();
    let dee = w.bot.messages(&w.general, 10, None).into_iter().find(|m| m.sent_at == at).unwrap().tag.unwrap();
    assert_eq!((dee.mark, dee.tip.as_deref(), dee.ink), (Mark::Link, Some("From Matrix"), None));
    assert_eq!(channel(&w.bot, &w.sid, &w.general).bridged.unwrap().tip.as_deref(), Some("Bridged with Matrix"));
}

/// An app from before the list drops the field and hashes what's left. So
/// the list is outside a change's id: it takes the change (with the field
/// in the id it would turn down this one and wait for ever with every later
/// one), and what it changes afterwards leaves the list alone.
#[tokio::test]
async fn an_older_app_takes_the_change_and_keeps_the_list() {
    let w = world().await;
    let general = id_of(&w.bot, &w.sid, &w.general);
    let before = w.bot.manifest(&w.sid).unwrap();
    assert!(w.bot.bridge_channels(&w.sid, [general.clone()].into()).await.unwrap());
    let now = w.bot.manifest(&w.sid).unwrap();

    let mut said = 0;
    for bodies in control_events(&w.net, &now.control_group.id, &w.bot.me()) {
        let mut r = control::Reassembler::default();
        let new = bodies.iter().find_map(|b| r.push(&w.bot.me(), b, 0).unwrap());
        let Some(ControlEvent::Delta { delta: new }) = new else { continue };
        let old::ControlEvent::Delta { delta: theirs } = old::decode(&bodies).expect("it parses");
        assert_eq!(theirs.id, theirs.chain_id(), "it checks out on an older app: v{}", new.version);
        said += usize::from(new.bridges.iter().flatten().any(|b| b.channels.is_some()));
    }
    assert_eq!(said, 1, "the change with the list in was among them");

    // What the older app has, and its own change on top of it.
    let strip = |m: &Manifest| {
        let mut m = m.clone();
        m.bridges.iter_mut().for_each(|b| b.channels = None);
        m
    };
    assert_eq!(delta::genesis_id(&strip(&before)), delta::genesis_id(&before));
    assert_eq!(delta::genesis_id(&strip(&now)), delta::genesis_id(&now), "a whole snapshot's id has it out too");
    let theirs = strip(&now);
    let mut renamed = theirs.next_version(&w.bot.me());
    renamed.name = "Renamed by an older app".into();
    let d = delta::diff(&theirs, &renamed);
    assert!(d.bridges.is_none());
    let here = delta::apply(&now, &d);
    now.validate_update(&here, &w.bot.me()).unwrap();
    assert_eq!((here.name.as_str(), here.bridges[0].channels.clone()), ("Renamed by an older app", Some([general].into())));
}

/// A manifest from before the list reads as one whose bridge doesn't say,
/// and is written back as it was; an empty list stays one.
#[test]
fn manifests_from_before_read_as_silent() {
    let was = serde_json::json!({"id": "b", "name": "Discord", "host": "aci-1", "created_by": "aci-1"});
    let b: Bridge = serde_json::from_value(was.clone()).unwrap();
    assert_eq!(b.channels, None);
    assert_eq!(serde_json::to_value(&b).unwrap(), was);
    let none = Bridge { channels: Some(Default::default()), ..b };
    assert_eq!(serde_json::from_str::<Bridge>(&serde_json::to_string(&none).unwrap()).unwrap(), none);
}
