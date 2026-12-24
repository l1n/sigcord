//! A chat's notification goes when the chat is read somewhere else (see
//! docs/design/notifications.md, Read somewhere else): on another device of
//! the account, or here by another way than opening it. Two devices of one
//! account on the mock network, each with the notifications an app of ours
//! would have up.

use guild_core::backend::{Backend, OutgoingMessage};
use guild_core::client::{Client, ClientOptions};
use guild_core::control::ReactionEmoji;
use guild_core::ids::*;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::notify_fold::{self, FoldState, Folded, Shown, ELSEWHERE_MS, PER_CHAT_MS};
use guild_core::views::Notification;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::broadcast::Receiver;

mod support;
use support::*;

async fn client(b: MockBackend, dir: Option<PathBuf>) -> Client {
    Client::start(Arc::new(b), ClientOptions { data_dir: dir, ..Default::default() }).await
}

/// What an app does with core's notifications, on a clock of its own: each
/// `look` is a gathering's end, long enough after the last to alert again.
struct Shade {
    notes: Receiver<Notification>,
    state: FoldState,
    now: u64,
    up: BTreeMap<String, Shown>,
    /// How many times it alerted.
    alerts: usize,
}

impl Shade {
    fn of(c: &Client) -> Shade {
        Shade { notes: c.notifications(), state: Default::default(), now: 1_000_000, up: Default::default(), alerts: 0 }
    }

    /// Fold what came (`and` first) and do as core says.
    fn look_with(&mut self, and: Vec<Notification>) -> Folded {
        self.now += PER_CHAT_MS;
        self.fold(and)
    }

    fn fold(&mut self, and: Vec<Notification>) -> Folded {
        let batch = and.into_iter().chain(std::iter::from_fn(|| self.notes.try_recv().ok())).collect();
        let f = notify_fold::fold(&mut self.state, batch, None, self.now);
        for tag in &f.gone {
            self.up.remove(tag);
        }
        for s in &f.shown {
            if s.quiet {
                assert!(self.up.contains_key(&s.tag), "quiet, with none up: {s:?}");
            } else {
                self.alerts += 1;
            }
            self.up.insert(s.tag.clone(), s.clone());
        }
        f
    }

    /// (Chat, what it says) of all that's up, by chat, once nothing waits.
    fn look(&mut self) -> Vec<(String, String)> {
        let mut f = self.look_with(vec![]);
        while let Some(at) = f.wake_at {
            assert!(at > self.now && at <= self.now + ELSEWHERE_MS);
            self.now = at;
            f = self.fold(vec![]);
        }
        self.says()
    }

    /// The same at a gathering's end `ms` after the last, whatever waits.
    fn glance(&mut self, ms: u64) -> Vec<(String, String)> {
        self.now += ms;
        self.fold(vec![]);
        self.says()
    }

    fn says(&self) -> Vec<(String, String)> {
        let mut up: Vec<_> = self.up.values().map(|s| (s.chat.clone(), s.body.clone())).collect();
        up.sort();
        up
    }
}

fn says(chat: &str, body: &str) -> (String, String) {
    (chat.to_string(), body.to_string())
}

/// You on this computer, and Ada and Bo, in two groups.
struct World {
    net: MockNetwork,
    you_b: MockBackend,
    you: Client,
    ada_b: MockBackend,
    ada: Client,
    friends: GroupId,
    family: GroupId,
}

async fn world(dir: Option<PathBuf>) -> World {
    let net = MockNetwork::new();
    let (you_b, ada_b) = (net.account("You"), net.account("Ada"));
    let (you, ada) = (client(you_b.clone(), dir).await, client(ada_b.clone(), None).await);
    let friends = ada_b.create_group("Friends", "", &[you.me()]).await.unwrap().id;
    let family = ada_b.create_group("Family", "", &[you.me()]).await.unwrap().id;
    let w = World { net, you_b, you, ada_b, ada, friends, family };
    until("you're in both", || chats(&w.you) == 2 && chats(&w.ada) == 2).await;
    w
}

fn chats(c: &Client) -> usize {
    c.channels(guild_core::HOME).categories.iter().flat_map(|k| &k.channels).count()
}

fn unread(c: &Client, g: &GroupId) -> u32 {
    c.channels(guild_core::HOME).categories.iter().flat_map(|k| &k.channels).find(|v| v.group == g.to_base64()).map_or(0, |v| v.unread)
}

fn has(c: &Client, g: &GroupId, at: u64) -> bool {
    c.messages(g, 50, None).iter().any(|m| m.sent_at == at)
}

/// Read on one of the account's devices, a chat's notification goes on the
/// other; the other chats' stay.
#[tokio::test]
async fn a_read_on_one_device_takes_the_notification_down_on_the_other() {
    let w = world(None).await;
    let phone = client(w.net.link_device(&w.you_b), None).await;
    until("the phone has both chats", || chats(&phone) == 2).await;
    let (mut here, mut there) = (Shade::of(&w.you), Shade::of(&phone));
    w.ada.send_text(&w.friends, "hi", None).await.unwrap();
    let t = w.ada.send_text(&w.friends, "anyone up?", None).await.unwrap();
    let f = w.ada.send_text(&w.family, "dinner?", None).await.unwrap();
    until("both devices have all three", || [&w.you, &phone].iter().all(|c| has(c, &w.friends, t) && has(c, &w.family, f))).await;
    let both = [says("Family", "Ada: dinner?"), says("Friends", "Ada: anyone up? (+1 more)")];
    assert_eq!(here.look(), both);
    assert_eq!(there.look(), both);

    phone.mark_read(&w.friends);
    until("read here too", || unread(&w.you, &w.friends) == 0).await;
    assert_eq!(here.look(), [says("Family", "Ada: dinner?")]);
    assert_eq!(there.look(), [says("Family", "Ada: dinner?")], "and there, where it wasn't by a press on it");

    // The next message is a new notification, counted afresh.
    let t = w.ada.send_text(&w.friends, "nobody?", None).await.unwrap();
    until("it comes", || has(&w.you, &w.friends, t)).await;
    assert_eq!(here.look()[1], says("Friends", "Ada: nobody?"));

    // Writing from the phone reads the chat too, as in Signal.
    let t = phone.send_text(&w.friends, "me", None).await.unwrap();
    until("the phone's message is here", || has(&w.you, &w.friends, t)).await;
    assert_eq!(here.look(), [says("Family", "Ada: dinner?")]);
}

/// Signal's own app on the phone reads as its person scrolls: some of a
/// chat, then the rest. What's left is counted again without alerting, and
/// a message read while it was still being gathered never shows.
#[tokio::test]
async fn a_phone_that_reads_part_of_a_chat_leaves_the_rest_up() {
    let w = world(None).await;
    let mut here = Shade::of(&w.you);
    let mut at = vec![];
    for text in ["one", "two", "three", "four"] {
        at.push(w.ada.send_text(&w.friends, text, None).await.unwrap());
    }
    until("all four", || has(&w.you, &w.friends, at[3])).await;
    assert_eq!(here.look(), [says("Friends", "Ada: four (+3 more)")]);
    let read = |times: &[u64]| w.net.read_sync(&w.you.me(), &times.iter().map(|t| (w.ada.me(), *t)).collect::<Vec<_>>());

    read(&at[..2]);
    until("two are read", || unread(&w.you, &w.friends) == 2).await;
    assert_eq!(here.look(), [says("Friends", "Ada: four (+1 more)")]);
    assert_eq!(here.up[&w.friends.to_base64()].messages.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["three", "four"]);
    assert_eq!(here.alerts, 1, "the same notification, not another");

    // The rest, with a fifth that came just before: neither is up after.
    at.push(w.ada.send_text(&w.friends, "five", None).await.unwrap());
    until("the fifth", || has(&w.you, &w.friends, at[4])).await;
    read(&at[2..]);
    until("all read", || unread(&w.you, &w.friends) == 0).await;
    assert_eq!(here.look(), []);
    assert_eq!(here.alerts, 1);
}

/// The read can come first: its message had to be sent again, say. It's
/// read as it comes, with no notification, and its timer runs.
#[tokio::test]
async fn a_read_that_comes_before_its_message() {
    let w = world(None).await;
    let mut here = Shade::of(&w.you);
    let first = w.ada.send_text(&w.friends, "first", None).await.unwrap();
    until("the first", || has(&w.you, &w.friends, first)).await;
    assert_eq!(here.look(), [says("Friends", "Ada: first")]);

    let late = first + 1;
    w.net.read_sync(&w.you.me(), &[(w.ada.me(), late)]);
    w.ada_b.send(&w.friends, OutgoingMessage { body: "late".into(), sent_at: Some(late), expire_timer: Some(3600), ..Default::default() }).await.unwrap();
    until("the late one", || has(&w.you, &w.friends, late)).await;
    assert_eq!(unread(&w.you, &w.friends), 0);
    assert_eq!(here.look(), [], "never up, and the first is read with it");
    assert_eq!(here.alerts, 1);
    let m = w.you.messages(&w.friends, 5, None).into_iter().find(|m| m.sent_at == late).unwrap();
    assert!(m.expires_at.is_some(), "read, so it counts down");
}

/// Here, by a way other than opening the chat.
#[tokio::test]
async fn every_other_way_to_read_a_chat_here() {
    let w = world(None).await;
    let sid = w.ada.create_server("Night Owls", None).await.unwrap();
    w.ada.invite(&sid, &w.you.me(), true).await.unwrap();
    let general = w.ada.manifest(&sid).unwrap().channels[0].group.id;
    until("you're in the server", || w.you.channels(sid.as_str()).categories.iter().flat_map(|k| &k.channels).any(|c| c.group == general.to_base64() && c.joined)).await;
    let mut here = Shade::of(&w.you);
    let me = w.you.me().0;
    let say = async |g: &GroupId, text: String| {
        let at = w.ada.send_text(g, &text, None).await.unwrap();
        until("it comes", || has(&w.you, g, at)).await;
        at
    };

    // A menu's Mark As Read, and a whole server's.
    say(&w.friends, "one".into()).await;
    say(&general, "two".into()).await;
    assert_eq!(here.look().len(), 2);
    w.you.mark_read(&w.friends);
    assert_eq!(here.look(), [says("#general · Night Owls", "Ada: two")]);
    assert_eq!(w.you.mark_server_read(sid.as_str()), 1);
    assert_eq!(here.look(), []);

    // The inbox's Mark all read.
    say(&general, format!("<@{me}> look")).await;
    say(&w.friends, "no mention".into()).await;
    assert_eq!(here.look().len(), 2);
    assert_eq!(w.you.mark_inbox_read().await, 1);
    assert_eq!(here.look(), [says("Friends", "Ada: no mention")]);

    // Acting in the chat: a reaction.
    let at = say(&w.friends, "react to this".into()).await;
    assert_eq!(here.look(), [says("Friends", "Ada: react to this (+1 more)")]);
    w.you.react(&MessageRef { group: w.friends, author: w.ada.me(), sent_at: at }, ReactionEmoji::Unicode("👍".into()), true).await.unwrap();
    assert_eq!(here.look(), []);

    // Muting it isn't reading it: in Signal's apps neither takes it down.
    say(&w.friends, "still here".into()).await;
    assert_eq!(here.look(), [says("Friends", "Ada: still here")]);
    let mut s = w.you.notify_setting(&w.friends.to_base64());
    s.muted_until = Some(u64::MAX);
    w.you.set_notify(&w.friends.to_base64(), s);
    assert_eq!(here.look(), [says("Friends", "Ada: still here")]);
}

/// Many chats at once are one notification, which goes with the last of
/// them, wherever each is read.
#[tokio::test]
async fn a_burst_read_elsewhere_takes_its_summary_down() {
    let w = world(None).await;
    let mut groups = vec![w.friends, w.family];
    for i in 0..4 {
        groups.push(w.ada_b.create_group(&format!("Club {i}"), "", &[w.you.me()]).await.unwrap().id);
    }
    until("you're in all", || chats(&w.you) == 6 && chats(&w.ada) == 6).await;
    let mut here = Shade::of(&w.you);
    let mut at = vec![];
    for g in &groups {
        at.push(w.ada.send_text(g, "hi", None).await.unwrap());
    }
    until("all six", || groups.iter().zip(&at).all(|(g, t)| has(&w.you, g, *t))).await;
    here.look();
    assert_eq!(here.up.keys().collect::<Vec<_>>(), ["summary"]);
    let read = |times: &[u64]| w.net.read_sync(&w.you.me(), &times.iter().map(|t| (w.ada.me(), *t)).collect::<Vec<_>>());
    read(&at[..5]);
    until("five are read", || groups[..5].iter().all(|g| unread(&w.you, g) == 0)).await;
    here.look();
    assert_eq!(here.up.keys().collect::<Vec<_>>(), ["summary"], "one of its chats is unread still");
    read(&at[5..]);
    until("the sixth", || unread(&w.you, &groups[5]) == 0).await;
    assert_eq!(here.look(), []);
}

/// A notification can be up from before the app was closed or ended; all
/// that's known of it then is its chat. It goes when the phone's read
/// reaches us, whether that comes while we listen or was through first.
#[tokio::test]
async fn one_left_up_by_the_last_run_goes_when_its_chat_was_read() {
    let dir = std::env::temp_dir().join(format!("sg-read-elsewhere-{}", uuid::Uuid::new_v4().simple()));
    let w = world(Some(dir.clone())).await;
    let mut here = Shade::of(&w.you);
    let f = w.ada.send_text(&w.friends, "hi", None).await.unwrap();
    let d = w.ada.send_text(&w.family, "dinner?", None).await.unwrap();
    until("both", || has(&w.you, &w.friends, f) && has(&w.you, &w.family, d)).await;
    assert_eq!(here.look().len(), 2);
    let left = here.up.clone();
    w.you.save_now();
    w.you.shutdown();

    // The next run knows nothing of what's up. The first chat's read was
    // waiting for us, and is through before the app listens.
    let phone_read = |at: u64| w.net.read_sync(&w.you.me(), &[(w.ada.me(), at)]);
    let again_b = w.net.link_device(&w.you_b);
    phone_read(f);
    let you = client(again_b, Some(dir.clone())).await;
    until("the first chat's read is through", || unread(&you, &w.friends) == 0).await;
    let mut here = Shade { up: left, ..Shade::of(&you) };
    let starting = you.notes_at_start();
    here.look_with(starting);
    assert_eq!(here.look(), [says("Family", "Ada: dinner?")]);
    // The other's, while it listens.
    phone_read(d);
    until("the second", || unread(&you, &w.family) == 0).await;
    assert_eq!(here.look(), []);
    you.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// With the phone in use a message waits here for five seconds, counted as
/// unread at once: read there meanwhile it never shows, else it alerts.
#[tokio::test]
async fn with_the_phone_in_use_a_message_waits_here() {
    let w = world(None).await;
    let phone = client(w.net.link_device(&w.you_b), None).await;
    until("the phone has both chats", || chats(&phone) == 2).await;
    let (mut here, mut there) = (Shade::of(&w.you), Shade::of(&phone));
    // Nobody has used the phone yet; and reading here isn't using it.
    let at = w.ada.send_text(&w.friends, "one", None).await.unwrap();
    until("both have it", || has(&w.you, &w.friends, at) && has(&phone, &w.friends, at)).await;
    assert_eq!(here.glance(PER_CHAT_MS), [says("Friends", "Ada: one")]);
    assert_eq!(there.glance(PER_CHAT_MS).len(), 1);
    w.you.mark_read(&w.friends);
    until("the phone hears", || unread(&phone, &w.friends) == 0).await;
    let at = w.ada.send_text(&w.family, "two", None).await.unwrap();
    until("both have it", || has(&w.you, &w.family, at) && has(&phone, &w.family, at)).await;
    assert_eq!(here.glance(PER_CHAT_MS), [says("Family", "Ada: two")], "this computer is the one in use");
    assert_eq!(there.glance(PER_CHAT_MS), [], "so the phone waits");
    assert_eq!(unread(&phone, &w.family), 1, "its count doesn't");
    assert_eq!(there.glance(ELSEWHERE_MS - 1), []);
    assert_eq!(there.glance(1), [says("Family", "Ada: two")]);
    assert_eq!(there.alerts, 2, "as loud as any");

    // Now the phone reads it, and the next in Friends too, in time.
    phone.mark_read(&w.family);
    until("read here", || unread(&w.you, &w.family) == 0).await;
    let at = w.ada.send_text(&w.friends, "three", None).await.unwrap();
    until("both have it", || has(&w.you, &w.friends, at) && has(&phone, &w.friends, at)).await;
    let before = here.alerts;
    assert_eq!(here.glance(PER_CHAT_MS), []);
    assert_eq!(app_badge(&w.you), 1);
    phone.mark_read(&w.friends);
    until("read here", || unread(&w.you, &w.friends) == 0).await;
    assert_eq!(here.glance(4_000), []);
    assert_eq!(here.look(), []);
    assert_eq!(here.alerts, before, "never shown");
}

fn app_badge(c: &Client) -> u32 {
    c.app_badge()
}

/// What our app on the phone does by itself doesn't make the phone in use;
/// a message written there does.
#[tokio::test]
async fn only_what_someone_does_there_counts() {
    let w = world(None).await;
    let phone = client(w.net.link_device(&w.you_b), None).await;
    let sid = phone.create_server("Night Owls", None).await.unwrap();
    until("the server is here", || w.you.servers().iter().any(|s| s.id == sid.0)).await;
    let mut here = Shade::of(&w.you);
    let at = w.ada.send_text(&w.friends, "one", None).await.unwrap();
    until("it comes", || has(&w.you, &w.friends, at)).await;
    assert_eq!(here.glance(PER_CHAT_MS).len(), 1, "a server's upkeep is the app's own");
    let at = phone.send_text(&w.family, "dinner?", None).await.unwrap();
    until("ours is here", || has(&w.you, &w.family, at)).await;
    let at = w.ada.send_text(&w.family, "yes", None).await.unwrap();
    until("it comes", || has(&w.you, &w.family, at)).await;
    assert_eq!(here.glance(PER_CHAT_MS).len(), 1, "Family's waits");
    assert_eq!(here.glance(ELSEWHERE_MS).len(), 2);
}

/// The app ends while a message waits: the next run shows it, once, unless
/// it was read by then.
#[tokio::test]
async fn a_message_still_waiting_when_the_app_ends_is_not_lost() {
    let dir = std::env::temp_dir().join(format!("sg-waiting-{}", uuid::Uuid::new_v4().simple()));
    let w = world(Some(dir.clone())).await;
    let shown = w.ada.send_text(&w.friends, "before", None).await.unwrap();
    until("the first", || has(&w.you, &w.friends, shown)).await;
    let mut here = Shade::of(&w.you);
    w.net.read_sync(&w.you.me(), &[(w.ada.me(), shown)]);
    until("the phone read it", || unread(&w.you, &w.friends) == 0).await;
    let one = w.ada.send_text(&w.friends, "one", None).await.unwrap();
    let two = w.ada.send_text(&w.family, "two", None).await.unwrap();
    until("both", || has(&w.you, &w.friends, one) && has(&w.you, &w.family, two)).await;
    assert_eq!(here.glance(PER_CHAT_MS), []);
    w.you.save_now();
    w.you.shutdown();

    let you = client(w.net.link_device(&w.you_b), Some(dir.clone())).await;
    w.net.read_sync(&you.me(), &[(w.ada.me(), one)]);
    until("the first was read since", || unread(&you, &w.friends) == 0).await;
    let mut here = Shade::of(&you);
    let starting = you.notes_at_start();
    here.look_with(starting);
    assert_eq!(here.says(), [says("Family", "Ada: two")]);
    assert_eq!(here.alerts, 1);
    assert!(you.notes_at_start().iter().all(|n| n.read.is_some()), "once");
    you.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A read whose message, or whose edit, is on the other side of a restart.
#[tokio::test]
async fn reads_that_wait_or_name_an_edit_outlast_a_restart() {
    let dir = std::env::temp_dir().join(format!("sg-early-{}", uuid::Uuid::new_v4().simple()));
    let w = world(Some(dir.clone())).await;
    let at = w.ada.send_text(&w.friends, "helo", None).await.unwrap();
    until("it comes", || has(&w.you, &w.friends, at)).await;
    // Told apart from the message's own time, as an iPhone names it.
    let phone = w.net.link_device(&w.you_b);
    w.ada.edit_message(&w.friends, at, "hello").await.unwrap();
    until("edited", || w.you.messages(&w.friends, 5, None).iter().any(|m| m.body == "hello")).await;
    let edit = phone.drain().into_iter().find_map(|e| match e {
        guild_core::BackendEvent::Message { edit_of: Some(_), sent_at, .. } => Some(sent_at),
        _ => None,
    });
    let (edit, late) = (edit.expect("the edit's time"), at + 1);
    w.net.read_sync(&w.you.me(), &[(w.ada.me(), late)]);
    // Whatever follows it is here once it is.
    let last = w.ada.send_text(&w.family, "x", None).await.unwrap();
    until("through", || has(&w.you, &w.family, last)).await;
    w.you.save_now();
    w.you.shutdown();

    let you = client(w.net.link_device(&w.you_b), Some(dir.clone())).await;
    assert_eq!(unread(&you, &w.friends), 1);
    w.net.read_sync(&you.me(), &[(w.ada.me(), edit)]);
    until("read by its edit", || unread(&you, &w.friends) == 0).await;
    let mut here = Shade::of(&you);
    w.ada_b.send(&w.friends, OutgoingMessage { body: "late".into(), sent_at: Some(late), ..Default::default() }).await.unwrap();
    until("the late one", || has(&you, &w.friends, late)).await;
    assert_eq!((unread(&you, &w.friends), here.look()), (0, vec![]));
    you.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}
