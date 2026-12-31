//! Sending a contact card (docs/design/contact-cards.md), on the mock
//! network: what gets there, read off the wire, is what was ticked.

use guild_core::backend::{Backend, BackendEvent, OutgoingMessage};
use guild_core::client::{Client, ClientOptions};
use guild_core::ids::{Aci, GroupId, MessageRef};
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::share_contact::{Draft, Kind};
use guild_core::special::{ContactCard, Special};
use std::sync::Arc;

use crate::support::*;

const NUMBER: &str = "+15555550100";

struct World {
    you: Client,
    /// Whom you share: a number and a photo.
    bo: Aci,
    /// On official Signal.
    cy: MockBackend,
    friends: GroupId,
}

async fn world() -> World {
    let net = MockNetwork::new();
    let (you_b, bo, cy) = (net.account("You"), net.account("Bo"), net.account("Cy"));
    net.set_number(&bo, NUMBER);
    net.set_profile(&bo, None, None, Some(png()));
    let friends = you_b.create_group("Friends", "", &[cy.me()]).await.unwrap().id;
    let you = Client::start(Arc::new(you_b), ClientOptions::default()).await;
    until("Friends", || you.group_info(&friends).is_some()).await;
    World { you, bo: bo.me(), cy, friends }
}

fn png() -> Vec<u8> {
    let mut b = std::io::Cursor::new(vec![]);
    image::RgbImage::from_fn(6, 4, |x, y| image::Rgb([x as u8 * 40, y as u8 * 60, 9])).write_to(&mut b, image::ImageFormat::Png).unwrap();
    b.into_inner()
}

fn tick(d: &mut Draft, kinds: &[Kind]) {
    d.fields.iter_mut().filter(|f| kinds.contains(&f.kind)).for_each(|f| f.on = true);
}

async fn cys_card(w: &World) -> ContactCard {
    let got = std::cell::RefCell::new(None);
    until("the card", || {
        for e in w.cy.drain() {
            if let BackendEvent::Message { meta, body, .. } = e {
                assert_eq!(body, "");
                *got.borrow_mut() = meta.special.clone();
            }
        }
        got.borrow().is_some()
    })
    .await;
    match got.into_inner() {
        Some(Special::Contact { mut cards }) if cards.len() == 1 => cards.remove(0),
        other => panic!("{other:?}"),
    }
}

/// Only what was ticked is on the wire: no number, account or photo that
/// wasn't.
#[tokio::test]
async fn they_get_what_was_ticked() {
    let w = world().await;
    let d = w.you.contact_draft(&w.bo).await;
    assert_eq!(d.fields.iter().map(|f| (f.kind, f.on)).collect::<Vec<_>>(), [(Kind::Account, false), (Kind::Photo, false), (Kind::Number, false)]);
    assert_eq!(d.name, "Bo");
    assert!(w.you.share_contact(&w.friends, &d, None).await.is_err(), "nothing ticked: nothing to send");

    let mut only_number = d.clone();
    tick(&mut only_number, &[Kind::Number]);
    w.you.share_contact(&w.friends, &only_number, None).await.unwrap();
    let c = cys_card(&w).await;
    assert_eq!((c.name.as_str(), c.numbers[0].value.as_str()), ("Bo", NUMBER));
    assert_eq!((c.aci, c.avatar), (None, None));

    let mut the_rest = d.clone();
    tick(&mut the_rest, &[Kind::Account, Kind::Photo]);
    the_rest.name = "Bo Peep".into();
    w.you.share_contact(&w.friends, &the_rest, None).await.unwrap();
    let c = cys_card(&w).await;
    assert_eq!((c.name.as_str(), c.numbers.len(), c.aci), ("Bo Peep", 0, Some(w.bo.clone())));
    let photo = c.avatar.unwrap();
    assert_eq!((photo.content_type.as_str(), photo.width, photo.height), ("image/png", 6, 4));
    assert_eq!(w.cy.attachment(&photo.id).await.unwrap(), png());

    // Ours shows it as theirs does, Message and all.
    let mine = w.you.messages(&w.friends, 10, None);
    let shown = &mine.last().unwrap().special.as_ref().unwrap().contacts[0];
    assert_eq!((shown.name.as_str(), shown.aci.as_deref()), ("Bo Peep", Some(w.bo.0.as_str())));
}

/// What we call someone stays with us: the card starts from the name
/// they've given themselves.
#[tokio::test]
async fn not_our_name_for_them() {
    let net = MockNetwork::new();
    let (you_b, bo) = (net.account("You"), net.account("Bo"));
    net.set_nickname(&you_b, &bo, "Bo (owes me 20)");
    let you = Client::start(Arc::new(you_b), ClientOptions::default()).await;
    assert!(you.contacts().await.iter().any(|c| c.name == "Bo (owes me 20)"));
    assert_eq!(you.contact_draft(&bo.me()).await.name, "Bo");
    // Nor when theirs isn't known.
    let nobody = Aci("00000000-0000-4000-8000-0000000000ff".into());
    assert_eq!(you.contact_draft(&nobody).await.name, "");
}

/// One typed in, for someone Signal doesn't know.
#[tokio::test]
async fn someone_typed_in() {
    let w = world().await;
    let d = Draft { name: "Night Owls desk".into(), number: "555-0199".into(), ..Default::default() };
    w.you.share_contact(&w.friends, &d, None).await.unwrap();
    let c = cys_card(&w).await;
    assert_eq!((c.name.as_str(), c.numbers.len(), c.numbers[0].value.as_str(), c.aci), ("Night Owls desk", 1, "555-0199", None));
}

/// The list is people, not us, nor anyone we've blocked. Someone with no
/// name isn't given their number for one.
#[tokio::test]
async fn whom_the_list_offers() {
    let w = world().await;
    let names = |p: Vec<guild_core::new_message::NewMessagePerson>| p.into_iter().map(|p| p.name).collect::<Vec<_>>();
    until_async("Bo's there", || async { names(w.you.shareable_people("").await).contains(&"Bo".to_string()) }).await;
    let all = names(w.you.shareable_people("").await);
    assert!(!all.iter().any(|n| n == "You" || n == "Note to Self"), "{all:?}");
    assert_eq!(names(w.you.shareable_people("bO").await), ["Bo"]);
    w.you.set_blocked(&w.bo, true).await.unwrap();
    assert!(names(w.you.shareable_people("").await).iter().all(|n| n != "Bo"));
    assert_eq!(Draft::of_person(&w.bo, "", Some(NUMBER), false).card().err(), Some("Give the contact a name."));
}

/// In a server's thread it goes where the thread's files do.
#[tokio::test]
async fn in_a_thread() {
    let w = world().await;
    let sid = w.you.create_server("Night Owls", None).await.unwrap();
    let g = w.you.manifest(&sid).unwrap().channels[0].group.id;
    let at = w.you.send_text(&g, "who fixes the roof?", None).await.unwrap();
    let t = w.you.create_thread(&MessageRef { group: g, author: w.you.me(), sent_at: at }, "Roof").await.unwrap();
    let d = Draft { name: "Bo".into(), email: "bo@example.org".into(), ..Default::default() };
    let sent = w.you.share_contact_in_thread(&sid, &t, &d, None).await.unwrap();
    until("it's there", || w.you.thread_messages(&sid, &t).iter().any(|m| m.sent_at == sent && m.special.is_some() && m.sending.is_none())).await;
    assert!(w.you.share_contact_in_thread(&sid, "no such", &d, None).await.is_err());
}

/// While replying it's that reply, in a chat and in a thread, where it's in
/// reply to the first message otherwise.
#[tokio::test]
async fn in_reply() {
    let w = world().await;
    let d = Draft { name: "Bo".into(), email: "bo@example.org".into(), ..Default::default() };
    let asked = w.cy.send(&w.friends, OutgoingMessage { body: "who fixes the roof?".into(), ..Default::default() }).await.unwrap();
    until("Cy's question", || w.you.messages(&w.friends, 10, None).iter().any(|m| m.sent_at == asked)).await;
    let r = MessageRef { group: w.friends, author: w.cy.me(), sent_at: asked };
    let at = w.you.share_contact(&w.friends, &d, Some(&r)).await.unwrap();
    let quoted = |msgs: Vec<guild_core::views::MessageView>, at: u64| msgs.iter().find(|m| m.sent_at == at).and_then(|m| m.quote.clone()).map(|q| (q.author, q.sent_at));
    assert_eq!(quoted(w.you.messages(&w.friends, 10, None), at), Some((w.cy.me().0, asked)));
    // On the wire too.
    let theirs = std::cell::RefCell::new(None);
    until("the card", || {
        for e in w.cy.drain() {
            if let BackendEvent::Message { meta, quote, .. } = e {
                if meta.special.is_some() {
                    *theirs.borrow_mut() = quote;
                }
            }
        }
        theirs.borrow().is_some()
    })
    .await;
    let q = theirs.into_inner().unwrap();
    assert_eq!((q.author, q.sent_at, q.text.as_str()), (w.cy.me(), asked, "who fixes the roof?"));

    let sid = w.you.create_server("Night Owls", None).await.unwrap();
    let g = w.you.manifest(&sid).unwrap().channels[0].group.id;
    let mine = |at| MessageRef { group: g, author: w.you.me(), sent_at: at };
    let root = w.you.send_text(&g, "the roof", None).await.unwrap();
    let t = w.you.create_thread(&mine(root), "Roof").await.unwrap();
    let second = w.you.send_in_thread(&sid, &t, "it leaks", None).await.unwrap();
    let at = w.you.share_contact_in_thread(&sid, &t, &d, Some(&mine(second))).await.unwrap();
    assert_eq!(quoted(w.you.thread_messages(&sid, &t), at).map(|q| q.1), Some(second));
}

/// Passed on, the account goes too: it's what Message opens.
#[tokio::test]
async fn forwarded() {
    let w = world().await;
    let mut d = w.you.contact_draft(&w.bo).await;
    tick(&mut d, &[Kind::Account]);
    let at = w.you.share_contact(&w.friends, &d, None).await.unwrap();
    cys_card(&w).await;
    let r = MessageRef { group: w.friends, author: w.you.me(), sent_at: at };
    until("sent", || w.you.messages(&w.friends, 10, None).iter().any(|m| m.sent_at == at && m.sending.is_none())).await;
    w.you.forward(&r, &[w.friends], "", "").await.unwrap();
    assert_eq!(cys_card(&w).await.aci, Some(w.bo.clone()));
}
