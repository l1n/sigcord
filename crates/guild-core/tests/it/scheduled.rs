//! Messages written now to go later (see DESIGN.md, Scheduled messages):
//! at their time, everywhere a message can be written; once, whatever the
//! app or the clock does; not when they're very late, and not where the
//! person may no longer write, who is then told, without a word of the
//! message; and never as they were while they're being changed.

use guild_core::backend::{Backend, GroupChange, RequestAnswer};
use guild_core::client::{ChannelEdit, Client, ClientOptions};
use guild_core::engine::Change;
use guild_core::ids::*;
use guild_core::manifest::{Override, OverrideTarget, Permissions};
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::scheduled::{self, Act, Draft, Leaving, GRACE_MS};
use guild_core::views::{MessageView, Notification};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::support::*;

const HOUR: u64 = 3_600_000;
const PLACE: &[u8] = b"+37.3349-122.0090/";

fn has(b: &[u8], what: &[u8]) -> bool {
    b.windows(what.len()).any(|w| w == what)
}

/// A phone's video, with a place in its notes.
fn video() -> Vec<u8> {
    let bx = |kind: &[u8; 4], body: &[u8]| [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat();
    let moov = bx(b"moov", &[bx(b"mvhd", &[0; 100]), bx(b"udta", &bx(b"\xA9xyz", PLACE))].concat());
    [bx(b"ftyp", b"isom\0\0\0\0isom"), bx(b"mdat", &[7; 5000]), moov].concat()
}

fn opts(dir: Option<&Path>) -> ClientOptions {
    ClientOptions { data_dir: dir.map(Path::to_path_buf), admin_reconcile_delay: Duration::from_millis(50), save_interval: Duration::from_millis(40), ..Default::default() }
}

/// A folder of its own, gone after the test.
struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        let d = std::env::temp_dir().join(format!("sg-later-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    fn data(&self) -> PathBuf {
        self.0.join("data")
    }

    fn picks(&self) -> PathBuf {
        self.0.join("picks")
    }

    fn pick(&self, name: &str, b: &[u8]) -> String {
        let p = self.picks().join(uuid::Uuid::new_v4().to_string()).join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b).unwrap();
        p.to_string_lossy().into_owned()
    }

    /// Every file under `under`.
    fn files(&self, under: &str) -> Vec<PathBuf> {
        fn walk(d: &Path, out: &mut Vec<PathBuf>) {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                match e.path() {
                    p if p.is_dir() => walk(&p, out),
                    p => out.push(p),
                }
            }
        }
        let mut out = vec![];
        walk(&self.0.join(under), &mut out);
        out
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
    /// A plain group of the two.
    g: GroupId,
}

async fn world(dir: &Dir) -> World {
    let net = MockNetwork::new();
    let you_b = net.account("You");
    with(dir, net, you_b).await
}

async fn with(dir: &Dir, net: MockNetwork, you_b: MockBackend) -> World {
    let ada_b = net.account("Ada");
    let you = Client::start(Arc::new(you_b.clone()), opts(Some(&dir.data()))).await;
    let ada = Client::start(Arc::new(ada_b.clone()), opts(None)).await;
    let g = you_b.create_group("Friends", "", &[ada.me()]).await.unwrap().id;
    until("both see the group", || [&you, &ada].iter().all(|c| c.group_info(&g).is_some())).await;
    World { net, you_b, you, ada, g }
}

impl World {
    /// The app closes and opens again on the same data folder.
    async fn restart(&mut self, dir: &Dir) {
        self.you.shutdown();
        self.you = Client::start(Arc::new(self.net.link_device(&self.you_b)), opts(Some(&dir.data()))).await;
    }

    /// Ada's server, with us in it, and its first channel.
    async fn server(&self) -> (ServerId, GroupId) {
        let sid = self.ada.create_server("Night Owls", None).await.unwrap();
        let g = self.ada.manifest(&sid).unwrap().channels[0].group.id;
        self.ada.invite(&sid, &self.you.me(), true).await.unwrap();
        until("we're in the server", || self.you.group_info(&g).is_some_and(|i| i.members.contains(&self.you.me())) && self.you.manifest(&sid).is_some_and(|m| m.members.contains_key(&self.you.me()))).await;
        (sid, g)
    }

    fn got(&self, g: &GroupId, text: &str) -> usize {
        said(&self.ada, g, text).len()
    }
}

fn said(c: &Client, g: &GroupId, text: &str) -> Vec<MessageView> {
    c.messages(g, 50, None).into_iter().filter(|m| m.body == text).collect()
}

fn text(t: &str) -> Draft {
    Draft { text: t.into(), ..Default::default() }
}

/// Long enough that something going by itself would have gone (some 20
/// looks), for tests that nothing does.
async fn a_while() {
    tokio::time::sleep(Duration::from_millis(900)).await;
}

/// Schedule it for its time to be `due`.
async fn at(c: &Client, g: &GroupId, d: Draft, due: u64) -> u64 {
    let id = c.schedule(g, d, now_ms() + HOUR).await.unwrap();
    c.debug_scheduled_due(id, due).unwrap();
    id
}

/// What the channel list says of it.
fn may_send(c: &Client, sid: &ServerId, g: &GroupId) -> bool {
    c.channels(&sid.0).categories.iter().flat_map(|x| &x.channels).any(|x| x.group == g.to_base64() && x.can_send)
}

fn missed(c: &Client, g: &GroupId) -> Option<String> {
    c.scheduled(Some(g), None).items.first().and_then(|i| i.missed.clone())
}

async fn told(notes: &mut tokio::sync::broadcast::Receiver<Notification>) -> guild_core::notify_fold::Shown {
    within("the notification", async {
        loop {
            if let Some(s) = notes.recv().await.unwrap().shown {
                return *s;
            }
        }
    })
    .await
}

/// When a phone would set its alarm for.
fn next_alarm(c: &Client) -> Option<u64> {
    c.scheduled_reminders().first().map(|r| r.at)
}

#[tokio::test]
async fn it_goes_at_its_time_as_it_was_written() {
    let dir = Dir::new();
    let w = world(&dir).await;
    let hi = w.ada.send_text(&w.g, "hi", None).await.unwrap();
    until("we have Ada's", || !said(&w.you, &w.g, "hi").is_empty()).await;
    let r = MessageRef { group: w.g, author: w.ada.me(), sent_at: hi };
    let draft = Draft { text: format!("<@{}> see you **soon** :white_check_mark: ", w.ada.me().0), reply_to: Some(r), ..Default::default() };
    let due = now_ms() + 1_500;
    let id = w.you.schedule(&w.g, draft, due).await.unwrap();

    let list = w.you.scheduled(Some(&w.g), None);
    assert_eq!((list.items.len(), list.bar.as_str(), list.alert), (1, "1 message scheduled", false));
    let v = &list.items[0];
    assert_eq!((v.id, v.due, v.title.as_str()), (id, due, "Friends"));
    assert!(v.message.body.ends_with("see you soon ✅"), "as it will look: {}", v.message.body);
    assert_eq!(v.message.quote.as_ref().map(|q| q.sent_at), Some(hi));
    assert!(v.source.contains("**soon**"), "and as it's edited: {}", v.source);
    assert!(w.you.messages(&w.g, 50, None).iter().all(|m| !m.is_me), "not in the chat yet");
    assert_eq!(w.you.scheduled_reminders()[0].shown.body, "Open sigcord to send it to Friends.");

    until("Ada has it", || w.ada.messages(&w.g, 50, None).iter().any(|m| m.body.ends_with("see you soon ✅") && m.mentions_me && m.quote.as_ref().is_some_and(|q| q.sent_at == hi))).await;
    let m = w.ada.messages(&w.g, 50, None).into_iter().last().unwrap();
    assert!(m.sent_at >= due, "stamped when it went, not when it was written");
    assert!(w.you.scheduled(None, None).items.is_empty());
    assert_eq!(w.you.scheduled(None, None).bar, "");
    // It went by itself: that isn't us reading the chat.
    until("our row is sent", || w.you.messages(&w.g, 50, None).iter().any(|m| m.is_me && m.sending.is_none())).await;
    assert!(w.net.read_log().iter().all(|(who, ..)| *who != w.you.me()), "nobody's told we read Ada's");
    a_while().await;
    assert_eq!(w.ada.messages(&w.g, 50, None).len(), 2, "once");
}

#[tokio::test]
async fn a_thread_a_chat_and_a_server_channel() {
    let dir = Dir::new();
    let w = world(&dir).await;
    let (sid, ch) = w.server().await;
    let root = w.ada.send_text(&ch, "about owls", None).await.unwrap();
    let t = w.ada.create_thread(&MessageRef { group: ch, author: w.ada.me(), sent_at: root }, "late night").await.unwrap();
    until("we have the thread", || w.you.threads(&ch).iter().any(|x| x.id == t)).await;
    let dm = dm_group(&w.ada.me()).unwrap();
    let mine = dm_group(&w.you.me()).unwrap();

    let due = now_ms() + HOUR;
    let a = w.you.schedule(&ch, Draft { thread: Some(t.clone()), ..text("in the thread") }, due + 2).await.unwrap();
    let b = w.you.schedule(&ch, text("in the channel"), due + 1).await.unwrap();
    let c = w.you.schedule(&dm, text("just us"), due).await.unwrap();
    let here = w.you.scheduled(Some(&ch), None);
    assert_eq!(here.items.iter().map(|i| i.id).collect::<Vec<_>>(), [b, a], "soonest first, the channel's threads' too");
    assert_eq!((here.items[1].thread_line.as_deref(), here.items[1].title.as_str(), here.bar.as_str()), (Some("In late night"), "#general · Night Owls", "2 messages scheduled"));
    assert_eq!(w.you.scheduled(Some(&ch), Some(&t)).items.iter().map(|i| i.id).collect::<Vec<_>>(), [a], "the thread has its own");
    assert_eq!(w.you.scheduled(None, None).items.iter().map(|i| i.id).collect::<Vec<_>>(), [c, b, a]);
    assert_eq!(next_alarm(&w.you), Some(due));

    for id in [a, b, c] {
        w.you.debug_scheduled_due(id, now_ms()).unwrap();
    }
    until("all three are there", || {
        w.ada.thread_messages(&sid, &t).iter().any(|m| m.body == "in the thread") && w.got(&ch, "in the channel") == 1 && !said(&w.ada, &mine, "just us").is_empty()
    })
    .await;
    assert!(!w.ada.thread_messages(&sid, &t).iter().any(|m| m.body == "in the channel"));
}

/// The picked file is copied, cleaned and gone from the app's own pile as
/// it's scheduled; the copy lives through a restart, goes, and is gone.
#[tokio::test]
async fn files_are_cleaned_when_scheduled_and_kept_until_sent() {
    let dir = Dir::new();
    let mut w = world(&dir).await;
    w.you.picked_in(dir.picks(), None);
    let theirs = dir.0.join("mine.mp4");
    std::fs::write(&theirs, video()).unwrap();
    let files = vec![dir.pick("owl.mp4", &video()), theirs.to_string_lossy().into_owned(), dir.pick("plan.pdf", b"%PDF-1.4 the plan")];
    let id = w.you.schedule(&w.g, Draft { files, ..text("**look**") }, now_ms() + HOUR).await.unwrap();

    assert!(dir.files("picks").is_empty(), "the app's copies are the message's now");
    assert!(theirs.exists(), "a person's own file isn't touched");
    let kept = dir.files("data/outbox");
    assert_eq!(kept.len(), 3);
    assert!(kept.iter().all(|f| !has(&std::fs::read(f).unwrap(), PLACE)), "no place in any copy, while it waits");
    let v = w.you.scheduled(Some(&w.g), None).items.remove(0);
    let names: Vec<_> = v.message.attachments.iter().map(|a| a.file_name.clone().unwrap()).collect();
    assert_eq!(names, ["owl.mp4", "mine.mp4", "plan.pdf"]);
    assert_eq!(w.you.attachment(&v.message.attachments[2].id).await.unwrap(), b"%PDF-1.4 the plan", "to look at in the list");

    // Not taken for something an earlier run left behind.
    w.restart(&dir).await;
    w.you.picked_in(dir.picks(), None);
    a_while().await;
    assert_eq!(dir.files("data/outbox").len(), 3);

    w.you.debug_scheduled_due(id, now_ms()).unwrap();
    until("each came as a message", || w.ada.messages(&w.g, 50, None).iter().filter(|m| m.attachments.len() == 1).count() == 3).await;
    let first = &w.ada.messages(&w.g, 50, None)[0];
    assert_eq!((first.body.as_str(), first.attachments[0].content_type.as_str()), ("look", "video/mp4"), "the text is the first one's caption");
    assert!(!has(&w.ada.attachment(&first.attachments[0].id).await.unwrap(), PLACE));
    until("our copies are gone", || dir.files("data/outbox").is_empty()).await;
    assert!(theirs.exists());
}

#[tokio::test]
async fn deleting_one_takes_its_files_along() {
    let dir = Dir::new();
    let w = world(&dir).await;
    let id = w.you.schedule(&w.g, Draft { files: vec![dir.pick("a.pdf", b"%PDF")], ..Default::default() }, now_ms() + HOUR).await.unwrap();
    assert_eq!(dir.files("data/outbox").len(), 1);
    w.you.delete_scheduled(id).unwrap();
    assert!(dir.files("data/outbox").is_empty() && w.you.scheduled(None, None).items.is_empty());
    assert!(w.you.delete_scheduled(id).is_err(), "it's gone");
}

/// What can't be sent is refused while the person is there, and what they
/// picked can wait above the composer again.
#[tokio::test]
async fn refused_at_once() {
    let dir = Dir::new();
    let w = world(&dir).await;
    w.you.picked_in(dir.picks(), None);
    let soon = now_ms() + HOUR;
    let no = |r: Result<u64, guild_core::ClientError>| r.unwrap_err().user_text(now_ms());
    assert_eq!(no(w.you.schedule(&w.g, text("late"), now_ms() - 1).await), "That time has passed. Pick a later one.");
    assert_eq!(no(w.you.schedule(&w.g, text("late"), now_ms() + scheduled::AHEAD_MS + HOUR).await), "Pick a time within a year from now.");
    assert_eq!(no(w.you.schedule(&w.g, text("  \n"), soon).await), scheduled::NOTHING.text());
    for t in ["/shrug", "s/teh/the", "+👍"] {
        assert_eq!(no(w.you.schedule(&w.g, text(t), soon).await), scheduled::NO_COMMANDS.text(), "{t}");
    }
    assert_eq!(no(w.you.schedule(&w.g, Draft { files: vec!["/nowhere/a.pdf".into()], ..Default::default() }, soon).await), "The file is no longer available");
    // The second is damaged: the first's copy goes too, both picks stay.
    let files = vec![dir.pick("fine.mp4", &video()), dir.pick("cut.jpg", &[0xff, 0xd8, 0xff, 0xe1, 0xff])];
    let damaged = no(w.you.schedule(&w.g, Draft { files, ..Default::default() }, soon).await);
    assert!(damaged.starts_with("This file is damaged"), "{damaged}");
    assert_eq!((dir.files("picks").len(), dir.files("data/outbox").len()), (2, 0));
    assert!(w.you.scheduled(None, None).items.is_empty());
}

/// A notification profile holds back what others say, not that something of
/// ours didn't go: that comes, without a sound.
#[tokio::test]
async fn told_whatever_profile_is_on() {
    use guild_core::notify_profiles::{How, Op};
    let dir = Dir::new();
    let w = world(&dir).await;
    let id = w.you.change_notify_profile(&Op::Look { id: None, name: "Sleep".into(), emoji: String::new(), color: None }).unwrap().unwrap();
    w.you.change_notify_profile(&Op::On { id, how: How::Open }).unwrap();
    let mut notes = w.you.notifications();
    at(&w.you, &w.g, text("good night"), now_ms() - GRACE_MS - 1).await;
    let s = told(&mut notes).await;
    assert_eq!((s.title.as_str(), s.silent), ("Scheduled message not sent", true));
}

/// An hour late at most: later it waits, and the person decides.
#[tokio::test]
async fn a_late_one_waits_for_the_person() {
    let dir = Dir::new();
    let mut w = world(&dir).await;
    let mut notes = w.you.notifications();
    let a = at(&w.you, &w.g, text("running late"), now_ms() - GRACE_MS + 60_000).await;
    until("59 minutes late, it goes", || w.got(&w.g, "running late") == 1).await;
    assert!(w.you.reschedule(a, now_ms() + HOUR).is_err());

    let b = at(&w.you, &w.g, text("leaving in ten minutes"), now_ms() - GRACE_MS - 1).await;
    until("too late", || missed(&w.you, &w.g).is_some()).await;
    let s = told(&mut notes).await;
    assert_eq!((s.title.as_str(), s.body.as_str()), ("Scheduled message not sent", "Friends: sigcord wasn't open and connected at the time."));
    assert_eq!(missed(&w.you, &w.g).as_deref(), Some("Not sent: sigcord wasn't open and connected at the time."));
    let home = || w.you.home("", false, None).scheduled;
    assert_eq!(home().as_deref(), Some("1 scheduled message wasn't sent"));
    assert_eq!(next_alarm(&w.you), None, "nothing to wake for");
    // It stays so, across a restart too, and says so once.
    w.restart(&dir).await;
    a_while().await;
    assert_eq!(w.got(&w.g, "leaving in ten minutes"), 0);
    assert!(w.you.notes_at_start().iter().all(|n| n.shown.is_none()));
    assert!(missed(&w.you, &w.g).is_some());

    // Another time clears it.
    w.you.reschedule(b, now_ms() + HOUR).unwrap();
    assert_eq!((missed(&w.you, &w.g), w.you.home("", false, None).scheduled), (None, None));
    w.you.debug_scheduled_due(b, now_ms() - GRACE_MS - 1).unwrap();
    until("too late again", || missed(&w.you, &w.g).is_some()).await;
    // Or it goes now.
    assert_eq!(w.you.send_scheduled_now(b).unwrap().len(), 1);
    assert!(w.you.send_scheduled_now(b).is_err(), "only once, however fast it's pressed");
    until("sent", || w.got(&w.g, "leaving in ten minutes") == 1).await;
}

/// It opens after a weekend away: the person hears at the start, though
/// the app wasn't listening yet as that was found out.
#[tokio::test]
async fn late_at_the_start_is_told_once_someone_listens() {
    let dir = Dir::new();
    let mut w = world(&dir).await;
    at(&w.you, &w.g, text("see you Friday"), now_ms() + HOUR).await;
    w.you.shutdown();
    // As if its time had passed long ago meanwhile.
    {
        let s = guild_core::store::Store::open(&dir.data().join("messages.redb")).unwrap();
        let mut one = s.scheduled().remove(0);
        one.due = now_ms() - 48 * HOUR;
        s.put_scheduled(&one).unwrap();
    }
    w.restart(&dir).await;
    until("found late", || missed(&w.you, &w.g).is_some()).await;
    let told: Vec<_> = w.you.notes_at_start().into_iter().filter_map(|n| n.shown).collect();
    assert_eq!(told.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["Scheduled message not sent"]);
    assert_eq!(w.got(&w.g, "see you Friday"), 0);
}

#[tokio::test]
async fn it_waits_for_a_connection() {
    let dir = Dir::new();
    let w = world(&dir).await;
    let mut changes = w.you.subscribe();
    w.net.set_connected(&w.you_b, false);
    within("offline", async { while !matches!(changes.recv().await, Ok(Change::Connection { connected: false })) {} }).await;
    at(&w.you, &w.g, text("from the train"), now_ms()).await;
    a_while().await;
    assert_eq!((w.got(&w.g, "from the train"), missed(&w.you, &w.g)), (0, None), "waiting, not failed");
    let r = w.you.scheduled_reminders().remove(0);
    assert!(r.at <= now_ms() && r.remind_at > now_ms(), "a phone left now says so in a while");
    w.net.set_connected(&w.you_b, true);
    until("it goes", || w.got(&w.g, "from the train") == 1).await;
}

/// A backend that says when it's caught up: until then we may have been
/// removed from the chat without having heard.
#[tokio::test]
async fn nothing_goes_before_we_know_what_we_missed() {
    let dir = Dir::new();
    let net = MockNetwork::new();
    let you_b = net.account("You").telling();
    let w = with(&dir, net, you_b).await;
    at(&w.you, &w.g, text("hello again"), now_ms()).await;
    a_while().await;
    assert_eq!(w.got(&w.g, "hello again"), 0);
    w.net.set_connected(&w.you_b, true);
    until("caught up, it goes", || w.got(&w.g, "hello again") == 1).await;
}

/// Slowmode and a timeout end by themselves: it waits for that.
#[tokio::test]
async fn it_waits_out_slowmode_and_a_timeout() {
    let dir = Dir::new();
    let w = world(&dir).await;
    let (sid, ch) = w.server().await;
    let channel = w.ada.manifest(&sid).unwrap().channels[0].id.clone();
    let slow = |s: u32| ChannelEdit { slowmode: Some(s), ..Default::default() };
    w.ada.edit_channel(&sid, &channel, slow(3)).await.unwrap();
    until("slowmode is on", || w.you.manifest(&sid).is_some_and(|m| m.channels[0].slowmode == 3)).await;
    let first = w.you.start_text(&ch, "first", None).await.unwrap();
    // Slowmode doesn't stop scheduling; two at once wait for each other.
    let due = now_ms();
    at(&w.you, &ch, text("second"), due).await;
    at(&w.you, &ch, text("third"), due + 1).await;
    until("both go", || w.got(&ch, "second") == 1 && w.got(&ch, "third") == 1).await;
    let when = |t: &str| said(&w.ada, &ch, t)[0].sent_at;
    assert!(when("second") >= first + 3_000 && when("third") >= when("second") + 3_000, "each waited slowmode out");

    w.ada.edit_channel(&sid, &channel, slow(0)).await.unwrap();
    w.ada.timeout_member(&sid, &w.you.me(), Some(now_ms() + 3_000)).await.unwrap();
    until("timed out", || !may_send(&w.you, &sid, &ch)).await;
    let id = w.you.schedule(&ch, text("after the timeout"), now_ms() + HOUR).await.unwrap();
    w.you.debug_scheduled_due(id, now_ms()).unwrap();
    until("it goes once that's over", || w.got(&ch, "after the timeout") == 1).await;

    // One that outlasts the hour: it's said at once.
    w.ada.edit_channel(&sid, &channel, slow(2 * 3600)).await.unwrap();
    until("slowmode is long", || w.you.manifest(&sid).is_some_and(|m| m.channels[0].slowmode == 7200)).await;
    at(&w.you, &ch, text("never mind"), now_ms()).await;
    until("too long to wait", || missed(&w.you, &ch).is_some()).await;
    assert!(missed(&w.you, &ch).unwrap().starts_with("Not sent: slowmode is on: you can send another message in"), "{:?}", missed(&w.you, &ch));
}

/// Open to be changed, it doesn't go as it was. If its time comes
/// meanwhile, it waits, and that's said when they're done.
#[tokio::test]
async fn one_being_changed_never_goes_as_it_was() {
    let dir = Dir::new();
    let mut w = world(&dir).await;
    let mut notes = w.you.notifications();

    // Left as it was, too late.
    let a = at(&w.you, &w.g, text("old words"), now_ms() + HOUR).await;
    w.you.open_scheduled(a).unwrap();
    assert!(next_alarm(&w.you).is_some(), "left like that, a phone still says it's due");
    assert_eq!(missed(&w.you, &w.g), None);
    w.you.debug_scheduled_due(a, now_ms()).unwrap();
    a_while().await;
    assert_eq!(w.got(&w.g, "old words"), 0);
    assert_eq!(missed(&w.you, &w.g).as_deref(), Some("Not sent: its time came while you were changing it."), "marked in the list");
    assert_eq!(w.you.close_scheduled(a), Some(scheduled::PASSED_MEANWHILE.text()));
    assert_eq!(w.you.close_scheduled(a), None, "said once");
    a_while().await;
    assert_eq!(w.got(&w.g, "old words"), 0, "still theirs to send");
    assert!(notes.try_recv().map_or(true, |n| n.shown.is_none()), "they were there: no notification");
    w.you.delete_scheduled(a).unwrap();

    // Changed, too late: the new words wait too.
    let b = at(&w.you, &w.g, text("old plan"), now_ms() + HOUR).await;
    w.you.open_scheduled(b).unwrap();
    w.you.debug_scheduled_due(b, now_ms()).unwrap();
    assert!(w.you.edit_scheduled(b, "/nick x").is_err(), "refused as scheduling it would be");
    a_while().await;
    assert_eq!(w.got(&w.g, "old plan"), 0, "and still open");
    assert_eq!(w.you.edit_scheduled(b, "new **plan**").unwrap(), Some(scheduled::PASSED_MEANWHILE.text()));
    a_while().await;
    assert_eq!(w.ada.messages(&w.g, 50, None).len(), 0);
    w.you.send_scheduled_now(b).unwrap();
    until("as changed", || w.got(&w.g, "new plan") == 1).await;

    // Changed in time: it goes by itself, as changed.
    let c = at(&w.you, &w.g, text("old time"), now_ms() + HOUR).await;
    w.you.open_scheduled(c).unwrap();
    assert_eq!(w.you.edit_scheduled(c, "new time").unwrap(), None);
    w.you.debug_scheduled_due(c, now_ms()).unwrap();
    until("as changed", || w.got(&w.g, "new time") == 1).await;

    // The app dies with it open: what they'd typed is lost, and what it
    // said before may be what they didn't want sent.
    let d = at(&w.you, &w.g, text("old thought"), now_ms() + HOUR).await;
    w.you.open_scheduled(d).unwrap();
    w.restart(&dir).await;
    assert_eq!(missed(&w.you, &w.g).as_deref(), Some("Not sent: you were changing it when sigcord closed."));
    assert!(w.you.notes_at_start().iter().any(|n| n.shown.is_some()));
    w.you.debug_scheduled_due(d, now_ms()).unwrap();
    a_while().await;
    assert_eq!(w.got(&w.g, "old thought") + w.got(&w.g, "old plan") + w.got(&w.g, "old time"), 0);
    // Looked at, in time: it's on again.
    w.you.debug_scheduled_due(d, now_ms() + HOUR).unwrap();
    w.you.open_scheduled(d).unwrap();
    w.you.edit_scheduled(d, "a better thought").unwrap();
    assert_eq!(missed(&w.you, &w.g), None);
}

/// Where it was to go isn't there for us any more, or we may not write
/// there now: it isn't sent, and the person hears why.
#[tokio::test]
async fn it_isnt_sent_where_we_may_no_longer_write() {
    let dir = Dir::new();
    let w = world(&dir).await;
    let (sid, ch) = w.server().await;
    let mut notes = w.you.notifications();
    let me = w.you.me();
    let secret = "the eggplant plan";
    let acts = |g: &GroupId| w.you.scheduled(Some(g), None).items[0].actions.iter().map(|a| a.act).collect::<Vec<_>>();

    // AutoMod learned a word since. Its reason has the word; the
    // notification doesn't.
    let id = at(&w.you, &ch, text(secret), now_ms() + HOUR).await;
    w.ada.set_automod(&sid, vec!["eggplant".into()], Default::default()).await.unwrap();
    until("the filter is on", || w.you.manifest(&sid).is_some_and(|m| !m.automod.is_off())).await;
    w.you.debug_scheduled_due(id, now_ms()).unwrap();
    let s = told(&mut notes).await;
    assert_eq!(s.body, "#general · Night Owls: AutoMod blocked it.");
    assert_eq!((s.group.as_deref(), s.server.as_deref()), (Some(ch.to_base64().as_str()), Some(sid.0.as_str())), "a tap opens the chat");
    assert!(missed(&w.you, &ch).unwrap().contains("eggplant"), "the list, in the app, says which");
    assert!(acts(&ch).contains(&Act::Edit));
    w.you.delete_scheduled(id).unwrap();

    // Not allowed to post there now.
    let id = at(&w.you, &ch, text("hello"), now_ms() + HOUR).await;
    let channel = w.ada.manifest(&sid).unwrap().channels[0].id.clone();
    let quiet = Override { target: OverrideTarget::Member(me.clone()), allow: Permissions::NONE, deny: Permissions::SEND_MESSAGES };
    w.ada.edit_channel(&sid, &channel, ChannelEdit { overrides: Some(vec![quiet]), ..Default::default() }).await.unwrap();
    until("we may not", || !may_send(&w.you, &sid, &ch)).await;
    w.you.debug_scheduled_due(id, now_ms()).unwrap();
    assert_eq!(told(&mut notes).await.body, "#general · Night Owls: you don't have permission to send messages in this channel.");
    assert!(w.you.send_scheduled_now(id).is_err() && missed(&w.you, &ch).is_some(), "nor now; it stays");
    w.you.delete_scheduled(id).unwrap();

    // The thread went.
    w.ada.edit_channel(&sid, &channel, ChannelEdit { overrides: Some(vec![]), ..Default::default() }).await.unwrap();
    let root = w.ada.send_text(&ch, "about owls", None).await.unwrap();
    let t = w.ada.create_thread(&MessageRef { group: ch, author: w.ada.me(), sent_at: root }, "late night").await.unwrap();
    until("we have the thread", || w.you.threads(&ch).iter().any(|x| x.id == t) && w.you.scheduled(None, None).items.is_empty() && may_send(&w.you, &sid, &ch)).await;
    let id = at(&w.you, &ch, Draft { thread: Some(t.clone()), ..text("in there") }, now_ms() + HOUR).await;
    w.ada.delete_thread(&sid, &t).await.unwrap();
    until("the thread is gone", || w.you.threads(&ch).iter().all(|x| x.id != t)).await;
    w.you.debug_scheduled_due(id, now_ms()).unwrap();
    assert_eq!(told(&mut notes).await.body, "#general · Night Owls: the thread is gone.");
    assert_eq!(acts(&ch), [Act::Copy, Act::Delete], "nowhere to send it, or for another time");
    w.you.delete_scheduled(id).unwrap();

    // The channel went.
    let other = w.ada.create_channel(&sid, "memes", None, guild_core::manifest::ChannelKind::Text, guild_core::manifest::Visibility::Everyone).await.unwrap();
    let mg = w.ada.manifest(&sid).unwrap().channel(&other).unwrap().group.id;
    until("we're in it", || w.you.group_info(&mg).is_some_and(|i| i.members.contains(&me)) && w.you.manifest(&sid).is_some_and(|m| m.channel(&other).is_some())).await;
    let id = at(&w.you, &mg, text("a meme"), now_ms() + HOUR).await;
    w.ada.delete_channel(&sid, &other).await.unwrap();
    until("the channel is gone", || w.you.manifest(&sid).is_some_and(|m| m.channel(&other).is_none())).await;
    w.you.debug_scheduled_due(id, now_ms()).unwrap();
    assert_eq!(told(&mut notes).await.body, "#memes · Night Owls: the channel is gone, or you can't see it any more.");
    w.you.delete_scheduled(id).unwrap();

    // Kicked.
    let id = at(&w.you, &ch, text("bye"), now_ms() + HOUR).await;
    w.ada.kick(&sid, &me).await.unwrap();
    until("kicked", || w.you.manifest(&sid).is_none_or(|m| !m.members.contains_key(&me))).await;
    w.you.debug_scheduled_due(id, now_ms()).unwrap();
    assert_eq!(told(&mut notes).await.body, "#general · Night Owls: you're no longer in Night Owls.");
    let left = w.you.home("", false, None).scheduled;
    assert_eq!(left.as_deref(), Some("1 scheduled message wasn't sent"), "found from Home, its chat being gone");
    w.you.delete_scheduled(id).unwrap();

    // Taken out of a plain group.
    let theirs = w.net.account("Bo");
    let bg = theirs.create_group("Bo's", "", &[me.clone()]).await.unwrap().id;
    until("we're in Bo's", || w.you.group_info(&bg).is_some()).await;
    let id = at(&w.you, &bg, text("hey Bo"), now_ms() + HOUR).await;
    theirs.update_group(&bg, GroupChange { remove_members: vec![me.clone()], ..Default::default() }).await.unwrap();
    until("we're out", || w.you.group_info(&bg).is_none_or(|i| !i.members.contains(&me))).await;
    w.you.debug_scheduled_due(id, now_ms()).unwrap();
    assert!(told(&mut notes).await.body.ends_with("you're no longer in this group."));

    // Blocked since.
    let dm = dm_group(&w.ada.me()).unwrap();
    let id = at(&w.you, &dm, text("psst"), now_ms() + HOUR).await;
    w.you.set_blocked(&w.ada.me(), true).await.unwrap();
    w.you.debug_scheduled_due(id, now_ms()).unwrap();
    assert_eq!(told(&mut notes).await.body, "Ada: you've blocked Ada.");
    assert!(w.you.send_scheduled_now(id).is_err());

    let all: Vec<String> = [&ch, &mg, &w.g].iter().flat_map(|g| w.ada.messages(g, 50, None)).map(|m| m.body).collect();
    assert!(all.iter().all(|b| b == "about owls"), "nothing of ours went: {all:?}");
}

/// Somebody sets the clock, or it's put right: it goes once, or not at all
/// and the person is told.
#[tokio::test]
async fn the_clock_is_set_and_put_right() {
    let dir = Dir::new();
    let w = world(&dir).await;
    let mut notes = w.you.notifications();
    let hour = HOUR as i64;

    // On, past its time: it goes. Put right, before its time: not again.
    w.you.schedule(&w.g, text("half an hour on"), now_ms() + HOUR / 3).await.unwrap();
    w.you.debug_clock(hour / 2);
    until("its time by that clock", || w.got(&w.g, "half an hour on") == 1).await;
    w.you.debug_clock(0);
    a_while().await;
    w.you.debug_clock(hour / 2);
    a_while().await;
    w.you.debug_clock(0);
    assert_eq!((w.got(&w.g, "half an hour on"), w.you.scheduled(None, None).items.len()), (1, 0), "once");

    // Back a day: it waits for the day to pass, and a phone's alarm is for
    // the same moment. Put right, it goes.
    let due = now_ms() + 1_000;
    w.you.schedule(&w.g, text("a day back"), due).await.unwrap();
    w.you.debug_clock(-24 * hour);
    tokio::time::sleep(Duration::from_millis(1_100)).await;
    a_while().await;
    assert_eq!((w.got(&w.g, "a day back"), missed(&w.you, &w.g), next_alarm(&w.you)), (0, None, Some(due)));
    w.you.debug_clock(0);
    until("its time", || w.got(&w.g, "a day back") == 1).await;

    // On by a day: by that clock it's too late. They're told, and it's
    // there to send after.
    let id = w.you.schedule(&w.g, text("a day on"), now_ms() + HOUR).await.unwrap();
    w.you.debug_clock(24 * hour);
    assert_eq!(told(&mut notes).await.title, "Scheduled message not sent");
    w.you.debug_clock(0);
    a_while().await;
    assert_eq!(w.got(&w.g, "a day on"), 0);
    assert!(missed(&w.you, &w.g).is_some(), "not forgotten, nor sent after all: they've been told it wasn't");
    assert!(notes.try_recv().map_or(true, |n| n.shown.is_none()), "told once");
    w.you.reschedule(id, now_ms() + 500).unwrap();
    until("at its new time", || w.got(&w.g, "a day on") == 1).await;
    a_while().await;
    assert_eq!(["half an hour on", "a day back", "a day on"].map(|t| w.got(&w.g, t)), [1, 1, 1]);
}

/// A phone's alarm may fire twice, or as core looks by itself. All it does
/// is have core look, and however many look at once, it goes once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_alarm_that_fires_twice_sends_once() {
    let dir = Dir::new();
    let w = world(&dir).await;
    let texts: Vec<String> = (0..6).map(|n| format!("ring {n}")).collect();
    for t in &texts {
        at(&w.you, &w.g, text(t), now_ms()).await;
        let looks: Vec<_> = (0..8)
            .map(|_| {
                let c = w.you.clone();
                tokio::task::spawn_blocking(move || c.go_due())
            })
            .collect();
        for l in looks {
            l.await.unwrap();
        }
    }
    until("each is there", || texts.iter().all(|t| w.got(&w.g, t) > 0)).await;
    w.you.go_due();
    a_while().await;
    assert!(texts.iter().all(|t| w.got(&w.g, t) == 1), "{:?}", texts.iter().map(|t| w.got(&w.g, t)).collect::<Vec<_>>());
    assert!(w.you.scheduled(None, None).items.is_empty());
}

/// The clock set, the connection lost, the alarm early or twice, the app
/// closed and opened, a message opened to be changed and left: whatever
/// comes in whatever order, each goes once at the most, and one that hasn't
/// gone is there to see, in the list or failed in its chat.
#[tokio::test]
async fn once_or_there_to_see_whatever_comes() {
    for seed in 1..=10u64 {
        let dir = Dir::new();
        let mut w = world(&dir).await;
        let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut pick = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        };
        let minute = 60_000i64;
        let texts = ["in five", "in thirty", "in ninety"];
        for (t, m) in texts.iter().zip([5, 30, 90]) {
            w.you.schedule(&w.g, text(t), now_ms() + m * 60_000).await.unwrap();
        }
        let (mut clock, mut did) = (0, vec![]);
        for _ in 0..14 {
            let ids: Vec<u64> = w.you.scheduled(None, None).items.iter().map(|i| i.id).collect();
            let one = (!ids.is_empty()).then(|| ids[pick(ids.len() as u64) as usize]);
            let op = pick(9);
            did.push(op);
            match (op, one) {
                (0..=2, _) => {
                    clock = [-120, -20, 0, 6, 35, 100, 24 * 60][pick(7) as usize] * minute;
                    w.you.debug_clock(clock);
                }
                (3, _) => w.net.set_connected(&w.you_b, false),
                (4, _) => w.net.set_connected(&w.you_b, true),
                (5, _) => {
                    w.you.go_due();
                    w.you.go_due();
                }
                (6, Some(id)) => drop(w.you.open_scheduled(id)),
                (7, Some(id)) => drop(w.you.close_scheduled(id)),
                (8, _) => {
                    w.restart(&dir).await;
                    w.you.debug_clock(clock);
                }
                _ => {}
            }
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
        w.net.set_connected(&w.you_b, true);
        until("nothing under way", || w.you.sends_going() == 0).await;
        for t in texts {
            let here = w.you.scheduled(None, None).items.iter().filter(|i| i.source == t).count();
            let (got, ours) = (w.got(&w.g, t), said(&w.you, &w.g, t).len());
            assert!(got <= 1 && here <= 1, "seed {seed}, {t}: came {got} times, listed {here}; {did:?}");
            assert!(got == 0 || here == 0, "seed {seed}, {t}: gone, and still to go; {did:?}");
            assert!(here + ours > 0, "seed {seed}, {t}: lost; {did:?}");
        }
    }
}

/// Its 1:1 chat is deleted on another device of ours: it isn't sent into a
/// chat the person has done away with, nor dropped without a word.
#[tokio::test]
async fn a_chat_deleted_on_another_device() {
    let dir = Dir::new();
    let w = world(&dir).await;
    let mut notes = w.you.notifications();
    let dm = dm_group(&w.ada.me()).unwrap();
    let mine = dm_group(&w.you.me()).unwrap();
    w.you.send_text(&dm, "hello", None).await.unwrap();
    let id = at(&w.you, &dm, text("psst"), now_ms() + HOUR).await;
    let phone = Client::start(Arc::new(w.net.link_device(&w.you_b)), opts(None)).await;
    phone.answer_request(&dm, RequestAnswer::Delete).await.unwrap();
    until("deleted here too", || w.you.messages(&dm, 50, None).is_empty()).await;
    assert_eq!(w.you.scheduled(None, None).items.len(), 1, "still there");
    w.you.debug_scheduled_due(id, now_ms()).unwrap();
    assert_eq!(told(&mut notes).await.body, "Ada: you've deleted this chat since.");
    a_while().await;
    assert!(said(&w.ada, &mine, "psst").is_empty());
    assert!(w.you.home("", false, None).scheduled.is_some(), "found from Home");
    // Theirs to say: put off, it goes.
    w.you.reschedule(id, now_ms() + 300).unwrap();
    until("as they said since", || said(&w.ada, &mine, "psst").len() == 1).await;
}

/// The app dies while it copies the files picked: they're lost, but not
/// what was typed, and the person hears of both.
#[tokio::test]
async fn a_crash_as_its_files_are_copied() {
    let dir = Dir::new();
    let mut w = world(&dir).await;
    at(&w.you, &w.g, Draft { files: vec![dir.pick("a.pdf", b"%PDF")], ..text("have a look") }, now_ms() + HOUR).await;
    at(&w.you, &w.g, Draft { files: vec![dir.pick("b.pdf", b"%PDF")], ..Default::default() }, now_ms() + HOUR).await;
    w.you.shutdown();
    {
        let s = guild_core::store::Store::open(&dir.data().join("messages.redb")).unwrap();
        for mut one in s.scheduled() {
            one.making = true;
            s.put_scheduled(&one).unwrap();
        }
    }
    w.restart(&dir).await;
    let told: Vec<_> = w.you.notes_at_start().into_iter().filter_map(|n| n.shown).map(|s| s.body).collect();
    assert_eq!(told, ["Friends: sigcord closed while copying its files. Add them again."; 2]);
    let items = w.you.scheduled(None, None).items;
    assert_eq!(items.iter().map(|i| (i.source.as_str(), i.message.attachments.len())).collect::<Vec<_>>(), [("have a look", 0)], "the other said nothing");
    assert_eq!(items[0].missed.as_deref(), Some("Not sent: sigcord closed while copying its files. Add them again."));
    assert!(dir.files("data/outbox").is_empty());
    w.restart(&dir).await;
    assert!(w.you.notes_at_start().iter().all(|n| n.shown.is_none()), "told once");
    w.you.send_scheduled_now(items[0].id).unwrap();
    until("as it is", || w.got(&w.g, "have a look") == 1).await;
}

/// A record that can't be read back never goes. The person is notified
/// once, with the chat if that much is left, and Home says so until they've
/// seen it there. It's put aside rather than deleted, and the others are as
/// they were.
#[tokio::test]
async fn one_that_cant_be_read_is_told_once_and_kept_aside() {
    let dir = Dir::new();
    let mut w = world(&dir).await;
    let fine = at(&w.you, &w.g, text("still here"), now_ms() + HOUR).await;
    let known = format!(r#"{{"group":"{}","title":"Friends","draft":{{"text":7,"note":"the secret"}},"due":1}}"#, w.g.to_base64()).into_bytes();
    let put = |id: u64, record: &[u8]| guild_core::store::Store::open(&dir.data().join("messages.redb")).unwrap().debug_put_scheduled(id, record).unwrap();
    w.you.shutdown();
    put(5, &known);
    put(6, b"\0\0");
    w.restart(&dir).await;
    // The app died before anyone listened: the next start still says it.
    w.restart(&dir).await;
    let told: Vec<_> = w.you.notes_at_start().into_iter().filter_map(|n| n.shown).collect();
    let mut said: Vec<_> = told.iter().map(|s| (s.body.as_str(), s.group.clone())).collect();
    said.sort();
    assert_eq!(said, [("Friends: it couldn't be read, so it won't be sent.", Some(w.g.to_base64())), ("It couldn't be read, so it won't be sent.", None)]);
    assert!(told.iter().all(|s| s.title == "Scheduled message not sent"));
    assert_eq!(w.you.scheduled(None, None).items.iter().map(|i| i.id).collect::<Vec<_>>(), [fine]);
    let home = |c: &Client| c.home("", false, None).scheduled;
    assert_eq!(home(&w.you).as_deref(), Some("2 scheduled messages weren't sent"));
    w.restart(&dir).await;
    assert!(w.you.notes_at_start().iter().all(|n| n.shown.is_none()), "notified once");
    // With notifications off, that was nothing: Home says so still.
    assert_eq!(home(&w.you).as_deref(), Some("2 scheduled messages weren't sent"));
    let mut lines = w.you.scheduled(None, None).unreadable;
    lines.sort();
    assert_eq!(lines, ["A scheduled message couldn't be read, so it won't be sent.", "Friends: a scheduled message couldn't be read, so it won't be sent."]);
    let there = w.you.scheduled(Some(&w.g), None);
    assert_eq!((there.bar.as_str(), there.alert, there.unreadable.len()), ("1 message scheduled", false, 0));
    // Seen: not again, now or later.
    w.you.unreadable_seen();
    assert_eq!((home(&w.you), w.you.scheduled(None, None).unreadable.len()), (None, 0));
    w.restart(&dir).await;
    assert_eq!(home(&w.you), None);
    assert!(w.you.notes_at_start().iter().all(|n| n.shown.is_none()));
    w.you.shutdown();
    let store = guild_core::store::Store::open(&dir.data().join("messages.redb")).unwrap();
    assert_eq!(store.debug_unreadable(), [(5, known), (6, b"\0\0".to_vec())]);
    assert_eq!(store.scheduled().len(), 1);
    drop(store);
    w.restart(&dir).await;
    w.you.send_scheduled_now(fine).unwrap();
    until("the other goes", || w.got(&w.g, "still here") == 1).await;
}

/// Seen on Home before any app took the notification: put aside all the
/// same, and not said at the next start.
#[tokio::test]
async fn one_that_cant_be_read_can_be_seen_first() {
    let dir = Dir::new();
    let mut w = world(&dir).await;
    w.you.shutdown();
    guild_core::store::Store::open(&dir.data().join("messages.redb")).unwrap().debug_put_scheduled(5, b"junk").unwrap();
    w.restart(&dir).await;
    w.you.unreadable_seen();
    w.restart(&dir).await;
    assert!(w.you.notes_at_start().iter().all(|n| n.shown.is_none()));
    assert_eq!(w.you.home("", false, None).scheduled, None);
    w.you.shutdown();
    let store = guild_core::store::Store::open(&dir.data().join("messages.redb")).unwrap();
    assert_eq!(store.debug_unreadable(), [(5, b"junk".to_vec())]);
}

/// View once is about files: with none, it's the text that goes. (Handed
/// over as no message at all, it was gone without a word.)
#[tokio::test]
async fn view_once_without_files_is_a_message() {
    let dir = Dir::new();
    let w = world(&dir).await;
    at(&w.you, &w.g, Draft { view_once: true, ..text("just words") }, now_ms()).await;
    until("it goes", || w.got(&w.g, "just words") == 1).await;
}

/// The app dies as it goes: like any send then, it's in the chat, failed,
/// and never goes again by itself. Nor from the schedule.
#[tokio::test]
async fn a_crash_as_it_goes_never_sends_it_twice() {
    let dir = Dir::new();
    let mut w = world(&dir).await;
    w.net.trouble_sends(&w.you.me(), &[(Duration::from_secs(20), true)]);
    at(&w.you, &w.g, text("only once"), now_ms()).await;
    until("on its way", || !w.you.sending(&w.g).is_empty()).await;
    assert!(w.you.scheduled(None, None).items.is_empty(), "the outbox has it now");
    w.restart(&dir).await;
    let (sent_at, v) = w.you.sending(&w.g).remove(0);
    assert!(v.failed());
    assert!(w.you.scheduled(None, None).items.is_empty());
    let told: Vec<_> = w.you.notes_at_start().into_iter().filter_map(|n| n.shown).map(|s| s.body).collect();
    assert_eq!(told, ["Friends: sigcord closed while sending it. Open the chat to try again."]);
    a_while().await;
    assert_eq!(w.got(&w.g, "only once"), 0, "not by itself");
    w.restart(&dir).await;
    assert!(w.you.notes_at_start().iter().all(|n| n.shown.is_none()), "told once");
    w.you.retry_send(&w.g, sent_at).unwrap();
    until("Ada has it, under its first timestamp", || said(&w.ada, &w.g, "only once").iter().any(|m| m.sent_at == sent_at)).await;
    assert_eq!(w.got(&w.g, "only once"), 1);
}

/// It went, and Signal didn't take it: nobody may be looking at the chat.
#[tokio::test]
async fn a_failure_on_its_way_is_told() {
    let dir = Dir::new();
    let w = world(&dir).await;
    let mut notes = w.you.notifications();
    w.net.fail_sends(&w.you.me(), 1);
    at(&w.you, &w.g, text("hm"), now_ms()).await;
    assert_eq!(told(&mut notes).await.body, "Friends: open the chat to try again.");
    let (sent_at, _) = w.you.sending(&w.g).remove(0);
    // Pressed by the person, it's theirs to see fail.
    w.net.fail_sends(&w.you.me(), 1);
    w.you.retry_send(&w.g, sent_at).unwrap();
    until("failed again", || w.you.sending(&w.g)[0].1.failed()).await;
    a_while().await;
    assert!(notes.try_recv().map_or(true, |n| n.shown.is_none()));
}

/// The chat's disappearing timer is the one when it goes.
#[tokio::test]
async fn the_timer_is_the_one_when_it_goes() {
    let dir = Dir::new();
    let w = world(&dir).await;
    let id = at(&w.you, &w.g, text("fleeting"), now_ms() + HOUR).await;
    w.net.set_disappearing_timer(&w.g, Some(3600));
    until("we hear of it", || w.you.group_info(&w.g).is_some_and(|i| i.disappearing_timer == Some(3600))).await;
    w.you.debug_scheduled_due(id, now_ms()).unwrap();
    until("it goes, to disappear", || said(&w.ada, &w.g, "fleeting").iter().any(|m| m.expires_in == Some(3600))).await;
}

/// A backup doesn't have them, and who's about to make one hears so.
#[tokio::test]
async fn backups_leave_them_and_say_so() {
    let dir = Dir::new();
    let w = world(&dir).await;
    assert_eq!(w.you.scheduled_leaving(Leaving::Backup), None);
    assert_eq!(w.you.scheduled_leaving(Leaving::Relink), Some(guild_core::asks::link_again_confirm()));
    at(&w.you, &w.g, text("later"), now_ms() + HOUR).await;
    at(&w.you, &w.g, text("and later"), now_ms() + 2 * HOUR).await;
    assert_eq!(w.you.scheduled_leaving(Leaving::Backup).unwrap().title, "2 scheduled messages aren't in the backup");
    assert_eq!(w.you.scheduled_leaving(Leaving::Move).unwrap().title, "2 scheduled messages won't come along");

    let file = dir.0.join("owls.sgbackup");
    let key = w.you.export_backup(&file).await.unwrap();
    let new = dir.0.join("new");
    std::fs::create_dir_all(&new).unwrap();
    Client::restore_backup(&file, &key, &new, &w.you.me(), &guild_core::at_rest::Vault::plain()).unwrap();
    let there = Client::start(Arc::new(w.net.link_device(&w.you_b)), opts(Some(&new))).await;
    assert!(there.scheduled(None, None).items.is_empty());
    assert_eq!(w.you.scheduled(None, None).items.len(), 2, "and they're still here");
}

/// A 1:1 chat deleted here takes them along; and with nothing kept on
/// disk (the desktop's demo) they work, and leave no files.
#[tokio::test]
async fn deleted_with_the_chat_and_without_a_data_folder() {
    let net = MockNetwork::new();
    let (you_b, ada_b) = (net.account("You"), net.account("Ada"));
    let you = Client::start(Arc::new(you_b), opts(None)).await;
    let ada = Client::start(Arc::new(ada_b), opts(None)).await;
    let dm = dm_group(&ada.me()).unwrap();
    let dir = Dir::new();
    let file = dir.pick("a.pdf", b"%PDF");
    let id = you.schedule(&dm, Draft { files: vec![file.clone()], ..text("psst") }, now_ms() + HOUR).await.unwrap();
    let copy = std::env::temp_dir().join("signal-guilds-scheduled/outbox").join(format!("{id}-0"));
    assert!(copy.exists() && Path::new(&file).exists());
    assert!(you.delete_chat_ask(&dm, "Ada").body.ends_with("The message scheduled in it goes too, without being sent."), "said before");
    you.delete_chat(&dm);
    assert!(you.scheduled(None, None).items.is_empty() && !copy.exists());

    let id = you.schedule(&dm, Draft { files: vec![file], ..text("psst") }, now_ms() + HOUR).await.unwrap();
    you.debug_scheduled_due(id, now_ms()).unwrap();
    let mine = dm_group(&you.me()).unwrap();
    until("Ada has it", || said(&ada, &mine, "psst").iter().any(|m| m.attachments.len() == 1)).await;
    let id = you.schedule(&dm, text("another"), now_ms() + HOUR).await.unwrap();
    assert!(id > 0);
    you.shutdown();
}
