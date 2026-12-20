//! Recent emoji and quick reactions (see DESIGN.md, Recent emoji and quick
//! reactions): reactions we add and emoji we send fill Frequently Used,
//! most frecent first, once each; a server's own emoji show only there,
//! and only while it has them; the quick reactions don't count; all of it
//! outlives a restart. Quick reactions come from Signal's account record,
//! else Signal's defaults; ours chosen here stay until Signal's change.

use guild_core::chats::ChatOrganisation;
use guild_core::client::{Client, ClientOptions, NewEmoji};
use guild_core::emoji_use::{QuickSource, RecentEmoji, DEFAULT_REACTIONS};
use guild_core::ids::*;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::png::{draw_emoji, Face};
use guild_core::{ReactionEmoji, HOME};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

mod support;
use support::*;

fn opts(dir: Option<&Path>) -> ClientOptions {
    ClientOptions { data_dir: dir.map(Path::to_path_buf), admin_reconcile_delay: Duration::from_millis(50), ..Default::default() }
}

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("sg-emoji-use-{name}-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct World {
    net: MockNetwork,
    you_b: MockBackend,
    you: Client,
    ada: Client,
    sid: ServerId,
    general: GroupId,
}

/// You own a server with a custom emoji; Ada is in it.
async fn world(dir: &Path) -> World {
    let net = MockNetwork::new();
    let you_b = net.account("You");
    let ada_b = net.account("Ada");
    let you = Client::start(Arc::new(you_b.clone()), opts(Some(dir))).await;
    let ada = Client::start(Arc::new(ada_b), opts(None)).await;
    let sid = you.create_server("Night Owls", Some("🦉")).await.unwrap();
    you.invite(&sid, &ada.me(), true).await.unwrap();
    you.upload_emoji(&sid, vec![NewEmoji { name: "owl_eyes".into(), image: draw_emoji(64, 0x8E6E53, Face::Eyes), fallback: "🦉".into() }])
        .await
        .unwrap();
    let v = you.manifest(&sid).unwrap().version;
    until("Ada has the manifest", || ada.manifest(&sid).is_some_and(|m| m.version == v)).await;
    let general = you.manifest(&sid).unwrap().channels[0].group.id;
    World { net, you_b, you, ada, sid, general }
}

fn labels(list: &[RecentEmoji]) -> Vec<String> {
    list.iter().map(|r| r.label()).collect()
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[tokio::test]
async fn reactions_and_sent_emoji_fill_frequently_used_across_a_restart() {
    let dir = Dir::new("recent");
    let w = world(&dir.0).await;
    assert!(w.you.recent_emoji(27, Some(&w.sid)).is_empty(), "nothing used yet");

    let at = w.ada.send_text(&w.general, "who's up?", None).await.unwrap();
    let target = MessageRef { group: w.general, author: w.ada.me(), sent_at: at };
    until("You have Ada's message", || w.you.messages(&w.general, 5, None).iter().any(|m| m.sent_at == at)).await;

    w.you.react(&target, ReactionEmoji::Unicode("🦉".into()), true).await.unwrap();
    // One of the quick reactions: a tap away already, not counted (Signal).
    w.you.react(&target, ReactionEmoji::Unicode("❤️".into()), true).await.unwrap();
    w.you.react(&target, ReactionEmoji::Custom("owl_eyes".into()), true).await.unwrap();
    // Taking one back isn't a use.
    w.you.react(&target, ReactionEmoji::Unicode("🦉".into()), false).await.unwrap();
    // A message: each emoji once, the server's own too.
    w.you.start_text(&w.general, "night 🎉 :owl_eyes: 🎉🎉", None).await.unwrap();

    let here = labels(&w.you.recent_emoji(27, Some(&w.sid)));
    assert_eq!(here, [":owl_eyes:", ":tada:", ":owl:"], "used twice first, then the latest");
    let custom = &w.you.recent_emoji(1, Some(&w.sid))[0];
    assert!(matches!(custom, RecentEmoji::Custom { name, .. } if name == "owl_eyes"));
    assert_eq!(custom.reaction(), ReactionEmoji::Custom("owl_eyes".into()));
    // Elsewhere (a 1:1 chat, another server) the server's emoji can't be used.
    assert_eq!(labels(&w.you.recent_emoji(27, None)), [":tada:", ":owl:"]);
    assert_eq!(labels(&w.you.recent_emoji(27, Some(&ServerId(HOME.into())))), [":tada:", ":owl:"]);
    assert_eq!(w.you.recent_emoji(1, None).len(), 1, "limited");

    // Outlives a restart.
    w.you.shutdown();
    let you = Client::start(Arc::new(w.net.link_device(&w.you_b)), opts(Some(&dir.0))).await;
    until("the server is back", || you.manifest(&w.sid).is_some()).await;
    assert_eq!(labels(&you.recent_emoji(27, Some(&w.sid))), [":owl_eyes:", ":tada:", ":owl:"]);

    // A server emoji that's gone isn't offered.
    you.remove_emoji(&w.sid, "owl_eyes").await.unwrap();
    assert_eq!(labels(&you.recent_emoji(27, Some(&w.sid))), [":tada:", ":owl:"]);
}

#[tokio::test]
async fn quick_reactions_from_signal_else_defaults_and_ours_until_signal_changes() {
    let dir = Dir::new("quick");
    let w = world(&dir.0).await;
    let info = w.you.quick_reaction_info();
    assert_eq!((info.emoji, info.source), (strings(&DEFAULT_REACTIONS), QuickSource::Default));

    // The phone has its own (Signal's preferredReactionEmoji): they're ours.
    let phone = strings(&["🔥", "👍🏽", "❤️", "😂", "🙏", "🎉"]);
    w.net.set_chat_organisation(&w.you_b, ChatOrganisation { preferred_reactions: phone.clone(), ..Default::default() });
    until("read from Signal", || w.you.quick_reaction_info().source == QuickSource::Signal).await;
    assert_eq!(w.you.quick_reactions(), phone);
    // 🔥 is quick now, so reacting with it doesn't count; ❤️ isn't any more.
    let at = w.ada.send_text(&w.general, "hi", None).await.unwrap();
    let target = MessageRef { group: w.general, author: w.ada.me(), sent_at: at };
    until("You have Ada's message", || w.you.messages(&w.general, 5, None).iter().any(|m| m.sent_at == at)).await;
    w.you.react(&target, ReactionEmoji::Unicode("🔥".into()), true).await.unwrap();
    w.you.react(&target, ReactionEmoji::Unicode("😢".into()), true).await.unwrap();
    assert_eq!(labels(&w.you.recent_emoji(27, None)), [":cry:"]);

    // Chosen here: six different emoji, kept on this device across a restart.
    assert!(w.you.set_quick_reactions(strings(&["🦉", "👍"])).is_err());
    assert!(w.you.set_quick_reactions(strings(&["🦉", "👍", "👍🏿", "😂", "🙏", "🎉"])).is_err(), "👍 twice");
    let mine = strings(&["🦉", "✨", "❤️", "😂", "🙏", "🎉"]);
    w.you.set_quick_reactions(mine.clone()).unwrap();
    assert_eq!((w.you.quick_reactions(), w.you.quick_reaction_info().source), (mine.clone(), QuickSource::Here));
    // A call's bar leaves out what's a soundboard sound (✨ plays Ta-da).
    assert_eq!(w.you.call_reactions(), strings(&["🦉", "❤️", "😂", "🙏", "🎉"]));
    w.you.shutdown();
    let you = Client::start(Arc::new(w.net.link_device(&w.you_b)), opts(Some(&dir.0))).await;
    until("read from Signal again", || !you.chat_organisation().preferred_reactions.is_empty()).await;
    assert_eq!(you.quick_reactions(), mine, "ours outlive a restart");

    // The phone picks new ones: Signal's win again.
    let newer = strings(&["😮", "👍", "❤️", "😂", "🙏", "🎉"]);
    w.net.set_chat_organisation(&w.you_b, ChatOrganisation { preferred_reactions: newer.clone(), ..Default::default() });
    until("the phone's newer list", || you.quick_reactions() == newer).await;

    // Reset: Signal's again (and its defaults without any).
    you.set_quick_reactions(mine).unwrap();
    you.reset_quick_reactions().unwrap();
    assert_eq!(you.quick_reaction_info().source, QuickSource::Signal);
    w.net.set_chat_organisation(&w.you_b, ChatOrganisation::default());
    until("none in Signal: the defaults", || you.quick_reaction_info().source == QuickSource::Default).await;
}
