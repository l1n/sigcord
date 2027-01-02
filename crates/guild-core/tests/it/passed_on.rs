//! A followed channel's post looks the same where it's passed on, and what
//! it hides stays hidden (docs/design/spoilers.md): its first posting, its
//! edits, and a notification of it.

use guild_core::backend::{Backend, OutgoingMessage};
use guild_core::client::{Client, ClientOptions};
use guild_core::ids::*;
use guild_core::manifest::{ChannelKind, Visibility};
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::rich::{compose, BodyRange, RangeKind, MENTION};
use std::sync::Arc;
use std::time::Duration;

use crate::support::*;

#[tokio::test]
async fn a_passed_on_post_keeps_its_styles() {
    let net = MockNetwork::new();
    let (owner_b, ada_b, mo_b) = (net.account("Owner"), net.account("Ada"), net.account("Mo"));
    let client = |b: &MockBackend| Client::start(Arc::new(b.clone()), ClientOptions { crosspost_wait: Duration::from_millis(100), ..Default::default() });
    let (owner, ada, mo) = (client(&owner_b).await, client(&ada_b).await, client(&mo_b).await);
    let sid = owner.create_server("Night Owls", None).await.unwrap();
    let news = owner.create_channel(&sid, "news", None, ChannelKind::Announcement, Visibility::Everyone).await.unwrap();
    let ng = owner.manifest(&sid).unwrap().channel(&news).unwrap().group.id;
    owner.invite(&sid, &ada.me(), true).await.unwrap();
    let place = ada.create_server("Ada's Place", None).await.unwrap();
    ada.invite(&place, &mo.me(), true).await.unwrap();
    let to = ada.manifest(&place).unwrap().channels[0].clone();
    until("Ada can follow #news, and Mo is in her place", || !ada.follow_targets(&ng).is_empty() && mo.group_info(&to.group.id).is_some_and(|i| i.members.contains(&mo.me()))).await;
    ada.follow_into(&ng, &place, &to.id).await.unwrap();
    let mut notes = mo.notifications();

    let shown = |g: &GroupId, body: &str| {
        let m = mo.messages(g, 10, None).into_iter().find(|m| m.body == body)?;
        Some((m.crosspost?, m.spans.iter().filter(|s| s.style.spoiler).map(|s| s.text().to_string()).collect::<String>(), m.spans.iter().filter(|s| s.style.bold).map(|s| s.text().to_string()).collect::<String>()))
    };
    let (body, mut ranges) = compose("**Big** news: ||the butler|| did it, says X");
    let at = body.find('X').unwrap() as u32;
    let body = body.replace('X', &MENTION.to_string());
    ranges.push(BodyRange { start: at, length: 1, kind: RangeKind::Mention { aci: ada.me() } });
    owner_b.send(&ng, OutgoingMessage { body, ranges, ..Default::default() }).await.unwrap();
    let head = "Night Owls #news · Owner";
    until("it's passed on in its styles", || shown(&to.group.id, "Big news: the butler did it, says @Ada") == Some((head.into(), "the butler".into(), "Big".into()))).await;
    let n = within("Mo's notification", notes.recv()).await.unwrap();
    assert!(n.body.ends_with("\nBig news: ■■■■ did it, says @Ada"), "{}", n.body);

    let post = owner.send_text(&ng, "Big news: ||the maid|| did it", None).await.unwrap();
    until("one that's then edited", || shown(&to.group.id, "Big news: the maid did it").is_some()).await;
    owner.edit_message(&ng, post, "Big news: the ||**gardener**|| did it").await.unwrap();
    until("its edit too", || shown(&to.group.id, "Big news: the gardener did it") == Some((head.into(), "gardener".into(), "gardener".into()))).await;
    // The words are the same, but not what's hidden of them.
    owner.edit_message(&ng, post, "Big news: ||the gardener|| did it").await.unwrap();
    until("an edit of the styles alone", || shown(&to.group.id, "Big news: the gardener did it") == Some((head.into(), "the gardener".into(), "".into()))).await;
    owner.delete_message(&ng, post).await.unwrap();
    until("and its delete", || mo.messages(&to.group.id, 10, None).iter().any(|m| m.deleted)).await;
}
