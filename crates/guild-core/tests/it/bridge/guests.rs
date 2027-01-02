//! Emoji of other Discord servers that a bridge brings along (guests,
//! `guild_core_base::guest_emoji`): drawn where somebody used one, offered
//! nowhere, and what an app from before `Bridge::guests` makes of them.

use super::*;
use crate::mod_reason_compat::{control_events, old};
use guild_core::backend::StickerUpload;
use guild_core::control::{self, ControlEvent};
use guild_core::delta;
use guild_core::emoji::Segment;
use guild_core::engine::reaction_notes::ReactionNotify;
use guild_core::manifest::*;
use guild_core::png::{draw_emoji, Face};
use guild_core::views::Reacted;

/// As the bridge will: the server's own `owl`, a pack of its own and its
/// guests' (`splash`, and a sticker that's no emoji), in one edit each.
async fn bring(w: &World) -> String {
    let pack = async |title: &str| {
        let art = vec![(draw_emoji(32, 0x3D5AFE, Face::Smile), "🌊".to_string()), (draw_emoji(32, 0xFF0000, Face::Eyes), "👋".to_string())];
        w.bot.backend().upload_sticker_pack(StickerUpload { title: title.into(), author: "Discord".into(), stickers: art, cover: None }).await.unwrap()
    };
    let (own, guests) = (pack("Mirrored Guild emoji").await, pack("Other servers' emoji").await);
    let id = guests.pack_id.clone();
    w.bot
        .edit(&w.sid, |m| {
            let e = |name: &str, pack: &PackRef| CustomEmoji { name: name.into(), pack: pack.clone(), sticker_id: 0, fallback: "🌊".into(), animated: false };
            m.emoji = vec![e("owl", &own), e("splash", &guests)];
            m.sticker_packs = vec![StickerPackEntry { pack: own.clone(), title: "Mirrored Guild emoji".into() }, StickerPackEntry { pack: guests.clone(), title: "Other servers' emoji".into() }];
            m.bridges[0].guests = [guests.pack_id.clone()].into();
            Ok(())
        })
        .await
        .unwrap();
    until("Ada has them", || w.ada.manifest(&w.sid).is_some_and(|m| m.emoji.len() == 2 && m.is_guest(&id))).await;
    id
}

fn names(list: &[Segment]) -> Vec<&str> {
    list.iter().filter_map(|s| if let Segment::Custom { name, .. } = s { Some(name.as_str()) } else { None }).collect()
}

#[tokio::test]
async fn guests_are_drawn_and_offered_nowhere() {
    let w = world().await;
    let guests = bring(&w).await;
    let at = w.bot.bridge_post(&w.general, "Dee", "oh :splash: :owl:", vec![], None).await.unwrap();
    let post = || w.ada.messages(&w.general, 10, None).into_iter().find(|m| m.sent_at == at);
    until("Ada has the post", || post().is_some()).await;
    assert_eq!(names(&post().unwrap().segments), ["splash", "owl"]);
    let on = MessageRef { group: w.general, author: w.bot.me(), sent_at: at };
    w.bot.react(&on, ReactionEmoji::Custom("splash".into()), true).await.unwrap();
    until("a reaction has its picture", || post().unwrap().reactions.iter().any(|r| r.custom.is_some())).await;
    // Pressed by somebody else too, it's no emoji of theirs to pick.
    w.ada.react(&on, ReactionEmoji::Custom("splash".into()), true).await.unwrap();
    w.ada.react(&on, ReactionEmoji::Custom("owl".into()), true).await.unwrap();

    assert_eq!(names(&w.ada.emoji(&w.sid.0)), ["owl"], "the picker");
    assert_eq!(names(&w.ada.guest_emoji(&w.sid)), ["splash"], "the server's settings");
    let typed = |q: &str| w.ada.emoji_suggestions(&w.general, q, 50).into_iter().map(|s| s.label).collect::<Vec<_>>();
    assert!(typed("owl").contains(&":owl:".to_string()) && !typed("spla").contains(&":splash:".to_string()));
    let recent = serde_json::to_string(&w.ada.recent_emoji(50, Some(&w.sid))).unwrap();
    assert!(recent.contains("owl") && !recent.contains("splash"), "{recent}");
    let shelf = w.ada.sticker_shelf(Some(&w.sid)).await;
    assert!(!shelf.is_empty() && shelf.iter().all(|p| p.pack.pack_id != guests));
    let log = w.ada.audit_log(&w.sid.0);
    assert!(log.iter().any(|a| format!("{a:?}").contains(":owl:")) && !log.iter().any(|a| format!("{a:?}").contains("splash")), "nobody added it");

    // An admin can take one out.
    w.bot.remove_emoji(&w.sid, "splash").await.unwrap();
    until("it's out", || w.ada.guest_emoji(&w.sid).is_empty()).await;
    assert!(names(&post().unwrap().segments).eq(&["owl"]));
}

/// The list is outside a change's id, so an older app takes the change; and
/// what one changes itself, the server's emoji too, leaves the list alone.
#[tokio::test]
async fn an_older_app_takes_guests_and_keeps_the_list() {
    let w = world().await;
    let guests = bring(&w).await;
    let now = w.bot.manifest(&w.sid).unwrap();
    let mut said = 0;
    for bodies in control_events(&w.net, &now.control_group.id, &w.bot.me()) {
        let mut r = control::Reassembler::default();
        let Some(ControlEvent::Delta { delta: new }) = bodies.iter().find_map(|b| r.push(&w.bot.me(), b, 0).unwrap()) else { continue };
        let old::ControlEvent::Delta { delta: theirs } = old::decode(&bodies).expect("it parses");
        assert_eq!(theirs.id, theirs.chain_id(), "it checks out on an older app: v{}", new.version);
        said += usize::from(new.bridges.iter().flatten().any(|b| !b.guests.is_empty()));
    }
    assert_eq!(said, 1);

    let strip = |m: &Manifest| {
        let mut m = m.clone();
        m.bridges.iter_mut().for_each(|b| b.guests.clear());
        m
    };
    let theirs = strip(&now);
    assert_eq!(delta::genesis_id(&theirs), delta::genesis_id(&now), "a whole snapshot's id has it out too");
    let mut next = theirs.next_version(&w.bot.me());
    next.name = "Renamed by an older app".into();
    next.emoji.retain(|e| e.name != "owl");
    let d = delta::diff(&theirs, &next);
    assert!(d.bridges.is_none());
    let here = delta::apply(&now, &d);
    now.validate_update(&here, &w.bot.me()).unwrap();
    assert!(here.is_guest(&guests));
    assert_eq!(here.guest_emoji().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["splash"]);
    assert_eq!(here.own_emoji().count(), 0);
}

/// A bridge puts the picture where the nearest real emoji stood: whoever was
/// told of that one isn't told again.
#[tokio::test]
async fn a_picture_for_its_stand_in_is_no_news() {
    let w = world().await;
    w.ada.set_reaction_notify(ReactionNotify::Everywhere);
    let on = MessageRef { group: w.general, author: w.ada.me(), sent_at: w.ada.send_text(&w.general, "swim?", None).await.unwrap() };
    until("the bot has it", || w.bot.messages(&w.general, 10, None).iter().any(|m| m.sent_at == on.sent_at)).await;
    let mut notes = w.ada.notifications();
    let has = || w.ada.messages(&w.general, 10, None).into_iter().find(|m| m.sent_at == on.sent_at).unwrap().reactions.into_iter().map(|r| r.label).collect::<Vec<_>>();
    let mut told = || std::iter::from_fn(|| notes.try_recv().ok()).filter_map(|n| n.reacted).collect::<Vec<_>>();
    let (wave, splash) = (ReactionEmoji::Unicode("🌊".into()), ReactionEmoji::Custom("splash".into()));
    w.bot.react(&on, wave.clone(), true).await.unwrap();
    until("the stand-in", || has() == ["🌊"]).await;
    assert!(told().contains(&Reacted::New));
    w.ada.mark_read(&w.general);
    bring(&w).await;
    told();

    w.bot.react(&on, splash.clone(), true).await.unwrap();
    w.bot.react(&on, wave, false).await.unwrap();
    until("its picture", || has() == [":splash:"]).await;
    assert_eq!(told(), []);
    // Another is news, as ever.
    w.bot.react(&on, ReactionEmoji::Unicode("🎉".into()), true).await.unwrap();
    until("another", || has().len() == 2).await;
    assert!(told().contains(&Reacted::New));
}

/// What Signal's own apps show from the bridge is one emoji. It changes only
/// when what that stands for is gone, also with an emoji that the server has
/// no more.
#[tokio::test]
async fn signals_apps_hear_of_no_swap() {
    let w = world().await;
    bring(&w).await;
    let on = MessageRef { group: w.general, author: w.bot.me(), sent_at: w.bot.bridge_post(&w.general, "Dee", "swim?", vec![], None).await.unwrap() };
    // All that Linus was sent up to a post made now.
    let heard = async || {
        let at = w.bot.bridge_post(&w.general, "Dee", "next", vec![], None).await.unwrap();
        let all = std::cell::RefCell::new(vec![]);
        until("Linus has the post", || {
            all.borrow_mut().extend(w.linus.drain());
            all.borrow().iter().any(|e| matches!(e, BackendEvent::Message { sent_at, .. } if *sent_at == at))
        })
        .await;
        all.into_inner().into_iter().filter_map(|e| if let BackendEvent::Reaction { emoji, remove, .. } = e { Some((emoji, remove)) } else { None }).collect::<Vec<_>>()
    };
    let has = || w.bot.messages(&w.general, 10, None).into_iter().find(|m| m.sent_at == on.sent_at).unwrap().reactions.into_iter().map(|r| r.label).collect::<Vec<_>>();
    let (wave, party, splash) = (ReactionEmoji::Unicode("🌊".into()), ReactionEmoji::Unicode("🎉".into()), ReactionEmoji::Custom("splash".into()));
    w.bot.react(&on, wave.clone(), true).await.unwrap();
    assert_eq!(heard().await, [("🌊".to_string(), false)]);
    w.bot.bridge_swap_reaction(&on, Some(splash.clone()), Some(wave.clone())).await.unwrap();
    assert_eq!(has(), [":splash:"]);
    assert_eq!(heard().await, [], "the same emoji there");

    // Another is the last one: that stays what they show.
    w.bot.react(&on, wave.clone(), true).await.unwrap();
    w.bot.react(&on, party.clone(), true).await.unwrap();
    assert_eq!(heard().await.last(), Some(&("🎉".to_string(), false)));
    w.bot.bridge_swap_reaction(&on, None, Some(wave)).await.unwrap();
    assert_eq!(heard().await, []);
    w.bot.react(&on, party, false).await.unwrap();
    assert_eq!(heard().await.last(), Some(&("🌊".to_string(), false)), "what's left");

    w.bot.remove_emoji(&w.sid, "splash").await.unwrap();
    w.bot.react(&on, splash.clone(), true).await.unwrap_err();
    w.bot.react(&on, splash.clone(), false).await.unwrap();
    assert_eq!(heard().await, [("🌊".to_string(), true)], "taken back");
    assert!(has().is_empty());
    w.bot.react(&on, splash, false).await.unwrap_err();
}
