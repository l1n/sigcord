//! What the backend keeps until core has it on disk (`BackendEvent::Kept`):
//! when it hears it can let go, and what core makes of its copy when it
//! comes again after the app ended. guild-presage's `unsaved_tests.rs` kills
//! the app for real. See docs/design/broken-sessions.md, "Until core has
//! saved it".

use guild_core::backend::*;
use guild_core::ids::*;
use guild_core::{friend_map, Client, ClientOptions};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;

fn aci(w: u8) -> Aci {
    Aci(format!("00000000-0000-4000-8000-00000000000{w}"))
}

fn chat() -> GroupId {
    dm_group(&aci(1)).unwrap()
}

/// Gives what it's told to, and notes how far core says it's saved.
struct Keeper {
    events: tokio::sync::Mutex<mpsc::UnboundedReceiver<BackendEvent>>,
    saved: Mutex<Vec<u64>>,
    dir: Option<PathBuf>,
    /// The apps' payloads, each with the disk as it left.
    sent: Mutex<Vec<(friend_map::wire::Payload, Option<Dir>)>>,
}

fn no<T>() -> BResult<T> {
    Err(BackendError::Other("offline".into()))
}

#[async_trait::async_trait]
impl Backend for Keeper {
    fn me(&self) -> Aci {
        aci(0)
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }
    async fn next_event(&self) -> Option<BackendEvent> {
        self.events.lock().await.recv().await
    }
    fn saved(&self, up_to: u64) {
        self.saved.lock().unwrap().push(up_to);
    }
    async fn groups(&self) -> BResult<Vec<GroupInfo>> {
        Ok(vec![])
    }
    async fn contacts(&self) -> BResult<Vec<Contact>> {
        Ok(vec![])
    }
    async fn send(&self, _: &GroupId, _: OutgoingMessage) -> BResult<u64> {
        no()
    }
    async fn react(&self, _: &GroupId, _: &MessageRef, _: &str, _: bool) -> BResult<u64> {
        no()
    }
    async fn delete(&self, _: &GroupId, _: u64) -> BResult<()> {
        no()
    }
    async fn create_group(&self, _: &str, _: &str, _: &[Aci]) -> BResult<GroupRef> {
        no()
    }
    async fn update_group(&self, _: &GroupId, _: GroupChange) -> BResult<()> {
        no()
    }
    async fn leave_group(&self, _: &GroupId) -> BResult<()> {
        no()
    }
    async fn upload_sticker_pack(&self, _: StickerUpload) -> BResult<PackRef> {
        no()
    }
    async fn sticker_image(&self, _: &PackRef, _: u32) -> BResult<Vec<u8>> {
        no()
    }
    async fn attachment(&self, _: &str) -> BResult<Vec<u8>> {
        no()
    }
    async fn send_app_payload(&self, _: &Aci, bytes: Vec<u8>) -> BResult<()> {
        let p = friend_map::wire::decode(&bytes).unwrap();
        self.sent.lock().unwrap().push((p, self.dir.clone().map(|d| copy(&d))));
        Ok(())
    }
}

/// A client that saves on its own only after a long time.
struct App {
    client: Client,
    keeper: Arc<Keeper>,
    give: mpsc::UnboundedSender<BackendEvent>,
}

const SLOW: Duration = Duration::from_secs(3600);

async fn app(dir: Option<PathBuf>, save_interval: Duration) -> App {
    let (give, events) = mpsc::unbounded_channel();
    let keeper = Arc::new(Keeper { events: tokio::sync::Mutex::new(events), saved: Default::default(), dir: dir.clone(), sent: Default::default() });
    let client = Client::start(keeper.clone(), ClientOptions { data_dir: dir, save_interval, ..Default::default() }).await;
    App { client, keeper, give }
}

struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        let d = std::env::temp_dir().join(format!("sg-saving-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    /// What's on disk now, as a kill would leave it.
    fn as_it_is(&self) -> Dir {
        copy(&self.0)
    }
}

fn copy(from: &std::path::Path) -> Dir {
    let to = Dir::new();
    for f in std::fs::read_dir(from).unwrap().flatten().filter(|f| f.path().is_file()) {
        std::fs::copy(f.path(), to.0.join(f.file_name())).unwrap();
    }
    to
}

/// The friend map's state as it's on disk.
fn map_on_disk(d: &std::path::Path) -> String {
    use std::io::Read;
    let mut json = String::new();
    if let Ok(z) = std::fs::read(d.join("friend-map.json.z")) {
        flate2::read::DeflateDecoder::new(&z[..]).read_to_string(&mut json).unwrap();
    }
    json
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn until(what: &str, mut f: impl FnMut() -> bool) {
    for _ in 0..1000 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("never: {what}");
}

fn says(at: u64, body: &str) -> BackendEvent {
    BackendEvent::Message { group: chat(), author: aci(1), sent_at: at, body: body.into(), quote: None, sticker: None, attachments: vec![], edit_of: None, meta: Default::default() }
}

fn kept(id: u64, events: Vec<BackendEvent>) -> BackendEvent {
    BackendEvent::Kept { id, again: false, told: false, events }
}

/// The backend's copy, which an earlier run had.
fn again(id: u64, told: bool, events: Vec<BackendEvent>) -> BackendEvent {
    BackendEvent::Kept { id, again: true, told, events }
}

/// A minute ago, the same for a whole run.
fn at() -> u64 {
    static AT: std::sync::LazyLock<u64> = std::sync::LazyLock::new(|| now_ms() - 60_000);
    *AT
}

impl App {
    fn bodies(&self) -> Vec<String> {
        self.client.messages(&chat(), 50, None).into_iter().map(|m| m.body).collect()
    }
    fn unread(&self) -> u32 {
        self.client.home("", true, None).chats.iter().find(|c| c.group == chat().to_base64()).map_or(0, |c| c.unread)
    }
    fn saved(&self) -> Vec<u64> {
        self.keeper.saved.lock().unwrap().clone()
    }
}

/// Only once it's on disk, and then all of it is.
#[tokio::test(flavor = "multi_thread")]
async fn the_backend_hears_once_its_on_disk() {
    let d = Dir::new();
    let a = app(Some(d.0.clone()), SLOW).await;
    a.give.send(kept(10, vec![says(at(), "one")])).unwrap();
    // In the state file too: people we've blocked.
    a.give.send(kept(11, vec![BackendEvent::BlockedList { acis: vec![aci(5)] }])).unwrap();
    until("it comes", || a.bodies() == ["one"] && a.client.blocked().contains(&aci(5))).await;
    assert!(a.saved().is_empty(), "nothing is saved yet");
    a.client.save_now();
    assert_eq!(a.saved(), [11]);
    // The app ends here, before the backend let go of them: it gives them
    // again, and they've been taken in. The message was deleted since.
    let d2 = d.as_it_is();
    let b = app(Some(d2.0.clone()), SLOW).await;
    let mut notes = b.client.notifications();
    for e in [again(10, false, vec![says(at(), "one, once more")]), again(11, false, vec![BackendEvent::BlockedList { acis: vec![] }])] {
        b.give.send(e).unwrap();
    }
    until("it's told again", || b.saved().contains(&11)).await;
    assert_eq!(b.bodies(), ["one"]);
    assert!(b.client.blocked().contains(&aci(5)), "an old list undid a newer one");
    assert!(notes.try_recv().is_err());
}

/// With messages alone the state file isn't written; how far they're saved
/// is beside them.
#[tokio::test(flavor = "multi_thread")]
async fn messages_alone_say_how_far_they_go() {
    let d = Dir::new();
    let a = app(Some(d.0.clone()), SLOW).await;
    // The chat is made with the first one.
    a.give.send(kept(1, vec![says(at(), "one")])).unwrap();
    until("it comes", || a.bodies() == ["one"]).await;
    a.client.save_now();
    let state = std::fs::read(d.0.join("guild-state.json.z")).unwrap();
    a.give.send(kept(2, vec![says(at() + 1, "two")])).unwrap();
    until("it comes", || a.bodies().len() == 2).await;
    a.client.save_now();
    assert_eq!(std::fs::read(d.0.join("guild-state.json.z")).unwrap(), state, "the state file was written for a message");
    assert_eq!(a.saved(), [1, 2]);
    let d2 = d.as_it_is();
    let b = app(Some(d2.0.clone()), SLOW).await;
    b.give.send(again(2, false, vec![says(at() + 2, "not taken in")])).unwrap();
    until("it's told again", || b.saved() == [2]).await;
    assert_eq!(b.bodies(), ["one", "two"]);
}

/// What the last run may have told of is there and unread, and that's all;
/// what it never got is news.
#[tokio::test(flavor = "multi_thread")]
async fn told_once() {
    let d = Dir::new();
    let a = app(Some(d.0.clone()), SLOW).await;
    let mut notes = a.client.notifications();
    let mut calls = a.client.call_signals();
    let offer = |id| BackendEvent::CallSignal { peer: aci(1), device: 1, at: at(), to_device: None, signal: CallSignal::Offer { id, video: false, opaque: vec![] } };
    // Someone we've written to may call.
    a.give.send(BackendEvent::RequestAnswered { peer: aci(1), answer: RequestAnswer::Accept }).unwrap();
    a.give.send(again(1, true, vec![says(at(), "told")])).unwrap();
    a.give.send(again(2, true, vec![offer(7)])).unwrap();
    a.give.send(again(3, false, vec![offer(8)])).unwrap();
    a.give.send(again(4, false, vec![says(at() + 1, "news")])).unwrap();
    until("they come", || a.bodies() == ["told", "news"]).await;
    assert_eq!(a.unread(), 2);
    until("they're saved at once", || a.saved().last() == Some(&4)).await;
    let mut told = vec![];
    while let Ok(n) = notes.try_recv() {
        told.push(n.body);
    }
    assert_eq!(told, ["news"]);
    let mut rang = vec![];
    while let Ok(c) = calls.try_recv() {
        rang.push(c.signal);
    }
    assert_eq!(rang, [CallSignal::Offer { id: 8, video: false, opaque: vec![] }]);
}

/// A friend's buzz comes the same way, and buzzes once.
#[tokio::test(flavor = "multi_thread")]
async fn a_buzz_buzzes_once() {
    use friend_map::wire::{encode, Payload};
    for (told, buzzes) in [(true, 0), (false, 1)] {
        let a = app(None, SLOW).await;
        a.client.map_enable(true).await;
        a.give.send(BackendEvent::RequestAnswered { peer: aci(1), answer: RequestAnswer::Accept }).unwrap();
        let mut events = a.client.map_events();
        // A friend: they share with us.
        for (id, p) in [(1, Payload::Ghost), (2, Payload::Buzz)] {
            a.give.send(again(id, told, vec![BackendEvent::AppPayload { from: aci(1), device: 1, at: now_ms(), bytes: encode(&p).unwrap() }])).unwrap();
        }
        until("it's taken in", || a.saved().last() == Some(&2)).await;
        let mut n = 0;
        let mut count = || {
            while let Ok(e) = events.try_recv() {
                n += usize::from(matches!(e, friend_map::MapEvent::Buzz { .. }));
            }
            n
        };
        // What it calls for runs in tasks of its own.
        if !told {
            until("it buzzes", || count() > 0).await;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        count();
        assert_eq!(n, buzzes, "told: {told}");
    }
}

/// A friend's location that's a day old when the app starts is neither
/// shown nor left on disk, and one that Signal kept for as long doesn't
/// bring them back.
#[tokio::test(flavor = "multi_thread")]
async fn a_day_old_location_is_gone_as_the_app_starts() {
    use friend_map::wire::{encode, Loc, Payload, WireMode};
    use std::io::Write;
    const DAY: u64 = 24 * 3_600_000;
    let here = |at| encode(&Payload::Loc(Loc { m: WireMode::Precise, la: 37.7712, lo: -122.4534, ac: 5, at, bt: None, ch: false, sp: None, hd: None, wx: None, pl: None, tr: None, lv: false })).unwrap();
    let read = |d: &Dir| map_on_disk(&d.0);
    let d = Dir::new();
    let a = app(Some(d.0.clone()), SLOW).await;
    a.client.map_enable(true).await;
    a.give.send(BackendEvent::RequestAnswered { peer: aci(1), answer: RequestAnswer::Accept }).unwrap();
    a.give.send(BackendEvent::AppPayload { from: aci(1), device: 1, at: now_ms(), bytes: here(now_ms()) }).unwrap();
    until("she's on the map", || a.client.map_view().friends.len() == 1).await;
    // The app was closed for a day.
    a.client.shutdown();
    let d2 = d.as_it_is();
    let mut state: serde_json::Value = serde_json::from_str(&read(&d2)).unwrap();
    let heard = &mut state["heard"][&aci(1).0];
    for k in ["received", "sent"] {
        heard[k] = (heard[k].as_u64().unwrap() - DAY).into();
    }
    let mut z = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::fast());
    z.write_all(state.to_string().as_bytes()).unwrap();
    std::fs::write(d2.0.join("friend-map.json.z"), z.finish().unwrap()).unwrap();
    assert!(read(&d2).contains("37.77"));
    let b = app(Some(d2.0.clone()), SLOW).await;
    assert!(b.client.map_view().friends.is_empty(), "not even at first");
    until("it's off the disk", || !read(&d2).contains("37.77")).await;
    // Kept for us since, then one that's new.
    let mut events = b.client.map_events();
    b.give.send(again(1, false, vec![BackendEvent::AppPayload { from: aci(1), device: 1, at: now_ms() - DAY, bytes: here(now_ms()) }])).unwrap();
    until("it's taken in", || b.saved().last() == Some(&1)).await;
    assert!(b.client.map_view().friends.is_empty() && !read(&d2).contains("37.77"));
    assert!(events.try_recv().is_err(), "nothing to tell");
    b.give.send(BackendEvent::AppPayload { from: aci(1), device: 1, at: now_ms(), bytes: here(now_ms()) }).unwrap();
    until("she's back", || b.client.map_view().friends.len() == 1).await;
}

/// Ended as an exact location left, seconds before the map's next save: the
/// next start knows who may have it, and says Stop once we share nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_location_outlives_a_kill() {
    use friend_map::wire::Payload;
    use friend_map::{Fix, Share, ShareMode};
    let d = Dir::new();
    let a = app(Some(d.0.clone()), SLOW).await;
    a.client.map_enable(true).await;
    a.client.map_share(&aci(1), Share { mode: Some(ShareMode::Precise), ..Default::default() }).await.unwrap();
    until("the share is on disk", || map_on_disk(&d.0).contains(&aci(1).0)).await;
    a.client.map_fix(Fix { lat: 37.7712, lon: -122.4534, acc: 5.0, at: now_ms(), speed: None, heading: None, battery: None, charging: false }).await;
    let killed = a.keeper.sent.lock().unwrap().iter_mut().find(|x| matches!(x.0, Payload::Loc(_))).unwrap().1.take().unwrap();
    let b = app(Some(killed.0.clone()), SLOW).await;
    b.client.map_share(&aci(1), Share::default()).await.unwrap();
    assert!(b.keeper.sent.lock().unwrap().iter().any(|x| x.0 == Payload::Stop), "she keeps it");
}

/// A reply typed while App lock had it locked: the app may be ended as soon
/// as the press has been taken, and it's there at the next start.
#[tokio::test(flavor = "multi_thread")]
async fn a_waiting_reply_outlives_a_kill() {
    let d = Dir::new();
    let a = app(Some(d.0.clone()), SLOW).await;
    a.client.keep_reply(&chat(), "on my way");
    let killed = d.as_it_is();
    let b = app(Some(killed.0.clone()), SLOW).await;
    assert_eq!(b.client.take_replies(), vec![(chat(), "on my way".to_string())]);
    b.client.save_now();
    let later = killed.as_it_is();
    let after = app(Some(later.0.clone()), SLOW).await;
    assert!(after.client.take_replies().is_empty(), "given out once");
}

/// A message read just after it came is saved so at once, not at the next
/// tick: it would come again unread.
#[tokio::test(flavor = "multi_thread")]
async fn reading_saves_at_once() {
    let d = Dir::new();
    let a = app(Some(d.0.clone()), SLOW).await;
    a.give.send(kept(1, vec![says(at(), "one")])).unwrap();
    until("it comes", || a.unread() == 1).await;
    a.client.mark_read(&chat());
    until("it's saved", || a.saved() == [1]).await;
    let d2 = d.as_it_is();
    let b = app(Some(d2.0.clone()), SLOW).await;
    b.give.send(again(1, true, vec![says(at(), "one")])).unwrap();
    until("it's told again", || b.saved() == [1]).await;
    assert_eq!((b.bodies(), b.unread()), (vec!["one".to_string()], 0));
}

/// If a save fails, the backend keeps what was in it, and all since: core
/// may have let go of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_save_lets_go_of_nothing() {
    let d = Dir::new();
    let a = app(Some(d.0.clone()), SLOW).await;
    a.give.send(kept(1, vec![says(at(), "one")])).unwrap();
    until("it comes", || a.bodies().len() == 1).await;
    a.client.save_now();
    assert_eq!(a.saved(), [1]);
    // The state file can't be written.
    let state = d.0.join("guild-state.json.z");
    std::fs::remove_file(&state).unwrap();
    std::fs::create_dir_all(state.join("in the way")).unwrap();
    a.give.send(kept(2, vec![BackendEvent::BlockedList { acis: vec![aci(5)] }])).unwrap();
    until("it comes", || a.client.blocked().contains(&aci(5))).await;
    a.client.save_now();
    std::fs::remove_dir_all(&state).unwrap();
    a.give.send(kept(3, vec![says(at() + 1, "two")])).unwrap();
    until("it comes", || a.bodies().len() == 2).await;
    a.client.save_now();
    assert_eq!(a.saved(), [1]);
    // Next time it all comes again, and what was saved is there once.
    let d2 = d.as_it_is();
    let b = app(Some(d2.0.clone()), SLOW).await;
    b.give.send(again(2, true, vec![BackendEvent::BlockedList { acis: vec![aci(5)] }])).unwrap();
    b.give.send(again(3, true, vec![says(at() + 1, "two")])).unwrap();
    until("they're saved", || b.saved().last() == Some(&3)).await;
    assert_eq!(b.bodies(), ["one", "two"]);
    assert!(b.client.blocked().contains(&aci(5)));
}

/// Another install counts its own from one, so a backup's mark isn't its:
/// what it had and hadn't saved comes again and is taken in, and the
/// backend hears when it can let go.
#[tokio::test(flavor = "multi_thread")]
async fn a_restored_backup_counts_for_itself() {
    let d = Dir::new();
    let a = app(Some(d.0.clone()), SLOW).await;
    a.give.send(kept(50_000, vec![says(at(), "one")])).unwrap();
    until("it comes", || a.bodies() == ["one"]).await;
    a.client.save_now();
    assert_eq!(a.saved(), [50_000]);
    let file = d.0.join("b.sgbackup");
    let key = a.client.export_backup(&file).await.unwrap();
    let new = d.0.join("new");
    Client::restore_backup(&file, &key, &new, &aci(0), &Default::default()).unwrap();
    // It got one, and ended before core saved it.
    let b = app(Some(new.clone()), SLOW).await;
    b.give.send(again(1, true, vec![says(at() + 1, "two")])).unwrap();
    until("it's taken in", || b.bodies() == ["one", "two"]).await;
    b.give.send(kept(2, vec![says(at() + 2, "three")])).unwrap();
    until("and the next", || b.bodies().len() == 3).await;
    b.client.save_now();
    until("the backend hears", || b.saved().last() == Some(&2)).await;
}

/// An install restored before backups left the mark out: the first new
/// message shows whose it is.
#[tokio::test(flavor = "multi_thread")]
async fn anothers_mark_is_noticed() {
    let d = Dir::new();
    let a = app(Some(d.0.clone()), SLOW).await;
    a.give.send(kept(50_000, vec![says(at(), "one")])).unwrap();
    until("it comes", || a.bodies() == ["one"]).await;
    a.client.save_now();
    let d2 = d.as_it_is();
    let b = app(Some(d2.0.clone()), SLOW).await;
    // Saved before anything comes: the state file has nothing new to say
    // afterwards, and the other's mark in it.
    b.client.save_now();
    b.give.send(kept(7, vec![says(at() + 1, "two")])).unwrap();
    until("it comes", || b.bodies().len() == 2).await;
    b.client.save_now();
    assert_eq!(b.saved(), [7]);
    let d3 = d2.as_it_is();
    let c = app(Some(d3.0.clone()), SLOW).await;
    c.give.send(again(7, false, vec![says(at() + 1, "two")])).unwrap();
    c.give.send(again(8, false, vec![says(at() + 2, "three")])).unwrap();
    until("only what wasn't saved is taken in", || c.bodies() == ["one", "two", "three"]).await;
}
