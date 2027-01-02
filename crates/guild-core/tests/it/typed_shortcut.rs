//! `+:emoji:` and `s/old/new` typed in a composer (see
//! docs/design/composing.md, Typed shortcuts): which message they act on,
//! that nothing is posted, and what refuses them.

use guild_core::backend::{Backend as _, CallUpdate};
use guild_core::client::{ChannelEdit, Client, ClientError, ClientOptions, NewEmoji, SlashOutcome, TypedIn};
use guild_core::ids::*;
use guild_core::manifest::{ChannelKind, OverrideTarget, Permissions, Visibility};
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::png::{bouncing_emoji, draw_emoji, Face};
use guild_core::typed_shortcut as ts;
use guild_core::views::MessageView;
use std::sync::Arc;
use std::time::Duration;

use crate::support::*;

struct World {
    net: MockNetwork,
    you: Client,
    ada_b: MockBackend,
    ada: Client,
    sid: ServerId,
    general: GroupId,
}

fn opts() -> ClientOptions {
    ClientOptions { admin_reconcile_delay: Duration::from_millis(50), ..Default::default() }
}

/// Ada's server, with a still and an animated emoji; You're a member.
async fn world() -> World {
    let net = MockNetwork::new();
    let (you_b, ada_b) = (net.account("You"), net.account("Ada"));
    let you = Client::start(Arc::new(you_b), opts()).await;
    let ada = Client::start(Arc::new(ada_b.clone()), opts()).await;
    let sid = ada.create_server("Night Owls", None).await.unwrap();
    ada.invite(&sid, &you.me(), true).await.unwrap();
    let still = NewEmoji { name: "owl_eyes".into(), image: draw_emoji(64, 0x8E6E53, Face::Eyes), fallback: "🦉".into() };
    let moving = NewEmoji { name: "spin".into(), image: bouncing_emoji(64, 0x8E6E53, Face::Eyes, 3), fallback: "🌀".into() };
    ada.upload_emoji(&sid, vec![still, moving]).await.unwrap();
    let general = ada.manifest(&sid).unwrap().channels[0].group.id;
    let w = World { net, you, ada_b, ada, sid, general };
    w.synced().await;
    until("You're in #general", || w.you.group_info(&general).is_some_and(|i| i.members.contains(&w.you.me()))).await;
    w
}

impl World {
    async fn synced(&self) {
        let v = self.ada.manifest(&self.sid).unwrap().version;
        until("You have the manifest", || self.you.manifest(&self.sid).is_some_and(|m| m.version == v)).await;
    }

    /// Ada says it, and You have it.
    async fn ada_says(&self, g: &GroupId, text: &str) -> u64 {
        let at = self.ada.send_text(g, text, None).await.unwrap();
        until("You have Ada's message", || self.you.messages(g, 50, None).iter().any(|m| m.sent_at == at)).await;
        at
    }

    /// You say it from the composer, and it has gone.
    async fn you_say(&self, g: &GroupId, text: &str) -> u64 {
        let at = self.you.start_text(g, text, None).await.unwrap();
        self.you.send_outcome(g, at).await.unwrap();
        at
    }

    fn at(&self, g: &GroupId, at: u64) -> MessageView {
        self.you.messages(g, 200, None).into_iter().find(|m| m.sent_at == at).expect("the message")
    }

    fn reactions(&self, g: &GroupId, at: u64) -> Vec<String> {
        mine(&self.at(g, at))
    }

    async fn typed(&self, g: &GroupId, text: &str) -> Result<SlashOutcome, ClientError> {
        self.you.run_typed(&on_screen(&self.you, g), text, None, false).await
    }
}

/// Our reactions on it.
fn mine(m: &MessageView) -> Vec<String> {
    m.reactions.iter().filter(|r| r.me).map(|r| r.label.clone()).collect()
}

/// The chat's composer as it looks now.
fn on_screen(c: &Client, g: &GroupId) -> TypedIn {
    TypedIn { group: *g, thread: None, seen: c.messages(g, 200, None).last().map(Into::into) }
}

fn refused(r: Result<SlashOutcome, ClientError>, why: &str) {
    assert_eq!(r.expect_err(why).user_text(0), why);
}

#[tokio::test]
async fn a_reaction_goes_on_the_newest_message_and_nothing_is_posted() {
    let w = world().await;
    let g = &w.general;
    let old = w.ada_says(g, "first").await;
    let at = w.ada_says(g, "second").await;
    // A name, its emoji, the server's own, and one that moves.
    for t in ["+:tada:", "+🦉 ", "+:owl_eyes:", " +:spin: "] {
        assert_eq!(w.typed(g, t).await.unwrap(), SlashOutcome::Acted, "{t}");
    }
    let all = [":owl_eyes:", ":spin:", "🎉", "🦉"];
    let sorted = |mut v: Vec<String>| {
        v.sort();
        v
    };
    assert_eq!(sorted(w.reactions(g, at)), all);
    // Again leaves it there: it adds, never takes away.
    w.typed(g, "+:tada:").await.unwrap();
    assert_eq!(sorted(w.reactions(g, at)), all);
    assert!(w.reactions(g, old).is_empty());
    assert_eq!(w.you.messages(g, 50, None).len(), 2, "nothing was posted");
    until("Ada sees them", || w.ada.messages(g, 50, None).iter().any(|m| m.sent_at == at && m.reactions.len() == 4)).await;
    // They count as picked ones.
    let recent: Vec<String> = w.you.recent_emoji(9, Some(&w.sid)).iter().map(|r| r.label()).collect();
    assert_eq!(recent[0], ":tada:", "used twice: {recent:?}");
    assert!(recent.contains(&":spin:".into()) && recent.contains(&":owl_eyes:".into()));
    // Your own newest message takes one too.
    let own = w.you_say(g, "mine").await;
    w.typed(g, "+:owl:").await.unwrap();
    assert_eq!(w.reactions(g, own), ["🦉"]);
}

#[tokio::test]
async fn anything_else_goes_as_typed() {
    let w = world().await;
    let g = &w.general;
    let at = w.ada_says(g, "hello").await;
    for (typed, sent) in [("+:nosuch:", "+:nosuch:"), ("+:tada: yes", "+🎉 yes"), ("s/foo", "s/foo"), ("+1", "+1")] {
        assert!(matches!(w.typed(g, typed).await.unwrap(), SlashOutcome::Sent { .. }), "{typed}");
        assert_eq!(w.you.messages(g, 50, None).last().unwrap().body, sent);
    }
    // In a reply both are text.
    let r = MessageRef { group: *g, author: w.ada.me(), sent_at: at };
    for (typed, sent) in [("+:tada:", "+🎉"), ("s/hello/hi", "s/hello/hi")] {
        assert!(matches!(w.you.run_typed(&on_screen(&w.you, g), typed, Some(&r), false).await.unwrap(), SlashOutcome::Sent { .. }));
        assert_eq!(w.you.messages(g, 50, None).last().unwrap().body, sent);
    }
    assert!(w.reactions(g, at).is_empty());
    // "/" commands run from here as before.
    assert!(matches!(w.typed(g, "/shrug ok").await.unwrap(), SlashOutcome::Sent { .. }));
    assert_eq!(w.you.messages(g, 50, None).last().unwrap().body, "ok ¯\\_(ツ)_/¯");
}

/// What was newest when Send was pressed, whatever comes before core looks.
#[tokio::test]
async fn one_that_slips_in_meanwhile_isnt_touched() {
    let w = world().await;
    let g = &w.general;
    let mine_at = w.you_say(g, "teh plan").await;
    let seen_at = w.ada_says(g, "is it ready?").await;
    let pressed = on_screen(&w.you, g);
    let late = w.ada_says(g, "never mind, it's cancelled").await;
    w.you.run_typed(&pressed, "+:tada:", None, false).await.unwrap();
    assert_eq!((w.reactions(g, seen_at), w.reactions(g, late)), (vec!["🎉".to_string()], vec![]));
    let mine_late = w.you_say(g, "teh other plan").await;
    w.you.run_typed(&pressed, "s/teh/the", None, false).await.unwrap();
    assert_eq!((w.at(g, mine_at).body, w.at(g, mine_late).body), ("the plan".into(), "teh other plan".into()));

    // Deleted on the way: not the one before it either.
    let gone = w.ada_says(g, "oops").await;
    let pressed = on_screen(&w.you, g);
    w.ada.delete_message(g, gone).await.unwrap();
    until("You see it deleted", || w.at(g, gone).deleted).await;
    refused(w.you.run_typed(&pressed, "+:owl:", None, false).await, ts::GONE.text());
    assert!(w.reactions(g, mine_late).is_empty());
    // Already deleted when pressed: the newest there is.
    w.typed(g, "+:owl:").await.unwrap();
    assert_eq!(w.reactions(g, mine_late), ["🦉"]);
}

#[tokio::test]
async fn in_a_thread_and_a_forum_post() {
    let w = world().await;
    let g = &w.general;
    let root = w.ada_says(g, "picnic?").await;
    let id = w.ada.create_thread(&MessageRef { group: *g, author: w.ada.me(), sent_at: root }, "Picnic").await.unwrap();
    until("You see the thread", || w.you.threads(g).iter().any(|t| t.id == id)).await;
    let place = |id: &str, g: &GroupId| TypedIn { group: *g, thread: Some((w.sid.clone(), id.into())), seen: w.you.thread_messages(&w.sid, id).last().map(Into::into) };
    // Nothing said in it yet: its first message.
    w.you.run_typed(&place(&id, g), "+:tada:", None, false).await.unwrap();
    assert_eq!(w.reactions(g, root), ["🎉"]);
    let said = w.you.start_in_thread(&w.sid, &id, "teh hill", None).await.unwrap();
    w.you.send_outcome(g, said).await.unwrap();
    let below = w.ada_says(g, "in the channel, later").await;
    w.you.run_typed(&place(&id, g), "+:owl:", None, false).await.unwrap();
    w.you.run_typed(&place(&id, g), "s/teh/the", None, false).await.unwrap();
    let m = w.you.thread_messages(&w.sid, &id).pop().unwrap();
    assert_eq!((m.sent_at, m.body.as_str(), mine(&m)), (said, "the hill", vec!["🦉".to_string()]));
    assert!(w.reactions(g, below).is_empty());
    // An unknown name is a message in the thread, not the channel.
    let SlashOutcome::Sent { sent_at } = w.you.run_typed(&place(&id, g), "+:nosuch:", None, false).await.unwrap() else { panic!("a message") };
    w.you.send_outcome(g, sent_at).await.unwrap();
    assert_eq!(w.you.thread_messages(&w.sid, &id).last().unwrap().body, "+:nosuch:");

    w.ada.edit_thread(&w.sid, &id, None, Some(true)).await.unwrap();
    until("archived", || w.you.threads(g).iter().any(|t| t.id == id && t.archived)).await;
    refused(w.you.run_typed(&place(&id, g), "+:tada:", None, false).await, "This thread is archived.");
    refused(w.you.run_typed(&place(&id, g), "s/nosuch/x", None, false).await, "This thread is archived.");

    let ideas = w.ada.create_channel(&w.sid, "ideas", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    w.ada.edit_channel(&w.sid, &ideas, ChannelEdit { forum: Some(true), ..Default::default() }).await.unwrap();
    let fg = w.ada.manifest(&w.sid).unwrap().channel(&ideas).unwrap().group.id;
    until("You're in the forum", || w.you.group_info(&fg).is_some_and(|i| i.members.contains(&w.you.me()))).await;
    let post = w.ada.create_post(&fg, "An idea", "owls at noon", &[]).await.unwrap();
    until("You see the post", || w.you.thread_messages(&w.sid, &post).len() == 1).await;
    w.you.run_typed(&place(&post, &fg), "+:owl_eyes:", None, false).await.unwrap();
    assert_eq!(mine(&w.you.thread_messages(&w.sid, &post)[0]), [":owl_eyes:"]);
}

/// "/" in a thread's composer: what posts goes in the thread, a bot's
/// answer too, and what only a channel can do isn't offered.
#[tokio::test]
async fn slash_commands_in_a_thread() {
    let w = world().await;
    let g = &w.general;
    let root = w.ada_says(g, "picnic?").await;
    let id = w.ada.create_thread(&MessageRef { group: *g, author: w.ada.me(), sent_at: root }, "Picnic").await.unwrap();
    until("You see the thread", || w.you.threads(g).iter().any(|t| t.id == id)).await;
    let names = |thread| w.you.commands_at(g, thread, "").into_iter().map(|c| c.name).collect::<Vec<_>>();
    let gone: Vec<String> = names(false).into_iter().filter(|n| !names(true).contains(n)).collect();
    assert_eq!(gone, ["giphy", "thread"]);
    assert!(w.you.command_hint_at(g, true, "/giphy ").is_none() && w.you.command_hint_at(g, true, "/nick ").is_some());

    let at = TypedIn { group: *g, thread: Some((w.sid.clone(), id.clone())), seen: None };
    let last = |c: &Client| c.thread_messages(&w.sid, &id).pop().unwrap();
    let SlashOutcome::Sent { sent_at } = w.you.run_typed(&at, "/shrug ok", None, false).await.unwrap() else { panic!("a message") };
    w.you.send_outcome(g, sent_at).await.unwrap();
    assert_eq!((last(&w.you).sent_at, last(&w.you).body.as_str()), (sent_at, "ok ¯\\_(ツ)_/¯"));
    let out = w.you.run_typed(&at, "/nick Owlet", None, false).await.unwrap();
    assert_eq!(out, SlashOutcome::Done { notice: "Your nickname here is now Owlet.".into() });
    w.you.run_typed(&at, "/thread more", None, false).await.unwrap();
    assert_eq!(last(&w.you).body, "/thread more", "text here, and no new thread");
    assert_eq!(w.you.threads(g).len(), 1);

    w.ada.register_commands(&w.sid, &w.ada.me(), vec![("weather".into(), "The weather".into(), String::new())]).await.unwrap();
    until("/weather is offered", || names(true).contains(&"weather".to_string())).await;
    let mut asked = w.ada.interactions();
    w.you.run_typed(&at, "/weather", None, false).await.unwrap();
    let i = tokio::time::timeout(WAIT, asked.recv()).await.unwrap().unwrap();
    assert_eq!(i.command, "weather");
    w.ada.reply_to(&i, "Clear skies").await.unwrap();
    until("the answer, in the thread", || last(&w.you).body == "Clear skies").await;
}

#[tokio::test]
async fn refused_in_cores_words_with_nothing_sent() {
    let w = world().await;
    let g = &w.general;
    refused(w.typed(g, "+:tada:").await, ts::NOTHING_TO_REACT_TO.text());
    refused(w.typed(g, "s/a/b").await, ts::NOTHING_TO_EDIT.text());
    let at = w.ada_says(g, "hello").await;
    refused(w.typed(g, "s/hello/bye").await, ts::NOTHING_TO_EDIT.text());
    assert_eq!(w.at(g, at).body, "hello", "never someone else's");

    // The newest thing is a call's line.
    w.net.call(&w.ada_b, g, now_ms() + 5_000, 42, CallUpdate::GroupCall);
    until("the call's line", || w.you.messages(g, 50, None).last().is_some_and(|m| m.call.is_some())).await;
    refused(w.typed(g, "+:tada:").await, ts::CANT_REACT.text());
    assert!(w.reactions(g, at).is_empty(), "not the one before it");

    // Where the channel says no, then a timeout.
    let ch = w.ada.manifest(&w.sid).unwrap().channels[0].id.clone();
    w.ada.set_channel_override(&w.sid, &ch, OverrideTarget::Member(w.you.me()), Permissions::NONE, Permissions::ADD_REACTIONS).await.unwrap();
    w.synced().await;
    refused(w.typed(g, "+:tada:").await, &ClientError::NoReact.user_text(0));
    w.ada.timeout_member(&w.sid, &w.you.me(), Some(now_ms() + 600_000)).await.unwrap();
    w.synced().await;
    let e = w.typed(g, "+:tada:").await.unwrap_err();
    assert!(matches!(e, ClientError::TimedOut { .. }), "{e:?}");
    assert!(w.net.chat_attempts(&w.you.me(), g).is_empty(), "nothing went");
}

#[tokio::test]
async fn a_replacement_edits_your_last_message() {
    let w = world().await;
    let g = &w.general;
    let old = w.you_say(g, "teh start").await;
    let at = w.you_say(g, &format!("**teh** cat and teh dog, <@{}> :tada:", w.ada.me().0)).await;
    w.ada_says(g, "teh reply").await;
    assert_eq!(w.typed(g, "s/teh/the").await.unwrap(), SlashOutcome::Acted);
    let m = w.at(g, at);
    assert_eq!((m.body.as_str(), m.edited), ("the cat and teh dog, @Ada 🎉", true), "the first only");
    assert!(m.spans.iter().any(|s| s.style.bold) && m.spans.iter().any(|s| s.mention.is_some()), "formatting and mentions kept");
    assert_eq!(w.at(g, old).body, "teh start");
    // A shortcode is the emoji it became, on both sides.
    w.typed(g, "s/:tada:/:owl:").await.unwrap();
    assert_eq!(w.at(g, at).body, "the cat and teh dog, @Ada 🦉");
    w.typed(g, "s/ and teh dog/").await.unwrap();
    assert_eq!(w.at(g, at).body, "the cat, @Ada 🦉");
    until("Ada has the edit", || w.ada.messages(g, 50, None).iter().any(|m| m.sent_at == at && m.body == "the cat, @Ada 🦉")).await;

    // Not there, or in the id of a mention: nothing changes.
    refused(w.typed(g, "s/Cat/dog").await, &ts::not_in_it("Cat"));
    let id_part = &w.ada.me().0[..6];
    refused(w.typed(g, &format!("s/{id_part}/x")).await, &ts::not_in_it(id_part));
    assert_eq!(w.at(g, at).body, "the cat, @Ada 🦉");
    let short = w.you_say(g, "ok").await;
    refused(w.typed(g, "s/ok/").await, ts::WOULD_BE_EMPTY.text());
    assert_eq!((w.at(g, short).body.as_str(), w.at(g, short).edited), ("ok", false));

    // Your last isn't plain text: not the one before it.
    w.you.send_poll(g, "ok?", &["yes".into(), "no".into()], false).await.unwrap();
    refused(w.typed(g, "s/ok/fine").await, ts::CANT_EDIT.text());
    assert_eq!(w.at(g, short).body, "ok");
    assert_eq!(w.you.messages(g, 50, None).len(), 5, "nothing was posted");
}

#[tokio::test]
async fn in_a_plain_group_standard_emoji_only() {
    let net = MockNetwork::new();
    let (you_b, ada_b) = (net.account("You"), net.account("Ada"));
    let you = Client::start(Arc::new(you_b.clone()), opts()).await;
    let ada = Client::start(Arc::new(ada_b), opts()).await;
    let g = you_b.create_group("Family", "", &[ada.me()]).await.unwrap().id;
    until("Ada's in it", || ada.group_info(&g).is_some()).await;
    let at = ada.send_text(&g, "dinner?", None).await.unwrap();
    until("You have it", || you.messages(&g, 5, None).iter().any(|m| m.sent_at == at)).await;
    you.run_typed(&on_screen(&you, &g), "+:tada:", None, false).await.unwrap();
    assert_eq!(mine(&you.messages(&g, 5, None)[0]), ["🎉"]);
    // Signal keeps one each: a second takes the first's place, as picked.
    you.run_typed(&on_screen(&you, &g), "+:owl:", None, false).await.unwrap();
    assert_eq!(mine(&you.messages(&g, 5, None)[0]), ["🦉"]);
    assert!(matches!(you.run_typed(&on_screen(&you, &g), "+:owl_eyes:", None, false).await.unwrap(), SlashOutcome::Sent { .. }), "no such emoji here");
    assert!(you.emoji_suggestions(&g, "owl", 9).iter().all(|s| !s.insert.starts_with(':')));
}

#[tokio::test]
async fn suggestions_offer_the_servers_own_first() {
    let w = world().await;
    let got = w.you.emoji_suggestions(&w.general, "owl", 9);
    assert_eq!((got[0].label.as_str(), got[0].insert.as_str()), (":owl_eyes:", ":owl_eyes: "));
    assert!(got.iter().any(|s| s.insert == "🦉 "));
    assert!(w.you.emoji_suggestions(&w.general, "nosuchemoji", 9).is_empty());
}
