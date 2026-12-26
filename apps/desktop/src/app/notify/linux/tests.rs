//! What a server gets for what we post, by what it can show, and what we
//! make of what it sends back: real D-Bus messages, to a server of the
//! tests' own (fake.rs). No desktop's server hears any of it.

use super::fake::{Fake, GNOME, KDE};
use super::*;
use crate::private_bus::Bus;
use crate::test_wait::{until, within};
use core::prelude::v1::test;
use guild_core::notify_buttons::chat;
use tokio::sync::mpsc::unbounded_channel;
use zbus::zvariant::OwnedValue;

fn note(tag: &str, title: &str, body: &str) -> Note {
    Note { tag: tag.into(), title: title.into(), body: body.into(), buttons: chat(true), photo: None, kind: Kind::Chat, quiet: false, silent: false, toast: None }
}

fn caps(all: &[&str], spec: &str) -> Caps {
    Caps::new(&all.iter().map(|c| c.to_string()).collect::<Vec<_>>(), "sigcord's tests", spec)
}

fn pairs(actions: &[String]) -> Vec<(&str, &str)> {
    actions.chunks(2).map(|c| (c[0].as_str(), c[1].as_str())).collect()
}

#[test]
fn buttons_and_reply_by_what_the_server_has() {
    let n = note("g1", "#general", "hi");
    let gnome = args(&n, &caps(GNOME, "1.2"));
    assert_eq!(pairs(&gnome.actions), [("default", "Open"), ("read", "Mark As Read"), ("reply", "Reply")]);
    assert!(!gnome.hints.contains_key("x-kde-reply-placeholder-text"));
    let kde = args(&n, &caps(KDE, "1.2"));
    assert_eq!(pairs(&kde.actions), [("default", "Open"), ("read", "Mark As Read"), ("inline-reply", "Reply")]);
    assert_eq!(kde.hints["x-kde-reply-placeholder-text"], Value::from("Message"));
    assert_eq!(kde.hints["x-kde-reply-submit-button-text"], Value::from("Send"));
    // Can't post there: no Reply of either kind.
    let news = args(&Note { buttons: chat(false), ..n.clone() }, &caps(KDE, "1.2"));
    assert_eq!(pairs(&news.actions), [("default", "Open"), ("read", "Mark As Read")]);
    assert!(!news.hints.contains_key("x-kde-reply-placeholder-text"));
    // No buttons at all: none sent, which it would draw as text or refuse.
    assert!(args(&n, &caps(&["body"], "1.2")).actions.is_empty());
}

/// Other people write the body: shown as written where markup is read,
/// and untouched where it isn't. The title is never markup.
#[test]
fn the_body_is_escaped_only_where_markup_is_read() {
    let body = "Ada: <b>hi</b> & <a href=\"https://example.com\">'click'</a> <img src=x>";
    let n = note("g1", "R&D <3", body);
    let a = args(&n, &caps(GNOME, "1.2"));
    assert_eq!(a.summary, "R&D <3");
    assert_eq!(a.body, "Ada: &lt;b&gt;hi&lt;/b&gt; &amp; &lt;a href=&quot;https://example.com&quot;&gt;&apos;click&apos;&lt;/a&gt; &lt;img src=x&gt;");
    assert_eq!(args(&n, &caps(&["body"], "1.2")).body, body);
    // No body: it's said in the title rather than dropped.
    let a = args(&note("g1", "#general", "Ada: hi"), &caps(&[], "1.2"));
    assert_eq!((a.summary.as_str(), a.body.as_str()), ("#general: Ada: hi", ""));
    // D-Bus carries no NUL.
    assert_eq!(args(&note("g1", "a\0b", "c\0d"), &caps(GNOME, "1.2")).body, "cd");
}

#[test]
fn quiet_and_a_ring_stays_while_it_rings() {
    let a = args(&note("g1", "t", "b"), &caps(GNOME, "1.2"));
    assert_eq!((&a.hints["suppress-sound"], &a.hints["urgency"], &a.hints["category"]), (&Value::from(true), &Value::from(1u8), &Value::from("im.received")));
    assert_eq!(a.expire, -1);
    let low = args(&Note { silent: true, ..note("g1", "t", "b") }, &caps(GNOME, "1.2"));
    assert_eq!(low.hints["urgency"], Value::from(0u8), "into the list, without a banner");
    let ring = Note { kind: Kind::Ring, buttons: vec![], ..note("call-1", "Ada", "Incoming voice call") };
    assert_eq!(args(&ring, &caps(GNOME, "1.2")).expire, -1, "kept in the desktop's list till we close it");
    let bare = args(&ring, &caps(&["actions", "body"], "1.2"));
    assert_eq!((bare.expire, &bare.hints["category"]), (0, &Value::from("call.incoming")));
}

#[test]
fn the_picture_is_pixels_under_the_servers_name_for_it() {
    let mut n = note("g1", "t", "b");
    assert!(!args(&n, &caps(GNOME, "1.2")).hints.keys().any(|k| k.contains("data")));
    n.photo = Some(image::RgbaImage::from_pixel(2, 1, image::Rgba([1, 2, 3, 255])));
    for (spec, key) in [("1.0", "icon_data"), ("1.1", "image_data"), ("1.2", "image-data"), ("1.3", "image-data"), ("", "image-data")] {
        let a = args(&n, &caps(GNOME, spec));
        let v = &a.hints[key];
        assert_eq!(v.value_signature().to_string(), "(iiibiiay)", "{spec}");
        assert_eq!(*v, Value::new((2i32, 1i32, 8i32, true, 8i32, 4i32, vec![1u8, 2, 3, 255, 1, 2, 3, 255])));
    }
}

struct World {
    commands: UnboundedSender<Command>,
    events: UnboundedReceiver<Event>,
}

fn start(bus: &Bus) -> World {
    let (commands, posts) = unbounded_channel();
    let (tx, events) = unbounded_channel();
    tokio::spawn(run(Some(bus.address.clone()), posts, tx));
    World { commands, events }
}

impl World {
    fn show(&self, n: Note) {
        self.commands.send(Command::Show(Box::new(n))).unwrap();
    }
    fn dismiss(&self, tag: &str) {
        self.commands.send(Command::Dismiss(tag.into())).unwrap();
    }
    async fn pressed(&mut self) -> (String, Option<String>, Option<String>) {
        match within("a press", self.events.recv()).await {
            Some(Event::Pressed { tag, action, typed, .. }) => (tag, action, typed),
            e => panic!("{e:?}"),
        }
    }
}

/// A chat's: posted, replaced under the same number, its buttons and
/// typed reply told back with its tag, and closed when it's read.
#[tokio::test]
async fn posted_replaced_pressed_and_closed() {
    let bus = Bus::start();
    let server = Fake::start(&bus, KDE).await;
    let mut w = start(&bus);
    w.show(note("g1+/=", "#general", "Ada: hi <3"));
    w.show(note("g2", "#memes", "lol"));
    until("both", || server.sent().len() == 2).await;
    let s = &server.sent()[0];
    assert_eq!((s.app.as_str(), s.replaces, s.summary.as_str(), s.body.as_str(), s.expire), ("sigcord", 0, "#general", "Ada: hi &lt;3", -1));
    assert_eq!(s.hints["desktop-entry"], OwnedValue::try_from(Value::from("org.signalguilds.desktop")).unwrap());

    w.show(note("g1+/=", "#general", "Ada: again (+1 more)"));
    until("replaced", || server.sent().len() == 3).await;
    let s3 = server.sent()[2].clone();
    assert_eq!((s3.replaces, s3.id), (s.id, s.id));
    assert_eq!(server.up().len(), 2, "one for each chat");

    // Someone else's notification, which servers may tell everyone about.
    server.press(999, "read").await;
    server.press(s.id, "read").await;
    assert_eq!(w.pressed().await, ("g1+/=".into(), Some("read".into()), None));
    let g2 = server.sent()[1].id;
    server.reply(g2, "on my way 👋").await;
    assert_eq!(w.pressed().await, ("g2".into(), Some("reply".into()), Some("on my way 👋".into())));

    // Closed by then: the chat's next is a new one, not a replacement.
    caught_up(&mut w, &server).await;
    w.show(note("g2", "#memes", "more"));
    until("a new one", || said(&server).len() == 4).await;
    let s4 = said(&server)[3].clone();
    assert_eq!(s4.replaces, 0);
    server.press(s4.id, "default").await;
    assert_eq!(w.pressed().await, ("g2".into(), None, None));

    // Read here: closed, once. A tag with none up closes nothing.
    w.show(note("g3", "Ada", "hi"));
    w.dismiss("g3");
    w.dismiss("g3");
    w.dismiss("g1+/=");
    until("closed", || said(&server).len() == 5 && server.closed() == [said(&server)[4].id]).await;
    // A button that opens the chat, on a server with no typed reply.
    server.set_caps(GNOME, "1.2");
    assert!(w.events.try_recv().is_err());
}

/// Until we've heard all the server has signalled so far: it signals in
/// order, so a press after that, once it's told back. On a note of its
/// own each time, as one that took a closed one's place could be forgotten
/// with it; `said` leaves them out.
async fn caught_up(w: &mut World, server: &Fake) {
    let syncs = || server.sent().into_iter().filter(|s| s.summary == "sync").map(|s| s.id).collect::<Vec<_>>();
    let n = syncs().len();
    // After whatever's queued.
    let tag = format!("sync-{n}");
    w.show(note(&tag, "sync", ""));
    until("the sync", || syncs().len() > n).await;
    server.press(syncs()[n], "default").await;
    assert_eq!(w.pressed().await.0, tag);
}

fn said(server: &Fake) -> Vec<super::fake::Sent> {
    server.sent().into_iter().filter(|s| s.summary != "sync").collect()
}

/// Read in part: the one that's up says what's left, in its place, where
/// the server leaves it at that. GNOME's would pop it up again, so there it
/// stays as it was; and none up means none posted.
#[tokio::test]
async fn one_that_says_less_takes_the_place_of_the_one_up() {
    for (vendor, caps, changed) in [("KDE", KDE, true), ("GNOME", GNOME, false)] {
        let bus = Bus::start();
        let server = Fake::start(&bus, caps).await;
        server.set_vendor(vendor);
        let mut w = start(&bus);
        let less = |tag: &str| Note { quiet: true, ..note(tag, "#general", "Ada: hi") };
        // Before there's a server to ask, too.
        w.show(less("g1"));
        w.show(note("g1", "#general", "Ada: hi (+1 more)"));
        w.show(less("g2"));
        w.show(less("g1"));
        caught_up(&mut w, &server).await;
        let sent = said(&server);
        let first = (0, "Ada: hi (+1 more)");
        let second = changed.then_some((sent[0].id, "Ada: hi"));
        assert_eq!(sent.iter().map(|s| (s.replaces, s.body.as_str())).collect::<Vec<_>>(), [first].into_iter().chain(second).collect::<Vec<_>>(), "{vendor}");
        // Swept away: it isn't brought back.
        server.dismissed(sent[0].id).await;
        caught_up(&mut w, &server).await;
        w.show(less("g1"));
        caught_up(&mut w, &server).await;
        assert_eq!(said(&server).len(), sent.len(), "{vendor}");
        assert!(w.events.try_recv().is_err(), "nor shown in our window");
    }
}

/// KDE's says one's closed once its time is up, but keeps it in its list:
/// read later, it goes from there too. The chat's next is a new one, not a
/// replacement of one nobody would see change.
#[tokio::test]
async fn one_whose_time_ran_out_is_taken_from_the_list() {
    let bus = Bus::start();
    let server = Fake::start(&bus, KDE).await;
    let mut w = start(&bus);
    w.show(note("g2", "#memes", "lol"));
    for n in 0..3 {
        w.show(note("g1", "#general", &format!("Ada: {n}")));
        until("shown", || said(&server).len() == n + 2).await;
        let s = said(&server)[n + 1].clone();
        assert_eq!(s.replaces, 0);
        if n < 2 {
            server.expired(s.id).await;
            caught_up(&mut w, &server).await;
        }
    }
    let ids: Vec<u32> = said(&server).iter().map(|s| s.id).collect();
    w.dismiss("g1");
    until("all of the chat's", || server.closed().len() == 3).await;
    let mut closed = server.closed();
    closed.sort();
    assert_eq!(closed, ids[1..]);
    assert!(server.up().contains(&ids[0]), "#memes' stays");
}

/// GNOME and KDE send a token first, for the window to come forward with:
/// it goes with its own press, and no other.
#[tokio::test]
async fn a_press_brings_its_token() {
    let bus = Bus::start();
    let server = Fake::start(&bus, GNOME).await;
    let mut w = start(&bus);
    w.show(note("g1", "t", "b"));
    w.show(note("g2", "t", "b"));
    until("both", || server.sent().len() == 2).await;
    let ids: Vec<u32> = server.sent().iter().map(|s| s.id).collect();
    server.token(ids[0], "tok-1").await;
    server.press(ids[0], "default").await;
    assert!(matches!(within("a press", w.events.recv()).await, Some(Event::Pressed { tag, token: Some(t), .. }) if tag == "g1" && t == "tok-1"));
    server.token(999, "someone else's").await;
    server.press(ids[1], "default").await;
    assert!(matches!(within("a press", w.events.recv()).await, Some(Event::Pressed { tag, token: None, .. }) if tag == "g2"));
}

/// The desktop's server restarts, as another: its old numbers are
/// forgotten (they'd be someone else's), and it's asked what it can do.
#[tokio::test]
async fn another_server_is_asked_anew() {
    let bus = Bus::start();
    let first = Fake::start(&bus, KDE).await;
    let w = start(&bus);
    w.show(note("g1", "#general", "one"));
    until("shown", || first.sent().len() == 1).await;
    first.conn.release_name(SERVICE).await.unwrap();
    let second = Fake::start(&bus, &["body"]).await;
    // Told of the change before the next post: a sync on the same bus.
    tokio::time::sleep(Duration::from_millis(200)).await;
    w.show(note("g1", "#general", "a & b"));
    until("shown by the other", || second.sent().len() == 1).await;
    let s = second.sent()[0].clone();
    assert_eq!((s.replaces, s.body.as_str(), s.actions.len()), (0, "a & b", 0));
}

/// No server, then one: what couldn't show comes back for our window, and
/// the next shows.
#[tokio::test]
async fn with_no_server_the_note_comes_back() {
    let bus = Bus::start();
    let mut w = start(&bus);
    w.dismiss("g0");
    w.show(note("g1", "#general", "hi"));
    assert!(matches!(within("it back", w.events.recv()).await, Some(Event::NotShown(n)) if n.tag == "g1"));
    let server = Fake::start(&bus, GNOME).await;
    w.show(note("g1", "#general", "hi again"));
    until("shown", || server.sent().len() == 1).await;
    assert!(w.events.try_recv().is_err());

    // And no bus at all.
    let (commands, posts) = unbounded_channel();
    let (tx, mut events) = unbounded_channel();
    tokio::spawn(run(Some("unix:path=/nonexistent/sg-bus".into()), posts, tx));
    commands.send(Command::Show(Box::new(note("g1", "t", "b")))).unwrap();
    assert!(matches!(within("it back", events.recv()).await, Some(Event::NotShown(_))));
}

/// Quitting takes ours down: their buttons would do nothing.
#[tokio::test]
async fn quitting_leaves_none_behind() {
    let bus = Bus::start();
    let server = Fake::start(&bus, GNOME).await;
    let w = start(&bus);
    w.show(note("g1", "t", "b"));
    w.show(note("g2", "t", "b"));
    let (tx, done) = tokio::sync::oneshot::channel();
    w.commands.send(Command::Quit(tx)).unwrap();
    within("done", done).await.unwrap();
    assert_eq!(server.closed().len(), 2);
    assert!(server.up().is_empty());
}
