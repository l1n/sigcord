//! What Signal has no room for yet, on signal-cli's own JSON with the very
//! refusal it gave on 2027-01-01 (the fake's `fakeRoom`): nothing is lost,
//! comes twice or out of order, and old files go last. The order and the
//! waits themselves are guild-signalcli's (`uploads/room.rs`).

use super::member::Member;
use super::files::{photo, uploader, written};
use super::signal_files::SignalFiles;
use super::support::{until_async, WAIT};
use super::*;
use guild_core::control::{ControlEvent, Reassembler};
use guild_signalcli::{SignalCliBackend, SignalCliOptions};
use std::sync::atomic::AtomicBool;

pub(super) struct OnCli {
    pub s: Side,
    pub cli: Arc<SignalCliBackend>,
    signal: SignalFiles,
    server: ServerId,
    general: GroupId,
    pub dir: PathBuf,
}

pub(super) async fn on_cli() -> OnCli {
    let dir = tmp();
    let fake = format!("{}/../guild-signalcli/tests/fake_signal_cli.py", env!("CARGO_MANIFEST_DIR"));
    let o = SignalCliOptions { binary: "python3".into(), prefix_args: vec!["-I".into(), fake], timeout: WAIT, files_each: Duration::from_secs(1), ..Default::default() };
    let cli = Arc::new(SignalCliBackend::start(o).await.unwrap());
    let signal = SignalFiles::start(3, cli.me().as_str()).await;
    let s = start_with(cli.clone(), &dir, uploader(&signal, &dir, &cli.me()).map(|u| u.beside(cli.room())), |_, _| None).await;
    let r = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})).await;
    let (server, general) = (ServerId(r["server"].as_str().unwrap().into()), group_of(&r, "20"));
    OnCli { s, cli, signal, server, general, dir }
}

impl OnCli {
    /// Signal has room for so many files now, and one more each `each`
    /// seconds.
    pub async fn room(&self, files: u32, each: f64) {
        self.cli.call("fakeRoom", json!({"files": files, "each": each}), WAIT).await.unwrap();
    }

    /// How often the bridge said that there's history.
    async fn told(&self) -> usize {
        self.told_of().await.len()
    }

    /// And of how many channels each time.
    async fn told_of(&self) -> Vec<usize> {
        let all = self.cli.call("fakeSent", Value::Null, WAIT).await.unwrap();
        let mut r = Reassembler::default();
        let events = all.as_array().unwrap().iter().filter_map(|m| r.push(&self.cli.me(), m["message"].as_str()?, now_ms()).ok()?);
        let of = |e| match e {
            ControlEvent::HistoryReady { groups } => Some(groups.len()),
            _ => None,
        };
        events.filter_map(of).collect()
    }

    /// Carol's app, on the far side of signal-cli, which wants the history.
    async fn carol(&self) -> Client {
        let me = Aci("00000000-0000-4000-8000-00000000000c".into());
        let app = Client::start(Member::start(self.cli.clone(), me.clone()).await, opts()).await;
        self.s.bridge.client.invite(&self.server, &me, true).await.unwrap();
        until("Carol has the channel", || app.manifest(&self.server).is_some() && app.group_info(&self.general).is_some()).await;
        app
    }

    /// Copy so many old messages, every tenth with a file, and say so once
    /// Signal has no room, but for one more each `each` seconds.
    async fn copy(&self, messages: u64, each: Option<f64>) {
        let on = |i: u64| json!({"id": (5000 + i).to_string(), "filename": "owl.png", "size": 2048, "url": format!("https://discord.example/{i}")});
        for i in (0..messages).step_by(10) {
            self.s.call("file", json!({"id": 5000 + i, "message": 1000 + i, "filename": "owl.png", "path": written(&self.dir, "owl.png", &photo())})).await;
        }
        let item = |i: u64| json!({"id": 1000 + i, "author": {"name": "Dee"}, "content": format!("owl {i}"), "files": if i % 10 == 0 { json!([on(i)]) } else { json!([]) }});
        let items: Vec<Value> = (0..messages).map(item).collect();
        if let Some(each) = each {
            self.room(0, each).await;
        }
        let _turn = self.s.bridge.turn.lock().await;
        assert_eq!(self.s.call("history", json!({"channel": 20, "items": items, "done": true})).await["added"], messages);
    }

    /// Whether `app` has all of a copy of so many, and its files open.
    async fn has_copy(&self, app: &Client, messages: u64) {
        let old = || app.messages(&self.general, 500, None).into_iter().filter(|m| m.imported).collect::<Vec<_>>();
        until("the whole history is there", || old().len() as u64 == messages).await;
        for (i, m) in old().iter().enumerate() {
            assert_eq!((m.body.as_str(), m.attachments.len()), (format!("owl {i}").as_str(), usize::from(i % 10 == 0)));
            if let Some(a) = m.attachments.first() {
                assert!(self.s.bridge.uploads.as_ref().unwrap().download(&a.id).await.unwrap() == photo());
            }
        }
    }

    /// How often signal-cli was asked to send.
    async fn asked(&self) -> u64 {
        self.cli.call("fakeCounts", Value::Null, WAIT).await.unwrap()["send"].as_u64().unwrap_or(0)
    }

    /// What's in the channel on Signal: the words without the author's line,
    /// and how many files.
    async fn there(&self) -> Vec<(String, usize)> {
        let all = self.cli.call("fakeSent", Value::Null, WAIT).await.unwrap();
        let here = all.as_array().unwrap().iter().filter(|m| m["to"] == self.general.to_base64());
        here.map(|m| (m["message"].as_str().unwrap().split_once('\n').unwrap().1.to_string(), m["files"].as_array().map_or(0, Vec::len))).collect()
    }

    fn post(&self, id: u64, text: &str, files: usize) -> Value {
        let files: Vec<Value> = (0..files).map(|i| json!({"path": written(&self.dir, &format!("owl{i}.png"), &photo())})).collect();
        json!({"channel": 20, "id": id, "author": {"name": "Dee"}, "content": text, "files": files})
    }

    pub async fn end(self) {
        assert_eq!(self.signal.state().wrong, Vec::<String>::new());
        self.s.stop().await;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A live post whose photos are refused goes again after as long as Signal
/// says, once and before the next. Three photos need room for three:
/// signal-cli starts over each time, and what it got before counts.
#[tokio::test]
async fn a_refused_post_goes_when_theres_room() {
    let t = on_cli().await;
    t.room(0, 1.0).await;
    let (before, start) = (t.asked().await, Instant::now());
    for (id, text, files) in [(1001, "an owl", 1), (1002, "no photo", 0), (1003, "three owls", 3)] {
        assert!(t.s.call("post", t.post(id, text, files)).await["sent_at"].is_u64());
    }
    assert_eq!(t.there().await, [("an owl".into(), 1), ("no photo".into(), 0), ("three owls".into(), 3)]);
    assert!(start.elapsed() >= Duration::from_secs(4), "it asked too soon");
    assert!(t.asked().await - before <= 3 + 2, "each was refused once at most: it waits for long enough");
    assert_eq!(t.s.call("post", t.post(1001, "an owl", 1)).await["again"], true);
    assert_eq!(t.there().await.len(), 3, "none of them twice");
    let kept = t.s.bridge.client.messages(&t.general, 9, None);
    assert_eq!(kept.iter().map(|m| m.body.as_str()).collect::<Vec<_>>(), ["an owl", "no photo", "three owls"]);
    t.end().await;
}

/// A file that can't go (it's damaged, so there's no telling what it says of
/// where it was taken) is its name and a link to the post on Discord, beside
/// the words and files that do; and so it stays when the words are edited.
#[tokio::test]
async fn a_file_that_cant_go_is_a_link() {
    let t = on_cli().await;
    let bad = |name: &str| json!({"path": written(&t.dir, name, b"OggS\x09, a version that nobody knows"), "filename": name});
    let mut alone = t.post(1001, "", 0);
    alone["files"] = json!([bad("hoot.ogg")]);
    t.s.call("post", alone).await;
    let mut beside = t.post(1002, "a barn owl", 2);
    beside["files"].as_array_mut().unwrap().insert(1, bad("barn owl.ogg"));
    beside["links"] = json!([{"filename": "night.mov", "size": 300 << 20, "url": "https://discord.com/channels/1/20/1002"}]);
    t.s.call("post", beside).await;
    // The same for one that there was no room for.
    t.room(0, 60.0).await;
    t.s.call("post", t.post(1003, "an owl", 1)).await;
    let size = photo().len() as f64 / 1024.0;
    for (id, text) in [(1001, "it hoots"), (1002, "a tawny owl"), (1003, "my owl")] {
        let links = if id == 1002 { json!([{"filename": "night.mov", "size": 300 << 20, "url": "https://discord.com/channels/1/20/1002"}]) } else { json!([]) };
        t.s.call("edit", json!({"id": id, "author": {"name": "Dee"}, "content": text, "links": links})).await;
    }
    let on = |id: u64| format!("https://discord.com/channels/1/20/{id}");
    let hoot = format!("📎 hoot.ogg (34 B): {}", on(1001));
    let barn = format!("📎 night.mov (300.0 MB): {}\n📎 barn owl.ogg (34 B): {}", on(1002), on(1002));
    let owl = format!("📎 owl0.png ({size:.1} KB): {}", on(1003));
    let want = [(hoot.clone(), 0), (format!("a barn owl\n{barn}"), 2), (format!("an owl\n{owl}"), 0), (format!("it hoots\n{hoot}"), 0), (format!("a tawny owl\n{barn}"), 0), (format!("my owl\n{owl}"), 0)];
    assert_eq!(t.there().await, want);
    t.end().await;
}

/// A voice message on Discord is one on Signal too, as signal-cli marks a
/// whole message.
#[tokio::test]
async fn a_voice_message_is_one() {
    let t = on_cli().await;
    let post = |id: u64, text: &str, files: &[(&str, bool)]| {
        let files: Vec<Value> = files.iter().map(|(name, voice)| json!({"path": written(&t.dir, name, &photo()), "filename": name, "voice": voice})).collect();
        json!({"channel": 20, "id": id, "author": {"name": "Dee"}, "content": text, "files": files})
    };
    for p in [post(1001, "a hoot", &[("voice-message.ogg", true)]), post(1002, "a song", &[("hoot.ogg", false)]), post(1003, "both", &[("voice-message.ogg", true), ("owl.png", false)])] {
        t.s.call("post", p).await;
    }
    let all = t.cli.call("fakeSent", Value::Null, WAIT).await.unwrap();
    let here = all.as_array().unwrap().iter().filter(|m| m["to"] == t.general.to_base64());
    assert_eq!(here.map(|m| m["voice"] == true).collect::<Vec<_>>(), [true, false, false]);
    t.end().await;
}

/// With no room for longer than a post can wait, it goes at once as words,
/// with a link to it on Discord; words too long for a message, and an edit
/// to such words, are cut. Who replies to it still finds it.
#[tokio::test]
async fn without_room_the_words_go() {
    let t = on_cli().await;
    // Too long for one post, though not for all in line.
    t.room(0, 60.0).await;
    let start = Instant::now();
    let long = "hoo ".repeat(600);
    t.s.call("post", t.post(1001, "two owls", 2)).await;
    t.s.call("post", t.post(1002, &long, 0)).await;
    let mut inside = t.post(1003, "in a thread", 1);
    inside["thread"] = json!({"id": "700", "name": "Owls"});
    t.s.call("post", inside).await;
    t.s.call("edit", json!({"id": 1001, "author": {"name": "Dee"}, "content": long})).await;
    let mut reply = t.post(1004, "nice", 0);
    reply["reply_to"] = json!("1001");
    t.s.call("post", reply).await;
    assert!(start.elapsed() < Duration::from_secs(20), "it waited for nothing");

    let size = photo().len() as f64 * 2.0 / 1024.0;
    let there = t.there().await;
    assert!(there.iter().all(|(_, files)| *files == 0));
    assert_eq!(there[0].0, format!("two owls\n📎 owl0.png, owl1.png ({size:.1} KB): https://discord.com/channels/1/20/1001"));
    for (i, id) in [(1, 1002), (4, 1001)] {
        let (words, link) = there[i].0.split_once("…\n").unwrap();
        assert!(words.len() > 1800 && long.starts_with(words));
        assert_eq!(link, format!("📎 the whole message: https://discord.com/channels/1/20/{id}"));
    }
    assert_eq!(there[2].0, "🧵 Owls");
    assert!(there[3].0.starts_with("in a thread\n📎 owl0.png") && there[3].0.ends_with("https://discord.com/channels/1/700/1003"));
    let kept = t.s.bridge.client.messages(&t.general, 9, None);
    let (first, last) = (&kept[0], kept.last().unwrap());
    assert_eq!((last.body.as_str(), last.quote.as_ref().map(|q| q.sent_at)), ("nice", Some(first.sent_at)));
    assert!(t.s.bridge.store.all_later().unwrap().is_empty(), "who joins later gets the link too, and not the file besides");
    t.end().await;
}

/// Another trouble with an upload loses no words either.
#[tokio::test]
async fn an_upload_that_breaks_loses_no_words() {
    let t = on_cli().await;
    t.cli.call("fakeFail", json!({"method": "send", "n": 1, "error": "Failed to send message: /x/fl-1-owl.png: Connection reset (AttachmentInvalidException) (UnexpectedErrorException)"}), WAIT).await.unwrap();
    t.s.call("post", t.post(1001, "an owl", 1)).await;
    let there = t.there().await;
    assert!(there.len() == 1 && there[0].0.starts_with("an owl\n📎 owl0.png") && there[0].1 == 0, "{there:?}");
    // One that may have arrived isn't sent again.
    t.cli.call("fakeFail", json!({"method": "send", "n": 1}), WAIT).await.unwrap();
    assert!(t.s.bridge.handle("post", t.post(1002, "a barn", 1)).await.is_err());
    assert_eq!(t.there().await.len(), 1);
    t.end().await;
}

/// An author's picture goes again the same way, rather than when they're
/// next met.
#[tokio::test]
async fn a_refused_picture_goes_too() {
    let t = on_cli().await;
    t.room(0, 1.0).await;
    let path = written(&t.dir, "av.png", &photo());
    t.s.call("persona", json!({"guild": 1, "author": {"name": "Dee", "avatar": "a1"}, "path": path})).await;
    assert_eq!(t.s.bridge.state().guilds[&1].personas["Dee"], "a1");
    t.end().await;
}

/// No old file goes up while a live post waits or is being sent, and then
/// only once a few more live ones' files have room.
#[tokio::test]
async fn live_posts_go_before_old_files() {
    let t = on_cli().await;
    t.room(0, 1.0).await;
    let old = json!({"id": 71, "message": 900, "filename": "old.png", "path": written(&t.dir, "old.png", &photo())});
    let (start, start_ms) = (std::time::Instant::now(), now_ms());
    let out = AtomicBool::new(false);
    let (live, later) = tokio::join!(
        async {
            let r = t.s.call("post", t.post(1001, "an owl", 2)).await;
            out.store(true, Ordering::Relaxed);
            r["sent_at"].as_u64().unwrap()
        },
        async {
            until("the post is on its way", || out.load(Ordering::Relaxed) || !t.cli.room().quiet()).await;
            t.s.call("file", old).await
        }
    );
    assert_eq!(later, json!({}));
    assert_eq!(t.there().await, [("an owl".into(), 2)]);
    let asked = start_ms + (t.signal.state().forms[0].0 - start).as_millis() as u64;
    assert!(asked + 2 >= live, "the old one went {} ms before", live - asked);
    t.end().await;
}

/// The whole way, as on 2027-01-01: a copy with files is done, the apps are
/// told and ask at once, and Signal has no room for the answers. They go as
/// soon as it has, before the old files still to go, and the app ends up with
/// the whole history, files and all.
#[tokio::test]
async fn history_reaches_an_app_though_signal_refuses() {
    let t = on_cli().await;
    let carol = t.carol().await;
    let before = t.asked().await;
    t.copy(40, Some(3.0)).await;
    let next = json!({"id": 72, "message": 2000, "filename": "next.png", "path": written(&t.dir, "next.png", &photo())});
    let forms = t.signal.state().forms.len();
    tokio::join!(t.has_copy(&carol, 40), async {
        until("the answer was refused", || t.cli.room().so_far().is_some_and(|s| !s.contains("refused 0"))).await;
        t.s.call("file", next).await;
    });
    assert_eq!((t.signal.state().forms.len() - forms, t.told().await), (1, 1));
    assert!(t.asked().await - before >= 3, "it was refused, and sent again");
    assert!(std::fs::read_dir(t.dir.join("outgoing")).unwrap().next().is_none(), "nothing's left behind");
    carol.shutdown();
    t.end().await;
}

/// An answer that's lost after all: the apps are told again that there's
/// history, and then have it. And so they are of a copy from before the
/// bridge looked after that, once.
#[tokio::test]
async fn an_app_is_told_again_when_its_answer_is_lost() {
    let t = on_cli().await;
    let carol = t.carol().await;
    let again = |b: &Arc<Bridge>| {
        let b = b.clone();
        tokio::spawn(async move { b.tell_again().await })
    };
    let task = again(&t.s.bridge);
    // One that may have arrived isn't sent again, and here it hasn't.
    t.cli.call("fakeFail", json!({"method": "send", "n": 1, "files": true, "error": "signal-cli timed out on send"}), WAIT).await.unwrap();
    t.copy(20, None).await;
    t.has_copy(&carol, 20).await;
    assert_eq!(t.told().await, 2);
    let heard = || t.s.bridge.state().guilds[&1].channels[&20].told;
    until("nobody needs to hear it again", heard).await;
    assert_eq!(t.told().await, 2);
    task.abort();

    // As it's kept by a bridge from before.
    let mut st = t.s.bridge.state();
    let c = st.guilds.get_mut(&1).unwrap().channels.get_mut(&20).unwrap();
    (c.told, c.told_at) = (false, 0);
    assert!(!serde_json::to_string(&c).unwrap().contains("told"), "it says nothing of this");
    t.s.bridge.save(st).unwrap();
    t.s.bridge.told.lock().unwrap().clear();
    let task = again(&t.s.bridge);
    until("it's told once more", heard).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(t.told().await, 3);
    task.abort();
    carol.shutdown();
    t.end().await;
}

/// An earlier bridge took its channels' copies as known to everyone, though
/// it had dropped an app's request that came too soon. They're told of once
/// more: once ever, and all in one word, so each app makes one request and the
/// bridge one file for it. Those it's told of itself since aren't.
#[tokio::test]
async fn what_an_earlier_bridge_told_of_is_told_of_once_more() {
    let t = on_cli().await;
    let channels: Vec<Value> = [20, 21, 22, 23].map(|id| json!({"id": id, "name": format!("c{id}")})).into();
    t.s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": channels})).await;
    for id in 20..24u64 {
        let old = json!({"id": id * 100, "author": {"name": "Dee"}, "content": "an owl", "files": []});
        t.s.call("history", json!({"channel": id, "items": [old], "done": true})).await;
    }
    assert_eq!(t.told_of().await, [1, 1, 1, 1]);
    let mut st = t.s.bridge.state();
    for id in 20..23 {
        let c = st.guilds.get_mut(&1).unwrap().channels.get_mut(&id).unwrap();
        (c.told, c.told_at) = (true, 1);
        let mut kept = serde_json::to_value(&*c).unwrap();
        assert!(kept.as_object_mut().unwrap().remove("round").is_some(), "one from before says nothing of this");
        *c = serde_json::from_value(kept).unwrap();
    }
    st.guilds.get_mut(&1).unwrap().channels.get_mut(&23).unwrap().told = true;
    t.s.bridge.save(st).unwrap();
    t.s.bridge.told.lock().unwrap().clear();

    let start = |b: &Arc<Bridge>| {
        let b = b.clone();
        tokio::spawn(async move { b.tell_again().await })
    };
    let all_heard = |b: &Arc<Bridge>| b.state().guilds[&1].channels.values().all(|c| c.told);
    let task = start(&t.s.bridge);
    until_async("they're told", || async { t.told().await == 5 }).await;
    assert!(!all_heard(&t.s.bridge), "the answers may still be lost");
    until("nobody needs to hear it again", || all_heard(&t.s.bridge)).await;
    task.abort();
    let _ = task.await;

    let OnCli { s, cli, signal, server, general, dir } = t;
    s.stop().await;
    let s = start_with(cli.clone(), &dir, uploader(&signal, &dir, &cli.me()), |_, _| None).await;
    until("the bridge is back", || s.bridge.client.manifest(&server).is_some()).await;
    let t = OnCli { s, cli, signal, server, general, dir };
    let task = start(&t.s.bridge);
    // Longer than it waits before it tells of a channel again.
    tokio::time::sleep(Duration::from_millis(2500)).await;
    task.abort();
    let _ = task.await;
    assert_eq!(t.told_of().await, [1, 1, 1, 1, 3]);
    t.end().await;
}

/// Stopped while an answer waits: nothing of it is left behind, and the apps
/// are told again once the bridge is back. So they are after a crash, which
/// leaves the file, until the next start.
#[tokio::test]
async fn an_answer_that_waits_when_it_stops_comes_later() {
    let t = on_cli().await;
    let carol = t.carol().await;
    t.copy(20, Some(300.0)).await;
    until("Signal says for how long", || t.cli.room().full_for() > Duration::from_secs(60)).await;
    assert!(t.s.call("status", json!({})).await["guilds"][0]["no_room"].as_u64().unwrap() > 200);
    let out = t.dir.join("outgoing");
    let waits = || std::fs::read_dir(&out).unwrap().next().is_some();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(waits(), "a live post would have gone without its files by now");
    t.cli.room().close();
    until("the answer is given up", || !waits()).await;
    // For longer than the apps are left in peace after they were told.
    let b = t.s.bridge.clone();
    let task = tokio::spawn(async move { b.tell_again().await });
    tokio::time::sleep(Duration::from_millis(2500)).await;
    task.abort();
    let _ = task.await;
    assert_eq!(t.told().await, 1, "nobody is made to ask while there's no room to answer");
    assert!(!t.s.bridge.state().guilds[&1].channels[&20].told, "nobody is taken to have it");
    std::fs::write(out.join("history-0a1b.bin"), b"crashed").unwrap();

    let OnCli { s, cli, signal, server, general, dir } = t;
    s.stop().await;
    cli.call("fakeRoom", json!({"files": null}), WAIT).await.unwrap();
    let s = start_with(cli.clone(), &dir, uploader(&signal, &dir, &cli.me()), |_, _| None).await;
    assert!(!out.join("history-0a1b.bin").exists());
    assert!(s.bridge.handle("status", json!({})).await.unwrap()["guilds"][0]["no_room"].is_null());
    until("the bridge is back", || s.bridge.client.manifest(&server).is_some()).await;
    let t = OnCli { s, cli, signal, server, general, dir };
    let b = t.s.bridge.clone();
    let task = tokio::spawn(async move { b.tell_again().await });
    until_async("they're told again", || async { t.told().await == 2 }).await;
    task.abort();
    let _ = task.await;
    carol.shutdown();
    t.end().await;
}
