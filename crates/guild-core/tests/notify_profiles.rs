//! Notification profiles (see DESIGN.md, Notification profiles) on the mock
//! network: what one that's on holds back and lets through, for each kind
//! of thing that notifies, and that our devices and Signal's storage agree
//! on which it is.

use guild_core::backend::{BackendEvent, CallSignal, CallUpdate};
use guild_core::client::{Client, ClientOptions, EventSpec};
use guild_core::control::ReactionEmoji;
use guild_core::engine::Change;
use guild_core::friend_map::MapEvent;
use guild_core::ids::*;
use guild_core::local_clock::Zone;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::notify_profiles::{Hand, How, Op, Profile, Schedule, SignalProfiles, Target, EVERY_DAY};
use guild_core::views::Notification;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast::Receiver;

mod support;
use support::*;

fn opts(dir: Option<PathBuf>) -> ClientOptions {
    ClientOptions { data_dir: dir, admin_reconcile_delay: Duration::from_millis(50), save_interval: Duration::from_millis(40), zone: Zone::fixed(3600), ..Default::default() }
}

async fn client(b: &MockBackend) -> Client {
    Client::start(Arc::new(b.clone()), opts(None)).await
}

/// Us, with a phone and a Mac; Ada and Linus, each with a 1:1 chat with us
/// and in Friends with us; and Ada's server with a channel.
struct World {
    net: MockNetwork,
    you_b: MockBackend,
    you: Client,
    phone: Client,
    ada: Client,
    linus: Client,
    friends: GroupId,
    sid: ServerId,
    general: GroupId,
}

async fn world() -> World {
    use guild_core::backend::Backend;
    let net = MockNetwork::new();
    let (you_b, ada_b, linus_b) = (net.account("You"), net.account("Ada"), net.account("Linus"));
    let phone_b = net.link_device(&you_b);
    let (you, phone, ada, linus) = (client(&you_b).await, client(&phone_b).await, client(&ada_b).await, client(&linus_b).await);
    let friends = you_b.create_group("Friends", "", &[ada.me(), linus.me()]).await.unwrap().id;
    // We write first, so theirs aren't message requests.
    for who in [&ada, &linus] {
        you.send_text(&dm(who), "hello", None).await.unwrap();
        until("they have it", || who.messages(&dm(&you), 9, None).len() == 1).await;
    }
    let sid = ada.create_server("Night Owls", None).await.unwrap();
    ada.invite(&sid, &you.me(), true).await.unwrap();
    until("we're in the server", || you.channels(sid.as_str()).categories.iter().flat_map(|c| &c.channels).any(|c| c.joined)).await;
    let general = you.manifest(&sid).unwrap().channels[0].group.id;
    until("everyone's in Friends", || [&you, &phone, &ada, &linus].iter().all(|c| c.group_info(&friends).is_some())).await;
    World { net, you_b, you, phone, ada, linus, friends, sid, general }
}

fn dm(c: &Client) -> GroupId {
    dm_group(&c.me()).unwrap()
}

/// What notified: which chat, and its words (not that a chat was read,
/// which comes the same way, with none).
fn heard(notes: &mut Receiver<Notification>) -> Vec<String> {
    std::iter::from_fn(|| notes.try_recv().ok()).filter(|n| !n.body.is_empty()).map(|n| format!("{}: {}", n.title, n.body)).collect()
}

fn unread(c: &Client, server: &str, g: &GroupId) -> u32 {
    let tree = c.channels(server);
    let mut chats = tree.categories.iter().flat_map(|c| &c.channels);
    chats.find(|c| c.group == g.to_base64()).map_or(0, |c| c.unread)
}

impl World {
    /// Say `text` in `g`, as `who`, and have it here.
    async fn says(&self, who: &Client, g: &GroupId, text: &str) -> MessageRef {
        let at = who.send_text(g, text, None).await.unwrap();
        // A 1:1 chat's id is the other's, on each side.
        let here = if dm_peer(g).is_some() { dm(who) } else { *g };
        until(&format!("we have {text:?}"), || self.you.messages(&here, 50, None).iter().any(|m| m.sent_at == at)).await;
        MessageRef { group: here, author: who.me(), sent_at: at }
    }

    /// A new profile on the Mac that lets `who` through.
    fn profile(&self, name: &str, who: &[Target]) -> String {
        let id = self.does(Op::Look { id: None, name: name.into(), emoji: "💪".into(), color: None }).unwrap();
        self.does(Op::Calls { id: id.clone(), on: false });
        self.does(Op::Allow { id: id.clone(), who: who.to_vec(), on: true });
        id
    }

    fn does(&self, op: Op) -> Option<String> {
        self.you.change_notify_profile(&op).unwrap()
    }

    fn turn_on(&self, id: &str) {
        self.does(Op::On { id: id.into(), how: How::Open });
    }
}

/// What's on, by name, or "".
fn on(c: &Client) -> String {
    c.notify_profile_on(false).map(|s| s.name).unwrap_or_default()
}

#[tokio::test]
async fn only_those_in_it_notify() {
    let w = world().await;
    let mut notes = w.you.notifications();
    let you = &w.you;
    heard(&mut notes);
    let work = w.profile("Work", &[Target::Chat(dm(&w.ada)), Target::Server(w.sid.0.clone())]);
    w.says(&w.linus, &dm(you), "before").await;
    assert_eq!(heard(&mut notes), ["Linus: before"], "made, but not on");
    w.turn_on(&work);
    assert_eq!(on(you), "Work");
    let (badge, linus) = (you.app_badge(), unread(you, guild_core::HOME, &dm(&w.linus)));

    w.says(&w.linus, &dm(you), "psst").await;
    w.says(&w.linus, &w.friends, "anyone?").await;
    w.says(&w.ada, &w.friends, "me").await;
    let to_us = format!("<@{}> you?", you.me().0);
    w.says(&w.linus, &w.friends, &to_us).await;
    assert_eq!(heard(&mut notes), Vec::<String>::new(), "not Ada in a group that isn't in it, as in Signal");
    assert_eq!(unread(you, guild_core::HOME, &dm(&w.linus)), linus + 1, "counted as ever");
    assert_eq!(unread(you, guild_core::HOME, &w.friends), 3);
    assert!(you.app_badge() > badge);

    w.says(&w.ada, &dm(you), "lunch?").await;
    w.says(&w.ada, &w.general, "standup").await;
    assert_eq!(heard(&mut notes), ["Ada: lunch?", "#general · Night Owls: standup"]);

    // "Notify for all mentions", and replies to us are that too.
    w.does(Op::Mentions { id: work.clone(), on: true });
    let ours = you.send_text(&w.friends, "I'm here", None).await.unwrap();
    until("Linus has it", || w.linus.messages(&w.friends, 50, None).iter().any(|m| m.sent_at == ours)).await;
    heard(&mut notes);
    w.says(&w.linus, &w.friends, &to_us).await;
    w.linus.send_text(&w.friends, "good", Some(&MessageRef { group: w.friends, author: you.me(), sent_at: ours })).await.unwrap();
    until("his reply", || you.messages(&w.friends, 50, None).iter().any(|m| m.body == "good")).await;
    w.says(&w.linus, &w.friends, "unrelated").await;
    assert_eq!(heard(&mut notes).len(), 2, "the mention and the reply");

    // Off: what it held back stays quiet, and what comes now doesn't.
    w.does(Op::Off);
    assert_eq!(on(you), "");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(heard(&mut notes), Vec::<String>::new());
    w.says(&w.linus, &dm(you), "after").await;
    assert_eq!(heard(&mut notes), ["Linus: after"]);
}

#[tokio::test]
async fn calls_ring_or_leave_word() {
    let w = world().await;
    let you = &w.you;
    let mut signals = you.call_signals();
    let mut notes = you.notifications();
    let offer = |id| CallSignal::Offer { id, video: true, opaque: vec![1] };
    let work = w.profile("Work", &[Target::Chat(dm(&w.ada))]);
    w.turn_on(&work);
    heard(&mut notes);
    let line = |who: &Client| you.messages(&dm(who), 50, None).into_iter().rev().find_map(|m| m.call).map(|c| (c.state, c.text));
    // Each at its own time: two of one person's at the same one are one line.
    let start = now_ms();
    let rings = |who: &Client, id| BackendEvent::Call { group: dm(who), peer: who.me(), at: start + id, id, update: CallUpdate::Ringing { video: true } };

    // Linus isn't in it: the calling engine never hears of his call, and
    // there's word of it in the chat at once, as in Signal.
    w.linus.send_call_signal(&you.me(), None, offer(1)).await.unwrap();
    you.apply(rings(&w.linus, 1)).await;
    w.ada.send_call_signal(&you.me(), None, offer(2)).await.unwrap();
    you.apply(rings(&w.ada, 2)).await;
    let first = within("Ada's offer", signals.recv()).await.unwrap();
    assert_eq!((first.peer, first.signal), (w.ada.me(), offer(2)));
    assert_eq!(line(&w.linus).unwrap(), ("missed".into(), "📞 Missed video call while notification profile on".into()));
    assert_eq!(line(&w.ada).unwrap().0, "ringing");
    assert_eq!(heard(&mut notes), ["Ada: 📞 Incoming video call"]);
    assert!(!you.call_rings(&w.friends) && you.call_rings(&dm(&w.ada)), "a group's ring, asked by the apps");
    // Answered on the phone, where it did ring.
    you.apply(BackendEvent::Call { group: dm(&w.linus), peer: w.linus.me(), at: now_ms(), id: 1, update: CallUpdate::Logged { video: true, outgoing: false, accepted: true } }).await;
    assert_eq!(line(&w.linus).unwrap().1, "📞 Incoming video call");

    w.does(Op::Calls { id: work, on: true });
    assert!(you.call_rings(&w.friends));
    w.linus.send_call_signal(&you.me(), None, offer(3)).await.unwrap();
    you.apply(rings(&w.linus, 3)).await;
    assert_eq!(within("Linus' offer", signals.recv()).await.unwrap().signal, offer(3));
    assert_eq!(heard(&mut notes), ["Linus: 📞 Incoming video call"]);
}

/// A call missed while we were in another notifies as it's logged, not at
/// the next save or with the next thing to come (here neither does).
#[tokio::test]
async fn a_call_missed_while_busy_notifies_at_once() {
    use guild_core::backend::Backend;
    let net = MockNetwork::new();
    let (you_b, ada_b) = (net.account("You"), net.account("Ada"));
    let you = Client::start(Arc::new(you_b.clone()), ClientOptions { save_interval: Duration::from_secs(3600), ..opts(None) }).await;
    let chat = dm_group(&ada_b.me()).unwrap();
    // We write first, so it isn't a message request.
    you.send_text(&chat, "hello", None).await.unwrap();
    let mut notes = you.notifications();
    guild_core::calls::log_busy(&you, &ada_b.me(), 1, now_ms()).await;
    assert_eq!(heard(&mut notes), ["Ada: 📞 Missed voice call"]);
}

#[tokio::test]
async fn reactions_reminders_and_the_map() {
    let w = world().await;
    let you = &w.you;
    // Another server of Ada's, that isn't in it.
    let other = w.ada.create_server("Dunes", None).await.unwrap();
    w.ada.invite(&other, &you.me(), true).await.unwrap();
    until("we're in it", || you.manifest(&other).is_some_and(|m| m.members.contains_key(&you.me()))).await;
    let work = w.profile("Work", &[Target::Chat(dm(&w.ada)), Target::Server(w.sid.0.clone())]);
    w.does(Op::Mentions { id: work.clone(), on: true });
    w.turn_on(&work);
    let mut notes = you.notifications();

    let to_ada = you.send_text(&dm(&w.ada), "look", None).await.unwrap();
    let to_all = you.send_text(&w.friends, "look", None).await.unwrap();
    until("Ada has both", || w.ada.messages(&w.friends, 9, None).iter().any(|m| m.sent_at == to_all) && w.ada.messages(&dm(you), 9, None).iter().any(|m| m.sent_at == to_ada)).await;
    let r = |group, sent_at| MessageRef { group, author: you.me(), sent_at };
    w.ada.react(&r(w.friends, to_all), ReactionEmoji::Unicode("👍".into()), true).await.unwrap();
    w.ada.react(&r(dm(you), to_ada), ReactionEmoji::Unicode("🎉".into()), true).await.unwrap();
    let reacted = |g: GroupId| you.messages(&g, 50, None).iter().any(|m| m.is_me && !m.reactions.is_empty());
    until("we have both", || reacted(w.friends) && reacted(dm(&w.ada))).await;
    let mut got = vec![];
    for _ in 0..50 {
        got.extend(heard(&mut notes));
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(got.len(), 1, "a reaction in a group that isn't in it says nothing: {got:?}");
    assert!(got[0].starts_with("Ada: ") && got[0].contains('🎉'), "{got:?}");

    // An event in each server starts.
    let start = now_ms() + 700;
    for (sid, name) in [(&other, "Sand walk"), (&w.sid, "Movie night")] {
        let spec = EventSpec { name: name.into(), description: String::new(), start, end: None, channel: None, location: Some("The park".into()) };
        let id = w.ada.create_event(sid, spec).await.unwrap();
        until("we see it", || you.events(sid.as_str()).iter().any(|e| e.id == id)).await;
        you.set_interested(sid, &id, true).await.unwrap();
    }
    let mut got = vec![];
    let begun = std::time::Instant::now();
    while got.is_empty() && begun.elapsed() < WAIT {
        tokio::time::sleep(Duration::from_millis(10)).await;
        got.extend(heard(&mut notes));
    }
    assert_eq!(got, ["Night Owls: Movie night is starting now"]);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(heard(&mut notes), Vec::<String>::new());

    // The friend map's, by whose doing it is.
    assert!(you.map_moment(&MapEvent::Buzz { from: w.ada.me() }).is_some());
    assert!(you.map_moment(&MapEvent::Buzz { from: w.linus.me() }).is_none());
    assert!(you.map_moment(&MapEvent::Arrived { name: "Home".into() }).is_some(), "our own");
    w.does(Op::Off);
    assert!(you.map_moment(&MapEvent::Buzz { from: w.linus.me() }).is_some());
}

#[tokio::test]
async fn our_devices_and_signal() {
    let w = world().await;
    let (you, phone) = (&w.you, &w.phone);
    let work = w.profile("Work", &[Target::Chat(dm(&w.ada))]);
    until("the phone has it", || phone.notify_profiles(false).rows.iter().any(|r| r.name == "Work")).await;
    // On there, and here.
    phone.change_notify_profile(&Op::On { id: work.clone(), how: How::Hour }).unwrap();
    assert_eq!(on(phone), "Work", "at once");
    until("the Mac hears", || on(you) == "Work").await;
    assert!(you.notify_profile_on(false).unwrap().line.starts_with("On until "));
    let page = phone.notify_profile(&work, false).unwrap();
    assert_eq!(page.allowed.iter().map(|a| (a.place.name.as_str(), a.place.kind.as_str())).collect::<Vec<_>>(), [("Ada", "dm")]);
    assert!(!w.net.app_carries().is_empty());
    let mine = |b: &Vec<u8>| guild_core::notify_profiles::is_profiles(b);
    assert!(w.net.app_carries().iter().filter(|(b, _)| mine(b)).all(|(_, c)| *c == guild_core::backend::Carry::Quiet), "nobody's phone is woken for it");

    // Made and turned on in Signal, after that: it's the one.
    let sleep = Profile { id: "signal:01".into(), name: "Sleep".into(), created: 5, calls: true, ..Default::default() };
    let signal = |version, hand| guild_core::chats::ChatOrganisation { profiles: SignalProfiles { version, list: vec![sleep.clone()], hand, off: false }, ..Default::default() };
    w.net.set_chat_organisation(&w.you_b, signal(2, Hand::On { id: "signal:01".into(), until: None }));
    until("both follow", || on(you) == "Sleep" && on(phone) == "Sleep").await;
    let list = you.notify_profiles(false);
    assert_eq!(list.rows.iter().map(|r| (r.name.as_str(), r.on, r.from.is_some())).collect::<Vec<_>>(), [("Work", false, false), ("Sleep", true, true)]);
    // Off here: on all of sigcord, though Signal still says on.
    w.does(Op::Off);
    until("the phone too", || on(phone).is_empty()).await;
    assert_eq!(on(you), "");
    // Signal's "Sync across devices" off.
    let mut org = signal(3, Hand::Nothing);
    org.profiles.off = true;
    w.net.set_chat_organisation(&w.you_b, org);
    until("it's gone from the list", || you.notify_profiles(false).rows.len() == 1).await;
    assert_eq!(you.notify_profiles(false).notes.len(), 2, "and the list says why");
}

/// Nothing is woken when one starts or ends: what comes after is asked of
/// the clock then, and the apps are told so they draw it.
#[tokio::test]
async fn it_ends_and_starts_by_the_clock() {
    let w = world().await;
    let you = &w.you;
    let mut notes = you.notifications();
    let mut changes = you.subscribe();
    let work = w.profile("Work", &[]);
    let end = now_ms() + 600;
    w.does(Op::On { id: work.clone(), how: How::Until { at: end } });
    w.says(&w.linus, &dm(you), "early").await;
    assert_eq!(heard(&mut notes), Vec::<String>::new());
    while changes.try_recv().is_ok() {}
    within("word that it's over", async {
        while !matches!(changes.recv().await, Ok(Change::NotifyProfiles)) {}
    })
    .await;
    assert!(now_ms() >= end && on(you).is_empty());
    w.says(&w.linus, &dm(you), "late").await;
    assert_eq!(heard(&mut notes), ["Linus: late"]);

    // A schedule that covers now, but began before that was turned on: not
    // till it next starts. A new one with nothing said by hand since does.
    let whole = Schedule { on: true, start: 0, end: 0, days: EVERY_DAY };
    w.does(Op::Schedule { id: work.clone(), schedule: whole });
    assert_eq!(on(you), "");
    w.turn_on(&work);
    assert_eq!(on(you), "Work");
}

/// After a restart, and from a backup.
#[tokio::test]
async fn its_kept() {
    let dir = std::env::temp_dir().join(format!("sg-profiles-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(dir.join("new")).unwrap();
    let net = MockNetwork::new();
    let (you_b, linus_b) = (net.account("You"), net.account("Linus"));
    let linus = client(&linus_b).await;
    let you = Client::start(Arc::new(you_b.clone()), opts(Some(dir.join("mac")))).await;
    let id = you.change_notify_profile(&Op::Look { id: None, name: "Sleep".into(), emoji: "😴".into(), color: None }).unwrap().unwrap();
    you.change_notify_profile(&Op::On { id: id.clone(), how: How::Open }).unwrap();
    let file = dir.join("b.sgbackup");
    let key = you.export_backup(&file).await.unwrap();
    you.shutdown();
    let you = Client::start(Arc::new(net.link_device(&you_b)), opts(Some(dir.join("mac")))).await;
    assert_eq!(on(&you), "Sleep");
    // From the first message on, before any app has asked for anything.
    let mut notes = you.notifications();
    linus.send_text(&dm(&you), "hi", None).await.unwrap();
    until("it's here", || !you.messages(&dm(&linus), 9, None).is_empty()).await;
    assert_eq!(heard(&mut notes), Vec::<String>::new());
    you.shutdown();
    Client::restore_backup(&file, &key, &dir.join("new"), &you.me(), &guild_core::at_rest::Vault::plain()).unwrap();
    let back = Client::start(Arc::new(net.link_device(&you_b)), opts(Some(dir.join("new")))).await;
    assert_eq!(on(&back), "Sleep");
    back.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn whom_to_add() {
    let w = world().await;
    let work = w.profile("Work", &[]);
    let names = |q: &str| w.you.notify_profile_places(&work, q).into_iter().map(|a| (a.place.name, a.place.under, a.on)).collect::<Vec<_>>();
    let all = names("");
    assert_eq!(all[0], ("Night Owls".into(), String::new(), false), "servers first");
    assert!(all.contains(&("Friends".into(), "Signal".into(), false)) && all.contains(&("Ada".into(), "Signal".into(), false)));
    assert!(all.contains(&("general".into(), "Night Owls".into(), false)));
    assert_eq!(names("lin"), [("Linus".into(), "Signal".into(), false)]);
    let linus = w.you.notify_profile_places(&work, "lin").remove(0);
    w.does(linus.op.unwrap());
    assert_eq!(names("lin"), [("Linus".into(), "Signal".into(), true)]);
    w.does(w.you.notify_profile_places(&work, "lin").remove(0).op.unwrap());
    assert!(w.you.notify_profile(&work, false).unwrap().allowed.is_empty());
}
