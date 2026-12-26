//! The app through our own posting (own.rs, Linux's and Windows'), on the
//! demo in a headless window: what's posted for a chat, what a press, a
//! typed reply and seeing the chat do, and our window standing in when the
//! system can't show one. First with the system's side in the test's
//! hands, on every desktop; on Linux also through a real D-Bus to a server
//! of the test's own.

use super::own::{wire, Command, Event, Kind, Note};
use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;
use guild_core::notify_buttons::chat;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

struct World {
    runtime: tokio::runtime::Runtime,
    demo: guild_core::demo::Demo,
    app: Entity<GuildApp>,
    commands: UnboundedSender<Command>,
    /// What was posted and withdrawn, unless a server has it.
    posts: Option<UnboundedReceiver<Command>>,
    events: UnboundedSender<Event>,
}

/// The demo in #general, posting through us, its window behind another.
fn open(cx: &mut TestAppContext) -> (World, &mut VisualTestContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::appearance::init(None, cx));
    disable_system_notifications();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build().unwrap();
    let demo = runtime.block_on(guild_core::demo::start(None, false)).unwrap();
    let (client, rt) = (demo.you.clone(), crate::bridge::Rt::new(runtime.handle().clone()));
    let mut app = None;
    let window = cx.open_window(size(px(1320.), px(840.)), |window, cx| {
        let view = cx.new(|cx| GuildApp::new(client, rt, CallSetup::default(), window, cx));
        app = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    let app = app.unwrap();
    let (commands, posts) = unbounded_channel();
    let (events, heard) = unbounded_channel();
    let (a, sid, tx) = (app.clone(), demo.server.0.clone(), commands.clone());
    cx.update(|window, cx| {
        a.update(cx, |a, cx| {
            a.system_notify = true;
            wire(tx, heard, window, cx);
            a.select_server(sid, cx);
            a.debug_select_channel("general", cx);
        })
    });
    let w = World { runtime, demo, app, commands, posts: Some(posts), events };
    let a = w.app.clone();
    until(cx, "#general open", |cx| cx.update(|_, cx| a.read(cx).current_channel().is_some_and(|c| c.name == "general")));
    (w, cx)
}

fn until(cx: &mut VisualTestContext, what: &str, mut f: impl FnMut(&mut VisualTestContext) -> bool) {
    let start = Instant::now();
    loop {
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        if f(cx) {
            return;
        }
        assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Core's notification for a message from Ada in `group`.
fn from_ada(w: &World, group: &str, title: &str, body: &str) -> Notification {
    let ada = w.demo.bots[0].me().0;
    Notification { group: group.into(), title: title.into(), author: ada, author_name: "Ada".into(), body: body.into(), sent_at: now_ms(), can_send: true, ..Default::default() }
}

fn notify(w: &World, cx: &mut VisualTestContext, batch: Vec<Notification>) {
    let app = w.app.clone();
    cx.update(|_, cx| app.update(cx, |a, cx| a.on_notifications(batch, cx)));
}

/// The next thing posted, and the tags withdrawn before it.
fn posted(w: &mut World, cx: &mut VisualTestContext) -> (Note, Vec<String>) {
    let (mut got, mut down) = (None, vec![]);
    let mut posts = w.posts.take().unwrap();
    until(cx, "a post", |_| {
        while let Ok(c) = posts.try_recv() {
            match c {
                Command::Show(n) => {
                    got = Some(*n);
                    return true;
                }
                Command::Dismiss(t) => down.push(t),
                c => panic!("{c:?}"),
            }
        }
        false
    });
    w.posts = Some(posts);
    (got.unwrap(), down)
}

fn withdrawn(w: &mut World, cx: &mut VisualTestContext, tag: &str) {
    let mut posts = w.posts.take().unwrap();
    until(cx, "taken down", |_| std::iter::from_fn(|| posts.try_recv().ok()).any(|c| matches!(&c, Command::Dismiss(t) if t == tag)));
    w.posts = Some(posts);
}

/// All that's withdrawn, until `tag` is; nothing may be posted.
fn taken_down(w: &mut World, cx: &mut VisualTestContext, tag: &str) -> Vec<String> {
    let mut down = vec![];
    let mut posts = w.posts.take().unwrap();
    until(cx, "taken down", |_| {
        while let Ok(c) = posts.try_recv() {
            match c {
                Command::Dismiss(t) => down.push(t),
                c => panic!("{c:?}"),
            }
        }
        down.iter().any(|t| t == tag)
    });
    w.posts = Some(posts);
    down
}

fn family(w: &World) -> guild_core::views::ChannelView {
    w.demo.you.channels(HOME).categories.into_iter().flat_map(|c| c.channels).find(|c| c.name == "Family").expect("the demo's Family group")
}

#[gpui_kit::test]
fn a_chats_note_has_its_words_buttons_and_picture(cx: &mut TestAppContext) {
    let (mut w, cx) = open(cx);
    let g = family(&w).group;
    // Linus has no photo in the demo: his initials, on his colour.
    let linus = w.runtime.block_on(w.demo.you.contacts()).into_iter().find(|p| p.name == "Linus").unwrap().aci.0;
    let n = Notification { author: linus.clone(), author_name: "Linus".into(), ..from_ada(&w, &g, "Family", "dinner <at> 7?") };
    notify(&w, cx, vec![n]);
    let (n, _) = posted(&mut w, cx);
    assert_eq!((n.tag.as_str(), n.title.as_str(), n.body.as_str(), n.kind), (g.as_str(), "Family", "Linus: dinner <at> 7?", Kind::Chat));
    assert_eq!(n.buttons, chat(true));
    let face = n.photo.expect("a picture");
    let c = avatar_color(&linus);
    let edge = face.get_pixel(12, face.height() / 2).0;
    assert!(edge[0].abs_diff((c.r * 255.) as u8) <= 2 && edge[3] == 255, "{edge:?}");
    // GPUI posts nothing beside it.
    assert!(cx.delivered_system_notifications().is_empty());

    // Where we can't post, no Reply; a summary of many has neither.
    let news = Notification { can_send: false, ..from_ada(&w, "bmV3cw==", "#news", "hi") };
    notify(&w, cx, vec![news]);
    assert_eq!(posted(&mut w, cx).0.buttons, chat(false));
    let many = (0..6).map(|i| from_ada(&w, &format!("many{i}"), &format!("#c{i}"), "x")).collect();
    notify(&w, cx, many);
    let (s, _) = posted(&mut w, cx);
    assert_eq!((s.tag.as_str(), s.title.as_str(), s.buttons.len(), s.photo.is_none(), s.kind), ("summary", "6 new messages", 0, true, Kind::Plain));
}

/// Someone whose request we haven't answered, with a photo we could
/// fetch: their initials, whatever the system does with pictures.
#[gpui_kit::test]
fn a_strangers_photo_is_never_handed_over(cx: &mut TestAppContext) {
    let (mut w, cx) = open(cx);
    let pic = guild_core::demo::bridged_picture();
    let dee = |w: &World| {
        let general = w.demo.you.channels(&w.demo.server.0).categories.into_iter().flat_map(|c| c.channels).find(|c| c.name == "general").unwrap().group;
        w.demo.you.messages(&group_id(&general).unwrap(), 50, None).into_iter().find(|m| m.webhook_avatar.is_some())
    };
    let world = &w;
    until(cx, "the bridged author, with a picture", |_| dee(world).is_some());
    let m = dee(&w).unwrap();
    let from = |request: bool, group: &str| Notification { webhook: Some("Dee".into()), webhook_avatar: m.webhook_avatar.clone(), author: m.author.clone(), author_name: "Dee".into(), request, direct: request, ..from_ada(&w, group, "Dee", "hello?") };
    let (known, stranger) = (from(false, "Zy0x"), from(true, "Zy0y"));
    notify(&w, cx, vec![known]);
    let photo = posted(&mut w, cx).0.photo.unwrap();
    notify(&w, cx, vec![stranger]);
    let (n, _) = posted(&mut w, cx);
    let initials = n.photo.unwrap();
    assert_eq!((n.title.as_str(), &n.buttons), ("Message request · Dee", &chat(false)));
    assert_ne!(photo.as_raw(), initials.as_raw());
    let mid = photo.get_pixel(photo.width() / 2, photo.height() / 2).0;
    assert!(mid[0] > 0xF0 && mid[2] < 0x60, "the picture's own yellow ({mid:?}, {} bytes)", pic.len());
    let edge = initials.get_pixel(12, initials.height() / 2).0;
    let c = avatar_color(&m.author);
    assert!(edge[0].abs_diff((c.r * 255.) as u8) <= 2, "{edge:?}");
}

#[gpui_kit::test]
fn presses_read_reply_and_open(cx: &mut TestAppContext) {
    let (mut w, cx) = open(cx);
    let g = family(&w).group;
    let gid = group_id(&g).unwrap();
    let press = |w: &World, action: Option<&str>, typed: Option<&str>| {
        w.events.send(Event::Pressed { tag: g.clone(), action: action.map(str::to_string), typed: typed.map(str::to_string), token: None }).unwrap()
    };
    let you = w.demo.you.clone();
    until(cx, "Family unread", |_| family(&w).unread > 0);

    // A typed reply goes to its chat, which is then read, without the
    // window coming up or the chat opening.
    press(&w, Some(REPLY), Some("sunday works"));
    until(cx, "sent, and read", |_| family(&w).unread == 0 && you.messages(&gid, 20, None).iter().any(|m| m.body == "sunday works" && m.sending.is_none()));
    withdrawn(&mut w, cx, &g);
    let app = w.app.clone();
    let open_now = |cx: &mut VisualTestContext| cx.update(|_, cx| app.read(cx).selected_group.clone());
    assert_ne!(open_now(cx), Some(g.clone()));

    // Mark As Read, on another chat's.
    let memes = cx.update(|_, cx| app.read(cx).debug_group_b64("memes")).expect("#memes");
    let sid = w.demo.server.0.clone();
    let unread = || you.channels(&sid).categories.into_iter().flat_map(|c| c.channels).find(|c| c.group == memes).unwrap().unread;
    w.runtime.block_on(async { w.demo.bots[0].send_text(&group_id(&memes).unwrap(), "one more", None).await.unwrap() });
    // Itself: the demo's own there are unread already.
    until(cx, "unread", |_| unread() > 0 && you.messages(&group_id(&memes).unwrap(), 20, None).iter().any(|m| m.body == "one more"));
    w.events.send(Event::Pressed { tag: memes.clone(), action: Some(MARK_READ.into()), typed: None, token: None }).unwrap();
    until(cx, "read", |_| unread() == 0);
    withdrawn(&mut w, cx, &memes);
    assert_ne!(open_now(cx), Some(memes.clone()));

    // A click opens it in front, and seen, its notification goes.
    press(&w, None, None);
    until(cx, "open", |cx| open_now(cx) == Some(g.clone()));
    if cfg!(target_os = "macos") {
        // There the app comes forward as a whole (GPUI's test one doesn't).
        cx.update(|window, _| window.activate_window());
    }
    until(cx, "in front", |cx| cx.update(|window, _| window.is_window_active()));
    withdrawn(&mut w, cx, &g);
}

/// Read on the phone, or here from a menu, a chat's notification goes: no
/// press, the chat never opened, our window behind. Read in part it says
/// what's left; a ring's and a failed reply's have nothing to do with it.
#[gpui_kit::test]
fn a_chat_read_somewhere_else_takes_its_note_down(cx: &mut TestAppContext) {
    let (mut w, cx) = open(cx);
    let app = w.app.clone();
    let memes = cx.update(|_, cx| app.read(cx).debug_group_b64("memes")).expect("#memes");
    let (gid, me, ada) = (group_id(&memes).unwrap(), w.demo.you.me(), w.demo.bots[0].me());
    let say = |w: &World, text: &str| w.runtime.block_on(w.demo.bots[0].send_text(&gid, text, None)).unwrap();
    let words = guild_core::calls::words::ring_words(&guild_core::calls::words::Ring::Direct { name: "Ada".into(), video: false });
    let others = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| app.update(cx, |a, cx| {
            a.post_ring("call-7".into(), memes.clone(), words.clone(), cx);
            a.debug_post_reply_failed(&memes, cx);
        }))
    };
    others(cx);
    let failed = format!("reply-failed:{memes}");
    let mut first = vec![posted(&mut w, cx).0.tag, posted(&mut w, cx).0.tag];
    first.sort();
    assert_eq!(first, ["call-7", failed.as_str()]);

    // Two of Ada's. The phone reads the first, then the other.
    let one = say(&w, "one");
    let two = say(&w, "two");
    let (n, _) = posted(&mut w, cx);
    assert_eq!((n.tag.as_str(), n.body.as_str(), n.quiet), (memes.as_str(), "Ada: two (+1 more)", false));
    w.demo.network.read_sync(&me, &[(ada.clone(), one)]);
    let (n, _) = posted(&mut w, cx);
    assert_eq!((n.tag.as_str(), n.body.as_str(), n.quiet), (memes.as_str(), "Ada: two", true));
    w.demo.network.read_sync(&me, &[(ada.clone(), two)]);
    assert_eq!(taken_down(&mut w, cx, &memes), [memes.clone()], "and nothing else");

    // Here, with Mark As Read on the server.
    cx.executor().advance_clock(Duration::from_secs(6));
    say(&w, "three");
    assert_eq!(posted(&mut w, cx).0.body, "Ada: three");
    let sid = w.demo.server.0.clone();
    w.demo.you.mark_server_read(&sid);
    let down = taken_down(&mut w, cx, &memes);
    assert!(!down.contains(&failed) && !down.contains(&"call-7".to_string()), "{down:?}");
    assert!(cx.update(|window, cx| !window.is_window_active() && app.read(cx).selected_group.as_deref() != Some(memes.as_str())));
}

/// Reactions to a message of ours: a notification of its own, without a
/// chat's buttons; the next one says more without popping up; one taken
/// back, less; and looked at, it goes.
#[gpui_kit::test]
fn reactions_to_ours_have_a_note_of_their_own(cx: &mut TestAppContext) {
    let (mut w, cx) = open(cx);
    let you = w.demo.you.clone();
    you.set_reaction_notify(guild_core::engine::reaction_notes::ReactionNotify::Everywhere);
    let app = w.app.clone();
    let memes = cx.update(|_, cx| app.read(cx).debug_group_b64("memes")).expect("#memes");
    let g = group_id(&memes).unwrap();
    let at = w.runtime.block_on(async { you.send_text(&g, "who has the ladder?", None).await.unwrap() });
    let r = MessageRef { group: g, author: you.me(), sent_at: at };
    let (ada, second) = (w.demo.bots[0].clone(), w.demo.bots[1].clone());
    until(cx, "they have it", |_| [&ada, &second].iter().all(|b| b.messages(&g, 20, None).iter().any(|m| m.sent_at == at)));
    let react = |w: &World, who: &Client, e: &str, add: bool| w.runtime.block_on(who.react(&r, guild_core::control::ReactionEmoji::Unicode(e.into()), add)).unwrap();
    let tag = format!("reactions:{memes}:{at}");
    let name = you.display_name(&second.me());

    react(&w, &ada, "👍", true);
    let (n, _) = posted(&mut w, cx);
    assert_eq!((n.tag.as_str(), n.body.as_str(), n.silent, n.quiet), (tag.as_str(), "Ada reacted 👍 to “who has the ladder?”", false, false));
    assert!(n.title.starts_with("#memes") && n.buttons.is_empty() && n.photo.is_none(), "{n:?}");
    react(&w, &second, "🎉", true);
    let (n, _) = posted(&mut w, cx);
    assert_eq!((n.tag.as_str(), n.body, n.silent), (tag.as_str(), format!("Ada and {name} reacted 👍 🎉 to “who has the ladder?”"), true));
    react(&w, &ada, "👍", false);
    let (n, _) = posted(&mut w, cx);
    assert_eq!((n.body, n.silent, n.quiet), (format!("{name} reacted 🎉 to “who has the ladder?”"), false, true));
    you.mark_read(&g);
    taken_down(&mut w, cx, &tag);
}

/// With the phone in use, a message waits: read there meanwhile it's never
/// posted, however close to its time, and one that isn't comes.
#[gpui_kit::test]
fn a_message_waits_for_the_phone_in_use(cx: &mut TestAppContext) {
    let (mut w, cx) = open(cx);
    let app = w.app.clone();
    let memes = cx.update(|_, cx| app.read(cx).debug_group_b64("memes")).expect("#memes");
    let (gid, me, ada) = (group_id(&memes).unwrap(), w.demo.you.me(), w.demo.bots[0].me());
    let say = |w: &World, text: &str| w.runtime.block_on(w.demo.bots[0].send_text(&gid, text, None)).unwrap();
    let waiting = |cx: &mut VisualTestContext| cx.update(|_, cx| app.read(cx).notify_fold != Default::default());
    // The phone reads something.
    let old = say(&w, "old");
    posted(&mut w, cx);
    w.demo.network.read_sync(&me, &[(ada.clone(), old)]);
    taken_down(&mut w, cx, &memes);

    let quick = say(&w, "quick");
    until(cx, "it's held", waiting);
    w.demo.network.read_sync(&me, &[(ada.clone(), quick)]);
    // (`taken_down` fails on any post.)
    taken_down(&mut w, cx, &memes);
    say(&w, "slow");
    let start = now_ms();
    assert_eq!(posted(&mut w, cx).0.body, "Ada: slow");
    assert!(now_ms() - start >= guild_core::notify_fold::ELSEWHERE_MS);
}

/// One up from the last run, of which only the system knows: as the app
/// starts, the chats with nothing unread have theirs taken down.
#[gpui_kit::test]
fn one_from_the_last_run_goes_if_its_chat_is_read(cx: &mut TestAppContext) {
    let (mut w, cx) = open(cx);
    // #general, which `open` left on screen but behind: read by then.
    let general = w.app.clone();
    let general = cx.update(|_, cx| general.read(cx).selected_group.clone()).unwrap();
    let down = taken_down(&mut w, cx, &general);
    let family = family(&w);
    assert!(family.unread > 0 && !down.contains(&family.group), "unread still: {down:?}");
}

/// A ring has its own, until it ends; the friend map's shows in our window
/// if the system can't.
#[gpui_kit::test]
fn rings_and_what_the_system_cant_show(cx: &mut TestAppContext) {
    let (mut w, cx) = open(cx);
    let app = w.app.clone();
    let words = guild_core::calls::words::ring_words(&guild_core::calls::words::Ring::Direct { name: "Ada".into(), video: false });
    cx.update(|_, cx| app.update(cx, |a, cx| a.post_ring("call-7".into(), "g1".into(), words, cx)));
    let (n, _) = posted(&mut w, cx);
    assert_eq!((n.tag.as_str(), n.title.as_str(), n.kind, n.toast.is_none()), ("call-7", "Ada", Kind::Ring, true));
    // It isn't ringing by the call's own account, so it goes at its turn.
    cx.update(|_, cx| app.update(cx, |a, cx| a.ring_notes_follow(cx)));
    withdrawn(&mut w, cx, "call-7");

    let chat_note = from_ada(&w, "Zy0x", "#general", "hi");
    notify(&w, cx, vec![chat_note]);
    let (n, _) = posted(&mut w, cx);
    w.events.send(Event::NotShown(Box::new(n))).unwrap();
    let shown = |cx: &mut VisualTestContext| cx.update(|_, cx| app.read(cx).toasts.iter().map(|(t, _)| (t.title.clone(), t.group.clone())).collect::<Vec<_>>());
    until(cx, "in our window", |cx| shown(cx) == [("#general".to_string(), Some("Zy0x".to_string()))]);
    cx.update(|_, cx| app.update(cx, |a, cx| a.map_toast("Ada".into(), "buzzed you".into(), cx)));
    let (n, _) = posted(&mut w, cx);
    assert_eq!((n.tag.as_str(), n.kind), ("friend-map", Kind::Plain));
    w.events.send(Event::NotShown(Box::new(n))).unwrap();
    until(cx, "that too", |cx| shown(cx).len() == 2);
    let _ = &w.commands;
}

/// Closing the window quits on Linux and Windows, and the notifications
/// are told, though the window's view is gone by then.
#[gpui_kit::test]
fn quitting_by_the_window_tells_the_notifications(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let mut posts = w.posts.unwrap();
    drop(w.app);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    cx.app.borrow_mut().shutdown();
    assert!(std::iter::from_fn(|| posts.try_recv().ok()).any(|c| matches!(c, Command::Quit(_))));
}

/// So are servers: an Online that only idling had changed is put back, and
/// they hear we're offline.
#[gpui_kit::test]
fn quitting_by_the_window_puts_our_presence_right(cx: &mut TestAppContext) {
    use guild_core::presence::PresenceState;
    let (w, cx) = open(cx);
    let you = w.demo.you.clone();
    let app = w.app.clone();
    cx.update(|_, cx| app.update(cx, |a, _| a.debug_went_idle()));
    w.runtime.block_on(you.set_presence(PresenceState::Idle));
    assert_eq!(you.my_presence().state, PresenceState::Idle);
    drop((app, w.app));
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    cx.app.borrow_mut().shutdown();
    assert_eq!(you.my_presence().state, PresenceState::Online);
}

/// The whole of it on Linux: a message, D-Bus, a server with KDE's typed
/// reply, and back.
#[cfg(target_os = "linux")]
#[gpui_kit::test]
fn through_a_real_bus(cx: &mut TestAppContext) {
    use super::linux::fake::{Fake, KDE};
    let bus = crate::private_bus::Bus::start();
    let (mut w, cx) = open(cx);
    let server = w.runtime.block_on(Fake::start(&bus, KDE));
    w.runtime.spawn(super::linux::run(Some(bus.address.clone()), w.posts.take().unwrap(), w.events.clone()));
    let g = family(&w).group;
    let gid = group_id(&g).unwrap();
    let n = from_ada(&w, &g, "Family", "dinner <at> 7 & after?");
    notify(&w, cx, vec![n]);
    until(cx, "at the server", |_| server.sent().len() == 1);
    let s = server.sent()[0].clone();
    assert_eq!((s.summary.as_str(), s.body.as_str()), ("Family", "Ada: dinner &lt;at&gt; 7 &amp; after?"));
    assert!(s.hints.contains_key("image-data"), "her face, as pixels");
    assert!(s.actions.contains(&"inline-reply".to_string()));
    w.runtime.block_on(server.reply(s.id, "sunday works"));
    let you = w.demo.you.clone();
    until(cx, "sent from the notification", |_| you.messages(&gid, 20, None).iter().any(|m| m.body == "sunday works" && m.sending.is_none()));

    // The next is taken down when its chat is on screen.
    let app = w.app.clone();
    cx.executor().advance_clock(Duration::from_secs(6));
    let general = cx.update(|_, cx| app.read(cx).debug_group_b64("memes")).expect("#memes");
    let n = from_ada(&w, &general, "#memes", "lol");
    notify(&w, cx, vec![n]);
    until(cx, "the next", |_| server.sent().len() == 2);
    let id = server.sent()[1].id;
    cx.update(|window, _| window.activate_window());
    until(cx, "in front", |cx| cx.update(|_, cx| app.read(cx).window_active));
    assert!(server.up().contains(&id));
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_select_channel("memes", cx)));
    until(cx, "closed at the server", |_| server.closed().contains(&id));
}
