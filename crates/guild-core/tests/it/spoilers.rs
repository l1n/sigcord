//! What's behind a spoiler stays covered where a message's words stand
//! outside it, with nothing to tap (docs/design/spoilers.md): on the mock
//! network, from typing it to each of those places.

use guild_core::backend::{Backend, OutgoingMessage, PollSpec, Quote, Sticker};
use guild_core::client::{group_id, ChannelEdit, Client, ClientOptions};
use guild_core::engine::copy_ids::CopyTarget;
use guild_core::engine::reaction_notes::ReactionNotify;
use guild_core::ids::*;
use guild_core::lang;
use guild_core::manifest::{ChannelKind, Visibility};
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::rich::{compose, COVER};
use guild_core::views::{MessageView, Notification};
use std::sync::Arc;
use tokio::sync::broadcast::Receiver;

use crate::support::*;

const TYPED: &str = "the killer is ||the butler||, sorry";
const COVERED: &str = "the killer is ■■■■, sorry";

struct World {
    you: Client,
    ada: Client,
    ada_b: MockBackend,
    sid: ServerId,
    general: GroupId,
    notes: Receiver<Notification>,
}

/// A server of Ada's, with you in it.
async fn world() -> World {
    let net = MockNetwork::new();
    let (you_b, ada_b) = (net.account("You"), net.account("Ada"));
    let client = |b: &MockBackend| Client::start(Arc::new(b.clone()), ClientOptions::default());
    let (you, ada) = (client(&you_b).await, client(&ada_b).await);
    let sid = ada.create_server("Night Owls", None).await.unwrap();
    let general = ada.manifest(&sid).unwrap().channels[0].group.id;
    ada.invite(&sid, &you.me(), true).await.unwrap();
    until("you're in", || you.manifest(&sid).is_some() && you.group_info(&general).is_some_and(|i| i.members.contains(&you.me()))).await;
    let notes = you.notifications();
    World { you, ada, ada_b, sid, general, notes }
}

fn shown(who: &Client, g: &GroupId, at: u64) -> Option<MessageView> {
    who.messages(g, 100, None).into_iter().find(|m| m.sent_at == at)
}

impl World {
    /// Ada's, as her Signal sends it, once you have it.
    async fn from_ada(&self, msg: OutgoingMessage) -> MessageView {
        let at = self.ada_b.send(&self.general, msg).await.unwrap();
        until("Ada's message", || shown(&self.you, &self.general, at).is_some()).await;
        shown(&self.you, &self.general, at).unwrap()
    }

    async fn typed(&self, typed: &str) -> MessageView {
        let (body, ranges) = compose(typed);
        self.from_ada(OutgoingMessage { body, ranges, ..Default::default() }).await
    }

    fn at(&self, m: &MessageView) -> MessageRef {
        MessageRef { group: self.general, author: Aci(m.author.clone()), sent_at: m.sent_at }
    }

    /// The next message's notification's text.
    async fn notified(&mut self) -> String {
        loop {
            let n = within("a notification", self.notes.recv()).await.unwrap();
            if n.read.is_none() {
                return n.body;
            }
        }
    }
}

/// The message itself has the words, for a tap; what stands for it has not.
#[tokio::test]
async fn what_stands_for_a_message_has_its_spoilers_covered() {
    let mut w = world().await;
    let m = w.typed(TYPED).await;
    assert_eq!(w.notified().await, COVERED);
    assert!(m.spans.iter().any(|s| s.style.spoiler), "{:?}", m.spans);
    assert_eq!((m.body.as_str(), m.in_a_line()), ("the killer is the butler, sorry", COVERED));
    let copied = w.you.copy_items(&CopyTarget::Message { group: m.group.clone(), author: m.author.clone(), sent_at: m.sent_at }).remove(0).text;
    assert!(copied.contains("the butler"), "copied whole: {copied}");

    // Over a reply, here and where the quote came with its ranges.
    let reply = w.you.send_text(&w.general, "I knew it", Some(&w.at(&m))).await.unwrap();
    until("Ada has it", || shown(&w.ada, &w.general, reply).is_some()).await;
    for who in [&w.you, &w.ada] {
        let v = shown(who, &w.general, reply).unwrap();
        assert_eq!(v.quote.unwrap().text, COVERED);
        assert!(v.spoken.said.contains("the killer is spoiler, sorry") && !v.spoken.said.contains("butler"), "{}", v.spoken.said);
        assert_eq!(v.line, None, "its own words have nothing to hide");
    }

    // A search finds it by them, and draws it as the chat does.
    let hit = w.you.search("butler", None, 10).await.remove(0);
    assert!(hit.message.spans == m.spans && hit.preview.is_none());

    // A thread on it isn't named after them, and its row covers them.
    assert_eq!(guild_core::thread_words::create_form(m.in_a_line()).name, "the killer is …, sorry");
    w.you.create_thread(&w.at(&m), "Whodunit").await.unwrap();
    until("the thread", || w.you.threads(&w.general).len() == 1).await;
    assert_eq!(w.you.threads(&w.general)[0].preview, COVERED);
}

/// A reaction's notification says to what.
#[tokio::test]
async fn a_reaction_to_one_says_no_more() {
    let mut w = world().await;
    w.you.set_reaction_notify(ReactionNotify::Everywhere);
    let at = w.you.send_text(&w.general, TYPED, None).await.unwrap();
    until("Ada has it", || shown(&w.ada, &w.general, at).is_some()).await;
    w.ada.react(&MessageRef { group: w.general, author: w.you.me(), sent_at: at }, guild_core::control::ReactionEmoji::Unicode("😱".into()), true).await.unwrap();
    let note = w.notified().await;
    assert!(note.contains(COVERED) && !note.contains("butler"), "{note}");
}

/// A forum's list has the start of each post.
#[tokio::test]
async fn a_forums_rows() {
    let w = world().await;
    let forum = w.ada.create_channel(&w.sid, "theories", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    w.ada.edit_channel(&w.sid, &forum, ChannelEdit { forum: Some(true), ..Default::default() }).await.unwrap();
    let g = w.ada.manifest(&w.sid).unwrap().channel(&forum).unwrap().group.id;
    w.ada.create_post(&g, "Who did it", &format!("I say {TYPED}"), &[]).await.unwrap();
    until("the post", || w.ada.threads(&g).len() == 1).await;
    assert_eq!(w.ada.threads(&g)[0].preview, format!("I say {COVERED}"));
}

/// Over a mention, an emoji, a link and a line break, and over everything.
#[tokio::test]
async fn whatever_it_hides() {
    let mut w = world().await;
    let to_ada = format!("ask ||<@{}>||", w.ada.me().0);
    for (typed, covered) in [
        (to_ada.as_str(), "ask ■■■■"),
        ("bring ||🦉|| 🦉", "bring ■■■■ 🦉"),
        ("see ||https://example.org/the-end||", "see ■■■■"),
        ("it ends\n||badly\nfor all||\nbye", "it ends\n■■■■\nbye"),
        ("||all of it||", "■■■■"),
    ] {
        let m = w.typed(typed).await;
        assert_eq!(w.notified().await, covered, "{typed}");
        assert_eq!(m.in_a_line(), covered, "{typed}");
        let reply = w.you.send_text(&w.general, "oh", Some(&w.at(&m))).await.unwrap();
        assert_eq!(shown(&w.you, &w.general, reply).unwrap().quote.unwrap().text, covered, "{typed}");
    }
}

/// A reply from Signal's own app to a message we don't have: all that's
/// known of that is the quote, and its ranges.
#[tokio::test]
async fn a_quote_from_signals_app() {
    let w = world().await;
    let (text, ranges) = compose(TYPED);
    let quote = Quote { author: w.you.me(), sent_at: 1_000, text, ranges, group: None };
    let m = w.from_ada(OutgoingMessage { body: "no way".into(), quote: Some(quote), ..Default::default() }).await;
    assert_eq!(m.quote.unwrap().text, COVERED);
}

/// With no text there's a word for what it is, so an answer's bar never ends
/// in ": ".
#[tokio::test]
async fn a_word_where_theres_no_text() {
    let demo = guild_core::demo::start(None, false).await.unwrap();
    let chats: Vec<_> = demo.you.servers().iter().flat_map(|s| demo.you.channels(&s.id).categories).flat_map(|k| k.channels).collect();
    let all: Vec<MessageView> = chats.iter().flat_map(|c| demo.you.messages(&group_id(&c.group).unwrap(), 500, None)).collect();
    for m in &all {
        assert!(!m.in_a_line().trim().is_empty(), "nothing stands for {m:?}");
    }
    let w = world().await;
    let sticker = Sticker { pack: PackRef { pack_id: "aa".into(), pack_key: "bb".into() }, sticker_id: 1, emoji: "🦉".into() };
    let dir = std::env::temp_dir().join(format!("sg-spoilers-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    let sound = dir.join("Ada's phone 2026-09-01.m4a");
    std::fs::write(&sound, [3; 10]).unwrap();
    let poll = PollSpec { question: "who did it?".into(), options: vec!["the butler".into(), "the cook".into()], allow_multiple: false };
    for (msg, word) in [
        (OutgoingMessage { sticker: Some(sticker), ..Default::default() }, "Sticker"),
        (OutgoingMessage { voice: true, attachments: vec![sound.to_string_lossy().into()], ..Default::default() }, "Voice message"),
        (OutgoingMessage { poll: Some(poll), ..Default::default() }, "Poll: who did it?"),
    ] {
        assert_eq!(w.from_ada(msg).await.in_a_line(), word);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The cover is no word: the same in every language, where a screen reader
/// has one of its own.
#[tokio::test]
async fn in_another_language() {
    let w = world().await;
    let m = w.typed(TYPED).await;
    let reply = w.you.send_text(&w.general, "oh", Some(&w.at(&m))).await.unwrap();
    lang::with(lang::MADE_UP, || {
        let v = shown(&w.you, &w.general, reply).unwrap();
        assert_eq!(v.quote.unwrap().text, COVERED);
        assert!(!v.spoken.said.contains(COVER) && !v.spoken.said.contains("spoiler"), "{}", v.spoken.said);
        assert_eq!(shown(&w.you, &w.general, m.sent_at).unwrap().in_a_line(), COVERED);
    });
}
