//! Moving to another install of ours (docs/design/updates.md, The move):
//! the new one is linked first, a device of its own that receives nothing
//! yet; then the old one, still running, makes the backup; the new one
//! restores it and starts. So up to the backup it's all in there, and from
//! the linking on it's in what Signal kept for the new device. What comes
//! between the two is in both, and must count once.
//!
//! Each round below does one of everything, by us and by others, some of it
//! to messages of earlier rounds. At the end the new install must show just
//! what the old one does, which heard everything once.

use guild_core::at_rest::Vault;
use guild_core::backend::*;
use guild_core::client::{Client, ClientOptions};
use guild_core::control::ReactionEmoji;
use guild_core::ids::*;
use guild_core::manifest::*;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::stories::{StoryBody, StoryContent, TextStory};
use guild_core::Permissions;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::support::*;

struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        let d = std::env::temp_dir().join(format!("sg-moving-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn opts(dir: Option<PathBuf>) -> ClientOptions {
    ClientOptions { data_dir: dir, admin_reconcile_delay: Duration::from_millis(50), ..Default::default() }
}

struct World {
    net: MockNetwork,
    you_b: MockBackend,
    old: Client,
    ada: Client,
    ada_b: MockBackend,
    bo_b: MockBackend,
    sid: ServerId,
    general: GroupId,
    dm: GroupId,
    plain: GroupId,
    /// What earlier rounds left to change: ours, Ada's, a poll of Ada's, a
    /// pinned one.
    left: Vec<[MessageRef; 4]>,
}

async fn world(dir: &std::path::Path) -> World {
    let net = MockNetwork::new();
    let (you_b, ada_b, bo_b) = (net.account("You"), net.account("Ada"), net.account("Bo"));
    let old = Client::start(Arc::new(you_b.clone()), opts(Some(dir.to_path_buf()))).await;
    let ada = Client::start(Arc::new(ada_b.clone()), opts(None)).await;
    let sid = old.create_server("Night Owls", None).await.unwrap();
    old.invite(&sid, &ada.me(), true).await.unwrap();
    old.invite(&sid, &bo_b.me(), false).await.unwrap();
    until("Ada has the server", || ada.manifest(&sid).is_some()).await;
    let general = old.manifest(&sid).unwrap().channels[0].group.id;
    let dm = old.open_dm(&ada.me()).unwrap();
    let plain = bo_b.create_group("Friends", "", &[old.me(), ada.me()]).await.unwrap().id;
    until("the plain group", || old.group_info(&plain).is_some() && ada.group_info(&plain).is_some()).await;
    World { net, you_b, old, ada, ada_b, bo_b, sid, general, dm, plain, left: vec![] }
}

fn like(e: &str) -> ReactionEmoji {
    ReactionEmoji::Unicode(e.into())
}

impl World {
    fn has(&self, c: &Client, r: &MessageRef) -> bool {
        c.messages(&r.group, 500, None).iter().any(|m| m.sent_at == r.sent_at && m.author == r.author.0)
    }

    /// One of everything.
    async fn round(&mut self, n: &str) {
        let (old, ada, g) = (&self.old, &self.ada, self.general);
        let of = |who: &Client, group: GroupId, sent_at: u64| MessageRef { group, author: who.me(), sent_at };
        let mine = of(old, g, old.send_text(&g, &format!("{n}: from us"), None).await.unwrap());
        let theirs = of(ada, g, ada.send_text(&g, &format!("{n}: from Ada, <@{}>", old.me().0), Some(&mine)).await.unwrap());
        until("both have both", || self.has(old, &theirs) && self.has(ada, &mine)).await;

        // Edits, deletes and reactions, there and gone again.
        old.edit_message(&g, mine.sent_at, &format!("{n}: from us, edited")).await.unwrap();
        ada.edit_message(&g, theirs.sent_at, &format!("{n}: from Ada, edited")).await.unwrap();
        ada.edit_message(&g, theirs.sent_at, &format!("{n}: from Ada, edited twice")).await.unwrap();
        for who in [old, ada] {
            let gone = who.send_text(&g, &format!("{n}: deleted"), None).await.unwrap();
            who.delete_message(&g, gone).await.unwrap();
            for r in [&mine, &theirs] {
                who.react(r, like("👍"), true).await.unwrap();
                who.react(r, like("🎉"), true).await.unwrap();
                who.react(r, like("👍"), false).await.unwrap();
            }
            who.super_react(&mine, like("🔥"), true).await.unwrap();
        }

        // Polls: votes changed, one ended.
        let ask = |q: &str| (format!("{n}: {q}?"), vec!["yes".to_string(), "no".into(), "owls".into()]);
        let (q, a) = ask("open");
        let open = of(ada, g, ada.send_poll(&g, &q, &a, true).await.unwrap());
        let (q, a) = ask("ended");
        let ended = of(old, g, old.send_poll(&g, &q, &a, false).await.unwrap());
        until("the polls", || self.has(old, &open) && self.has(ada, &ended)).await;
        old.vote(&open, &[0, 1]).await.unwrap();
        old.vote(&open, &[2]).await.unwrap();
        ada.vote(&open, &[1]).await.unwrap();
        ada.vote(&ended, &[0]).await.unwrap();
        until("Ada's vote", || self.view(old, &ended).to_string().contains(&ada.me().0) || self.view(old, &ended).to_string().contains("\"votes\":1")).await;
        old.end_poll(&g, ended.sent_at).await.unwrap();

        // Pins, a thread, and an admin deleting Ada's message.
        old.pin(&mine, true).await.unwrap();
        ada.pin(&theirs, true).await.unwrap();
        ada.pin(&theirs, false).await.unwrap();
        let bad = of(ada, g, ada.send_text(&g, &format!("{n}: against the rules"), None).await.unwrap());
        until("it's here", || self.has(old, &bad)).await;
        old.delete_for_everyone(&bad).await.unwrap();
        old.create_thread(&theirs, &format!("{n} thread")).await.unwrap();

        // The server itself.
        let ch = old.create_channel(&self.sid, &format!("{n}-room"), None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
        old.create_role(&self.sid, &format!("{n} role"), 0xC27C0E, Permissions::NONE, true).await.unwrap();
        old.edit_server(&self.sid, None, Some(format!("As of {n}")), None).await.unwrap();
        old.set_member_nickname(&self.sid, &ada.me(), Some(format!("Ada ({n})"))).await.unwrap();
        let v = old.manifest(&self.sid).unwrap().version;
        until("Ada has the server's changes", || ada.manifest(&self.sid).is_some_and(|m| m.version >= v)).await;
        let room = old.manifest(&self.sid).unwrap().channel(&ch).unwrap().group.id;
        until("Ada is in the room", || ada.group_info(&room).is_some()).await;
        ada.send_text(&room, &format!("{n}: first here"), None).await.unwrap();

        // 1:1, and a plain Signal group, one message left unread in each.
        for (who, what) in [(ada, "from Ada"), (old, "from us"), (ada, "unread")] {
            who.send_text(&dm_group(&if who.me() == old.me() { ada.me() } else { old.me() }).unwrap(), &format!("{n}: {what}"), None).await.unwrap();
        }
        let at = self.bo_b.send(&self.plain, OutgoingMessage { body: format!("{n}: from Bo"), ..Default::default() }).await.unwrap();
        let bos = MessageRef { group: self.plain, author: self.bo_b.me(), sent_at: at };
        until("Bo's", || self.has(old, &bos)).await;
        old.react(&bos, like("❤️"), true).await.unwrap();
        self.bo_b.react(&self.plain, &bos, "😂", false).await.unwrap();
        self.bo_b.react(&self.plain, &bos, "😂", true).await.unwrap();
        let once = self.net.put_attachment(b"made up".to_vec(), "image/jpeg");
        self.net.unchecked(&self.ada_b, &self.dm_as_ada(), BackendEvent::Message {
            group: self.dm_as_ada(),
            author: ada.me(),
            sent_at: now_ms(),
            body: String::new(),
            quote: None,
            sticker: None,
            attachments: vec![once],
            edit_of: None,
            meta: MessageMeta { view_once: true, ..Default::default() },
        });

        // A call they made and we missed; someone blocked and unblocked.
        self.net.sync_call(&self.you_b, &ada.me(), now_ms(), now_ms(), CallUpdate::Logged { video: false, outgoing: false, accepted: false });
        old.set_blocked(&self.bo_b.me(), true).await.unwrap();
        old.set_blocked(&self.bo_b.me(), false).await.unwrap();

        // To what earlier rounds left.
        for [m, t, p, pinned] in &self.left {
            old.react(t, like("🎉"), false).await.unwrap();
            old.react(t, like("🌙"), true).await.unwrap();
            ada.edit_message(&g, t.sent_at, &format!("edited in {n}")).await.unwrap();
            ada.super_react(m, like("🔥"), false).await.unwrap();
            old.vote(p, &[1]).await.unwrap();
            old.pin(pinned, false).await.unwrap();
        }
        // A disappearing one that ran out here: it doesn't come back.
        self.net.set_disappearing_timer(&self.plain, Some(1));
        until("the timer", || old.group_info(&self.plain).is_some_and(|i| i.disappearing_timer == Some(1))).await;
        let at = self.bo_b.send(&self.plain, OutgoingMessage { body: format!("{n}: burn this"), expire_timer: Some(1), ..Default::default() }).await.unwrap();
        let burnt = MessageRef { group: self.plain, author: self.bo_b.me(), sent_at: at };
        until("it's here", || self.has(old, &burnt)).await;
        old.mark_read(&self.plain);
        until("it ran out", || !self.has(old, &burnt)).await;
        self.net.set_disappearing_timer(&self.plain, None);
        until("the timer's off", || old.group_info(&self.plain).is_some_and(|i| i.disappearing_timer.is_none())).await;
        // A story, and what our apps tell each other: folders.
        let story = StoryContent { body: StoryBody::Text(TextStory { text: format!("{n}: owls!"), ..Default::default() }), allows_replies: true };
        self.net.story(&self.ada_b, &[old.me()], None, now_ms(), story);
        // Read up to here; what follows isn't.
        old.mark_read(&g);
        old.mark_read(&self.dm);
        ada.send_text(&g, &format!("{n}: after we read"), None).await.unwrap();
        let last = of(ada, self.dm, ada.send_text(&self.dm_as_ada(), &format!("{n}: last"), None).await.unwrap());
        until("the last one", || self.has(old, &last)).await;
        self.left.push([mine.clone(), theirs, open, mine]);
    }

    /// Our 1:1 with Ada as she names it.
    fn dm_as_ada(&self) -> GroupId {
        dm_group(&self.old.me()).unwrap()
    }

    fn view(&self, c: &Client, r: &MessageRef) -> Value {
        c.messages(&r.group, 500, None).into_iter().find(|m| m.sent_at == r.sent_at).map(|m| serde_json::to_value(m).unwrap()).unwrap_or_default()
    }

    /// All a person sees: chats, servers, channels with their unread
    /// counts, members, messages, pins, threads and the server's own state.
    fn shown(&self, c: &Client) -> Vec<(String, Value)> {
        let j = |v: Value| v;
        let m = c.manifest(&self.sid).unwrap();
        let mut out = vec![
            ("home".to_string(), j(serde_json::to_value(c.home("", true, None)).unwrap())),
            ("servers".into(), j(serde_json::to_value(c.servers()).unwrap())),
            ("channels".into(), j(serde_json::to_value(c.channels(self.sid.as_str())).unwrap())),
            ("members".into(), j(serde_json::to_value(c.members(self.sid.as_str())).unwrap())),
            ("stories".into(), j(serde_json::to_value(c.stories()).unwrap())),
            ("blocked".into(), j(serde_json::to_value(c.blocked()).unwrap())),
            ("manifest".into(), j(serde_json::to_value(&m).unwrap())),
        ];
        let groups = m.channels.iter().map(|x| (x.name.clone(), x.group.id)).chain([("1:1".to_string(), self.dm), ("plain".into(), self.plain)]);
        for (name, g) in groups {
            for (i, x) in c.messages(&g, 500, None).into_iter().enumerate() {
                out.push((format!("{name} message {i}"), serde_json::to_value(x).unwrap()));
            }
            out.push((format!("{name} pins"), serde_json::to_value(c.pinned(&g)).unwrap()));
            out.push((format!("{name} threads"), serde_json::to_value(c.threads(&g)).unwrap()));
        }
        out
    }

    fn differ(&self, a: &Client, b: &Client) -> Vec<String> {
        let (a, b) = (self.shown(a), self.shown(b));
        let mut out: Vec<String> = a
            .iter()
            .zip(&b)
            .filter(|(x, y)| x != y)
            .flat_map(|((n, x), (m, y))| if n == m { parts(n, x, y) } else { vec![format!("old has {n}, new has {m}")] })
            .collect();
        if a.len() != b.len() {
            out.push(format!("{} things and {}", a.len(), b.len()));
        }
        out
    }
}

/// Where two values differ.
fn parts(at: &str, a: &Value, b: &Value) -> Vec<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let keys: std::collections::BTreeSet<_> = x.keys().chain(y.keys()).collect();
            keys.into_iter().flat_map(|k| parts(&format!("{at}.{k}"), &x.get(k).cloned().unwrap_or_default(), &y.get(k).cloned().unwrap_or_default())).collect()
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().flat_map(|(i, (a, b))| parts(&format!("{at}[{i}]"), a, b)).collect(),
        _ if a == b => vec![],
        _ => vec![format!("{at}: old {a}, new {b}")],
    }
}

/// Until the new one shows what the old one does.
async fn same(w: &World, new: &Client, when: &str) {
    let start = std::time::Instant::now();
    loop {
        let d = w.differ(&w.old, new);
        if d.is_empty() {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "{when}: {} differences\n{}", d.len(), d.join("\n"));
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn everything_of_each_gap_is_there_once() {
    let d = Dir::new();
    let mut w = world(&d.0.join("old")).await;
    w.round("before").await;
    // Linked: from here on Signal keeps everything for it. Not started, so
    // it takes nothing.
    let new_b = w.net.link_device(&w.you_b);
    w.round("between").await;
    let file = d.0.join("move.sgbackup");
    let key = w.old.export_move(&file).await.unwrap();
    w.round("restoring").await;
    let dir = d.0.join("new");
    Client::restore_backup(&file, &key, &dir, &w.you_b.me(), &Default::default()).unwrap();
    let new = Client::start(Arc::new(new_b), opts(Some(dir.clone()))).await;
    same(&w, &new, "started").await;
    w.round("after").await;
    same(&w, &new, "with both running").await;
    // And it's all on its disk.
    new.save_now();
    new.shutdown();
    let new = Client::start(Arc::new(w.net.link_device(&w.you_b)), opts(Some(dir))).await;
    same(&w, &new, "started again").await;
}

/// The other order, a backup first and then the linking, loses what came
/// between: this is what the test above would say.
#[tokio::test(flavor = "multi_thread")]
async fn a_backup_from_before_linking_misses_some() {
    let d = Dir::new();
    let mut w = world(&d.0.join("old")).await;
    let file = d.0.join("early.sgbackup");
    let key = w.old.export_move(&file).await.unwrap();
    w.round("between").await;
    let new_b = w.net.link_device(&w.you_b);
    let dir = d.0.join("new");
    Client::restore_backup(&file, &key, &dir, &w.you_b.me(), &Default::default()).unwrap();
    let new = Client::start(Arc::new(new_b), opts(Some(dir))).await;
    let has = |c: &Client| c.messages(&w.general, 500, None).iter().any(|m| m.body == "between: from us, edited");
    let after = w.ada.send_text(&w.general, "all here?", None).await.unwrap();
    until("it hears what comes now", || new.messages(&w.general, 500, None).iter().any(|m| m.sent_at == after)).await;
    assert!(has(&w.old) && !has(&new));
    assert!(!w.differ(&w.old, &new).is_empty());
}

/// What's kept in files of its own comes along to an install with a key of
/// its own, where it's in another folder. A backup leaves it out.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_backup_leaves_out_comes_along() {
    comes_along(Vault::made_up(), Vault::made_up()).await;
}

/// The same from an app that keeps plain files to one that encrypts them (97
/// and 98: neither has to know what the other does), and the other way.
#[tokio::test(flavor = "multi_thread")]
async fn it_comes_along_between_plain_and_encrypted() {
    comes_along(Vault::plain(), Vault::made_up()).await;
    comes_along(Vault::made_up(), Vault::plain()).await;
}

async fn comes_along(from: Vault, to: Vault) {
    let d = Dir::new();
    let net = MockNetwork::new();
    let (you_b, ada_b, bo_b) = (net.account("You"), net.account("Ada"), net.account("Bo"));
    let sealed = |dir: &std::path::Path, v: &Vault| ClientOptions { vault: v.clone(), ..opts(Some(dir.to_path_buf())) };
    let old = Client::start(Arc::new(you_b.clone()), sealed(&d.0.join("old"), &from)).await;
    let ada = Client::start(Arc::new(ada_b.clone()), opts(None)).await;
    let sid = old.create_server("Night Owls", None).await.unwrap();
    old.invite(&sid, &ada.me(), true).await.unwrap();
    old.invite(&sid, &bo_b.me(), false).await.unwrap();
    until("Ada sees Bo in the server", || ada.manifest(&sid).is_some_and(|m| m.is_member(&bo_b.me()))).await;
    let general = old.manifest(&sid).unwrap().channels[0].group.id;
    let gif = d.0.join("owl.gif");
    let bytes = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;";
    std::fs::write(&gif, bytes).unwrap();
    let at = ada.send_attachment(&general, gif.to_str().unwrap(), "").await.unwrap();
    until("the GIF", || old.messages(&general, 9, None).iter().any(|m| m.sent_at == at)).await;

    old.save_gif(&MessageRef { group: general, author: ada.me(), sent_at: at }, 0).await.unwrap();
    old.set_gif_search_key(Some(&"k".repeat(32))).unwrap();
    old.set_quick_reactions(["🦉", "🌙", "⭐", "🔭", "🌌", "☕"].map(String::from).to_vec()).unwrap();
    let sticker = Sticker { pack: PackRef { pack_id: "ab".repeat(16), pack_key: "cd".repeat(32) }, sticker_id: 3, emoji: "🦉".into() };
    old.send_sticker(&general, sticker).await.unwrap();
    old.new_sticker_draft().unwrap();
    ada.report_member(&sid, &bo_b.me(), guild_core::report::Reason::Other, "too loud").await.unwrap();
    until("Ada's report", || !old.reports(&sid).is_empty()).await;
    old.map_enable(true).await;
    old.map_add_place("The roost", guild_core::friend_map::places::PlaceKind::Home, 48.0, 11.0).unwrap();
    old.set_panel_prefs(guild_core::picker::PanelPrefs { keyboard: 301.0, ..Default::default() }).unwrap();

    let shows = |c: &Client| {
        let gifs: Vec<_> = c.gifs().into_iter().map(|g| (g.id.clone(), c.gif_file(&g.id).unwrap())).collect();
        let map = c.map_view();
        let drafts: Vec<String> = c.sticker_drafts().list().into_iter().map(|d| d.id).collect();
        let places: Vec<String> = map.places.iter().map(|p| p.name.clone()).collect();
        let reports: Vec<String> = c.reports(&sid).into_iter().map(|r| r.id).collect();
        (gifs, c.gif_search_on(), c.quick_reactions(), c.recent_stickers(), drafts, (map.enabled, places, c.panel_prefs().keyboard), reports)
    };
    let before = shows(&old);
    assert_eq!((before.0.len(), before.0[0].1 == bytes, before.1, before.3.len(), before.4.len()), (1, true, true, 1, 1));
    assert_eq!((before.5 .0, before.5 .1.len(), before.6.len()), (true, 1, 1));

    let (file, plain) = (d.0.join("move.sgbackup"), d.0.join("plain.sgbackup"));
    let (key, plain_key) = (old.export_move(&file).await.unwrap(), old.export_backup(&plain).await.unwrap());
    old.shutdown();
    // Nothing of the old one's own folder can be read from the new one.
    std::fs::rename(d.0.join("old"), d.0.join("gone")).unwrap();
    for (name, file, key, all) in [("new", &file, &key, true), ("restored", &plain, &plain_key, false)] {
        let (dir, v) = (d.0.join(name), to.clone());
        Client::restore_backup(file, key, &dir, &you_b.me(), &v).unwrap();
        let new = Client::start(Arc::new(net.link_device(&you_b)), sealed(&dir, &v)).await;
        assert_eq!(shows(&new) == before, all, "{name}: {:?}", shows(&new));
        assert!(new.messages(&general, 9, None).iter().any(|m| m.sent_at == at));
        new.shutdown();
    }
}

/// Messages and the state file of one moment, however much comes in while
/// the backup is made. Each message here comes before a change of the state
/// that names it, so a state that names one the messages lack is from later.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_backup_made_while_messages_come_is_of_one_moment() {
    let d = Dir::new();
    let w = world(&d.0.join("old")).await;
    let going = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let writer = {
        let (old, sid, g, going) = (w.old.clone(), w.sid.clone(), w.general, going.clone());
        tokio::spawn(async move {
            let mut n = 0;
            while going.load(std::sync::atomic::Ordering::SeqCst) {
                n += 1;
                old.send_text(&g, &format!("n{n}"), None).await.unwrap();
                old.edit_server(&sid, None, Some(format!("n{n}")), None).await.unwrap();
            }
            n
        })
    };
    let mut seen = vec![];
    for i in 0..12 {
        let file = d.0.join(format!("{i}.sgbackup"));
        let key = w.old.export_move(&file).await.unwrap();
        let dir = d.0.join(format!("new{i}"));
        Client::restore_backup(&file, &key, &dir, &w.you_b.me(), &Default::default()).unwrap();
        // On a network of its own: only what the backup has.
        let alone = MockNetwork::new().account_with_aci("You", w.you_b.me());
        let new = Client::start(Arc::new(alone), opts(Some(dir))).await;
        let of = |s: &str| s.strip_prefix('n').and_then(|n| n.parse::<u32>().ok()).unwrap_or(0);
        let said = new.messages(&w.general, 5, None).last().map_or(0, |m| of(&m.body));
        let named = of(&new.manifest(&w.sid).unwrap().description);
        assert!(said == named || said == named + 1, "backup {i}: messages up to {said}, the state's of {named}");
        seen.push(said);
        new.shutdown();
    }
    going.store(false, std::sync::atomic::Ordering::SeqCst);
    let n = writer.await.unwrap();
    assert!(n > 12 && seen.first() < seen.last(), "it kept coming: {n}, {seen:?}");
}

/// What the old install hasn't got yet, linked before the new one, waits at
/// Signal for it alone. So it catches up before it makes the copy.
#[tokio::test(flavor = "multi_thread")]
async fn what_waited_for_the_old_one_comes_along() {
    let d = Dir::new();
    let net = MockNetwork::new();
    let (you_b, ada) = (net.account("You").telling(), net.account("Ada"));
    let g = ada.create_group("Friends", "", &[you_b.me()]).await.unwrap().id;
    let old = Client::start(Arc::new(you_b.clone()), opts(Some(d.0.join("old")))).await;
    net.set_connected(&you_b, true);
    until("the group", || old.group_info(&g).is_some()).await;
    net.go_quiet(&you_b);
    let mut sent = vec![];
    for i in 0..40 {
        let body = format!("while it was quiet {i}");
        ada.send(&g, OutgoingMessage { body: body.clone(), ..Default::default() }).await.unwrap();
        sent.push(body);
    }
    let new_b = net.link_device(&you_b);
    let shows = |c: &Client| c.messages(&g, 100, None).into_iter().map(|m| m.body).filter(|b| b.starts_with("while")).collect::<Vec<_>>();
    assert!(shows(&old).is_empty());
    assert!(old.catch_up(Duration::from_secs(20)).await);
    let file = d.0.join("move.sgbackup");
    let key = old.export_move(&file).await.unwrap();
    let dir = d.0.join("new");
    Client::restore_backup(&file, &key, &dir, &you_b.me(), &Default::default()).unwrap();
    let new = Client::start(Arc::new(new_b), opts(Some(dir))).await;
    assert_eq!(shows(&new), sent);
}

/// It never says it has caught up while Signal can't be reached.
#[tokio::test]
async fn cut_off_it_has_not_caught_up() {
    let net = MockNetwork::new();
    let you = net.account("You").telling();
    let c = Client::start(Arc::new(you.clone()), opts(None)).await;
    net.set_connected(&you, false);
    assert!(!c.catch_up(Duration::from_millis(300)).await);
    net.set_connected(&you, true);
    assert!(c.catch_up(Duration::from_secs(20)).await);
}
