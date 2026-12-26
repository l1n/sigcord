//! Notifications for reactions to our own messages (docs/design/
//! notifications.md, Reactions to your messages): clients on the mock
//! network, each with the notifications an app of ours would have up.

use guild_core::client::{Client, ClientOptions, NewEmoji};
use guild_core::control::ReactionEmoji;
use guild_core::engine::reaction_notes::ReactionNotify;
use guild_core::ids::*;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::notify_fold::{self, FoldState, Shown, ELSEWHERE_MS, PER_CHAT_MS};
use guild_core::png::{draw_emoji, Face};
use guild_core::views::Notification;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::broadcast::Receiver;

mod support;
use support::*;

async fn client(b: &MockBackend, dir: Option<PathBuf>) -> Client {
    Client::start(Arc::new(b.clone()), ClientOptions { data_dir: dir, ..Default::default() }).await
}

/// What an app does with core's notifications, on a clock of its own.
struct Shade {
    notes: Receiver<Notification>,
    state: FoldState,
    now: u64,
    up: BTreeMap<String, Shown>,
    alerts: usize,
}

impl Shade {
    fn of(c: &Client) -> Shade {
        Shade { notes: c.notifications(), state: Default::default(), now: 1_000_000, up: Default::default(), alerts: 0 }
    }

    /// A gathering's end `ms` after the last, `and` folded first.
    fn fold(&mut self, ms: u64, and: Vec<Notification>) -> Option<u64> {
        self.now += ms;
        let batch = and.into_iter().chain(std::iter::from_fn(|| self.notes.try_recv().ok())).collect();
        let f = notify_fold::fold(&mut self.state, batch, None, self.now);
        for tag in &f.gone {
            self.up.remove(tag);
        }
        for s in f.shown {
            self.alerts += usize::from(!s.quiet && !s.silent);
            if !s.quiet || self.up.contains_key(&s.tag) {
                self.up.insert(s.tag.clone(), s);
            }
        }
        f.wake_at
    }

    /// (Chat, what it says) of what's up, long enough after the last look
    /// to alert again.
    fn look(&mut self) -> Vec<(String, String)> {
        self.fold(PER_CHAT_MS, vec![]);
        let mut up: Vec<_> = self.up.values().map(|s| (s.title.clone(), s.body.clone())).collect();
        up.sort();
        up
    }
}

fn says(chat: &str, body: &str) -> (String, String) {
    (chat.to_string(), body.to_string())
}

fn real(e: &str) -> ReactionEmoji {
    ReactionEmoji::Unicode(e.into())
}

fn custom(e: &str) -> ReactionEmoji {
    ReactionEmoji::Custom(e.into())
}

fn reactions(c: &Client, r: &MessageRef) -> Vec<String> {
    let m = c.messages(&r.group, 50, None).into_iter().find(|m| m.sent_at == r.sent_at);
    m.map_or(vec![], |m| m.reactions.into_iter().map(|x| format!("{}{}", x.label, x.count)).collect())
}

fn chats(c: &Client) -> usize {
    c.channels(guild_core::HOME).categories.iter().flat_map(|k| &k.channels).count()
}

fn has(c: &Client, r: &MessageRef) -> bool {
    c.messages(&r.group, 50, None).iter().any(|m| m.sent_at == r.sent_at)
}

struct World {
    net: MockNetwork,
    you_b: MockBackend,
    you: Client,
    ada: Client,
    linus: Client,
    friends: GroupId,
}

async fn world(dir: Option<PathBuf>) -> World {
    let net = MockNetwork::new();
    let (you_b, ada_b, linus_b) = (net.account("You"), net.account("Ada"), net.account("Linus"));
    let (you, ada, linus) = (client(&you_b, dir).await, client(&ada_b, None).await, client(&linus_b, None).await);
    let friends = {
        use guild_core::backend::Backend;
        you_b.create_group("Friends", "", &[ada.me(), linus.me()]).await.unwrap().id
    };
    until("everyone's in Friends", || [&you, &ada, &linus].iter().all(|c| chats(c) == 1)).await;
    World { net, you_b, you, ada, linus, friends }
}

impl World {
    /// Something of yours in `g`, which `them` have.
    async fn yours(&self, g: GroupId, text: &str, them: &[&Client]) -> MessageRef {
        let at = self.you.send_text(&g, text, None).await.unwrap();
        let r = MessageRef { group: g, author: self.you.me(), sent_at: at };
        until("they have it", || them.iter().all(|c| has(c, &r))).await;
        r
    }
}

/// In a group and a 1:1, two of your devices: both say who reacted with
/// what, one reaction after another, and it goes from both once one has
/// looked. Neither counts anything unread.
#[tokio::test]
async fn reactions_to_your_messages_notify_until_looked_at() {
    let w = world(None).await;
    let phone = client(&w.net.link_device(&w.you_b), None).await;
    let dm = w.you.open_dm(&w.ada.me()).unwrap();
    until("the phone's in Friends", || chats(&phone) >= 1).await;
    let picnic = w.yours(w.friends, "picnic on Saturday?", &[&w.ada, &w.linus, &phone]).await;
    let hello = w.yours(dm, "hello", &[&phone]).await;
    until("ada has it", || w.ada.channels(guild_core::HOME).categories.iter().flat_map(|k| &k.channels).count() == 2).await;
    let (mut here, mut there) = (Shade::of(&w.you), Shade::of(&phone));

    w.ada.react(&picnic, real("👍"), true).await.unwrap();
    until("both devices have it", || [&w.you, &phone].iter().all(|c| reactions(c, &picnic) == ["👍1"])).await;
    let ada = says("Friends", "Ada reacted 👍 to “picnic on Saturday?”");
    assert_eq!((here.look(), here.alerts), (vec![ada.clone()], 1));
    // The phone's in use here: you wrote from it just now, as it sees it.
    there.fold(0, vec![]);
    assert_eq!((there.look(), there.alerts), (vec![ada], 1));

    w.linus.react(&picnic, real("❤️"), true).await.unwrap();
    let on_dm = MessageRef { group: dm_group(&w.you.me()).unwrap(), ..hello.clone() };
    w.ada.react(&on_dm, real("🎉"), true).await.unwrap();
    until("both are here", || reactions(&w.you, &picnic).len() == 2 && reactions(&w.you, &hello).len() == 1).await;
    let both = [says("Ada", "Reacted 🎉 to “hello”"), says("Friends", "Ada and Linus reacted 👍 ❤️ to “picnic on Saturday?”")];
    assert_eq!((here.look(), here.alerts), (both.to_vec(), 2), "one message, one alert");
    assert!(w.you.channels(guild_core::HOME).categories.iter().flat_map(|k| &k.channels).all(|c| c.unread == 0));
    assert_eq!(w.you.app_badge(), 0);

    // Ada takes hers back; you look at the 1:1 on the phone.
    w.ada.react(&picnic, real("👍"), false).await.unwrap();
    until("it's gone", || reactions(&w.you, &picnic) == ["❤️1"]).await;
    until("the phone has the other", || reactions(&phone, &hello).len() == 1).await;
    phone.mark_read(&dm);
    let left = says("Friends", "Linus reacted ❤️ to “picnic on Saturday?”");
    until("the computer hears", || here.notes.len() >= 2).await;
    assert_eq!((here.look(), here.alerts), (vec![left], 2));
    // And here, which the phone hears of.
    until("the phone has them all", || reactions(&phone, &picnic) == ["❤️1"]).await;
    w.you.mark_read(&w.friends);
    assert_eq!(here.look(), []);
    let heard = |s: &mut Shade| s.look().is_empty();
    let start = std::time::Instant::now();
    while !heard(&mut there) {
        assert!(start.elapsed() < WAIT, "the phone's is still up");
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

/// Off in servers till it's asked for; there, one press is two events (a
/// real emoji for Signal's own apps, ours beside it), which end as what the
/// chat shows. Someone blocked doesn't come through by the second.
#[tokio::test]
async fn in_a_server_only_if_asked_for() {
    let w = world(None).await;
    let sid = w.you.create_server("Night Owls", None).await.unwrap();
    let emoji = |name: &str| NewEmoji { name: name.into(), image: draw_emoji(64, 0x8E6E53, Face::Eyes), fallback: "🦉".into() };
    w.you.upload_emoji(&sid, vec![emoji("owl"), emoji("bat")]).await.unwrap();
    for c in [&w.ada, &w.linus] {
        w.you.invite(&sid, &c.me(), true).await.unwrap();
    }
    let v = w.you.manifest(&sid).unwrap().version;
    until("they're in", || [&w.ada, &w.linus].iter().all(|c| c.manifest(&sid).is_some_and(|m| m.version == v))).await;
    let general = w.you.manifest(&sid).unwrap().channels[0].group.id;
    let first = w.yours(general, "who's up?", &[&w.ada, &w.linus]).await;
    let mut here = Shade::of(&w.you);
    w.ada.react(&first, real("👍"), true).await.unwrap();
    until("it's here", || reactions(&w.you, &first) == ["👍1"]).await;
    assert_eq!(here.look(), []);

    let on = |c: &Client| c.reaction_notify_choices().into_iter().filter(|x| x.on).map(|x| x.label).collect::<Vec<_>>();
    assert_eq!(on(&w.you), ["Direct messages and groups"]);
    w.you.set_reaction_notify(ReactionNotify::Everywhere);
    assert_eq!(on(&w.you), ["Everywhere"]);
    let second = w.yours(general, "anyone?", &[&w.ada, &w.linus]).await;
    w.ada.react(&second, custom("owl"), true).await.unwrap();
    until("it's :owl:", || reactions(&w.you, &second) == [":owl:1"]).await;
    let owl = says("#general · Night Owls", "Ada reacted :owl: to “anyone?”");
    // Whichever of the two came last.
    until("both parts of it", || here.notes.len() >= 1).await;
    assert_eq!((here.look(), here.alerts), (vec![owl.clone()], 1));

    w.you.set_blocked(&w.linus.me(), true).await.unwrap();
    w.linus.react(&second, custom("bat"), true).await.unwrap();
    w.ada.react(&second, real("🎉"), true).await.unwrap();
    until("ada's second", || reactions(&w.you, &second).iter().any(|r| r == "🎉1")).await;
    let now = here.look();
    assert_eq!((now.len(), here.alerts), (1, 1));
    assert_eq!(now[0].1, "Ada reacted :owl: 🎉 to “anyone?”");

    w.you.set_reaction_notify(ReactionNotify::Plain);
    assert_eq!(here.look(), [], "turned off, it goes");
}

/// The phone's in use, and the app ends before it shows one: the next run
/// does. One read on the phone while nothing ran here comes down.
#[tokio::test]
async fn a_restart_loses_none_and_leaves_none() {
    let dir = std::env::temp_dir().join(format!("sg-reacted-{}", uuid::Uuid::new_v4().simple()));
    let w = world(Some(dir.clone())).await;
    let one = w.yours(w.friends, "one", &[&w.ada, &w.linus]).await;
    let mut here = Shade::of(&w.you);
    w.net.read_sync(&w.you.me(), &[(w.ada.me(), 1)]);
    w.ada.react(&one, real("👍"), true).await.unwrap();
    until("it's here", || reactions(&w.you, &one).len() == 1).await;
    assert_eq!(here.fold(PER_CHAT_MS, vec![]), Some(here.now + ELSEWHERE_MS));
    assert!(here.up.is_empty());
    w.you.save_now();
    w.you.shutdown();

    let again = client(&w.net.link_device(&w.you_b), Some(dir.clone())).await;
    let mut here = Shade::of(&again);
    let start = again.notes_at_start();
    here.fold(PER_CHAT_MS, start);
    assert_eq!((here.look(), here.alerts), (vec![says("Friends", "Ada reacted 👍 to “one”")], 1));
    again.set_reaction_notify(ReactionNotify::Everywhere);
    // Another, on top of what the last run knew.
    w.linus.react(&one, real("👍"), true).await.unwrap();
    until("linus's", || reactions(&again, &one) == ["👍2"]).await;
    assert_eq!((here.look(), here.alerts), (vec![says("Friends", "Ada and Linus reacted 👍 to “one”")], 1));
    // Looked at, but the app ends before it has taken it down.
    w.net.read_sync(&again.me(), &[(again.me(), one.sent_at)]);
    until("read", || here.notes.len() >= 1).await;
    again.save_now();
    again.shutdown();

    let last = client(&w.net.link_device(&w.you_b), Some(dir.clone())).await;
    let up = here.up.clone();
    let mut here = Shade { up, ..Shade::of(&last) };
    let start = last.notes_at_start();
    here.fold(PER_CHAT_MS, start);
    assert_eq!(here.look(), []);
    assert!(last.reaction_notify_choices()[0].on, "the setting is kept");
    last.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}
