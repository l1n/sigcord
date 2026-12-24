//! Someone's name comes after their first message (Signal gives it only
//! once we have their profile key): everything that showed "User ab12cd"
//! must hear of it, their photo and card included. On the mock network, a
//! `stranger` who is then `introduce`d.

use guild_core::backend::{Backend, BackendEvent, Contact, OutgoingMessage};
use guild_core::client::{Client, ClientOptions};
use guild_core::engine::{Change, HOME};
use guild_core::ids::*;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::notify_fold::{self, FoldState};
use std::sync::Arc;
use tokio::sync::broadcast::Receiver;

mod support;
use support::*;

async fn client(b: &MockBackend) -> Client {
    Client::start(Arc::new(b.clone()), ClientOptions::default()).await
}

fn said<T: Clone>(rx: &mut Receiver<T>) -> Vec<T> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

/// Listen until all of `want` came.
async fn hears(rx: &mut Receiver<Change>, want: &[Change]) {
    let mut left = want.to_vec();
    while !left.is_empty() {
        match tokio::time::timeout(WAIT, rx.recv()).await {
            Ok(c) => left.retain(|w| *w != c.clone().expect("the client runs")),
            Err(_) => panic!("never told: {left:?}"),
        }
    }
}

fn text(body: &str) -> OutgoingMessage {
    OutgoingMessage { body: body.into(), ..Default::default() }
}

/// Home's chats: what each is called, and whether it's a request.
fn home(c: &Client) -> Vec<(String, bool)> {
    c.channels(HOME).categories.into_iter().flat_map(|c| c.channels).map(|c| (c.name, c.request)).collect()
}

/// The user's case: a message request from someone new, whose name is
/// found seconds later. The list, the open chat, the notification that's
/// up, the photo and the card all have it then, with no restart.
#[tokio::test]
async fn a_new_persons_name_reaches_everything_that_showed_them() {
    let net = MockNetwork::new();
    let me = net.account("Owner");
    let c = client(&me).await;
    let ada = net.stranger("Ada");
    net.set_profile(&ada, Some("Night owl"), None, Some(vec![1, 2, 3]));
    let (mut changes, mut notes) = (c.subscribe(), c.notifications());

    ada.send(&dm_group(&c.me()).unwrap(), text("hello")).await.unwrap();
    let chat = dm_group(&ada.me()).unwrap();
    until("her message", || !c.messages(&chat, 10, None).is_empty()).await;
    let fallback = c.display_name(&ada.me());
    assert!(fallback.starts_with("User "));
    let mut shade = FoldState::default();
    let up = notify_fold::fold(&mut shade, said(&mut notes), None, 1_000_000).shown;
    assert_eq!((up.len(), up[0].title.as_str()), (1, format!("Message request · {fallback}").as_str()));
    // Drawn meanwhile: no photo and no About to be had.
    assert!(c.avatar(&ada.me()).await.is_none());
    assert_eq!(c.profile(&ada.me()).await.about, "");
    said(&mut changes);

    net.introduce(&ada);
    until("her name", || c.display_name(&ada.me()) == "Ada").await;
    // Home's people changed: its list, and the open chat's header, banner
    // and messages, are read again; and her photo.
    hears(&mut changes, &[Change::Servers, Change::Members { server: HOME.into() }, Change::Profile { who: ada.me() }]).await;
    assert!(home(&c).contains(&("Ada".into(), true)), "and a name alone accepts nobody");
    assert_eq!(c.messages(&chat, 10, None)[0].author_name, "Ada");
    // Her photo and card, though both were asked for in vain a moment ago.
    assert!(c.avatar(&ada.me()).await.is_some());
    assert_eq!(c.profile(&ada.me()).await.about, "Night owl");
    // The notification that's up says her name, without alerting again.
    let up = notify_fold::fold(&mut shade, said(&mut notes), None, 1_002_000).shown;
    assert_eq!(up.iter().map(|s| (s.title.as_str(), s.messages[0].name.as_str(), s.quiet)).collect::<Vec<_>>(), [("Message request · Ada", "Ada", true)]);
}

/// A contact told again without a name (Signal's list of contacts has one
/// for someone it knows only by account) doesn't take the name we found.
/// Nothing new says nothing.
#[tokio::test]
async fn a_nameless_contact_keeps_the_name_we_know() {
    let net = MockNetwork::new();
    let c = client(&net.account("Owner")).await;
    let ada = Aci("5e1f0000-0000-4000-8000-000000000001".into());
    let tell = async |name: &str, number: Option<&str>| c.apply(BackendEvent::Contact { contact: Contact { aci: ada.clone(), name: name.into(), number: number.map(Into::into) } }).await;
    tell("Ada", None).await;
    let mut changes = c.subscribe();
    tell("", None).await;
    assert_eq!(c.display_name(&ada), "Ada");
    tell("Ada", None).await;
    assert_eq!(said(&mut changes), vec![], "told again, as every sync does");
    // Their number is news: it settles whether they're a request.
    tell("", Some("+15550100")).await;
    assert_eq!((c.display_name(&ada).as_str(), said(&mut changes)), ("Ada", vec![Change::Servers]));
}
