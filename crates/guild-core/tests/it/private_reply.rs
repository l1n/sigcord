//! Replying privately (docs/design/private-replies.md), on the mock
//! network: what goes over the wire, what's shown of it, and a quote that
//! names a chat it may not.

use guild_core::backend::{Backend, BackendEvent, OutgoingMessage, Quote};
use guild_core::client::{Client, ClientOptions};
use guild_core::ids::*;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::views::MessageView;
use std::sync::Arc;

use crate::support::*;

const NOT_HERE: &str = "That message can't be answered here.";

struct World {
    you: Client,
    ada: Client,
    ada_b: MockBackend,
    cy: Client,
    /// You, Ada and Cy.
    club: GroupId,
    /// A server of Ada's, with you in it.
    general: GroupId,
    /// The 1:1 chat of you two: its id in your apps, and in Ada's.
    you_ada: GroupId,
    ada_you: GroupId,
}

async fn world() -> World {
    let net = MockNetwork::new();
    let (you_b, ada_b, cy_b) = (net.account("You"), net.account("Ada"), net.account("Cy"));
    let client = |b: &MockBackend| Client::start(Arc::new(b.clone()), ClientOptions::default());
    let (you, ada, cy) = (client(&you_b).await, client(&ada_b).await, client(&cy_b).await);
    let club = ada_b.create_group("Book club", "", &[you.me(), cy.me()]).await.unwrap().id;
    let sid = ada.create_server("Night Owls", None).await.unwrap();
    let general = ada.manifest(&sid).unwrap().channels[0].group.id;
    ada.invite(&sid, &you.me(), true).await.unwrap();
    until("you're in both", || you.group_info(&club).is_some() && you.manifest(&sid).is_some() && you.group_info(&general).is_some_and(|i| i.members.contains(&you.me()))).await;
    until("Cy is in the club", || cy.group_info(&club).is_some()).await;
    let (you_ada, ada_you) = (dm_group(&ada.me()).unwrap(), dm_group(&you.me()).unwrap());
    World { you, ada, ada_b, cy, club, general, you_ada, ada_you }
}

/// What `who` has of the message of `at` in `g`.
fn shown(who: &Client, g: &GroupId, at: u64) -> Option<MessageView> {
    who.messages(g, 100, None).into_iter().find(|m| m.sent_at == at)
}

/// `body` from Ada in `g`, once you have it.
async fn from_ada(w: &World, g: &GroupId, body: &str) -> MessageRef {
    let sent_at = w.ada_b.send(g, OutgoingMessage { body: body.into(), ..Default::default() }).await.unwrap();
    until("Ada's message", || shown(&w.you, g, sent_at).is_some()).await;
    MessageRef { group: *g, author: w.ada.me(), sent_at }
}

/// A plain group's and a channel's message, answered: it lands in the 1:1
/// chat of both, with the quote and the name of the chat it's from.
#[tokio::test]
async fn it_goes_to_the_author_alone() {
    let w = world().await;
    for (g, name, server) in [(w.club, "Book club", false), (w.general, "#general", true)] {
        let r = from_ada(&w, &g, "who wants the last ticket?").await;
        assert!(shown(&w.you, &g, r.sent_at).unwrap().actions.can_reply_privately);
        let at = w.you.send_text(&w.you_ada, "me, but don't tell Cy", Some(&r)).await.unwrap();
        until("Ada has it", || shown(&w.ada, &w.ada_you, at).is_some()).await;
        for (who, chat) in [(&w.you, &w.you_ada), (&w.ada, &w.ada_you)] {
            let q = shown(who, chat, at).unwrap().quote.unwrap();
            assert_eq!((q.author.as_str(), q.sent_at, q.text.as_str()), (w.ada.me().0.as_str(), r.sent_at, "who wants the last ticket?"));
            let from = q.from.expect("the chat it's from");
            assert_eq!((from.group, from.server.is_some(), from.thread), (g.to_base64(), server, None));
            assert!(from.name.contains(name), "{}", from.name);
        }
        assert!(shown(&w.you, &g, at).is_none() && shown(&w.cy, &w.club, at).is_none(), "the group sees nothing of it");
    }
}

/// Where it's offered: others' messages in a group, not ours, a deleted
/// one or a 1:1 chat's. And what's refused when it's sent anyway.
#[tokio::test]
async fn only_to_who_wrote_it() {
    let w = world().await;
    let r = from_ada(&w, &w.club, "hello").await;
    let may = |g: &GroupId, at| shown(&w.you, g, at).unwrap().actions.can_reply_privately;
    let ours = w.you.send_text(&w.club, "hi", None).await.unwrap();
    assert!(!may(&w.club, ours));
    let alone = w.ada_b.send(&w.ada_you, OutgoingMessage { body: "psst".into(), ..Default::default() }).await.unwrap();
    until("Ada's message", || shown(&w.you, &w.you_ada, alone).is_some()).await;
    assert!(!may(&w.you_ada, alone));

    let you_cy = dm_group(&w.cy.me()).unwrap();
    let mine = MessageRef { author: w.you.me(), sent_at: ours, ..r.clone() };
    for (to, r) in [(&you_cy, &r), (&w.general, &r), (&w.you_ada, &mine)] {
        assert_eq!(w.you.send_text(to, "no", Some(r)).await.unwrap_err().user_text(0), NOT_HERE);
        assert!(w.you.start_text(to, "no", Some(r)).await.is_err());
    }

    w.ada.delete_message(&w.club, r.sent_at).await.unwrap();
    until("deleted", || shown(&w.you, &w.club, r.sent_at).is_some_and(|m| m.deleted)).await;
    assert!(!may(&w.club, r.sent_at));
    assert!(w.you.send_text(&w.you_ada, "no", Some(&r)).await.is_err());
}

/// A message in a thread: the quote leads into it. And a webhook's post,
/// which its host only carried: nobody to answer.
#[tokio::test]
async fn in_a_thread_and_from_a_webhook() {
    let w = world().await;
    let sid = ServerId(w.ada.servers().into_iter().find(|s| s.name == "Night Owls").unwrap().id);
    let root = from_ada(&w, &w.general, "the roof").await;
    let id = w.ada.create_thread(&root, "Roof").await.unwrap();
    let inside = w.ada.send_in_thread(&sid, &id, "it leaks", None).await.unwrap();
    let here = || w.you.thread_messages(&sid, &id).into_iter().find(|m| m.sent_at == inside);
    until("the thread", || here().is_some()).await;
    assert!(here().unwrap().actions.can_reply_privately);
    let r = MessageRef { group: w.general, author: w.ada.me(), sent_at: inside };
    let at = w.you.send_text(&w.you_ada, "I have a ladder", Some(&r)).await.unwrap();
    let from = shown(&w.you, &w.you_ada, at).unwrap().quote.unwrap().from.unwrap();
    assert_eq!(from.thread.as_deref(), Some(id.as_str()));

    w.ada.host_webhooks("https://hooks.example.org/").await.unwrap();
    until("Ada hosts", || !w.ada.webhook_hosts(&sid).is_empty()).await;
    let channel = w.ada.manifest(&sid).unwrap().channels[0].id.clone();
    let (hook, token) = w.ada.create_webhook(&sid, &channel, "Builds", &w.ada.me()).await.unwrap();
    until("you have it", || w.you.webhooks(&sid).iter().any(|h| h.id == hook)).await;
    let post = guild_core::webhook::WebhookPayload { content: Some("Build passed".into()), ..Default::default() };
    let sent_at = w.ada.webhook_post(&hook, &token, &post).await.unwrap();
    until("the post", || shown(&w.you, &w.general, sent_at).is_some_and(|m| m.webhook.is_some())).await;
    assert!(!shown(&w.you, &w.general, sent_at).unwrap().actions.can_reply_privately);
    let r = MessageRef { sent_at, ..r };
    assert_eq!(w.you.send_text(&w.you_ada, "no", Some(&r)).await.unwrap_err().user_text(0), NOT_HERE);
}

/// A quote made up to name another chat: of a message that isn't the other
/// person's, or in a group. The message stays and its quote goes, as in
/// Signal's apps. One of a group we aren't in is shown, with no name.
#[tokio::test]
async fn a_quote_that_names_a_chat_it_may_not() {
    let w = world().await;
    let sent = from_ada(&w, &w.club, "hello").await.sent_at;
    let quote = |author: Aci, group: GroupId| Some(Quote { author, sent_at: sent, text: "hello".into(), ranges: vec![], group: Some(group) });
    let send = |to: GroupId, quote| {
        let b = w.ada_b.clone();
        async move { b.send(&to, OutgoingMessage { body: "look".into(), quote, ..Default::default() }).await.unwrap() }
    };
    // Ada may answer yours, not her own or Cy's.
    for who in [w.ada.me(), w.cy.me()] {
        let at = send(w.ada_you, quote(who, w.club)).await;
        until("it came", || shown(&w.you, &w.you_ada, at).is_some()).await;
        assert!(shown(&w.you, &w.you_ada, at).unwrap().quote.is_none());
    }
    let at = send(w.club, quote(w.you.me(), w.general)).await;
    until("it came", || shown(&w.you, &w.club, at).is_some()).await;
    assert!(shown(&w.you, &w.club, at).unwrap().quote.is_none());

    let at = send(w.ada_you, quote(w.you.me(), GroupId([7; 32]))).await;
    until("it came", || shown(&w.you, &w.you_ada, at).is_some()).await;
    let q = shown(&w.you, &w.you_ada, at).unwrap().quote.unwrap();
    assert_eq!((q.text.as_str(), q.from), ("hello", None));
}

/// What someone on official Signal gets: the chat is named only when it's
/// another.
#[tokio::test]
async fn an_ordinary_reply_names_no_chat() {
    let net = MockNetwork::new();
    let (you_b, dee) = (net.account("You"), net.account("Dee"));
    let you = Client::start(Arc::new(you_b.clone()), ClientOptions::default()).await;
    let g = dee.create_group("Two of us", "", &[you.me()]).await.unwrap().id;
    let sent_at = dee.send(&g, OutgoingMessage { body: "one".into(), ..Default::default() }).await.unwrap();
    until("you have it", || shown(&you, &g, sent_at).is_some()).await;
    let r = MessageRef { group: g, author: dee.me(), sent_at };
    for (to, named) in [(g, None), (dm_group(&dee.me()).unwrap(), Some(g))] {
        you.send_text(&to, "yes", Some(&r)).await.unwrap();
        let got = std::cell::RefCell::new(vec![]);
        until("Dee has it", || {
            let quotes = dee.drain().into_iter().filter_map(|e| match e {
                BackendEvent::Message { quote, .. } => quote,
                _ => None,
            });
            got.borrow_mut().extend(quotes);
            !got.borrow().is_empty()
        })
        .await;
        let q = got.into_inner().remove(0);
        assert_eq!((q.group, q.sent_at, q.text.as_str()), (named, sent_at, "one"));
    }
}
