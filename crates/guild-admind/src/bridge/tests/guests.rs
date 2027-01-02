//! Emoji and stickers of other guilds in a bridged one's posts and reactions
//! (docs/design/bridges-fletcher-emoji.md, Other servers' emoji).

use super::*;
use guild_core::control::ReactionEmoji;
use guild_core::emoji::Segment;
use guild_core::manifest::Manifest;
use guild_core::views::MessageView;

struct W {
    dir: PathBuf,
    net: MockNetwork,
    s: Side,
    sid: ServerId,
    general: GroupId,
    /// With our app, and with Signal's.
    ada: Client,
    linus: MockBackend,
}

async fn world() -> W {
    let dir = tmp();
    std::fs::create_dir_all(&dir).unwrap();
    let net = MockNetwork::new();
    let s = start(net.account("Bridge"), &dir).await;
    let r = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})).await;
    let (sid, general) = (ServerId(r["server"].as_str().unwrap().into()), group_of(&r, "20"));
    let (ada, linus) = (Client::start(Arc::new(net.account("Ada")), opts()).await, net.account("Linus"));
    s.bridge.client.invite(&sid, &ada.me(), true).await.unwrap();
    s.bridge.client.invite(&sid, &linus.me(), false).await.unwrap();
    until("both are in", || net.group(&general).is_some_and(|g| g.members.contains(&ada.me()) && g.members.contains(&linus.me()))).await;
    W { dir, net, s, sid, general, ada, linus }
}

impl W {
    fn guest(&self, id: u64, name: &str) -> Value {
        json!({"id": id, "name": name, "fallback": "🌊", "path": emoji_png(&self.dir, id, id as u32 * 7919)})
    }

    async fn sync(&self, guests: Value) -> Value {
        self.s.call("emoji_sync", json!({"guild": 1, "guests": guests})).await
    }

    fn m(&self) -> Manifest {
        self.s.bridge.client.manifest(&self.sid).unwrap()
    }

    /// Names, the guild's own and the guests'.
    fn names(&self) -> [Vec<String>; 2] {
        let m = self.m();
        let mut out = [m.own_emoji().map(|e| e.name.clone()).collect::<Vec<_>>(), m.guest_emoji().map(|e| e.name.clone()).collect()];
        out.iter_mut().for_each(|l| l.sort());
        out
    }

    async fn post(&self, id: u64, content: &str) -> MessageRef {
        let p = self.s.call("post", json!({"channel": 20, "id": id, "author": {"name": "Dee"}, "content": content})).await;
        let at = p["sent_at"].as_u64().unwrap();
        until("Ada has the post", || self.sees(at).is_some()).await;
        MessageRef { group: self.general, author: self.s.bridge.client.me(), sent_at: at }
    }

    fn sees(&self, at: u64) -> Option<MessageView> {
        self.ada.messages(&self.general, 50, None).into_iter().find(|m| m.sent_at == at)
    }

    /// What's on a post as Ada sees it.
    fn on(&self, post: &MessageRef) -> Vec<String> {
        self.sees(post.sent_at).unwrap().reactions.into_iter().map(|r| r.label).collect()
    }

    async fn react(&self, id: u64, emoji: &str, near: Option<&str>, user: u64, remove: bool) -> Value {
        self.s.call("react", json!({"id": id, "emoji": emoji, "user": user, "remove": remove, "near": near})).await
    }

    async fn done(self) {
        self.s.stop().await;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn drawn(m: &MessageView) -> Vec<&str> {
    m.segments.iter().filter_map(|s| if let Segment::Custom { name, .. } = s { Some(name.as_str()) } else { None }).collect()
}

/// They come after the guild's own: their names make way for those and for a
/// standard emoji's, their packs are last, and the bridge's entry says whose
/// they are. A post from before has its picture then.
#[tokio::test]
async fn guests_come_after_the_guilds_own() {
    let w = world().await;
    let old = w.post(100, "what a <:Splash:901>").await;
    assert_eq!(w.sees(old.sent_at).unwrap().body, "what a :splash:");
    let both = json!([w.guest(901, "Splash"), w.guest(902, "fire"), w.guest(903, "Hoot")]);
    let a = w.sync(both.clone()).await;
    assert_eq!((a["guests"].as_u64(), a["packs"].as_u64(), a["uploaded"].as_u64()), (Some(3), Some(1), Some(1)), "{a}");
    assert_eq!(w.names(), [vec![], vec!["fire_2".to_string(), "hoot".into(), "splash".into()]]);
    until("the old post has its picture", || drawn(&w.sees(old.sent_at).unwrap()) == ["splash"]).await;
    let m = w.m();
    assert!(m.bridges[0].guests.len() == 1 && m.emoji_named("splash").unwrap().fallback == "🌊");
    w.sync(both.clone()).await;
    assert_eq!((w.net.sticker_packs_uploaded(), w.m().version), (1, m.version), "the same again changes nothing");

    // The guild has one of that name too.
    w.s.call("emoji_sync", json!({"guild": 1, "emoji": [{"id": 501, "name": "hoot", "path": emoji_png(&w.dir, 501, 0x3D5AFE)}]})).await;
    assert_eq!(w.names(), [vec!["hoot".to_string()], vec!["fire_2".into(), "hoot_2".into(), "splash".into()]]);
    let shelf: Vec<String> = w.m().sticker_packs.iter().map(|p| p.title.clone()).collect();
    assert_eq!(shelf, ["Guild emoji", "Guild from other servers"]);

    // What's new has a pack of its own; what isn't wanted costs none.
    let more = json!([w.guest(904, "blorb"), w.guest(901, "Splash"), w.guest(501, "hoot")]);
    let a = w.sync(more).await;
    assert_eq!((a["guests"].as_u64(), a["packs"].as_u64(), w.net.sticker_packs_uploaded()), (Some(2), Some(2), 3), "{a}");
    assert_eq!(w.names()[1], ["blorb", "splash"]);
    assert_eq!(w.m().bridges[0].guests.len(), 2);

    // None: they're off the server, for no pack.
    let a = w.sync(json!([])).await;
    assert_eq!((a["guests"].as_u64(), w.net.sticker_packs_uploaded()), (Some(0), 3), "{a}");
    let m = w.m();
    assert!(w.names() == [vec!["hoot".to_string()], vec![]] && m.bridges[0].guests.is_empty() && m.sticker_packs.len() == 1);
    w.done().await;
}

/// After ten small packs the next is one with all of them.
#[tokio::test]
async fn many_small_packs_become_one() {
    let w = world().await;
    let mut list: Vec<Value> = vec![];
    for n in 0..11 {
        // Each is given its picture once.
        for g in &mut list {
            g.as_object_mut().unwrap().remove("path");
        }
        list.insert(0, w.guest(900 + n, &format!("splash{n}")));
        let a = w.sync(json!(list)).await;
        let packs = if n < 10 { n + 1 } else { 1 };
        assert_eq!((a["guests"].as_u64(), a["packs"].as_u64(), a["need"] == json!([])), (Some(n + 1), Some(packs), true), "{a}");
    }
    let m = w.m();
    assert_eq!((w.net.sticker_packs_uploaded(), m.sticker_packs.len(), m.bridges[0].guests.len()), (11, 1, 1));
    for n in 0..11u64 {
        let e = m.emoji_named(&format!("splash{n}")).unwrap();
        let art = w.ada.backend().sticker_image(&e.pack, e.sticker_id).await.unwrap();
        assert_eq!(art, std::fs::read(w.dir.join(format!("emoji-{}.png", 900 + n))).unwrap(), "each is its own picture");
    }
    w.done().await;
}

/// One that an admin takes off the server stays off; but a server that went
/// back to records without any has them again, and an older app's loss of the
/// list is made good at the next start.
#[tokio::test]
async fn an_admin_has_the_last_word() {
    let w = world().await;
    let list = json!([w.guest(901, "splash"), w.guest(902, "blorb")]);
    w.sync(list.clone()).await;
    w.s.bridge.client.remove_emoji(&w.sid, "blorb").await.unwrap();
    let a = w.sync(list.clone()).await;
    assert_eq!((a["guests"].as_u64(), &a["out"], w.names()[1].clone()), (Some(1), &json!(["902"]), vec!["splash".to_string()]), "{a}");

    let edit = async |f: fn(&mut Manifest)| {
        let done = w.s.bridge.client.edit(&w.sid, move |m| {
            f(m);
            Ok(())
        });
        done.await.unwrap();
    };
    edit(|m| m.bridges[0].guests.clear()).await;
    w.s.bridge.say_all_channels().await;
    assert_eq!(w.names()[1], ["splash"], "it's said again");
    edit(|m| {
        m.emoji.clear();
        m.sticker_packs.clear();
        m.bridges[0].guests.clear();
    })
    .await;
    w.sync(list).await;
    assert_eq!((w.names()[1].clone(), w.net.sticker_packs_uploaded()), (vec!["splash".to_string()], 1));
    w.done().await;
}

/// The nearest real emoji stands in for a guest until its picture comes, and
/// then that takes its place, which Signal's apps hear nothing of. It's taken
/// back by whoever gave it, before that, after, and when the picture is gone.
#[tokio::test]
async fn a_picture_takes_its_stand_ins_place() {
    let w = world().await;
    let of = |at: u64| snowflake_at(now_ms() - at) + 1;
    let (new, other, long_ago) = (of(1000), of(2000), of(4 * 86_400_000));
    let (a, b, c) = (w.post(new, "one").await, w.post(other, "two").await, w.post(long_ago, "three").await);
    let (splash, near) = ("<:Splash:901>", Some("🌊"));
    for id in [new, other, long_ago] {
        w.react(id, splash, near, 7, false).await;
    }
    w.react(new, splash, near, 8, false).await;
    w.react(other, splash, near, 8, false).await;
    // And the real one, for its own sake.
    w.react(other, "🌊", None, 8, false).await;
    for p in [&a, &b, &c] {
        until("a real one stands in", || w.on(p) == ["🌊"]).await;
    }
    w.react(new, splash, near, 8, true).await;
    w.linus.drain();
    w.sync(json!([w.guest(901, "Splash")])).await;
    until("the picture's in its place", || w.on(&a) == [":splash:"]).await;
    until("beside what was meant", || w.on(&b) == ["🌊", ":splash:"]).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(w.on(&c), ["🌊"], "not on what's days old");
    let told = w.linus.drain().into_iter().filter(|e| matches!(e, BackendEvent::Reaction { .. })).count();
    assert_eq!(told, 0, "Signal's apps see no change");
    assert!(w.s.bridge.store.stand_ins(0).unwrap().is_empty());

    w.react(other, "🌊", None, 8, true).await;
    w.react(other, splash, near, 7, true).await;
    until("one of two is still there", || w.on(&b) == [":splash:"]).await;
    w.react(other, splash, near, 8, true).await;
    until("and then not", || w.on(&b).is_empty()).await;
    w.react(long_ago, splash, near, 7, true).await;
    until("a stand-in goes too", || w.on(&c).is_empty()).await;

    // Turned off: what's there can be taken back, on Signal as well.
    w.sync(json!([])).await;
    w.linus.drain();
    w.react(new, splash, near, 7, true).await;
    until("it's gone", || w.on(&a).is_empty()).await;
    until("for Signal's apps too", || w.linus.drain().iter().any(|e| matches!(e, BackendEvent::Reaction { emoji, remove: true, .. } if emoji == "🌊"))).await;
    // One that stood in from before the bridge kept them: Fletcher says it
    // once more.
    w.react(new, "🌊", None, 7 ^ 901, false).await;
    // Something else since: that stays what Signal's apps show.
    w.react(new, "🎉", None, 7, false).await;
    w.sync(json!([w.guest(901, "Splash")])).await;
    until("they're both there", || w.linus.drain().iter().any(|e| matches!(e, BackendEvent::Reaction { emoji, .. } if emoji == "🎉"))).await;
    w.react(new, splash, near, 7, false).await;
    until("it's swapped then", || w.on(&a) == ["🎉", ":splash:"]).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!w.linus.drain().iter().any(|e| matches!(e, BackendEvent::Reaction { .. })));
    w.react(new, "🎉", None, 7, true).await;
    until("and that's what is left", || w.linus.drain().iter().any(|e| matches!(e, BackendEvent::Reaction { emoji, .. } if emoji == "🌊"))).await;
    w.done().await;
}

/// Pressed on sigcord, a guest goes to Discord as itself where it's already
/// there: nowhere else may a bot use it.
#[tokio::test]
async fn a_guest_goes_back_only_where_it_is() {
    let w = world().await;
    w.sync(json!([w.guest(901, "Splash")])).await;
    let (a, b) = (w.post(100, "one").await, w.post(101, "two").await);
    w.react(100, "<:Splash:901>", None, 7, false).await;
    until("it's there", || w.on(&a) == [":splash:"]).await;
    let guest = || ReactionEmoji::Custom("splash".into());
    w.ada.react(&a, guest(), true).await.unwrap();
    w.ada.react(&b, guest(), true).await.unwrap();
    let said = |id: &str| -> Vec<(String, bool)> { w.s.said("reaction").iter().filter(|e| e["id"] == id).map(|e| (e["emoji"].as_str().unwrap().into(), e["remove"] == true)).collect() };
    until("both went", || !said("100").is_empty() && !said("101").is_empty()).await;
    // All of Discord's take theirs back: the one that stays is Ada's.
    w.react(100, "<:Splash:901>", None, 7, true).await;
    w.ada.react(&a, guest(), false).await.unwrap();
    until("hers went back", || said("100").len() == 2).await;
    assert_eq!(said("100"), [("<:Splash:901>".to_string(), false), ("<:Splash:901>".into(), true)]);
    assert_eq!(said("101"), [("🌊".to_string(), false)]);
    w.done().await;
}

/// Another guild's sticker is its picture the first time, and then a sticker.
/// A picture that can't go is the sticker's name.
#[tokio::test]
async fn a_guest_sticker_is_a_picture_first() {
    let w = world().await;
    let far = |path: Option<String>| json!([{"id": 801, "name": "Far off", "path": path}]);
    let post = |id: u64, content: &str, stickers: Value| json!({"channel": 20, "id": id, "author": {"name": "Dee"}, "content": content, "stickers": stickers});
    let shown = || -> Vec<(String, usize, bool)> {
        let all = w.ada.messages(&w.general, 50, None).into_iter().filter(|m| m.webhook.as_deref() == Some("Dee") && !m.deleted);
        all.map(|m| (m.body, m.attachments.len(), m.sticker.is_some())).collect()
    };
    let art = emoji_png(&w.dir, 801, 0x123456);
    w.s.call("post", post(100, "[sticker: Far off]", far(Some(art.clone())))).await;
    w.s.call("post", post(101, "look\n[sticker: Far off]", far(Some(art.clone())))).await;
    let broken = w.dir.join("none.png").to_string_lossy().into_owned();
    w.s.call("post", post(102, "[sticker: Far off]", far(Some(broken)))).await;
    w.s.call("edit", json!({"id": 101, "author": {"name": "Dee"}, "content": "see\n[sticker: Far off]", "stickers": far(None)})).await;
    w.sync(json!([{"id": 801, "name": "Far off", "sticker": true, "fallback": "wave", "path": art}])).await;
    w.s.call("post", post(103, "[sticker: Far off]", far(None))).await;
    let want = [("", 1, false), ("see", 1, false), ("[sticker: Far off]", 0, false), ("", 0, true)].map(|(b, n, s)| (b.to_string(), n, s));
    until("each as it can be", || shown() == want).await;
    assert!(w.m().emoji.is_empty(), "it's no emoji");
    w.s.call("delete", json!({"id": 101})).await;
    until("its picture goes with it", || shown().len() == 3).await;
    w.done().await;
}
