//! Signal groups an admin ended, on the mock network
//! (docs/design/ended-groups.md). That every way of posting is refused is
//! in stages.rs (`an_ended_group_takes_nothing`), beside the other refusals.

use guild_core::backend::Backend;
use guild_core::client::{Client, ClientError, ClientOptions};
use guild_core::ids::*;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::send_offers::SendAct;
use std::sync::Arc;
use std::time::Duration;

use crate::support::*;

const WHY: &str = "You can't send messages because the group has ended.";

async fn client(b: &MockBackend) -> Client {
    Client::start(Arc::new(b.clone()), ClientOptions { data_dir: None, admin_reconcile_delay: Duration::from_millis(50), ..Default::default() }).await
}

/// You, and Ada, the admin, in a plain group.
async fn pair() -> (MockNetwork, Client, Client, GroupId) {
    let net = MockNetwork::new();
    let (ada_b, you_b) = (net.account("Ada"), net.account("You"));
    let (ada, you) = (client(&ada_b).await, client(&you_b).await);
    let g = ada_b.create_group("Book club", "", &[you.me()]).await.unwrap().id;
    until("you see it", || chat(&you, &g).is_some_and(|c| c.can_send)).await;
    (net, ada, you, g)
}

fn chat(c: &Client, g: &GroupId) -> Option<guild_core::views::ChannelView> {
    c.channels(guild_core::HOME).categories.iter().flat_map(|k| k.channels.clone()).find(|v| v.group == g.to_base64())
}

/// Why our message of `at` shows as not sent.
fn unsent(c: &Client, g: &GroupId, at: u64) -> Option<String> {
    c.messages(g, 50, None).into_iter().find(|m| m.is_me && m.sent_at == at)?.sending?.error
}

/// Ended while we don't know yet: what we write goes, and Ada's client,
/// which knows, drops it. Once we hear, it shows as not sent, to delete.
#[tokio::test]
async fn written_before_we_heard_of_the_end() {
    let (net, ada, you, g) = pair().await;
    let before = you.send_text(&g, "see you there", None).await.unwrap();
    until("Ada has it", || ada.messages(&g, 50, None).iter().any(|m| m.sent_at == before)).await;
    let at = net.end_group_unheard(&g);
    net.tell_ended(&g, at, &[&ada.me()]);
    until("Ada knows", || chat(&ada, &g).is_some_and(|c| !c.can_send)).await;

    let after = you.start_text(&g, "anyone there?", None).await.unwrap();
    until("it goes", || you.sending(&g).is_empty()).await;
    assert_eq!(unsent(&you, &g, after), None, "we can't know yet");
    net.tell_ended(&g, at, &[&you.me()]);
    until("it says it didn't", || unsent(&you, &g, after).as_deref() == Some(WHY)).await;
    assert_eq!(unsent(&you, &g, before), None);
    assert!(!ada.messages(&g, 50, None).iter().any(|m| m.sent_at == after), "nobody has it");

    // In place of the composer, the same words, and nothing to react with.
    let c = chat(&you, &g).unwrap();
    assert_eq!((c.can_send, c.can_react, c.send_refusal.as_deref()), (false, false, Some(WHY)));
    assert!(you.retry_send(&g, after).is_err());
    assert!(you.discard_send(&g, before).is_err(), "everyone has that one");
    you.discard_send(&g, after).unwrap();
    until("gone", || !you.messages(&g, 50, None).iter().any(|m| m.sent_at == after)).await;
}

/// The end comes while two texts are on their way: the one Signal had
/// already, and the one waiting behind it, which never leaves.
#[tokio::test]
async fn texts_on_their_way_when_the_end_comes() {
    let (net, _ada, you, g) = pair().await;
    net.trouble_sends(&you.me(), &[(Duration::from_millis(600), false)]);
    let first = you.start_text(&g, "one", None).await.unwrap();
    let second = you.start_text(&g, "two", None).await.unwrap();
    net.end_group(&g);
    until("you know", || chat(&you, &g).is_some_and(|c| !c.can_send)).await;
    until("neither shows as sent", || [first, second].iter().all(|at| unsent(&you, &g, *at).as_deref() == Some(WHY))).await;
    let went: Vec<String> = net.log().into_iter().filter(|(gg, who, _)| *gg == g && *who == you.me()).map(|(_, _, b)| b).collect();
    assert_eq!(went, ["one"]);
    // Retry says why, and sends nothing.
    assert!(matches!(you.retry_send(&g, second), Err(ClientError::GroupEnded { server: false })));
    for at in [first, second] {
        you.discard_send(&g, at).unwrap();
    }
    until("both gone", || you.messages(&g, 50, None).iter().all(|m| !m.is_me)).await;
}

/// Its settings say it has ended and offer no change; leaving it still
/// takes it off the list, its only admin too.
#[tokio::test]
async fn an_ended_groups_settings() {
    let (net, ada, you, g) = pair().await;
    assert!(!ada.plain_group(&g).unwrap().leave_first.is_empty());
    net.end_group(&g);
    until("Ada knows", || chat(&ada, &g).is_some_and(|c| !c.can_send)).await;
    let v = ada.plain_group(&g).unwrap();
    assert_eq!(v.member_line, "This group has ended. 2 members");
    assert!(!v.powers.admin && !v.powers.edit_details && !v.powers.add);
    assert!(v.permissions.iter().all(|p| !p.can_change) && !v.link.can_change);
    assert!(v.members.iter().all(|m| !m.can_remove && !m.can_make_admin));
    let e = ada.remove_from_group(&g, &you.me()).await.unwrap_err();
    assert!(e.user_text(0).contains("This group has ended."), "{}", e.user_text(0));
    assert!(v.leave_first.is_empty(), "nobody is left without an admin");
    ada.leave_plain_group(&g).await.unwrap();
    until("off the list", || chat(&ada, &g).is_none()).await;
}

/// Delete is all that's offered for such a message.
#[tokio::test]
async fn only_delete_is_offered() {
    let (net, _ada, you, g) = pair().await;
    let at = net.end_group_unheard(&g);
    let after = you.send_text(&g, "hello?", None).await.unwrap();
    net.tell_ended(&g, at, &[&you.me()]);
    until("not sent", || unsent(&you, &g, after).is_some()).await;
    let s = you.messages(&g, 50, None).into_iter().find(|m| m.sent_at == after).unwrap().sending.unwrap();
    assert_eq!(guild_core::send_offers::offers(&s).iter().map(|o| o.does).collect::<Vec<_>>(), [SendAct::Delete]);
}
