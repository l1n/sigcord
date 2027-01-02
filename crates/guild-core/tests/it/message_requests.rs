//! A 1:1 chat with somebody we haven't accepted
//! (docs/design/message-requests.md), on the mock network: what Signal's
//! apps ask in it and what they don't.

use guild_core::backend::{Backend, RequestAnswer};
use guild_core::client::{Client, ClientOptions};
use guild_core::ids::*;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::views::ChannelView;
use std::sync::Arc;

use crate::support::*;

struct World {
    net: MockNetwork,
    you: Client,
    /// Another device of yours.
    tablet: Client,
    ada: Client,
    /// The 1:1 chat of you two: its id in your apps, and in Ada's.
    you_ada: GroupId,
    ada_you: GroupId,
}

/// You and Ada, in a group together, who have never written to each other.
async fn world() -> World {
    let net = MockNetwork::new();
    let (you_b, ada_b) = (net.account("You"), net.account("Ada"));
    let tablet_b = net.link_device(&you_b);
    let client = |b: &MockBackend| Client::start(Arc::new(b.clone()), ClientOptions::default());
    let (you, tablet, ada) = (client(&you_b).await, client(&tablet_b).await, client(&ada_b).await);
    let club = you_b.create_group("Book club", "", &[ada.me()]).await.unwrap().id;
    until("Ada is in the club", || ada.group_info(&club).is_some()).await;
    let (you_ada, ada_you) = (dm_group(&ada.me()).unwrap(), dm_group(&you.me()).unwrap());
    World { net, you, tablet, ada, you_ada, ada_you }
}

fn chat(who: &Client, g: &GroupId) -> Option<ChannelView> {
    who.channels(guild_core::HOME).categories.into_iter().flat_map(|c| c.channels).find(|c| c.group == g.to_base64())
}

/// Whether Ada is accepted, as far as it shows: she may be rung, and is one
/// of the friend map's people.
fn accepted(you: &Client, g: &GroupId) -> bool {
    let (rung, mapped) = (chat(you, g).unwrap().can_call, !you.map_people().is_empty());
    assert_eq!(rung, mapped);
    rung
}

/// Opened by us it's ours to write in, and that accepts her. What she gets
/// is a request.
#[tokio::test]
async fn a_chat_we_opened_is_ours_to_write_in() {
    let w = world().await;
    assert_eq!(w.you.open_dm(&w.ada.me()).unwrap(), w.you_ada);
    let c = chat(&w.you, &w.you_ada).unwrap();
    assert!(!c.request && c.can_send && !accepted(&w.you, &w.you_ada));
    w.you.send_text(&w.you_ada, "hello Ada", None).await.unwrap();
    assert!(accepted(&w.you, &w.you_ada));
    until("Ada has a request", || chat(&w.ada, &w.ada_you).is_some_and(|c| c.request)).await;
}

/// Opened, looked at, something typed and left: nothing goes to anybody,
/// not to our own devices either, and nobody is accepted by it. Our profile
/// key goes in messages and answers to requests, so it doesn't either. What
/// she writes later is a request like any stranger's.
#[tokio::test]
async fn opened_and_left_it_tells_nobody() {
    let w = world().await;
    let before = (w.net.log(), w.net.answers().len(), w.net.read_log(), w.net.app_log());
    w.you.open_dm(&w.ada.me()).unwrap();
    w.you.messages(&w.you_ada, 50, None);
    w.you.mark_read(&w.you_ada);
    w.you.typing_started(&w.you_ada, true).await;
    w.you.typing_started(&w.you_ada, false).await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!((w.net.log(), w.net.answers().len(), w.net.read_log(), w.net.app_log()) == before);
    assert!(w.ada.typing(&w.ada_you).is_empty() && chat(&w.ada, &w.ada_you).is_none() && chat(&w.tablet, &w.you_ada).is_none());
    assert!(!accepted(&w.you, &w.you_ada));

    w.ada.send_text(&w.ada_you, "psst", None).await.unwrap();
    until("it's a request now", || chat(&w.you, &w.you_ada).unwrap().request).await;
    assert!(!accepted(&w.you, &w.you_ada));
}

/// Somebody we blocked can't be written to, chat or no chat: only Unblock
/// undoes it.
#[tokio::test]
async fn writing_unblocks_nobody() {
    let w = world().await;
    w.you.set_blocked(&w.ada.me(), true).await.unwrap();
    for listed in [false, true] {
        for refused in [w.you.send_text(&w.you_ada, "hi", None).await, w.you.start_text(&w.you_ada, "hi", None).await] {
            assert_eq!(refused.unwrap_err().user_text(0), "You've blocked them.", "{listed}");
        }
        w.you.open_dm(&w.ada.me()).unwrap();
    }
    let c = chat(&w.you, &w.you_ada).unwrap();
    assert!(c.blocked && !c.can_send && w.you.messages(&w.you_ada, 50, None).is_empty());
    assert_eq!(w.you.blocked(), [w.ada.me()]);
    assert!(chat(&w.ada, &w.ada_you).is_none());

    w.you.set_blocked(&w.ada.me(), false).await.unwrap();
    let c = chat(&w.you, &w.you_ada).unwrap();
    assert!(c.can_send && !c.request && !accepted(&w.you, &w.you_ada), "as it was before");
}

/// A request we deleted is gone with its messages, so the chat opened again
/// is empty and asks nothing. That accepted nobody: her next message is a
/// request again.
#[tokio::test]
async fn a_deleted_request_opens_empty() {
    let w = world().await;
    w.ada.send_text(&w.ada_you, "psst", None).await.unwrap();
    until("her request", || chat(&w.you, &w.you_ada).is_some_and(|c| c.request)).await;
    w.you.open_dm(&w.ada.me()).unwrap();
    assert!(chat(&w.you, &w.you_ada).unwrap().request, "opening it answers nothing");
    w.you.answer_request(&w.you_ada, RequestAnswer::Delete).await.unwrap();
    assert!(chat(&w.you, &w.you_ada).is_none());

    w.you.open_dm(&w.ada.me()).unwrap();
    let c = chat(&w.you, &w.you_ada).unwrap();
    assert!(!c.request && c.can_send && w.you.messages(&w.you_ada, 50, None).is_empty() && !accepted(&w.you, &w.you_ada));
    w.ada.send_text(&w.ada_you, "psst!", None).await.unwrap();
    until("a request again", || chat(&w.you, &w.you_ada).unwrap().request).await;
}

/// Signal's apps accept as the message sets out, so one that fails for good
/// has accepted her all the same: her answer, or her next word, is no
/// request.
#[tokio::test]
async fn a_message_that_fails_accepts_all_the_same() {
    let w = world().await;
    w.you.open_dm(&w.ada.me()).unwrap();
    w.net.fail_sends(&w.you.me(), 1);
    let at = w.you.start_text(&w.you_ada, "hello Ada", None).await.unwrap();
    assert!(accepted(&w.you, &w.you_ada), "before it's known how it ends");
    assert!(w.you.send_outcome(&w.you_ada, at).await.is_err());
    assert!(accepted(&w.you, &w.you_ada) && chat(&w.ada, &w.ada_you).is_none());
    w.ada.send_text(&w.ada_you, "psst", None).await.unwrap();
    until("Ada's message", || w.you.messages(&w.you_ada, 50, None).iter().any(|m| m.body == "psst")).await;
    assert!(!chat(&w.you, &w.you_ada).unwrap().request);
}
