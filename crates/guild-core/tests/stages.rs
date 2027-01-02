//! End-to-end tests of all four stages on the mock Signal network.
//!
//! Cast: `owner` and `ada` run signal-guilds with full admin backends,
//! `mobile` runs it on a backend without group admin powers (like presage
//! on a phone), and `linus` only has the official Signal app: we look at
//! the raw events his account receives.

use guild_core::above::Above;
use guild_core::backend::*;
use guild_core::client::{ChannelEdit, Client, ClientOptions, NewEmoji, OpenRead};
use guild_core::control::{self, ControlEvent, ReactionEmoji};
use guild_core::ids::*;
use guild_core::manifest::*;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::png::{draw_emoji, Face};
use guild_core::views::{OnceState, OnceView};
use std::sync::Arc;
use std::time::Duration;

mod support;
use support::*;

fn opts() -> ClientOptions {
    ClientOptions { data_dir: None, admin_reconcile_delay: Duration::from_millis(50), history_spread: Duration::ZERO, crosspost_wait: Duration::from_millis(400), ..Default::default() }
}

async fn client(b: &MockBackend) -> Client {
    Client::start(Arc::new(b.clone()), opts()).await
}

struct World {
    net: MockNetwork,
    owner: Client,
    owner_b: MockBackend,
    ada: Client,
    ada_b: MockBackend,
    mobile_b: MockBackend,
    mobile: Client,
    linus: MockBackend,
    sid: ServerId,
}

async fn world() -> World {
    let net = MockNetwork::new();
    let owner_b = net.account("Owner");
    let ada_b = net.account("Ada");
    let mobile_b = net.account("Mo").without_admin();
    let linus = net.account("Linus");
    let owner = client(&owner_b.clone()).await;
    let ada = client(&ada_b).await;
    let mobile = client(&mobile_b).await;
    let sid = owner.create_server("Night Owls", Some("🦉")).await.unwrap();
    owner.invite(&sid, &ada.me(), true).await.unwrap();
    owner.invite(&sid, &mobile.me(), true).await.unwrap();
    owner.invite(&sid, &linus.me(), false).await.unwrap();
    let v = owner.manifest(&sid).unwrap().version;
    until("members have the manifest", || {
        ada.manifest(&sid).map(|m| m.version == v).unwrap_or(false)
            && mobile.manifest(&sid).map(|m| m.version == v).unwrap_or(false)
    })
    .await;
    World { net, owner, owner_b, ada, ada_b, mobile_b, mobile, linus, sid }
}

fn general(w: &World) -> GroupId {
    w.owner.manifest(&w.sid).unwrap().channels[0].group.id
}

fn members_of(net: &MockNetwork, g: &GroupId) -> std::collections::BTreeSet<Aci> {
    net.group(g).map(|i| i.members).unwrap_or_default()
}

// ------------------------------------------------------------------ stage 1

#[tokio::test]
async fn stage1_plain_group_messaging_replies_edits_deletes_reactions() {
    let net = MockNetwork::new();
    let a_b = net.account("A");
    let b_b = net.account("B");
    let a = client(&a_b).await;
    let b = client(&b_b).await;
    let g = a_b.create_group("Friends", "", &[b.me()]).await.unwrap();
    until("b sees group", || b.channels(guild_core::HOME).categories[0].channels.iter().any(|c| c.name == "Friends")).await;

    let t1 = a.send_text(&g.id, "hello", None).await.unwrap();
    until("b gets message", || b.messages(&g.id, 10, None).len() == 1).await;
    let r1 = MessageRef { group: g.id, author: a.me(), sent_at: t1 };
    b.send_text(&g.id, "hi back", Some(&r1)).await.unwrap();
    until("a gets reply", || a.messages(&g.id, 10, None).len() == 2).await;
    let reply = &a.messages(&g.id, 10, None)[1];
    assert_eq!(reply.quote.as_ref().unwrap().text, "hello");

    // Plain Signal groups: one reaction per person, the newest replaces the old.
    b.react(&r1, ReactionEmoji::Unicode("👍".into()), true).await.unwrap();
    b.react(&r1, ReactionEmoji::Unicode("❤️".into()), true).await.unwrap();
    until("a sees single reaction", || {
        let r = &a.messages(&g.id, 10, None)[0].reactions;
        r.len() == 1 && r[0].label == "❤️"
    })
    .await;
    // Custom emoji are refused outside server channels.
    assert!(b.react(&r1, ReactionEmoji::Custom("party_parrot".into()), true).await.is_err());

    a.edit_message(&g.id, t1, "hello (edited)").await.unwrap();
    until("b sees edit", || b.messages(&g.id, 10, None)[0].edited).await;
    assert_eq!(b.messages(&g.id, 10, None)[0].body, "hello (edited)");
    a.delete_message(&g.id, t1).await.unwrap();
    until("b sees delete", || b.messages(&g.id, 10, None)[0].deleted).await;

    b.typing_started(&g.id, true).await;
    until("a sees typing", || a.typing(&g.id) == vec!["B".to_string()]).await;
}

#[tokio::test]
async fn stage1_state_persists_across_restarts() {
    let dir = std::env::temp_dir().join(format!("sg-test-{}", uuid_like()));
    let net = MockNetwork::new();
    let a_b = net.account("A");
    let g = a_b.create_group("Notes", "", &[]).await.unwrap();
    {
        let a = Client::start(Arc::new(a_b.clone()), ClientOptions { data_dir: Some(dir.clone()), ..opts() }).await;
        a.send_text(&g.id, "remember me", None).await.unwrap();
        a.save_now();
        a.shutdown();
    }
    let a2 = Client::start(Arc::new(net.link_device(&a_b)), ClientOptions { data_dir: Some(dir.clone()), ..opts() }).await;
    assert_eq!(a2.messages(&g.id, 10, None)[0].body, "remember me");
    let _ = std::fs::remove_dir_all(dir);
}

/// Unique across tests and test processes running at once (they share
/// the temp folder).
fn uuid_like() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

// ------------------------------------------------------------------ stage 2

#[tokio::test]
async fn stage2_servers_channels_categories_sync_to_members() {
    let w = world().await;
    let cat = w.owner.create_category(&w.sid, "Projects").await.unwrap();
    let ch = w.owner.create_channel(&w.sid, "Build Logs", Some(cat.clone()), ChannelKind::Text, Visibility::Everyone).await.unwrap();
    let m = w.owner.manifest(&w.sid).unwrap();
    let c = m.channel(&ch).unwrap();
    assert_eq!(c.name, "build-logs");
    until("ada sees the new channel in its category", || {
        let t = w.ada.channels(w.sid.as_str());
        t.categories.iter().any(|k| k.name == "Projects" && k.channels.iter().any(|x| x.name == "build-logs" && x.joined))
    })
    .await;
    // The channel's Signal group carries a readable title for official clients.
    let info = w.net.group(&c.group.id).unwrap();
    assert_eq!(info.title, "🦉 Night Owls · #build-logs");
    assert!(info.members.contains(&w.linus.me()));

    // Messages in a channel reach everyone, including the official-app user.
    w.ada.send_text(&c.group.id, "first!", None).await.unwrap();
    until("mobile gets it", || w.mobile.messages(&c.group.id, 5, None).len() == 1).await;
    let linus_saw = w.linus.drain().into_iter().any(|e| matches!(e, BackendEvent::Message { ref body, .. } if body == "first!"));
    assert!(linus_saw);

    // Servers view lists the server plus the Home pseudo-server.
    let names: Vec<String> = w.ada.servers().into_iter().map(|s| s.name).collect();
    assert_eq!(names, vec!["Signal".to_string(), "Night Owls".to_string()]);
}

#[tokio::test]
async fn stage2_control_traffic_never_reaches_official_only_members() {
    let w = world().await;
    w.owner.create_channel(&w.sid, "x", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    let control = w.owner.manifest(&w.sid).unwrap().control_group.id;
    // Linus has sync = false, so he is not in the control group...
    assert!(!members_of(&w.net, &control).contains(&w.linus.me()));
    // ...and no control message was ever sent to a group he is in.
    let his_groups: Vec<GroupId> =
        w.net.all_groups().into_iter().filter(|g| g.members.contains(&w.linus.me())).map(|g| g.group.id).collect();
    for (g, _, body) in w.net.log() {
        if control::is_control_body(&body) {
            assert!(!his_groups.contains(&g), "control traffic leaked into a group Linus is in");
        }
    }
}

#[tokio::test]
async fn stage2_member_cannot_forge_manifest_changes() {
    let w = world().await;
    // Mo (no permissions) tries to rename the server by sending a snapshot
    // straight into the control group.
    let mut evil = w.owner.manifest(&w.sid).unwrap().next_version(&w.mobile.me());
    evil.name = "Pwned".into();
    let control = evil.control_group.id;
    for body in control::encode(&ControlEvent::Manifest { manifest: evil.clone() }) {
        w.mobile.backend().send(&control, OutgoingMessage { body, ..Default::default() }).await.unwrap();
    }
    // And a snapshot claiming to be from the owner.
    let mut forged = w.owner.manifest(&w.sid).unwrap().next_version(&w.owner.me());
    forged.name = "Forged".into();
    for body in control::encode(&ControlEvent::Manifest { manifest: forged }) {
        w.mobile.backend().send(&control, OutgoingMessage { body, ..Default::default() }).await.unwrap();
    }
    until("ada rejected both", || w.ada.rejected(&w.sid).len() >= 2).await;
    assert_eq!(w.ada.manifest(&w.sid).unwrap().name, "Night Owls");
    assert_eq!(w.owner.manifest(&w.sid).unwrap().name, "Night Owls");
    // Mo's own client refuses to even publish it.
    assert!(w.mobile.edit_server(&w.sid, Some("Pwned".into()), None, None).await.is_err());
}

#[tokio::test]
async fn stage2_new_linked_device_catches_up_via_sync_request() {
    let w = world().await;
    w.owner.create_channel(&w.sid, "later", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    let v = w.owner.manifest(&w.sid).unwrap().version;
    // Ada links a new device. It gets no history, only the group list, so
    // it recognises the control group and asks for the manifest.
    let new_dev = w.net.link_device(&w.ada_b);
    let ada2 = client(&new_dev).await;
    assert!(ada2.servers().iter().all(|s| s.name != "Night Owls") || ada2.manifest(&w.sid).is_some());
    until("new device has the manifest", || ada2.manifest(&w.sid).map(|m| m.version == v).unwrap_or(false)).await;
}

/// A device linked after everyone said hello never hears those hellos. It
/// calls nobody who syncs a Signal app user, and learns who runs sigcord
/// from what they do next.
#[tokio::test]
async fn a_new_device_learns_who_runs_sigcord_without_their_hello() {
    let w = world().await;
    let ada2 = client(&w.net.link_device(&w.ada_b)).await;
    until("new device has the server", || ada2.manifest(&w.sid).is_some()).await;
    let line = |who: &Aci| ada2.members(w.sid.as_str()).sections.into_iter().flat_map(|s| s.members).find(|m| m.aci == who.0).map(|m| m.sub_line);
    assert_eq!(line(&w.mobile.me()).as_deref(), Some("Not seen on sigcord yet"), "they may have said so before we came");
    // Someone who joins from now on we would hear.
    let gus = w.net.account("Gus").me();
    w.owner.invite(&w.sid, &gus, true).await.unwrap();
    until("Gus is listed", || line(&gus).is_some()).await;
    assert_eq!(line(&gus).as_deref(), Some("Hasn’t started sigcord yet"));
    assert_eq!(line(&w.linus.me()).as_deref(), Some("Signal app"));
    // Mo's app asks for anything newer: no hello, but only sigcord asks.
    w.mobile.request_sync(&w.sid).await.unwrap();
    until("Mo is on sigcord", || line(&w.mobile.me()).as_deref() == Some("sigcord")).await;
}

/// A new device of a server's only admin gets the server from that admin's
/// other device: there's nobody else to ask.
#[tokio::test]
async fn new_device_of_sole_admin_gets_its_server() {
    let net = MockNetwork::new();
    let solo_b = net.account("Solo");
    let solo = client(&solo_b).await;
    let sid = solo.create_server("Solo's", None).await.unwrap();
    solo.create_channel(&sid, "later", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    let v = solo.manifest(&sid).unwrap().version;
    let solo2 = client(&net.link_device(&solo_b)).await;
    until("the new device has the server", || solo2.manifest(&sid).is_some_and(|m| m.version == v)).await;
}

/// Invited to a server while creating one of your own: both arrive.
#[tokio::test]
async fn invited_while_creating_a_server() {
    let w = world().await;
    let fay = client(&w.net.account("Fay")).await;
    let me = fay.me();
    let (made, invited) = tokio::join!(fay.create_server("Fay's Den", None), w.owner.invite(&w.sid, &me, true));
    made.unwrap();
    invited.unwrap();
    until("Fay has Night Owls", || fay.manifest(&w.sid).is_some()).await;
    // As in a session: a channel made, someone invited, then their own
    // server made and someone asked into it.
    let gus_b = w.net.account("Gus");
    let gus = Client::start(Arc::new(gus_b.clone()), ClientOptions { data_dir: None, ..opts() }).await;
    let news = w.owner.create_channel(&w.sid, "news", None, ChannelKind::Announcement, Visibility::Everyone).await.unwrap();
    w.owner.invite(&w.sid, &gus.me(), true).await.unwrap();
    let den = gus.create_server("Gus's Den", None).await.unwrap();
    gus.invite(&den, &w.mobile.me(), true).await.unwrap();
    until("Gus has Night Owls, #news too", || gus.manifest(&w.sid).is_some_and(|m| m.channel(&news).is_some())).await;
}

// ------------------------------------------------------------------ stage 3

async fn with_emoji(w: &World) {
    w.owner
        .upload_emoji(
            &w.sid,
            vec![
                NewEmoji { name: "party_parrot".into(), image: draw_emoji(64, 0xFF6B6B, Face::Smile), fallback: "🦜".into() },
                NewEmoji { name: "gold_star".into(), image: draw_emoji(64, 0x3D5AFE, Face::Star), fallback: "⭐".into() },
            ],
        )
        .await
        .unwrap();
    let v = w.owner.manifest(&w.sid).unwrap().version;
    until("emoji synced", || {
        w.ada.manifest(&w.sid).map(|m| m.version == v).unwrap_or(false)
            && w.mobile.manifest(&w.sid).map(|m| m.version == v).unwrap_or(false)
    })
    .await;
}

#[tokio::test]
async fn stage3_custom_emoji_render_in_text_and_fetch_images() {
    let w = world().await;
    with_emoji(&w).await;
    let g = general(&w);
    w.ada.send_text(&g, "nice :party_parrot: and :not_an_emoji: ok", None).await.unwrap();
    until("mobile has it", || w.mobile.messages(&g, 5, None).len() == 1).await;
    let segs = &w.mobile.messages(&g, 5, None)[0].segments;
    use guild_core::emoji::Segment;
    assert!(matches!(&segs[0], Segment::Text { text } if text == "nice "));
    let Segment::Custom { name, pack_id, pack_key, sticker_id, .. } = &segs[1] else { panic!("{segs:?}") };
    assert_eq!(name, "party_parrot");
    assert!(matches!(&segs[2], Segment::Text { text } if text == " and :not_an_emoji: ok"));
    let png = w
        .mobile
        .sticker_image(&PackRef { pack_id: pack_id.clone(), pack_key: pack_key.clone() }, *sticker_id)
        .await
        .unwrap();
    assert_eq!(&png[1..4], b"PNG");
    assert_eq!(w.mobile.emoji(w.sid.as_str()).len(), 2);
}

#[tokio::test]
async fn stage3_custom_and_multiple_reactions_with_fallbacks() {
    let w = world().await;
    with_emoji(&w).await;
    let g = general(&w);
    let t = w.owner.send_text(&g, "shipping tonight", None).await.unwrap();
    let target = MessageRef { group: g, author: w.owner.me(), sent_at: t };
    until("mobile has message", || w.mobile.messages(&g, 5, None).len() == 1).await;
    w.linus.drain();

    // Mo (on a phone backend) adds three reactions, two of them custom.
    w.mobile.react(&target, ReactionEmoji::Custom("party_parrot".into()), true).await.unwrap();
    w.mobile.react(&target, ReactionEmoji::Unicode("👍".into()), true).await.unwrap();
    w.mobile.react(&target, ReactionEmoji::Custom("gold_star".into()), true).await.unwrap();

    // Our clients see all three, custom ones by name.
    until("ada sees three reactions from Mo", || {
        let r = &w.ada.messages(&g, 5, None)[0].reactions;
        let labels: Vec<&str> = r.iter().map(|x| x.label.as_str()).collect();
        labels == vec![":party_parrot:", "👍", ":gold_star:"]
    })
    .await;
    let r = &w.ada.messages(&g, 5, None)[0].reactions;
    assert!(r[0].custom.is_some());
    assert_eq!(r[0].fallback, "🦜");

    // Linus (official app) sees real Signal reactions only, and since Signal
    // keeps one per person, the last one wins: ⭐, the gold_star fallback.
    let mut linus_view: std::collections::BTreeMap<Aci, String> = Default::default();
    for e in w.linus.drain() {
        if let BackendEvent::Reaction { author, emoji, remove, .. } = e {
            assert!(guild_core::emoji::is_signal_reaction_emoji(&emoji));
            if remove {
                linus_view.remove(&author);
            } else {
                linus_view.insert(author, emoji);
            }
        }
    }
    assert_eq!(linus_view.get(&w.mobile.me()).map(String::as_str), Some("⭐"));

    // Removing the latest moves the Signal reaction back to the previous one.
    w.mobile.react(&target, ReactionEmoji::Custom("gold_star".into()), false).await.unwrap();
    until("ada sees removal", || w.ada.messages(&g, 5, None)[0].reactions.len() == 2).await;
    let mut last = None;
    for e in w.linus.drain() {
        if let BackendEvent::Reaction { emoji, remove: false, .. } = e {
            last = Some(emoji);
        }
    }
    assert_eq!(last.as_deref(), Some("👍"));

    // Linus reacts from the official app; our clients count him too.
    w.linus.react(&g, &target, "😂", false).await.unwrap();
    until("owner sees Linus's reaction", || w.owner.messages(&g, 5, None)[0].reactions.iter().any(|r| r.label == "😂")).await;
}

#[tokio::test]
async fn stage3_invalid_signal_reactions_are_dropped() {
    let w = world().await;
    let g = general(&w);
    let t = w.owner.send_text(&g, "x", None).await.unwrap();
    let target = MessageRef { group: g, author: w.owner.me(), sent_at: t };
    // Injected directly, as if a buggy client had sent it.
    w.ada
        .apply(BackendEvent::Reaction { group: g, author: w.owner.me(), target: target.clone(), emoji: ":party_parrot:".into(), remove: false, at: 1 })
        .await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(w.ada.messages(&g, 5, None).iter().all(|m| m.reactions.is_empty()));
    assert!(w.ada.react(&target, ReactionEmoji::Unicode("not emoji".into()), true).await.is_err());
    assert!(w.ada.react(&target, ReactionEmoji::Custom("missing".into()), true).await.is_err());
}

#[tokio::test]
async fn installed_sticker_packs_follow_the_account() {
    let w = world().await;
    with_emoji(&w).await;
    let pack = w.owner.manifest(&w.sid).unwrap().sticker_packs[0].pack.clone();
    assert!(w.ada.installed_sticker_packs().await.is_empty());
    w.ada.install_sticker_pack(&pack, true).await.unwrap();
    w.ada.install_sticker_pack(&pack, true).await.unwrap();
    // Every device of the account has it, once; nobody else does.
    let ada2 = client(&w.net.link_device(&w.ada_b)).await;
    let mine = ada2.installed_sticker_packs().await;
    assert_eq!(mine.iter().map(|p| p.pack.clone()).collect::<Vec<_>>(), vec![pack.clone()]);
    assert!(!mine[0].title.is_empty());
    assert!(w.mobile.installed_sticker_packs().await.is_empty());
    w.ada.install_sticker_pack(&pack, false).await.unwrap();
    assert!(ada2.installed_sticker_packs().await.is_empty());
    // A pack that doesn't exist (or a wrong key) can't be installed.
    let bad = PackRef { pack_id: pack.pack_id.clone(), pack_key: "00".repeat(32) };
    assert!(w.ada.install_sticker_pack(&bad, true).await.is_err());
}

#[tokio::test]
async fn stage3_stickers_and_shared_sticker_packs() {
    let w = world().await;
    with_emoji(&w).await;
    let g = general(&w);
    let pack = w.owner.manifest(&w.sid).unwrap().sticker_packs[0].pack.clone();
    w.ada.send_sticker(&g, Sticker { pack: pack.clone(), sticker_id: 1, emoji: "⭐".into() }).await.unwrap();
    until("mobile gets sticker", || w.mobile.messages(&g, 5, None).iter().any(|m| m.sticker.is_some())).await;
    assert!(pack.signal_art_url().starts_with("https://signal.art/addstickers/#pack_id="));
    // Packs from elsewhere can be added to the server's list by emoji managers only.
    let other = PackRef { pack_id: "00".repeat(16), pack_key: "11".repeat(32) };
    assert!(w.mobile.add_sticker_pack(&w.sid, other.clone(), "Mo's pack").await.is_err());
    w.owner.add_sticker_pack(&w.sid, other, "Shared").await.unwrap();
    assert_eq!(w.owner.manifest(&w.sid).unwrap().sticker_packs.len(), 2);
}

/// A pack made here (DESIGN.md, Making sticker packs): pictures added,
/// one cut out, emoji, a cover and an outline chosen, then published
/// through the network's ordinary pack upload, installed in our Signal,
/// fetched by someone else as made, and put in a server we manage the
/// emoji of; after that the draft can't change.
#[tokio::test]
async fn stage3_a_sticker_pack_made_here_is_published_and_shared() {
    use guild_core::sticker_maker::{art, Change, Mask, MakerError};
    let w = world().await;
    let emoji_role = w.owner.create_role(&w.sid, "Emoji", 0x3498DB, Permissions::MANAGE_EMOJI, false).await.unwrap();
    w.owner.set_role(&w.sid, &w.ada.me(), &emoji_role, true).await.unwrap();
    until("ada manages emoji", || w.ada.manifest(&w.sid).is_some_and(|m| m.permissions_of(&w.ada.me()).contains(Permissions::MANAGE_EMOJI))).await;

    let drafts = w.ada.sticker_drafts();
    let v = w.ada.new_sticker_draft().unwrap();
    assert_eq!((v.author.as_str(), v.heading.as_str(), v.can_publish), ("Ada", "Untitled pack", false));
    let id = v.id.clone();
    drafts.add_picture(&id, &draw_emoji(300, 0x8E6E53, Face::Eyes)).unwrap();
    let d = drafts.add_picture(&id, &guild_core::png::bouncing_emoji(128, 0xB57EDC, Face::Heart, 4)).unwrap();
    let (owl, heart) = (d.stickers[0].id.clone(), d.stickers[1].id.clone());
    // A cut-out's mask (the model's, on the apps: sticker_maker::cutout).
    let (mw, mh) = (d.stickers[0].width, d.stickers[0].height);
    let alpha = (0..mw * mh).map(|i| if (i % mw) < mw / 2 { 255 } else { 0 }).collect();
    drafts.set_mask(&id, &owl, Mask::new(mw, mh, alpha).unwrap()).unwrap();
    assert_eq!(drafts.set_mask(&id, &heart, Mask::new(128, 128, vec![255; 128 * 128]).unwrap()), Err(MakerError::Animated));
    for c in [
        Change::Title { title: " Night Birds ".into() },
        Change::ToggleEmoji { sticker: owl.clone(), emoji: "🦉".into() },
        Change::ToggleEmoji { sticker: owl.clone(), emoji: "👀".into() },
        Change::ToggleEmoji { sticker: heart.clone(), emoji: "💜".into() },
        Change::Outline { sticker: owl.clone(), on: true },
        Change::Cover { sticker: heart.clone() },
    ] {
        drafts.change(&id, c).unwrap();
    }
    assert!(drafts.load(&id).unwrap().view().can_publish);
    assert_eq!(w.ada.sticker_pack_servers(&id).unwrap().iter().map(|s| (s.label.as_str(), s.has_it)).collect::<Vec<_>>(), vec![("Add to Night Owls", false)]);
    let mo_draft = w.mobile.new_sticker_draft().unwrap().id;
    assert!(w.mobile.sticker_pack_servers(&mo_draft).unwrap().is_empty(), "Mo manages no server's emoji");
    let _ = w.mobile.sticker_drafts().delete(&mo_draft);

    let v = w.ada.publish_sticker_draft(&id).await.unwrap();
    let p = v.published.clone().expect("published");
    assert!(v.locked && p.link.starts_with("https://signal.art/addstickers/#pack_id="));
    assert_eq!(p.link, p.pack.signal_art_url());
    // In our Signal's stickers, on every device.
    assert!(w.ada.installed_sticker_packs().await.iter().any(|e| e.pack == p.pack && e.title == "Night Birds"));
    let ada2 = client(&w.net.link_device(&w.ada_b)).await;
    assert!(ada2.installed_sticker_packs().await.iter().any(|e| e.pack == p.pack));

    // Someone else fetches it from the network as it was made.
    let info = w.mobile.sticker_pack(&p.pack).await.unwrap();
    assert_eq!((info.title.as_str(), info.author.as_str(), info.cover), ("Night Birds", "Ada", Some(1)));
    assert_eq!(info.stickers.iter().map(|s| s.emoji.as_str()).collect::<Vec<_>>(), vec!["🦉👀", "💜"]);
    let still = w.mobile.sticker_image(&p.pack, 0).await.unwrap();
    assert_eq!(still, drafts.render(&id, &owl).unwrap());
    let a = art::check_sticker(&still).unwrap();
    assert_eq!((a.format, a.width), (guild_core::emoji::ImageFormat::Webp, 512));
    let moving = art::check_sticker(&w.mobile.sticker_image(&p.pack, 1).await.unwrap()).unwrap();
    assert_eq!(moving.format, guild_core::emoji::ImageFormat::Apng);
    // Searching by any of a sticker's emoji finds it.
    w.mobile.install_sticker_pack(&p.pack, true).await.unwrap();
    assert!(w.mobile.search_stickers(None, "eyes").await.iter().any(|s| s.pack == p.pack && s.sticker_id == 0));

    // Into the server's sticker picker, for everyone there.
    w.ada.add_sticker_draft_to_server(&id, &w.sid).await.unwrap();
    until("Mo's server shelf has it", || mo_sees_pack(&w, &p.pack)).await;
    assert_eq!(w.ada.sticker_pack_servers(&id).unwrap()[0].label, "In Night Owls");
    assert!(w.mobile.add_sticker_draft_to_server(&id, &w.sid).await.is_err(), "Mo has no such draft");

    // Published packs never change.
    assert_eq!(drafts.change(&id, Change::Title { title: "Other".into() }).unwrap_err(), MakerError::Locked);
    assert!(w.ada.publish_sticker_draft(&id).await.is_err());
    let _ = drafts.delete(&id);
}

/// Mo's copy of the server lists the pack.
fn mo_sees_pack(w: &World, pack: &PackRef) -> bool {
    w.mobile.manifest(&w.sid).is_some_and(|m| m.sticker_packs.iter().any(|e| e.pack == *pack && e.title == "Night Birds"))
}

/// A sticker in a message opens its pack (see DESIGN.md, Stickers, The
/// pack view): its stickers with that one marked, Add or Remove for our
/// own stickers, and Add to the server for those who manage emoji only.
#[tokio::test]
async fn stage3_a_sticker_opens_its_pack() {
    use guild_core::views::sticker_pack::PackAction;
    let w = world().await;
    let g = general(&w);
    let stickers = vec![(draw_emoji(32, 0x3D5AFE, Face::Eyes), "🦉".to_string()), (draw_emoji(32, 0xFF6B6B, Face::Star), "⭐".to_string())];
    let birds = w.ada.backend().upload_sticker_pack(StickerUpload { title: "Night Birds".into(), author: "Ada".into(), stickers, cover: None }).await.unwrap();
    w.ada.send_sticker(&g, Sticker { pack: birds.clone(), sticker_id: 1, emoji: "⭐".into() }).await.unwrap();
    until("Mo gets the sticker", || w.mobile.messages(&g, 5, None).iter().any(|m| m.sticker.is_some())).await;
    let st = w.mobile.messages(&g, 5, None).into_iter().find_map(|m| m.sticker).unwrap();

    // Mo, a plain member: the pack, the sticker tapped marked, and Add.
    let v = w.mobile.sticker_pack_view(&st.pack, Some(&w.sid), Some(st.sticker_id)).await;
    assert_eq!((v.title.as_str(), v.summary.as_str(), v.marked, v.cover), ("Night Birds", "2 stickers · by Ada", Some(1), 1));
    assert_eq!(v.stickers.iter().map(|s| s.emoji.as_str()).collect::<Vec<_>>(), ["🦉", "⭐"]);
    assert_eq!(v.link, birds.signal_art_url());
    assert_eq!(v.actions.iter().map(|a| (a.action, a.label.as_str())).collect::<Vec<_>>(), [(PackAction::Install, "Add to my stickers")], "no server button without Manage Emoji");
    assert_eq!(w.mobile.act_on_sticker_pack(&st.pack, PackAction::Install, Some(&w.sid)).await.unwrap(), "Added Night Birds to your stickers.");
    assert!(w.mobile.installed_sticker_packs().await.iter().any(|p| p.pack == birds));
    let v = w.mobile.sticker_pack_view(&st.pack, Some(&w.sid), Some(1)).await;
    assert!(v.installed && v.can(PackAction::Remove) && !v.can(PackAction::Install));
    assert_eq!(w.mobile.act_on_sticker_pack(&st.pack, PackAction::Remove, Some(&w.sid)).await.unwrap(), "Removed Night Birds from your stickers.");
    assert!(w.mobile.installed_sticker_packs().await.is_empty());
    assert!(w.mobile.act_on_sticker_pack(&st.pack, PackAction::AddToServer, Some(&w.sid)).await.is_err(), "core refuses Mo too");
    assert!(w.mobile.manifest(&w.sid).unwrap().sticker_packs.is_empty());

    // The owner adds it to Night Owls, under its own title; then it's the
    // server's, for everyone, and nobody's offered it again.
    let v = w.owner.sticker_pack_view(&birds, Some(&w.sid), None).await;
    assert_eq!(v.actions.iter().map(|a| a.label.as_str()).collect::<Vec<_>>(), ["Add to my stickers", "Add to Night Owls"]);
    assert_eq!(w.owner.act_on_sticker_pack(&birds, PackAction::AddToServer, Some(&w.sid)).await.unwrap(), "Added Night Birds to Night Owls.");
    let m = w.owner.manifest(&w.sid).unwrap();
    assert_eq!(m.sticker_packs.iter().map(|p| (p.pack.clone(), p.title.as_str())).collect::<Vec<_>>(), [(birds.clone(), "Night Birds")]);
    until("Mo has the pack in the server", || w.mobile.manifest(&w.sid).is_some_and(|m| !m.sticker_packs.is_empty())).await;
    assert!(w.mobile.sticker_pack_view(&birds, Some(&w.sid), None).await.in_server);
    assert!(w.owner.sticker_pack_view(&birds, Some(&w.sid), None).await.in_server);
    assert!(!w.owner.sticker_pack_view(&birds, Some(&w.sid), None).await.can(PackAction::AddToServer));
    // Outside a server (a 1:1 chat, Home): no server to add it to.
    assert!(!w.owner.sticker_pack_view(&birds, Some(&ServerId(guild_core::HOME.into())), None).await.can(PackAction::AddToServer));

    // A pack that can't be fetched (Ada's link, on a network that blocks
    // Signal's file servers) says so, with nothing to add.
    let elsewhere = w.ada.backend().upload_sticker_pack(StickerUpload { title: "Far Away".into(), author: String::new(), stickers: vec![(draw_emoji(32, 0, Face::Smile), "🙂".into())], cover: None }).await.unwrap();
    w.net.block_files(&w.owner.me(), guild_core::mock::FilesMode::FailAfter(Duration::from_millis(10)));
    let v = w.owner.sticker_pack_view(&elsewhere, Some(&w.sid), None).await;
    assert_eq!(v.error.as_deref(), Some("Couldn't load this sticker pack. Check your connection and try again."));
    assert!(v.stickers.is_empty() && v.actions.is_empty());
    assert!(w.owner.act_on_sticker_pack(&elsewhere, PackAction::AddToServer, Some(&w.sid)).await.is_err());
    // Back online it opens.
    w.net.block_files(&w.owner.me(), guild_core::mock::FilesMode::Open);
    let v = w.owner.sticker_pack_view(&elsewhere, Some(&w.sid), None).await;
    assert!(v.error.is_none() && v.title == "Far Away", "{v:?}");
    // A link no pack answers to.
    let nowhere = PackRef { pack_id: "0f".repeat(16), pack_key: "11".repeat(32) };
    let v = w.owner.sticker_pack_view(&nowhere, None, None).await;
    assert!(v.error.as_deref().is_some_and(|e| e.starts_with("This sticker pack isn't available")), "{v:?}");
}

// ------------------------------------------------------------------ stage 4

#[tokio::test]
async fn stage4_roles_gate_channels_through_signal_membership() {
    let w = world().await;
    let mods = w
        .owner
        .create_role(&w.sid, "Moderator", 0x2ECC71, Permissions(Permissions::KICK_MEMBERS.0 | Permissions::MANAGE_ROLES.0), true)
        .await
        .unwrap();
    let ch = w.owner.create_channel(&w.sid, "mod-chat", None, ChannelKind::Text, Visibility::Roles([mods.clone()].into())).await.unwrap();
    let g = w.owner.manifest(&w.sid).unwrap().channel(&ch).unwrap().group.id;
    until("only owner in mod-chat", || members_of(&w.net, &g) == [w.owner.me()].into()).await;

    w.owner.set_role(&w.sid, &w.ada.me(), &mods, true).await.unwrap();
    until("ada added to mod-chat and made Signal admin", || {
        let info = w.net.group(&g).unwrap();
        info.members.contains(&w.ada.me()) && info.admins.contains(&w.ada.me())
    })
    .await;
    assert!(!members_of(&w.net, &g).contains(&w.mobile.me()));
    until("ada's UI shows the role section", || {
        w.ada.members(w.sid.as_str()).sections.iter().any(|s| s.title == "Moderator" && s.members.iter().any(|m| m.name == "Ada"))
    })
    .await;

    w.owner.set_role(&w.sid, &w.ada.me(), &mods, false).await.unwrap();
    until("ada removed from mod-chat", || !members_of(&w.net, &g).contains(&w.ada.me())).await;
    let gen = general(&w);
    until("ada no longer Signal admin of general", || !w.net.group(&gen).unwrap().admins.contains(&w.ada.me())).await;
}

#[tokio::test]
async fn stage4_opt_in_channels_hold_only_followers() {
    let w = world().await;
    let ch = w.owner.create_channel(&w.sid, "firehose", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    let g = w.owner.manifest(&w.sid).unwrap().channel(&ch).unwrap().group.id;
    until("everyone in firehose", || members_of(&w.net, &g).contains(&w.ada.me())).await;

    // Opt-in: nobody stays but the owner, who runs it.
    w.owner.edit_channel(&w.sid, &ch, ChannelEdit { opt_in: Some(true), ..Default::default() }).await.unwrap();
    until("only the owner left", || members_of(&w.net, &g) == [w.owner.me()].into()).await;
    until("ada sees an opt-in channel she doesn't follow", || {
        w.ada.channels(w.sid.as_str()).categories.iter().flat_map(|c| &c.channels).any(|c| c.id == ch.0 && c.opt_in && !c.following && !c.joined && !c.follow_waiting)
    })
    .await;

    // Ada follows: the owner's client adds her; she can talk there.
    w.ada.follow_channel(&w.sid, &ch, true).await.unwrap();
    until("ada added", || members_of(&w.net, &g).contains(&w.ada.me())).await;
    assert!(!members_of(&w.net, &g).contains(&w.mobile.me()));
    until("ada's view says following and joined", || {
        w.ada.channels(w.sid.as_str()).categories.iter().flat_map(|c| &c.channels).any(|c| c.id == ch.0 && c.following && c.joined && c.can_send && !c.follow_waiting)
    })
    .await;
    w.ada.send_text(&g, "drinking from the firehose", None).await.unwrap();
    until("owner gets it", || w.owner.messages(&g, 5, None).iter().any(|m| m.body == "drinking from the firehose")).await;

    // Unfollow: removed again.
    w.ada.follow_channel(&w.sid, &ch, false).await.unwrap();
    until("ada removed", || !members_of(&w.net, &g).contains(&w.ada.me())).await;

    // Created opt-in: nobody else is ever added.
    let quiet = w.owner.create_channel_opt_in(&w.sid, "quiet", None, ChannelKind::Text, Visibility::Everyone, true).await.unwrap();
    let qg = w.owner.manifest(&w.sid).unwrap().channel(&quiet).unwrap().group.id;
    until("ada sees it, unfollowed", || {
        w.ada.channels(w.sid.as_str()).categories.iter().flat_map(|c| &c.channels).any(|c| c.id == quiet.0 && c.opt_in && !c.following)
    })
    .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(members_of(&w.net, &qg), [w.owner.me()].into());

    // Following doesn't get you into a channel you can't see.
    let mods = w.owner.create_role(&w.sid, "Mods", 0, Permissions::KICK_MEMBERS, false).await.unwrap();
    let secret = w.owner.create_channel(&w.sid, "secret", None, ChannelKind::Text, Visibility::Roles([mods].into())).await.unwrap();
    w.owner.edit_channel(&w.sid, &secret, ChannelEdit { opt_in: Some(true), ..Default::default() }).await.unwrap();
    let v = w.owner.manifest(&w.sid).unwrap().version;
    until("ada synced", || w.ada.manifest(&w.sid).map(|m| m.version >= v).unwrap_or(false)).await;
    assert!(w.ada.follow_channel(&w.sid, &secret, true).await.is_err());
}

/// Follow is offered (`ChannelView::can_follow`, both apps' rule) where
/// core takes it: an opt-in channel we can see and don't follow yet. A
/// role-gated one is followed by its role's members (the computer hid
/// Follow on any role-gated channel); a channel manager who lists it
/// without the role isn't offered it (the phone's sheet offered it, and
/// core refused).
#[tokio::test]
async fn stage4_follow_is_offered_where_core_takes_it() {
    let w = world().await;
    let view = |c: &Client, id: &ChannelId| c.channels(w.sid.as_str()).categories.into_iter().flat_map(|c| c.channels).find(|c| c.id == id.0);
    let crew = w.owner.create_role(&w.sid, "Crew", 0, Permissions::NONE, false).await.unwrap();
    let chiefs = w.owner.create_role(&w.sid, "Chiefs", 0, Permissions::MANAGE_CHANNELS, false).await.unwrap();
    let backstage = w.owner.create_channel_opt_in(&w.sid, "backstage", None, ChannelKind::Text, Visibility::Roles([crew.clone()].into()), true).await.unwrap();
    let g = w.owner.manifest(&w.sid).unwrap().channel(&backstage).unwrap().group.id;
    w.owner.set_role(&w.sid, &w.ada.me(), &crew, true).await.unwrap();
    w.owner.set_role(&w.sid, &w.mobile.me(), &chiefs, true).await.unwrap();
    until("ada sees it, role-gated, Follow offered", || view(&w.ada, &backstage).is_some_and(|c| c.locked && c.opt_in && !c.following && c.can_follow)).await;
    until("mobile lists it, without Follow", || view(&w.mobile, &backstage).is_some_and(|c| c.locked && c.opt_in && !c.can_follow)).await;
    // Core's words for each, both apps' tip (join_words).
    let note = |c: &Client| view(c, &backstage).and_then(|c| c.join_note);
    assert_eq!(note(&w.ada).as_deref(), Some("Opt-in channel: follow it to be added to its Signal group."));
    assert_eq!(note(&w.mobile).as_deref(), Some("You're not in this channel's Signal group yet; an admin's device adds you."));
    assert!(w.mobile.follow_channel(&w.sid, &backstage, true).await.is_err(), "core refuses what isn't offered");

    w.ada.follow_channel(&w.sid, &backstage, true).await.unwrap();
    until("ada added", || members_of(&w.net, &g).contains(&w.ada.me())).await;
    until("followed: not offered again", || view(&w.ada, &backstage).is_some_and(|c| c.following && c.joined && !c.can_follow && c.join_note.is_none())).await;
    // A channel everyone's in isn't followed at all.
    let general_id = w.owner.manifest(&w.sid).unwrap().channels[0].id.clone();
    assert!(view(&w.ada, &general_id).is_some_and(|c| !c.opt_in && !c.can_follow));
}

#[tokio::test]
async fn stage4_kick_and_ban_remove_from_every_group() {
    let w = world().await;
    let ch = w.owner.create_channel(&w.sid, "random", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    let g2 = w.owner.manifest(&w.sid).unwrap().channel(&ch).unwrap().group.id;
    let gen = general(&w);
    let control = w.owner.manifest(&w.sid).unwrap().control_group.id;
    until("mobile everywhere", || {
        members_of(&w.net, &gen).contains(&w.mobile.me())
            && members_of(&w.net, &g2).contains(&w.mobile.me())
            && members_of(&w.net, &control).contains(&w.mobile.me())
    })
    .await;
    w.owner.kick(&w.sid, &w.mobile.me()).await.unwrap();
    until("mobile gone everywhere", || {
        [gen, g2, control].iter().all(|g| !members_of(&w.net, g).contains(&w.mobile.me()))
    })
    .await;
    // Re-inviting brings them back.
    w.owner.invite(&w.sid, &w.mobile.me(), true).await.unwrap();
    until("mobile back", || members_of(&w.net, &gen).contains(&w.mobile.me())).await;

    w.owner.ban(&w.sid, &w.linus.me()).await.unwrap();
    until("linus gone", || !members_of(&w.net, &gen).contains(&w.linus.me())).await;
    assert!(w.owner.invite(&w.sid, &w.linus.me(), false).await.is_err());
    // Strangers added to an open channel by someone else are left alone, but
    // a banned person added back is removed again.
    w.owner.backend().update_group(&gen, GroupChange { add_members: vec![w.linus.me()], ..Default::default() }).await.unwrap();
    w.owner.reconcile(&w.sid).await.unwrap();
    until("banned person removed again", || !members_of(&w.net, &gen).contains(&w.linus.me())).await;
}

#[tokio::test]
async fn stage4_announcement_channels_only_admins_post() {
    let w = world().await;
    let ch = w.owner.create_channel(&w.sid, "news", None, ChannelKind::Announcement, Visibility::Everyone).await.unwrap();
    let g = w.owner.manifest(&w.sid).unwrap().channel(&ch).unwrap().group.id;
    until("announcement-only set", || w.net.group(&g).map(|i| i.announcement_only && i.members.contains(&w.mobile.me())).unwrap_or(false)).await;
    until("mobile sees it can't send", || {
        w.mobile.channels(w.sid.as_str()).categories.iter().flat_map(|c| c.channels.iter()).any(|c| c.name == "news" && !c.can_send)
    })
    .await;
    // The composer's place says why, in the words a send is refused with.
    let news = w.mobile.channels(w.sid.as_str()).categories.into_iter().flat_map(|c| c.channels).find(|c| c.name == "news").unwrap();
    let refused = w.mobile.send_text(&g, "hi", None).await.unwrap_err();
    assert_eq!(news.send_refusal.as_deref(), Some("Only admins can post in this announcement channel."));
    assert_eq!(news.send_refusal, Some(refused.user_text(0)));
    let general = w.owner.channels(w.sid.as_str()).categories.into_iter().flat_map(|c| c.channels).find(|c| c.can_send).unwrap();
    assert_eq!(general.send_refusal, None, "nothing to say where we may post");
    let mut notes = w.mobile.notifications();
    w.owner.send_text(&g, "news!", None).await.unwrap();
    until("mobile gets the news", || w.mobile.messages(&g, 10, None).iter().any(|m| m.body == "news!")).await;
    let n = notes.try_recv().unwrap();
    assert!(!n.direct && !n.can_send, "no Reply on the phone's notification: {n:?}");
}

#[tokio::test]
async fn stage4_phone_member_edits_manifest_and_an_admin_client_carries_it_out() {
    let w = world().await;
    // Mo becomes a moderator, but runs on a backend that can't change groups.
    let mods = w
        .owner
        .create_role(&w.sid, "Moderator", 0x2ECC71, Permissions(Permissions::MANAGE_ROLES.0 | Permissions::KICK_MEMBERS.0), false)
        .await
        .unwrap();
    let helper = w.owner.create_role(&w.sid, "Helper", 0x3498DB, Permissions::NONE, false).await.unwrap();
    let ch = w.owner.create_channel(&w.sid, "helpers", None, ChannelKind::Text, Visibility::Roles([helper.clone()].into())).await.unwrap();
    let g = w.owner.manifest(&w.sid).unwrap().channel(&ch).unwrap().group.id;
    w.owner.set_role(&w.sid, &w.mobile.me(), &mods, true).await.unwrap();
    // Role positions: Helper must be below Moderator for Mo to grant it.
    w.owner.edit_role(&w.sid, &mods, guild_core::client::RoleEdit { position: Some(10), ..Default::default() }).await.unwrap();
    let v = w.owner.manifest(&w.sid).unwrap().version;
    until("mobile synced", || w.mobile.manifest(&w.sid).map(|m| m.version == v).unwrap_or(false)).await;

    // Mo gives Ada the Helper role from the phone...
    w.mobile.set_role(&w.sid, &w.ada.me(), &helper, true).await.unwrap();
    // ...and the owner's desktop client adds Ada to #helpers.
    until("ada added to helpers by owner's client", || members_of(&w.net, &g).contains(&w.ada.me())).await;
    // Mo can't grant Moderator (same rank as their own top role).
    assert!(w.mobile.set_role(&w.sid, &w.ada.me(), &mods, true).await.is_err());
}

#[tokio::test]
async fn stage4_another_admin_reconciles_when_owner_is_offline() {
    let w = world().await;
    let admin = w
        .owner
        .create_role(&w.sid, "Admin", 0xE74C3C, Permissions::ADMINISTRATOR, true)
        .await
        .unwrap();
    w.owner.set_role(&w.sid, &w.ada.me(), &admin, true).await.unwrap();
    let gen = general(&w);
    until("ada is Signal admin", || w.net.group(&gen).unwrap().admins.contains(&w.ada.me())).await;
    let v = w.owner.manifest(&w.sid).unwrap().version;
    until("ada synced", || w.ada.manifest(&w.sid).map(|m| m.version == v).unwrap_or(false)).await;
    w.owner.shutdown();
    // With the owner gone, Ada kicks Mo; Ada's client does the group work.
    w.ada.kick(&w.sid, &w.mobile.me()).await.unwrap();
    until("mobile removed by ada's client", || !members_of(&w.net, &gen).contains(&w.mobile.me())).await;
}

/// Notices a client has shown so far.
fn notices(seen: &mut tokio::sync::broadcast::Receiver<guild_core::Change>) -> Vec<String> {
    let mut out = vec![];
    while let Ok(c) = seen.try_recv() {
        if let guild_core::Change::Notice { text } = c {
            out.push(text);
        }
    }
    out
}

/// The owner on two devices (a Mac and a phone) reconcile the same
/// manifest change at once: the owner's devices don't wait. Both fetch the
/// control group at the same revision and build on it; Signal takes one
/// device's change and refuses the other's (409: the group moved on). The
/// refused one fetches again, finds its work done, and says nothing.
#[tokio::test]
async fn owner_devices_reconciling_at_once_agree_without_a_notice() {
    let net = MockNetwork::new();
    let mac_b = net.account("Owner");
    let mac = client(&mac_b).await;
    let sid = mac.create_server("Night Owls", Some("🦉")).await.unwrap();
    let phone_b = net.link_device(&mac_b);
    let phone = client(&phone_b).await;
    let v = mac.manifest(&sid).unwrap().version;
    until("the phone has the server", || phone.manifest(&sid).is_some_and(|m| m.version == v)).await;
    let (mut mac_saw, mut phone_saw) = (mac.subscribe(), phone.subscribe());
    let control = mac.manifest(&sid).unwrap().control_group.id;
    let before = net.group_change_log().len();

    // The next two group writes, one per device, are held after their
    // fetch until both have fetched.
    net.race_group_changes(2);
    let zed = net.account("Zed");
    mac.invite(&sid, &zed.me(), true).await.unwrap();
    let m = mac.manifest(&sid).unwrap();
    let groups: Vec<GroupId> = std::iter::once(control).chain(m.channels.iter().map(|c| c.group.id)).collect();
    until("Zed is in every group", || groups.iter().all(|g| members_of(&net, g).contains(&zed.me()))).await;
    // Each device's change to the control group, as it ended.
    let ended = || -> Vec<(usize, Result<(), String>)> {
        net.group_change_log()[before..].iter().filter(|(_, _, g, _)| *g == control).map(|(_, d, _, r)| (*d, r.clone())).collect()
    };
    until("both devices' changes ended", || {
        let e = ended();
        e.iter().any(|(d, _)| *d == 0) && e.iter().any(|(d, _)| *d == 1)
    })
    .await;
    assert!(net.group_conflicts() >= 1, "the devices collided, as on Signal");
    assert!(ended().iter().all(|(_, r)| r.is_ok()), "{:?}", ended());
    assert!(net.group_change_log()[before..].iter().all(|(_, _, _, r)| r.is_ok()), "{:?}", net.group_change_log());
    until("both devices find nothing left to do", || {
        [&mac, &phone].iter().all(|c| c.pending_plan(&sid).is_some_and(|p| p.ops.is_empty()))
    })
    .await;
    assert_eq!(notices(&mut mac_saw), Vec::<String>::new());
    assert_eq!(notices(&mut phone_saw), Vec::<String>::new());
}

/// A change someone else makes between our fetch of a group and our write
/// (the owner's other device adding the same person, say) isn't an error:
/// Signal refuses our write, we fetch again and send only what's left.
#[tokio::test]
async fn a_change_landing_between_fetch_and_write_is_tried_again() {
    let net = MockNetwork::new();
    let mac = net.account("Owner");
    let (zed, kim) = (net.account("Zed"), net.account("Kim"));
    let g = mac.create_group("Night Owls · #general", "", &[]).await.unwrap().id;
    let rev = net.group_revision(&g);

    // The phone adds Zed first; the Mac's add of Zed and Kim meets it.
    net.interpose(&g, &mac.me(), GroupChange { add_members: vec![zed.me()], ..Default::default() });
    let change = GroupChange { add_members: vec![zed.me(), kim.me()], make_admin: vec![kim.me()], ..Default::default() };
    mac.update_group(&g, change.clone()).await.unwrap();
    assert_eq!(net.group_conflicts(), 1);
    let info = net.group(&g).unwrap();
    assert!(info.members.contains(&zed.me()) && info.members.contains(&kim.me()) && info.admins.contains(&kim.me()), "{info:?}");
    assert_eq!(net.group_revision(&g), rev + 2, "the phone's change, then what was left of ours");

    // All of it there already: nothing to write, which is success.
    net.interpose(&g, &mac.me(), GroupChange { title: Some("renamed".into()), ..Default::default() });
    mac.update_group(&g, change).await.unwrap();
    assert_eq!((net.group_revision(&g), net.group_conflicts()), (rev + 2, 1), "no fetch-and-write, so the queued change waits");

    // Leaving meets a change too, and still leaves.
    zed.leave_group(&g).await.unwrap();
    assert_eq!(net.group_conflicts(), 2);
    let info = net.group(&g).unwrap();
    assert!(!info.members.contains(&zed.me()) && info.title == "renamed", "{info:?}");
}

// ------------------------------------------------- plain Signal groups

/// A plain group (outside any server) with You as its admin, Ada and Bo in
/// it on sigcord, and Cy on Signal's own app: the raw events Cy gets.
struct Plain {
    net: MockNetwork,
    you: Client,
    ada: Client,
    ada_b: MockBackend,
    bo: Client,
    cy: MockBackend,
    g: GroupId,
}

async fn plain_group() -> Plain {
    let net = MockNetwork::new();
    let (you_b, ada_b, bo_b, cy) = (net.account("You"), net.account("Ada"), net.account("Bo"), net.account("Cy"));
    let (you, ada, bo) = (client(&you_b).await, client(&ada_b).await, client(&bo_b).await);
    let g = you_b.create_group("Family", "", &[ada.me(), bo.me()]).await.unwrap().id;
    until("everyone has the group", || [&you, &ada, &bo].iter().all(|c| c.is_plain_group(&g))).await;
    Plain { net, you, ada, ada_b, bo, cy, g }
}

/// Signal's own apps' group settings, on a plain group: add people, the
/// link with approval, a request approved, the link reset, someone
/// removed, admins, details, photo and permissions.
#[tokio::test]
async fn a_plain_groups_admin_manages_it_as_signal_does() {
    let p = plain_group().await;
    let (net, you, g) = (&p.net, &p.you, &p.g);
    let v = you.plain_group(g).unwrap();
    assert!(v.powers.admin && v.members[0].me && v.members[0].admin, "{v:?}");
    assert_eq!((v.member_line.as_str(), v.link.on), ("3 members", false));
    // 1:1 chats and server channels have no group settings.
    assert!(you.plain_group(&dm_group(&p.ada.me()).unwrap()).is_err());

    // Add someone, picked from contacts.
    let found = you.plain_group_candidates(g, "c").await.unwrap();
    assert_eq!(found.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["Cy"], "contacts not in it, matching");
    assert_eq!(you.add_to_group(g, &[p.cy.me()]).await.unwrap(), "Added Cy to Family.");
    assert!(members_of(net, g).contains(&p.cy.me()));
    assert!(you.add_to_group(g, &[p.cy.me()]).await.unwrap_err().to_string().contains("already"));

    // The link: on (anyone joins, Signal's default), then with approval.
    you.set_group_link(g, true).await.unwrap();
    let link = net.group(g).unwrap().invite_link.unwrap();
    assert!(!link.approval);
    you.set_group_link_approval(g, true).await.unwrap();
    assert!(net.group(g).unwrap().invite_link.unwrap().approval);
    until("the view says so", || you.plain_group(g).is_ok_and(|v| v.link.approval && v.link.url == link.url)).await;
    assert_eq!(you.group_link(g).unwrap(), link.url);

    // Someone asks through it; the admin lets them in.
    let dee = net.account("Dee");
    let asked = dee.join_by_link(&link.url).await.unwrap();
    assert!(asked.requested && !asked.joined);
    until("the request shows", || you.plain_group(g).is_ok_and(|v| v.requesting.iter().any(|r| r.aci == dee.me().0))).await;
    you.answer_group_request(g, &dee.me(), true).await.unwrap();
    assert!(members_of(net, g).contains(&dee.me()));
    // Another asks and is turned down.
    let eve = net.account("Eve");
    eve.join_by_link(&link.url).await.unwrap();
    until("Eve's request shows", || you.plain_group(g).is_ok_and(|v| v.requesting.len() == 1)).await;
    you.answer_group_request(g, &eve.me(), false).await.unwrap();
    let info = net.group(g).unwrap();
    assert!(!info.members.contains(&eve.me()) && info.requesting.is_empty());

    // Reset: the old link stops working.
    you.reset_group_link(g).await.unwrap();
    let new = net.group(g).unwrap().invite_link.unwrap();
    assert_ne!(new.url, link.url);
    assert!(net.account("Fay").join_by_link(&link.url).await.is_err(), "the old link is dead");

    // Remove someone; make and unmake an admin.
    you.remove_from_group(g, &p.bo.me()).await.unwrap();
    assert!(!members_of(net, g).contains(&p.bo.me()));
    you.set_group_admin(g, &p.ada.me(), true).await.unwrap();
    assert!(net.group(g).unwrap().admins.contains(&p.ada.me()));
    you.set_group_admin(g, &p.ada.me(), false).await.unwrap();
    assert!(!net.group(g).unwrap().admins.contains(&p.ada.me()));

    // Name, description and photo.
    you.edit_group_details(g, Some("Family 🏡"), Some("Sunday dinners")).await.unwrap();
    let info = net.group(g).unwrap();
    assert_eq!((info.title.as_str(), info.description.as_str()), ("Family 🏡", "Sunday dinners"));
    assert!(you.edit_group_details(g, Some("  "), None).await.unwrap_err().to_string().contains("needs a name"));
    let pic = std::env::temp_dir().join(format!("sg-group-photo-{}.png", uuid::Uuid::new_v4()));
    std::fs::write(&pic, draw_emoji(96, 0x44AA88, Face::Smile)).unwrap();
    you.set_group_photo(g, Some(&pic.to_string_lossy())).await.unwrap();
    let _ = std::fs::remove_file(&pic);
    assert!(!net.group(g).unwrap().avatar.is_empty());
    until_async("the photo comes, as a JPEG", || async { you.group_photo(g).await.is_some_and(|b| b.starts_with(&[0xFF, 0xD8])) }).await;
    you.set_group_photo(g, None).await.unwrap();
    assert!(net.group(g).unwrap().avatar.is_empty());

    // Who may do what.
    use guild_core::plain_group::Permission;
    you.set_group_permission(g, Permission::AddMembers, WhoMay::Members).await.unwrap();
    you.set_group_permission(g, Permission::SendMessages, WhoMay::Admins).await.unwrap();
    let info = net.group(g).unwrap();
    assert_eq!((info.access.members, info.access.details, info.announcement_only), (WhoMay::Members, WhoMay::Admins, true));
    until("the view follows", || you.plain_group(g).is_ok_and(|v| v.permissions.iter().map(|p| p.label.as_str()).collect::<Vec<_>>() == ["All members", "Only admins", "Only admins"])).await;
}

/// A member who isn't an admin is refused what only admins may do, in
/// plain words, before anything is sent; Signal's server (the mock) would
/// refuse it too. What the admins open to everyone, they may do.
#[tokio::test]
async fn a_plain_groups_member_is_refused_admin_things() {
    let p = plain_group().await;
    let (net, ada, g) = (&p.net, &p.ada, &p.g);
    let err = |r: Result<(), guild_core::ClientError>| r.unwrap_err().to_string();
    assert_eq!(ada.add_to_group(g, &[p.cy.me()]).await.unwrap_err().to_string(), "Only admins can add people to this group.");
    assert_eq!(err(ada.remove_from_group(g, &p.bo.me()).await), "Only admins can remove people from this group.");
    assert_eq!(err(ada.set_group_admin(g, &p.bo.me(), true).await), "Only admins can make or remove admins.");
    assert_eq!(err(ada.set_group_link(g, true).await), "Only admins can change the group link.");
    assert_eq!(err(ada.edit_group_details(g, Some("Fam"), None).await), "Only admins can change this group's name, description or photo.");
    let v = ada.plain_group(g).unwrap();
    assert!(!v.powers.admin && !v.powers.add && v.members.iter().all(|m| !m.can_remove && m.remove.is_none()));
    // Signal's server refuses it too, if an app asked anyway.
    let r = p.ada_b.update_group(g, GroupChange { remove_members: vec![p.bo.me()], ..Default::default() }).await;
    assert!(matches!(r, Err(BackendError::Forbidden(_))), "{r:?}");
    assert!(members_of(net, g).contains(&p.bo.me()));

    // All members may add people and edit details once the admin says so.
    use guild_core::plain_group::Permission;
    p.you.set_group_permission(g, Permission::AddMembers, WhoMay::Members).await.unwrap();
    p.you.set_group_permission(g, Permission::EditDetails, WhoMay::Members).await.unwrap();
    until("Ada may add people", || ada.plain_group(g).is_ok_and(|v| v.powers.add && v.powers.edit_details)).await;
    ada.add_to_group(g, &[p.cy.me()]).await.unwrap();
    ada.edit_group_details(g, Some("Fam"), None).await.unwrap();
    assert_eq!(net.group(g).unwrap().title, "Fam");
    // Approving a request is still an admin's.
    p.you.set_group_link(g, true).await.unwrap();
    p.you.set_group_link_approval(g, true).await.unwrap();
    let dee = net.account("Dee");
    dee.join_by_link(&net.group(g).unwrap().invite_link.unwrap().url).await.unwrap();
    until("Ada knows of Dee's request", || ada.group_info(g).is_some_and(|i| i.requesting.contains(&dee.me()))).await;
    assert_eq!(err(ada.answer_group_request(g, &dee.me(), true).await), "Only admins can approve or deny requests to join.");

    // The only admin makes someone else one before leaving, as in Signal.
    assert!(err(p.you.leave_plain_group(g).await).contains("only admin"));
    p.you.set_group_admin(g, &ada.me(), true).await.unwrap();
    until("You know Ada is an admin", || p.you.plain_group(g).is_ok_and(|v| v.leave_first.is_empty())).await;
    p.you.leave_plain_group(g).await.unwrap();
    assert!(!members_of(net, g).contains(&p.you.me()));
}

/// Two admins changing a plain group at once: Signal refuses one (409),
/// which fetches the group again and sends what's left.
#[tokio::test]
async fn plain_group_changes_meeting_others_are_tried_again() {
    let p = plain_group().await;
    let (net, g) = (&p.net, &p.g);
    p.you.set_group_admin(g, &p.ada.me(), true).await.unwrap();
    until("Ada knows she's an admin", || p.ada.plain_group(g).is_ok_and(|v| v.powers.admin)).await;
    // Ada's change lands between our fetch and our write.
    let dee = net.account("Dee");
    net.interpose(g, &p.ada.me(), GroupChange { add_members: vec![dee.me()], ..Default::default() });
    let before = net.group_conflicts();
    p.you.add_to_group(g, &[p.cy.me()]).await.unwrap();
    assert_eq!(net.group_conflicts(), before + 1);
    let info = net.group(g).unwrap();
    assert!(info.members.contains(&dee.me()) && info.members.contains(&p.cy.me()));
    // Both at the same moment, each on the same revision.
    net.race_group_changes(2);
    let (a, b) = tokio::join!(p.you.set_group_link(g, true), p.ada.edit_group_details(g, None, Some("Sundays at 6")));
    a.unwrap();
    b.unwrap();
    assert!(net.group_conflicts() >= before + 2, "they collided, as on Signal");
    let info = net.group(g).unwrap();
    assert!(info.invite_link.is_some() && info.description == "Sundays at 6", "{info:?}");
}

/// Discord's built-in slash commands, where sigcord can do them: offered
/// in the popup beside bots' (labelled built-in, with their options), run
/// by core with the menus' checks and questions, and anything else sent
/// as typed.
#[tokio::test]
async fn built_in_slash_commands_in_a_plain_group() {
    let p = plain_group().await;
    let (net, you, ada, g) = (&p.net, &p.you, &p.ada, &p.g);
    let grace = net.account("Grace Hopper");
    let names = |c: &Client, g: &GroupId| c.commands_in(g, "").into_iter().filter(|c| c.builtin).map(|c| c.name).collect::<Vec<_>>();
    assert_eq!(names(you, g), ["giphy", "invite", "kick", "leave", "me", "msg", "shrug", "spoiler", "tableflip", "topic", "unflip"]);
    assert_eq!(names(ada, g), ["giphy", "leave", "me", "msg", "shrug", "spoiler", "tableflip", "unflip"], "not an admin: no invite, kick or topic");
    let dm = dm_group(&ada.me()).unwrap();
    you.open_dm(&ada.me()).unwrap();
    assert!(!names(you, &dm).iter().any(|n| ["invite", "kick", "leave", "topic", "nick"].contains(&n.as_str())), "a 1:1 chat has none of a group's");
    let shrug = you.commands_in(g, "shr").remove(0);
    assert_eq!((shrug.builtin, shrug.bot_name.as_str(), shrug.usage.as_str()), (true, "Built-in", "[message]"));

    // What a message command sends, as Cy's Signal app gets it.
    you.add_to_group(g, &[p.cy.me()]).await.unwrap();
    p.cy.drain();
    let sent = |out| matches!(out, guild_core::client::SlashOutcome::Sent { .. });
    assert!(sent(you.run_command(g, "/shrug so it goes", None, false).await.unwrap()));
    assert!(sent(you.run_command(g, "/me waves", None, false).await.unwrap()));
    assert!(sent(you.run_command(g, "/spoiler the ending", None, false).await.unwrap()));
    assert!(sent(you.run_command(g, "/tableflip", None, false).await.unwrap()));
    assert!(sent(you.run_command(g, "/weather tonight", None, false).await.unwrap()), "not a command here: sent as typed");
    let mut got = vec![];
    until_blocking_events(&p.cy, &mut got, 5).await;
    let bodies: Vec<(String, Vec<String>)> = got
        .iter()
        .filter_map(|e| match e {
            BackendEvent::Message { body, meta, .. } => Some((body.clone(), meta.ranges.iter().map(|r| format!("{:?}@{}+{}", r.kind, r.start, r.length)).collect())),
            _ => None,
        })
        .collect();
    assert_eq!(
        bodies,
        [
            ("so it goes ¯\\_(ツ)_/¯".to_string(), vec![]),
            ("waves".to_string(), vec!["Italic@0+5".to_string()]),
            ("the ending".to_string(), vec!["Spoiler@0+10".to_string()]),
            ("(╯°□°)╯︵ ┻━┻".to_string(), vec![]),
            ("/weather tonight".to_string(), vec![]),
        ]
    );
    assert!(you.run_command(g, "/me", None, false).await.unwrap_err().to_string().contains("message is needed"));

    // /invite: a name with a space; /topic; /kick asks first.
    use guild_core::client::{SlashOpen, SlashOutcome};
    let hint = you.command_hint(g, "/invite Gr").unwrap();
    assert!(hint.builtin && hint.hint.choices.contains(&"Grace Hopper".to_string()), "{hint:?}");
    assert_eq!(you.run_command(g, "/invite Grace Hopper", None, false).await.unwrap(), SlashOutcome::Done { notice: "Added Grace Hopper to Family.".into() });
    assert!(members_of(net, g).contains(&grace.me()));
    assert_eq!(you.run_command(g, "/invite", None, false).await.unwrap(), SlashOutcome::Open { open: SlashOpen::Invite });
    you.run_command(g, "/topic Sunday dinners", None, false).await.unwrap();
    assert_eq!(net.group(g).unwrap().description, "Sunday dinners");
    let SlashOutcome::Confirm { confirm } = you.run_command(g, "/kick Bo", None, false).await.unwrap() else { panic!("asks first") };
    assert_eq!((confirm.title.as_str(), confirm.danger), ("Remove Bo?", true));
    assert!(members_of(net, g).contains(&p.bo.me()), "not until it's answered");
    you.run_command(g, "/kick Bo", None, true).await.unwrap();
    assert!(!members_of(net, g).contains(&p.bo.me()));
    assert!(you.run_command(g, "/kick Nobody", None, false).await.unwrap_err().to_string().contains("who:"));

    // /msg opens the 1:1 chat and sends there.
    let SlashOutcome::Open { open: SlashOpen::Chat { group } } = you.run_command(g, "/msg Ada see you sunday", None, false).await.unwrap() else { panic!() };
    assert_eq!(group, dm.to_base64());
    until("Ada gets it", || ada.messages(&dm_group(&you.me()).unwrap(), 5, None).iter().any(|m| m.body == "see you sunday")).await;
    // /giphy needs GIF search on.
    assert!(you.run_command(g, "/giphy owls", None, false).await.unwrap_err().to_string().contains("GIF search is off"));

    // /leave asks, then leaves.
    let SlashOutcome::Confirm { confirm } = ada.run_command(g, "/leave", None, false).await.unwrap() else { panic!("asks first") };
    assert_eq!(confirm.title, "Leave group?");
    ada.run_command(g, "/leave", None, true).await.unwrap();
    assert!(!members_of(net, g).contains(&ada.me()));
}

/// Bots' and apps' commands offered here, without the built-in ones.
fn bots_in(c: &Client, g: &GroupId, prefix: &str) -> Vec<guild_core::views::CommandView> {
    c.commands_in(g, prefix).into_iter().filter(|c| !c.builtin).collect()
}

/// Drain an official-app account's events until `n` messages came.
async fn until_blocking_events(who: &MockBackend, got: &mut Vec<BackendEvent>, n: usize) {
    let start = std::time::Instant::now();
    loop {
        got.extend(who.drain());
        if got.iter().filter(|e| matches!(e, BackendEvent::Message { .. })).count() >= n {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "timed out waiting for {n} messages: {got:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// In a server: /nick, /topic, /thread, and the moderators' /kick, /ban
/// and /timeout with the member menu's checks and questions; a bot's
/// command of the same name wins over a built-in one.
#[tokio::test]
async fn built_in_slash_commands_in_a_server() {
    use guild_core::client::{SlashOpen, SlashOutcome};
    let w = world().await;
    let gen = general(&w);
    let names = |c: &Client| c.commands_in(&gen, "").into_iter().filter(|c| c.builtin).map(|c| c.name).collect::<Vec<_>>();
    assert_eq!(names(&w.owner).len(), 14, "all but /leave, which the owner can't: {:?}", names(&w.owner));
    assert!(!names(&w.owner).contains(&"leave".to_string()));
    let ada = names(&w.ada);
    assert!(ada.contains(&"nick".to_string()) && ada.contains(&"leave".to_string()) && !ada.contains(&"kick".to_string()) && !ada.contains(&"ban".to_string()), "{ada:?}");

    assert_eq!(w.ada.run_command(&gen, "/nick Night Ada", None, false).await.unwrap(), SlashOutcome::Done { notice: "Your nickname here is now Night Ada.".into() });
    until("the nickname lands", || w.owner.manifest(&w.sid).is_some_and(|m| m.members[&w.ada.me()].nickname.as_deref() == Some("Night Ada"))).await;
    w.owner.run_command(&gen, "/topic owls only", None, false).await.unwrap();
    assert_eq!(w.owner.manifest(&w.sid).unwrap().channels[0].topic, "owls only");
    let SlashOutcome::Open { open: SlashOpen::Thread { server, id } } = w.owner.run_command(&gen, "/thread snack logistics", None, false).await.unwrap() else { panic!() };
    assert_eq!(server, w.sid.0);
    assert_eq!(w.owner.manifest(&w.sid).unwrap().threads[&id].name, "snack logistics");

    // Kick: the member menu's question, without its reason field (the
    // reason came with the command).
    let SlashOutcome::Confirm { confirm } = w.owner.run_command(&gen, "/kick Mo too loud", None, false).await.unwrap() else { panic!("asks first") };
    assert_eq!((confirm.title.as_str(), confirm.reason.is_none()), ("Kick Mo from Night Owls?", true));
    w.owner.run_command(&gen, "/kick Mo too loud", None, true).await.unwrap();
    assert!(!w.owner.manifest(&w.sid).unwrap().members.contains_key(&w.mobile.me()));
    let SlashOutcome::Done { notice } = w.owner.run_command(&gen, "/timeout Night Ada 10m", None, false).await.unwrap() else { panic!() };
    assert_eq!(notice, "Timed out Night Ada for 10 minutes.", "her nickname, with a space");
    assert!(w.owner.manifest(&w.sid).unwrap().members[&w.ada.me()].timeout_until.is_some());
    assert!(w.owner.run_command(&gen, "/timeout Night Ada forever", None, false).await.unwrap_err().to_string().contains("duration is one of"));
    // Not a moderator: not offered, and sent as typed if typed anyway.
    assert!(matches!(w.ada.run_command(&gen, "/ban Linus", None, false).await, Err(_) | Ok(SlashOutcome::Sent { .. })));

    // A bot's /shrug wins: no built-in one, and the use goes as typed.
    w.owner.register_commands(&w.sid, &w.ada.me(), vec![("shrug".into(), "Ada's shrug".into(), String::new())]).await.unwrap();
    until("the bot's /shrug", || w.owner.commands_in(&gen, "shrug").iter().any(|c| !c.builtin)).await;
    let shrugs = w.owner.commands_in(&gen, "shrug");
    assert_eq!((shrugs.len(), shrugs[0].builtin), (1, false));
    assert!(matches!(w.owner.run_command(&gen, "/shrug", None, false).await.unwrap(), SlashOutcome::Sent { .. }));
    until("sent as typed", || w.owner.messages(&gen, 5, None).iter().any(|m| m.body == "/shrug")).await;
}

/// A change that keeps meeting others' gives up after a few tries and
/// says so once, in core's plain words; the reconcile those others'
/// changes set off still gets there.
#[tokio::test]
async fn a_group_change_that_keeps_meeting_others_says_so_plainly() {
    let w = world().await;
    let gen = general(&w);
    let mut seen = w.owner.subscribe();
    let topic = w.net.group(&gen).unwrap().description;
    for i in 0..guild_core::group_retry::ATTEMPTS {
        w.net.interpose(&gen, &w.ada.me(), GroupChange { description: Some(format!("busy {i}")), ..Default::default() });
    }
    let zed = w.net.account("Zed");
    w.owner.invite(&w.sid, &zed.me(), false).await.unwrap();
    let said = within("a notice", async {
        loop {
            match seen.recv().await {
                Ok(guild_core::Change::Notice { text }) => break text,
                Ok(_) => {}
                Err(e) => panic!("{e}"),
            }
        }
    })
    .await;
    assert_eq!(
        said,
        "Couldn't update the Signal group for #general: it was being changed from somewhere else at the same moment. sigcord will try again."
    );
    assert_eq!(w.net.group_conflicts(), guild_core::group_retry::ATTEMPTS);
    until("Zed added, the topic put back", || w.net.group(&gen).is_some_and(|i| i.members.contains(&zed.me()) && i.description == topic)).await;
    until("nothing left to do", || w.owner.pending_plan(&w.sid).is_some_and(|p| p.ops.is_empty())).await;
    assert_eq!(notices(&mut seen), Vec::<String>::new(), "said once");
}

#[tokio::test]
async fn demo_world_builds() {
    let demo = guild_core::demo::start(None, false).await.unwrap();
    let servers = demo.you.servers();
    assert!(servers.iter().any(|s| s.name == "Night Owls"));
    let tree = demo.you.channels(demo.server.as_str());
    let names: Vec<String> = tree.categories.iter().flat_map(|c| c.channels.iter().map(|x| x.name.clone())).collect();
    assert_eq!(names, vec!["general", "memes", "night-shift", "announcements", "mod-chat", "Lounge"]);
    let gen = guild_core::client::group_id(&tree.categories[0].channels[0].group).unwrap();
    let msgs = demo.you.messages(&gen, 50, None);
    assert!(msgs.iter().any(|m| m.reactions.iter().any(|r| r.custom.is_some())), "{msgs:#?}");
    // Regulars sit in the Lounge (two, not us, the same each run).
    {
        use guild_core::calls::CallControl;
        let lounge = tree.categories.iter().flat_map(|c| &c.channels).find(|c| c.name == "Lounge").unwrap();
        let lounge = guild_core::client::group_id(&lounge.group).unwrap();
        let calls = guild_core::calls::DemoCalls::new(demo.you.clone());
        calls.seat_regulars();
        let seated = calls.peek_group(&lounge).await.unwrap();
        assert_eq!(seated.len(), 2);
        assert!(!seated.contains(&demo.you.me()));
        let again = guild_core::calls::DemoCalls::new(demo.you.clone());
        again.seat_regulars();
        assert_eq!(again.peek_group(&lounge).await.unwrap(), seated);
    }
    // Calls, for the apps' screenshots.
    let memes = guild_core::client::group_id(&tree.categories[0].channels[1].group).unwrap();
    let grace = guild_core::ids::dm_group(&demo.bots[1].me()).unwrap();
    for (g, text) in [(memes, "📞 Ada started a group call"), (grace, "📞 Missed voice call")] {
        until(text, || demo.you.messages(&g, 50, None).iter().any(|m| m.call.as_ref().is_some_and(|c| c.text == text))).await;
    }
    // Discovery: the server's own listing and the Moth Club's link.
    until("two listings", || demo.you.discover("").len() == 2).await;
    let found = demo.you.discover("");
    assert!(found.iter().any(|l| l.name == "Night Owls" && l.vanity.as_deref() == Some("nightowls.01")), "{found:#?}");
    let moths = found.iter().find(|l| l.name.is_empty()).unwrap();
    assert_eq!(demo.you.preview_invite(&moths.url).await.unwrap().title, "Moth Club");
    // GIF search answers from the mock.
    assert!(demo.you.gif_search_on());
    let owls = demo.you.search_gifs("owl", 0).await.unwrap();
    assert_eq!(owls.len(), 6);
    assert!(demo.you.gif_bytes(&owls[1].preview_url).await.unwrap().starts_with(b"GIF89a"));
}

// ------------------------------------------------------------- extra paths

#[tokio::test]
async fn new_member_discovers_server_from_control_group_alone() {
    // A member whose client starts *after* being added (so it never saw the
    // manifest messages) finds the control group by its marker and asks.
    let net = MockNetwork::new();
    let owner_b = net.account("Owner");
    let late_b = net.account("Late");
    let owner = client(&owner_b).await;
    let sid = owner.create_server("Late Night", None).await.unwrap();
    owner.invite(&sid, &late_b.me(), true).await.unwrap();
    let control = owner.manifest(&sid).unwrap().control_group.id;
    until("late added to control group", || members_of(&net, &control).contains(&late_b.me())).await;
    late_b.drain(); // the manifest messages are gone, as for a fresh device
    let late = client(&late_b).await;
    let v = owner.manifest(&sid).unwrap().version;
    until("late learns the server", || late.manifest(&sid).map(|m| m.version == v).unwrap_or(false)).await;
    assert!(late.servers().iter().any(|s| s.name == "Late Night"));
}

#[tokio::test]
async fn catch_up_after_missing_versions() {
    let w = world().await;
    // The owner makes several edits; a device that only ever sees the latest
    // snapshot has a version gap and must still accept it.
    let cat = w.owner.create_category(&w.sid, "A").await.unwrap();
    w.owner.create_channel(&w.sid, "a1", Some(cat), ChannelKind::Text, Visibility::Everyone).await.unwrap();
    let role = w.owner.create_role(&w.sid, "R", 1, Permissions::NONE, false).await.unwrap();
    w.owner.set_role(&w.sid, &w.ada.me(), &role, true).await.unwrap();
    let v = w.owner.manifest(&w.sid).unwrap().version;
    // A brand-new device of Mo's that only gets the latest snapshot.
    let fresh = w.net.link_device(&w.mobile_b);
    let c = client(&fresh).await;
    until("fresh device caught up", || c.manifest(&w.sid).map(|m| m.version == v).unwrap_or(false)).await;
}

#[tokio::test]
async fn unread_counts_and_mark_read() {
    let w = world().await;
    let g = general(&w);
    w.owner.send_text(&g, "one", None).await.unwrap();
    w.owner.send_text(&g, "two", None).await.unwrap();
    until("ada has 2 unread", || {
        w.ada.channels(w.sid.as_str()).categories[0].channels.iter().find(|c| c.name == "general").map(|c| c.unread) == Some(2)
    })
    .await;
    assert!(w.ada.servers().iter().any(|s| s.name == "Night Owls" && s.unread == 2));
    w.ada.mark_read(&g);
    assert_eq!(w.ada.channels(w.sid.as_str()).categories[0].channels[0].unread, 0);
}

/// Mark a whole server read (the desktop's Shift+Esc, the phone's rail
/// long-press): each of its channels with something new, as opening each
/// would, our other devices told; never Home's chats, whose senders would
/// all get receipts at once.
#[tokio::test]
async fn a_whole_server_marked_read() {
    let w = world().await;
    let g = general(&w);
    let logs = w.owner.create_channel(&w.sid, "logs", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    let logs = w.owner.manifest(&w.sid).unwrap().channel(&logs).unwrap().group.id;
    until("Ada is in #logs", || w.ada.channels(w.sid.as_str()).categories.iter().flat_map(|k| &k.channels).any(|c| c.group == logs.to_base64() && c.joined)).await;
    let plain = w.owner_b.create_group("Book club", "", &[w.ada.me()]).await.unwrap();
    let phone = w.net.link_device(&w.ada_b);
    let heard = std::sync::Mutex::new(vec![]);
    let t1 = w.owner.send_text(&g, &format!("<@{}> look", w.ada.me().0), None).await.unwrap();
    let t2 = w.owner.send_text(&logs, "build green", None).await.unwrap();
    w.owner.send_text(&plain.id, "chapter 3?", None).await.unwrap();
    let unread = |c: &Client, server: &str| c.channels(server).categories.iter().flat_map(|k| &k.channels).map(|c| c.unread + c.mentions).sum::<u32>();
    until("Ada has all three", || unread(&w.ada, w.sid.as_str()) == 3 && unread(&w.ada, guild_core::HOME) == 1).await;

    // The server menus' Mark As Read, from the same rule: offered here,
    // never for Home.
    assert!(w.ada.channels(w.sid.as_str()).can_mark_read);
    assert!(!w.ada.channels(guild_core::HOME).can_mark_read, "Home's chats are never read at once");
    assert_eq!(w.ada.mark_server_read(guild_core::HOME), 0, "never Home");
    assert_eq!(unread(&w.ada, guild_core::HOME), 1);
    assert_eq!(w.ada.mark_server_read(w.sid.as_str()), 2);
    assert!(!w.ada.channels(w.sid.as_str()).can_mark_read, "nothing left to read");
    assert_eq!(unread(&w.ada, w.sid.as_str()), 0);
    assert!(w.ada.servers().iter().any(|s| s.name == "Night Owls" && s.unread == 0 && s.mentions == 0));
    assert_eq!(unread(&w.ada, guild_core::HOME), 1, "the plain group stays unread");
    until("Ada's phone hears both read", || {
        let mut t = read_syncs(&phone, &heard);
        t.sort();
        t == [t1, t2]
    })
    .await;
    assert_eq!(w.ada.mark_server_read(w.sid.as_str()), 0, "nothing left");

    // A muted channel counts nowhere on the rail, but reading the server
    // still reads it, so the menus offer Mark As Read (the phone's sheet
    // used to go by the rail's count and rest).
    use guild_core::views::NotifySetting;
    w.ada.set_notify(&logs.to_base64(), NotifySetting { muted_until: Some(u64::MAX), ..Default::default() });
    w.owner.send_text(&logs, "build red", None).await.unwrap();
    until("Ada has it", || unread(&w.ada, w.sid.as_str()) == 1).await;
    assert!(w.ada.servers().iter().any(|s| s.name == "Night Owls" && s.unread == 0 && s.mentions == 0), "muted: not on the rail");
    assert!(w.ada.channels(w.sid.as_str()).can_mark_read);
    assert_eq!(w.ada.mark_server_read(w.sid.as_str()), 1);
    assert!(!w.ada.channels(w.sid.as_str()).can_mark_read);
}

/// Home's chats say where Report Spam goes (a 1:1 chat or a plain group,
/// not Note to Self, never a server's channel), and New Message lists Note
/// to Self, then contacts A to Z, from core for every app.
#[tokio::test]
async fn report_spam_and_new_message_people_come_from_core() {
    let w = world().await;
    let plain = w.owner_b.create_group("Book club", "", &[w.ada.me()]).await.unwrap();
    let dm = w.ada.open_dm(&w.owner.me()).unwrap();
    let me = w.ada.open_dm(&w.ada.me()).unwrap();
    w.ada.send_text(&dm, "hi", None).await.unwrap();
    w.ada.send_text(&me, "milk", None).await.unwrap();
    w.owner.send_text(&plain.id, "hi", None).await.unwrap();
    until("Ada has the group", || w.ada.channels(guild_core::HOME).categories[0].channels.iter().any(|c| c.group == plain.id.to_base64())).await;
    let spam = |g: &GroupId| w.ada.channels(guild_core::HOME).categories[0].channels.iter().find(|c| c.group == g.to_base64()).map(|c| c.can_report_spam);
    assert_eq!((spam(&plain.id), spam(&dm), spam(&me)), (Some(true), Some(true), Some(false)));
    assert!(w.ada.channels(w.sid.as_str()).categories.iter().flat_map(|k| &k.channels).all(|c| !c.can_report_spam), "never a server's channel");
    // The rest of a chat's menu: Block and the safety number only with
    // someone else; Delete Chat and the timer for any 1:1 chat, ours too.
    let menu = |g: &GroupId| {
        w.ada.channels(guild_core::HOME).categories[0].channels.iter().find(|c| c.group == g.to_base64()).map(|c| (c.can_block, c.has_safety_number, c.can_delete_chat, c.can_set_timer))
    };
    assert_eq!(menu(&dm), Some((true, true, true, true)));
    assert_eq!(menu(&me), Some((false, false, true, true)), "Note to Self");
    assert_eq!(menu(&plain.id), Some((false, false, false, false)), "a plain group");
    assert!(
        w.ada.channels(w.sid.as_str()).categories.iter().flat_map(|k| &k.channels).all(|c| !(c.can_block || c.has_safety_number || c.can_delete_chat || c.can_set_timer)),
        "never a server's channel"
    );

    let people = w.ada.new_message_people().await;
    let names: Vec<&str> = people.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Note to Self", "Linus", "Mo", "Owner"], "us first, the rest A to Z, without us again");
    assert!(people[0].me && people[0].aci == w.ada.me().0);
    let found = guild_core::new_message::matching(&people, "o");
    assert_eq!(found.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Note to Self", "Mo", "Owner"]);

    // The share picker's chats: Signal's own first (Note to Self too, with
    // its note), then the server's that take a plain message; and its
    // search, New Message's rule on a chat's name or its server's.
    let targets = w.ada.share_targets();
    let home: Vec<&str> = targets.iter().take_while(|t| t.server.is_none()).map(|t| t.group.as_str()).collect();
    for g in [&plain.id, &dm, &me] {
        assert!(home.contains(&g.to_base64().as_str()), "{targets:?}");
    }
    assert!(targets.iter().any(|t| t.group == me.to_base64() && t.note_to_self && t.server_name == "Signal"));
    let gen = general(&w).to_base64();
    let ch = targets.iter().find(|t| t.group == gen).expect("the server's #general");
    assert_eq!((ch.server.as_deref(), ch.server_name.as_str(), ch.kind.as_str()), (Some(w.sid.as_str()), "Night Owls", "text"));
    assert!(targets.iter().all(|t| ["text", "announcement", "dm", "group"].contains(&t.kind.as_str())));
    let found = guild_core::share::matching(&targets, "night");
    assert!(!found.is_empty() && found.iter().all(|t| t.server.as_deref() == Some(w.sid.as_str())), "{found:?}");
    assert_eq!(guild_core::share::matching(&targets, "BOOK").iter().map(|t| t.group.clone()).collect::<Vec<_>>(), [plain.id.to_base64()]);
}

/// General's (unread, mentions) for `c`.
fn general_unread(w: &World, c: &Client) -> (u32, u32) {
    c.channels(w.sid.as_str()).categories[0].channels.iter().find(|c| c.name == "general").map(|c| (c.unread, c.mentions)).unwrap()
}

/// The times in the read syncs a raw device of ours has heard so far
/// (kept in `heard`, since draining takes them).
fn read_syncs(dev: &MockBackend, heard: &std::sync::Mutex<Vec<u64>>) -> Vec<u64> {
    let mut h = heard.lock().unwrap();
    for ev in dev.drain() {
        if let BackendEvent::ReadSync { reads } = ev {
            h.extend(reads.into_iter().map(|(_, t)| t));
        }
    }
    h.clone()
}

/// Acting in a chat reads it, as in Signal and Discord: sending, reacting,
/// voting and editing read what the chat held when we acted, here and (as
/// opening it does) on our other devices, with read receipts asked for.
/// What came in after, even during an upload, stays unread.
#[tokio::test]
async fn sending_reacting_voting_and_editing_read_the_chat() {
    let w = world().await;
    let g = general(&w);
    let phone = w.net.link_device(&w.ada_b);
    let heard = std::sync::Mutex::new(vec![]);
    let reported = |times: &[u64]| w.net.read_log().iter().any(|(who, at, t, receipts)| *who == w.ada.me() && *at == g && t == times && *receipts);

    let t1 = w.owner.send_text(&g, &format!("<@{}> can you look?", w.ada.me().0), None).await.unwrap();
    let t2 = w.owner.send_text(&g, "two", None).await.unwrap();
    until("ada has 2 unread, a mention", || general_unread(&w, &w.ada) == (2, 1)).await;
    assert!(w.ada.inbox(10).await.iter().any(|i| i.message.sent_at == t1 && i.unread));
    let marker = w.ada.unread_marker(&g).unwrap();

    // Send.
    let mine = w.ada.send_text(&g, "on it", None).await.unwrap();
    assert_eq!(general_unread(&w, &w.ada), (0, 0));
    assert!(w.ada.servers().iter().any(|s| s.name == "Night Owls" && s.unread == 0 && s.mentions == 0));
    assert!(w.ada.unread_marker(&g).is_none());
    assert!(w.ada.acted_in(&g) > marker.acted, "the apps put the NEW line and bar away");
    assert!(w.ada.inbox(10).await.iter().all(|i| !i.unread), "the inbox's mention is read");
    until("ada's phone hears both read", || read_syncs(&phone, &heard) == [t1, t2]).await;
    assert!(reported(&[t1, t2]), "{:?}", w.net.read_log());

    // What comes after stays unread.
    let t3 = w.owner.send_text(&g, "three", None).await.unwrap();
    until("the later one is unread", || general_unread(&w, &w.ada) == (1, 0)).await;

    // React.
    w.ada.react(&MessageRef { group: g, author: w.owner.me(), sent_at: t3 }, ReactionEmoji::Unicode("👍".into()), true).await.unwrap();
    assert_eq!(general_unread(&w, &w.ada), (0, 0));
    until("ada's phone hears it", || read_syncs(&phone, &heard).contains(&t3)).await;

    // Vote.
    let poll = w.owner.send_poll(&g, "Pizza?", &["yes".into(), "no".into()], false).await.unwrap();
    let t4 = w.owner.send_text(&g, "vote!", None).await.unwrap();
    until("two more unread", || general_unread(&w, &w.ada) == (2, 0)).await;
    w.ada.vote(&MessageRef { group: g, author: w.owner.me(), sent_at: poll }, &[0]).await.unwrap();
    assert_eq!(general_unread(&w, &w.ada), (0, 0));
    until("ada's phone hears both", || read_syncs(&phone, &heard).ends_with(&[poll, t4])).await;

    // A message that comes in while a file uploads is after our action.
    w.net.set_upload_delay(Duration::from_millis(400));
    let file = std::env::temp_dir().join(format!("sg-acted-{}.txt", uuid_like()));
    std::fs::write(&file, b"notes").unwrap();
    let t5 = w.owner.send_text(&g, "before the file", None).await.unwrap();
    until("one unread", || general_unread(&w, &w.ada) == (1, 0)).await;
    let ada = w.ada.clone();
    let (gg, path) = (g, file.to_string_lossy().to_string());
    let upload = tokio::spawn(async move { ada.send_attachment(&gg, &path, "").await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    let t6 = w.owner.send_text(&g, "during the upload", None).await.unwrap();
    let sent = upload.await.unwrap().unwrap();
    // Stamped when send was pressed, as Signal does, so its row never
    // moves: what came in during the upload shows below it (DESIGN.md,
    // Sending files), and stays unread.
    assert!(sent < t6, "it shows below the file");
    until("ada has the one from during the upload", || w.ada.messages(&g, 3, None).iter().any(|m| m.sent_at == t6)).await;
    assert_eq!(general_unread(&w, &w.ada), (1, 0), "only what came before the upload is read");
    until("ada's phone hears the one before", || read_syncs(&phone, &heard).contains(&t5)).await;
    assert!(!read_syncs(&phone, &heard).contains(&t6));
    let _ = std::fs::remove_file(&file);

    // Edit.
    w.ada.edit_message(&g, mine, "on it!").await.unwrap();
    assert_eq!(general_unread(&w, &w.ada), (0, 0));
    until("ada's phone hears it", || read_syncs(&phone, &heard).contains(&t6)).await;
}

/// A message of ours from another device (Signal's sent transcript, say
/// from the official app) reads the chat here up to it, as Signal's apps
/// do. Nobody is told: that device read it. Signal's "marked unread"
/// stays until Signal drops it; acting here hides it, as opening does.
#[tokio::test]
async fn our_message_from_another_device_reads_the_chat_here() {
    use guild_core::chats::*;
    let w = world().await;
    let g = general(&w);
    let phone = w.net.link_device(&w.ada_b);
    w.owner.send_text(&g, "one", None).await.unwrap();
    w.owner.send_text(&g, "two", None).await.unwrap();
    until("ada has 2 unread", || general_unread(&w, &w.ada) == (2, 0)).await;
    let marker = w.ada.unread_marker(&g).unwrap();

    phone.send(&g, OutgoingMessage { body: "from my phone".into(), ..Default::default() }).await.unwrap();
    until("read here", || general_unread(&w, &w.ada) == (0, 0)).await;
    assert!(w.ada.acted_in(&g) > marker.acted);
    assert!(w.ada.unread_marker(&g).is_none());
    w.owner.send_text(&g, "three", None).await.unwrap();
    until("the later one is unread", || general_unread(&w, &w.ada) == (1, 0)).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!w.net.read_log().iter().any(|(who, _, _, _)| *who == w.ada.me()), "nothing sent for it: {:?}", w.net.read_log());
    assert!(!phone.drain().iter().any(|e| matches!(e, BackendEvent::ReadSync { .. })));

    // A plain chat the phone marked unread in Signal.
    let fam = w.owner_b.create_group("Family", "", &[w.ada.me()]).await.unwrap();
    w.net.set_chat_organisation(&w.ada_b, ChatOrganisation { chats: [(fam.id, ChatMarks { marked_unread: true, ..Default::default() })].into(), ..Default::default() });
    let marked = || w.ada.home(ALL, false, None).chats.iter().any(|c| c.name == "Family" && c.marked_unread);
    until("ada sees the mark", marked).await;
    phone.send(&fam.id, OutgoingMessage { body: "from my phone".into(), ..Default::default() }).await.unwrap();
    until("ada has it", || w.ada.messages(&fam.id, 5, None).len() == 1).await;
    assert!(marked(), "the phone's own storage says when it's gone");
    w.ada.send_text(&fam.id, "and from here", None).await.unwrap();
    assert!(!marked(), "acting here hides it, as opening does");
}

/// A notification's Mark As Read on a phone started for the press, which
/// iOS suspends once the press is done and may end there without a word:
/// when `mark_read_reported` returns, our other devices and the sender have
/// been told and the read is on disk, with no save tick in between.
#[test]
fn a_notifications_read_is_told_and_saved_before_the_press_is_done() {
    let dir = std::env::temp_dir().join(format!("sg-press-read-{}", uuid_like()));
    let net = MockNetwork::new();
    let (you_b, ada_b) = (net.account("You"), net.account("Ada"));
    // No save tick within the test: only what the press saved is left.
    let opts = || ClientOptions { data_dir: Some(dir.clone()), save_interval: Duration::from_secs(3600), ..opts() };
    let rt = || tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let first = rt();
    let g = first.block_on(you_b.create_group("Friends", "", &[ada_b.me()])).unwrap().id;
    let t = first.block_on(async {
        let you = Client::start(Arc::new(you_b.clone()), opts()).await;
        let t = ada_b.send(&g, OutgoingMessage { body: "still up?".into(), ..Default::default() }).await.unwrap();
        until("it's unread", || you.unread_marker(&g).is_some()).await;
        you.mark_read_reported(&g).await;
        let log = net.read_log();
        assert!(log.iter().any(|(who, at, times, receipts)| *who == you.me() && *at == g && times == &[t] && *receipts), "told before it returned: {log:?}");
        // Suspended, then ended: no shutdown, no last save.
        drop(you);
        t
    });
    first.shutdown_timeout(Duration::from_secs(5));

    let second = rt();
    second.block_on(async {
        let you = Client::start(Arc::new(you_b.clone()), opts()).await;
        assert!(you.messages(&g, 10, None).iter().any(|m| m.sent_at == t), "the message was saved with it");
        assert!(you.unread_marker(&g).is_none(), "still read at the next start");
        you.shutdown();
    });
    let _ = std::fs::remove_dir_all(&dir);
}

/// Mark Unread (DESIGN.md, Navigation: Mark Unread): from a message, it
/// and what follows are unread again, mentions too, with the NEW line
/// there; the open chat's reading leaves it until the chat is opened
/// again; and nothing goes to Signal for it. Opened again, only what
/// Signal hadn't heard read is reported. A chat's menu marks it Signal's
/// way. A read on another device after the mark wins.
#[tokio::test]
async fn mark_unread_holds_while_open_and_tells_signal_nothing() {
    let w = world().await;
    let g = general(&w);
    let phone = w.net.link_device(&w.ada_b);
    let heard = std::sync::Mutex::new(vec![]);
    let ada_reads = || w.net.read_log().into_iter().filter(|(who, at, _, _)| *who == w.ada.me() && *at == g).map(|(_, _, t, _)| t).collect::<Vec<_>>();

    let t1 = w.owner.send_text(&g, &format!("<@{}> have a look", w.ada.me().0), None).await.unwrap();
    let t2 = w.owner.send_text(&g, "two", None).await.unwrap();
    let t3 = w.owner.send_text(&g, "three", None).await.unwrap();
    until("ada has 3 unread, a mention", || general_unread(&w, &w.ada) == (3, 1)).await;
    // Opened and read, as the apps do.
    assert_eq!(w.ada.open_chat(&g).map(|m| m.sent_at), Some(t1));
    w.ada.read_open(&g, false);
    assert_eq!(general_unread(&w, &w.ada), (0, 0));
    until("ada's phone hears it read", || read_syncs(&phone, &heard) == [t1, t2, t3]).await;
    let reads = ada_reads();

    // Mark Unread on the mention: everything from it counts again.
    let first = MessageRef { group: g, author: w.owner.me(), sent_at: t1 };
    w.ada.mark_unread(&first).unwrap();
    assert_eq!(general_unread(&w, &w.ada), (3, 1));
    let chan = |c: &Client| c.channels(w.sid.as_str()).categories[0].channels.iter().find(|c| c.name == "general").cloned().unwrap();
    assert_eq!(chan(&w.ada).badge.map(|b| (b.kind, b.text)), Some(("mention".into(), "1".into())));
    let night_owls = w.ada.servers().into_iter().find(|s| s.name == "Night Owls").unwrap();
    assert!(night_owls.unread >= 3 && night_owls.mentions == 1, "{night_owls:?}");
    let m = w.ada.unread_marker(&g).expect("the NEW line");
    assert_eq!((m.sent_at, m.count, m.more), (t1, 3, false), "\"3 new messages since …\" from the one marked");
    assert!(w.ada.inbox(10).await.iter().any(|i| i.message.sent_at == t1 && i.unread), "the inbox's mention is unread again");
    // Ours can't be marked: they never count as unread.
    let mine = w.ada.send_text(&g, "looking", None).await.unwrap();
    assert!(w.ada.mark_unread(&MessageRef { group: g, author: w.ada.me(), sent_at: mine }).is_err());
    // Sending read it, as acting does; mark it again.
    assert_eq!(general_unread(&w, &w.ada), (0, 0));
    w.ada.mark_unread(&first).unwrap();
    assert_eq!(general_unread(&w, &w.ada), (3, 1));
    let reads = { let now = ada_reads(); assert_eq!(now.len(), reads.len(), "sending reported nothing new: {now:?}"); now };

    // It stays unread while it's open, whatever comes in.
    for _ in 0..3 {
        w.ada.read_open(&g, false);
    }
    let t4 = w.owner.send_text(&g, "four", None).await.unwrap();
    until("the new one is unread too", || general_unread(&w, &w.ada) == (4, 1)).await;
    w.ada.read_open(&g, false);
    assert_eq!(general_unread(&w, &w.ada), (4, 1));
    assert!(w.ada.holds_unread(&g));

    // Nothing went to Signal for it: no read sync, no receipt.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(ada_reads(), reads);
    assert_eq!(read_syncs(&phone, &heard), [t1, t2, t3]);

    // Left and come back: the NEW line where it was marked, then read,
    // telling Signal only of what it hadn't heard read.
    assert_eq!(w.ada.open_chat(&g).map(|m| m.sent_at), Some(t1));
    w.ada.read_open(&g, false);
    assert_eq!(general_unread(&w, &w.ada), (0, 0));
    until("ada's phone hears the new one", || read_syncs(&phone, &heard) == [t1, t2, t3, t4]).await;
    assert_eq!(ada_reads().last().cloned(), Some(vec![t4]));

    // The chat's menu: Signal's mark, no read position moved.
    assert!(chan(&w.ada).can_mark_unread && !chan(&w.ada).can_mark_read);
    w.ada.mark_chat_unread(&g).unwrap();
    let c = chan(&w.ada);
    assert!(c.marked_unread && c.can_mark_read && !c.can_mark_unread && c.unread == 0);
    assert!(w.ada.unread_marker(&g).is_none(), "nothing new, no NEW line");
    w.ada.read_open(&g, false);
    assert!(chan(&w.ada).marked_unread, "held while it's open");
    w.ada.open_chat(&g);
    w.ada.read_open(&g, false);
    assert!(!chan(&w.ada).marked_unread, "opened again: read");

    // A read on another device after the mark wins.
    w.ada.mark_unread(&first).unwrap();
    let t5 = w.owner.send_text(&g, "five", None).await.unwrap();
    until("five is here", || general_unread(&w, &w.ada) == (5, 1)).await;
    let before = ada_reads();
    phone.mark_read(&g, &[MessageRef { group: g, author: w.owner.me(), sent_at: t5 }], true).await.unwrap();
    until("read here too", || general_unread(&w, &w.ada) == (0, 0)).await;
    assert!(!w.ada.holds_unread(&g));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(ada_reads(), [before, vec![vec![t5]]].concat(), "only the phone's own read: nothing from here");
}

/// A tap on a chat's notification (docs/design/notifications.md, What a tap
/// opens): its newest message from someone else may be in a thread, which
/// the chat doesn't show, so the tap goes on to that.
#[tokio::test]
async fn a_notification_leads_to_the_thread_its_message_is_in() {
    let w = world().await;
    let g = general(&w);
    let at = w.owner.send_text(&g, "picnic?", None).await.unwrap();
    let root = MessageRef { group: g, author: w.owner.me(), sent_at: at };
    until("ada has it", || w.ada.messages(&g, 10, None).iter().any(|m| m.sent_at == at)).await;
    assert_eq!(w.ada.notified_thread(&g, None), None, "in the chat itself");
    let id = w.owner.create_thread(&root, "Picnic").await.unwrap();
    until("ada sees the thread", || !w.ada.threads(&g).is_empty()).await;
    let t = w.owner.send_in_thread(&w.sid, &id, "Saturday?", None).await.unwrap();
    until("the reply leads to its thread", || w.ada.notified_thread(&g, None).is_some_and(|n| n.thread == id && n.sent_at == t)).await;
    // Ours isn't what notified; someone's next one in the chat is.
    let yes = w.ada.send_in_thread(&w.sid, &id, "yes", None).await.unwrap();
    assert_eq!(w.ada.notified_thread(&g, None).map(|n| n.sent_at), Some(t));
    // Unless what notified is a reaction to it.
    assert_eq!(w.ada.notified_thread(&g, Some(yes)).map(|n| (n.thread, n.author, n.sent_at)), Some((id.clone(), w.ada.me().0, yes)));
    let cake = w.ada.send_text(&g, "cake?", None).await.unwrap();
    assert_eq!((w.ada.notified_thread(&g, Some(cake)), w.ada.notified_thread(&g, Some(1))), (None, None));
    w.owner.send_text(&g, "bring cake", None).await.unwrap();
    until("back in the chat", || w.ada.notified_thread(&g, None).is_none()).await;
}

/// "Mark as read only at the newest message" (DESIGN.md, Navigation: When a
/// chat is read): opened above its newest message, a chat stays unread,
/// and nobody hears otherwise: no receipt, no read sync, its notification
/// left up. Reaching the newest reads all of it. Mark As Read, a
/// notification's, and replying need no scrolling.
#[tokio::test]
async fn an_open_chat_waits_for_its_newest_message_to_be_read() {
    let w = world().await;
    let g = general(&w);
    let mut notes = w.ada.notifications();
    let mut read_notes = move || {
        let mut n = vec![];
        while let Ok(x) = notes.try_recv() {
            n.extend(x.read.map(|left| (x.group.clone(), left)));
        }
        n
    };
    let ada_reads = || w.net.read_log().into_iter().filter(|(who, at, _, _)| *who == w.ada.me() && *at == g).map(|(_, _, t, _)| t).collect::<Vec<_>>();
    w.ada.set_read_at_newest(true);

    let t1 = w.owner.send_text(&g, "one", None).await.unwrap();
    let t2 = w.owner.send_text(&g, "two", None).await.unwrap();
    until("ada has 2 unread", || general_unread(&w, &w.ada).0 == 2).await;
    let before = ada_reads();
    read_notes();
    assert_eq!(w.ada.open_chat(&g).map(|m| m.sent_at), Some(t1));
    assert_eq!(w.ada.read_open(&g, false), OpenRead::Waits);
    let t3 = w.owner.send_text(&g, "three", None).await.unwrap();
    until("the third too", || general_unread(&w, &w.ada).0 == 3).await;
    assert_eq!(w.ada.read_open(&g, false), OpenRead::Waits);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(ada_reads(), before, "nothing told");
    assert!(read_notes().is_empty(), "its notification stays");

    assert_eq!(w.ada.read_open(&g, true), OpenRead::Read);
    assert_eq!(general_unread(&w, &w.ada).0, 0);
    until("told, all at once", || ada_reads().last() == Some(&vec![t1, t2, t3])).await;
    assert_eq!(read_notes(), [(g.to_base64(), 0)], "its notification goes");

    // Without the bottom: Mark As Read, a notification's, and sending.
    for how in 0..3 {
        let t = w.owner.send_text(&g, "again", None).await.unwrap();
        until("one unread", || general_unread(&w, &w.ada).0 == 1).await;
        assert_eq!(w.ada.read_open(&g, false), OpenRead::Waits);
        match how {
            0 => w.ada.mark_read(&g),
            1 => w.ada.mark_read_reported(&g).await,
            _ => drop(w.ada.send_text(&g, "a reply", None).await.unwrap()),
        }
        assert_eq!(general_unread(&w, &w.ada).0, 0);
        until("told", || ada_reads().last() == Some(&vec![t])).await;
    }
}

/// Mark Unread lasts across a restart, as the read position does; and a
/// chat Signal marked unread that we read here stays read here (we never
/// clear Signal's mark) until Signal drops it.
#[tokio::test]
async fn mark_unread_lasts_across_a_restart() {
    use guild_core::chats::*;
    let dir = std::env::temp_dir().join(format!("sg-test-{}", uuid_like()));
    let net = MockNetwork::new();
    let a_b = net.account("A");
    let b_b = net.account("B");
    let b = client(&b_b).await;
    let talk = a_b.create_group("Talk", "", &[b.me()]).await.unwrap();
    let quiet = a_b.create_group("Quiet", "", &[b.me()]).await.unwrap();
    let flagged = a_b.create_group("Flagged", "", &[b.me()]).await.unwrap();
    let start = |be: MockBackend| Client::start(Arc::new(be), ClientOptions { data_dir: Some(dir.clone()), ..opts() });
    let home = |a: &Client, name: &str| a.channels(guild_core::HOME).categories[0].channels.iter().find(|c| c.name == name).cloned().unwrap();
    let t1;
    {
        let a = start(a_b.clone()).await;
        until("A has the groups", || a.channels(guild_core::HOME).categories[0].channels.len() == 3).await;
        t1 = b.send_text(&talk.id, "one", None).await.unwrap();
        b.send_text(&talk.id, "two", None).await.unwrap();
        until("A has both", || home(&a, "Talk").unread == 2).await;
        a.open_chat(&talk.id);
        a.read_open(&talk.id, false);
        a.mark_unread(&MessageRef { group: talk.id, author: b.me(), sent_at: t1 }).unwrap();
        a.mark_chat_unread(&quiet.id).unwrap();
        // Signal's own mark, read here.
        net.set_chat_organisation(&a_b, ChatOrganisation { chats: [(flagged.id, ChatMarks { marked_unread: true, ..Default::default() })].into(), ..Default::default() });
        a.refresh_chat_organisation().await.unwrap();
        assert!(home(&a, "Flagged").marked_unread);
        a.open_chat(&flagged.id);
        a.read_open(&flagged.id, false);
        assert!(!home(&a, "Flagged").marked_unread);
        assert_eq!((home(&a, "Talk").unread, home(&a, "Quiet").marked_unread), (2, true));
        a.save_now();
        a.shutdown();
    }
    let a = start(net.link_device(&a_b)).await;
    assert_eq!(home(&a, "Talk").unread, 2, "the read position lasts");
    assert_eq!(a.unread_marker(&talk.id).map(|m| m.sent_at), Some(t1));
    assert!(home(&a, "Quiet").marked_unread, "the chat's mark lasts");
    assert!(!a.holds_unread(&talk.id), "a restart is a new visit");
    a.read_open(&quiet.id, false);
    assert!(!home(&a, "Quiet").marked_unread);
    a.refresh_chat_organisation().await.unwrap();
    assert!(!home(&a, "Flagged").marked_unread, "read here, while Signal still marks it");
    let _ = std::fs::remove_dir_all(dir);
}

/// A device with no network: every call to Signal fails.
struct Offline(Aci);

#[async_trait::async_trait]
impl Backend for Offline {
    fn me(&self) -> Aci {
        self.0.clone()
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }
    async fn next_event(&self) -> Option<BackendEvent> {
        std::future::pending().await
    }
    async fn groups(&self) -> BResult<Vec<GroupInfo>> {
        Err(BackendError::Other("offline".into()))
    }
    async fn contacts(&self) -> BResult<Vec<Contact>> {
        Err(BackendError::Other("offline".into()))
    }
    async fn send(&self, _: &GroupId, _: OutgoingMessage) -> BResult<u64> {
        Err(BackendError::Other("offline".into()))
    }
    async fn react(&self, _: &GroupId, _: &MessageRef, _: &str, _: bool) -> BResult<u64> {
        Err(BackendError::Other("offline".into()))
    }
    async fn delete(&self, _: &GroupId, _: u64) -> BResult<()> {
        Err(BackendError::Other("offline".into()))
    }
    async fn create_group(&self, _: &str, _: &str, _: &[Aci]) -> BResult<GroupRef> {
        Err(BackendError::Other("offline".into()))
    }
    async fn update_group(&self, _: &GroupId, _: GroupChange) -> BResult<()> {
        Err(BackendError::Other("offline".into()))
    }
    async fn leave_group(&self, _: &GroupId) -> BResult<()> {
        Err(BackendError::Other("offline".into()))
    }
    async fn upload_sticker_pack(&self, _: StickerUpload) -> BResult<PackRef> {
        Err(BackendError::Other("offline".into()))
    }
    async fn sticker_image(&self, _: &PackRef, _: u32) -> BResult<Vec<u8>> {
        Err(BackendError::Other("offline".into()))
    }
    async fn attachment(&self, _: &str) -> BResult<Vec<u8>> {
        Err(BackendError::Other("offline".into()))
    }
}

/// Our own line on the demo's network says it's a demo; any other
/// backend's keeps saying it's Signal.
#[tokio::test(flavor = "multi_thread")]
async fn only_the_demo_says_nothing_is_sent() {
    let demo = guild_core::demo::start(None, false).await.unwrap();
    let v = demo.you.my_presence_view();
    assert_eq!((v.line.as_str(), v.line_kind.as_str()), ("Demo: nothing sent", "demo"));
    let real = Client::start(Arc::new(Offline(Aci::new("someone"))), ClientOptions::default()).await;
    let v = real.my_presence_view();
    assert_eq!((v.line.as_str(), v.line_kind.as_str()), ("Connected to Signal", "connected"));
}

/// Everything already seen stays readable with no network after a restart:
/// history beyond the in-memory window, reactions, custom emoji images and
/// attachments.
#[tokio::test]
async fn offline_after_restart_shows_everything_seen() {
    let dir = std::env::temp_dir().join(format!("sg-offline-{}", uuid_like()));
    let w = world().await;
    with_emoji(&w).await;
    let g = general(&w);
    // A tiny window, so most history is only on disk.
    let opts = ClientOptions {
        data_dir: Some(dir.clone()),
        limits: guild_core::engine::Limits { window: 5, budget: 10 },
        save_interval: std::time::Duration::from_millis(50),
        ..opts()
    };
    let ada2 = Client::start(Arc::new(w.net.link_device(&w.ada_b)), opts.clone()).await;
    let v = w.owner.manifest(&w.sid).unwrap().version;
    until("ada2 synced", || ada2.manifest(&w.sid).map(|m| m.version == v).unwrap_or(false)).await;
    for i in 0..30 {
        w.owner.send_text(&g, &format!("history {i}"), None).await.unwrap();
    }
    let file = dir.with_extension("txt");
    std::fs::write(&file, b"the attachment's bytes").unwrap();
    w.owner.send_attachment(&g, file.to_str().unwrap(), "a file").await.unwrap();
    let t = w.owner.send_text(&g, "party :party_parrot:", None).await.unwrap();
    let target = MessageRef { group: g, author: w.owner.me(), sent_at: t };
    w.mobile.react(&target, ReactionEmoji::Custom("gold_star".into()), true).await.unwrap();
    until("ada2 has it all", || {
        ada2.messages(&g, 3, None).last().map(|m| m.reactions.iter().any(|r| r.label == ":gold_star:")).unwrap_or(false)
    })
    .await;
    // Look at the attachment and the custom emoji once, as the UI would.
    let att = ada2.messages(&g, 3, None).iter().find_map(|m| m.attachments.first().cloned()).expect("attachment");
    assert_eq!(ada2.attachment(&att.id).await.unwrap(), b"the attachment's bytes");
    let parrot = ada2.messages(&g, 1, None)[0].segments.iter().find_map(|s| match s {
        guild_core::emoji::Segment::Custom { pack_id, pack_key, sticker_id, .. } => {
            Some((PackRef { pack_id: pack_id.clone(), pack_key: pack_key.clone() }, *sticker_id))
        }
        _ => None,
    });
    let (pack, sid) = parrot.expect("custom emoji segment");
    let img = ada2.sticker_image(&pack, sid).await.unwrap();
    ada2.save_now();
    ada2.shutdown();

    // Restart with no network at all.
    let off = Client::start(Arc::new(Offline(ada2.me())), opts).await;
    assert!(off.manifest(&w.sid).is_some(), "server and channels");
    let mut all = vec![];
    let mut before = None;
    loop {
        let page = off.messages(&g, 7, before);
        if page.is_empty() {
            break;
        }
        before = Some(page[0].sent_at);
        all.splice(0..0, page);
    }
    let bodies: Vec<&str> = all.iter().map(|m| m.body.as_str()).collect();
    for i in 0..30 {
        assert!(bodies.contains(&format!("history {i}").as_str()), "history {i} missing offline");
    }
    let last = all.last().unwrap();
    assert!(last.reactions.iter().any(|r| r.label == ":gold_star:"), "reactions offline");
    assert_eq!(off.attachment(&att.id).await.unwrap(), b"the attachment's bytes", "attachment offline");
    assert_eq!(off.sticker_image(&pack, sid).await.unwrap(), img, "custom emoji offline");
    off.shutdown();
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_file(file);
}

#[tokio::test]
async fn reactions_survive_restart() {
    let dir = std::env::temp_dir().join(format!("sg-react-{}", uuid_like()));
    let w = world().await;
    with_emoji(&w).await;
    let g = general(&w);
    let ada2 = Client::start(Arc::new(w.net.link_device(&w.ada_b)), ClientOptions { data_dir: Some(dir.clone()), ..opts() }).await;
    let v = w.owner.manifest(&w.sid).unwrap().version;
    until("ada2 synced", || ada2.manifest(&w.sid).map(|m| m.version == v).unwrap_or(false)).await;
    // Sent after linking: new devices get no history.
    let t = w.owner.send_text(&g, "persist", None).await.unwrap();
    let target = MessageRef { group: g, author: w.owner.me(), sent_at: t };
    until("ada2 has message", || !ada2.messages(&g, 5, None).is_empty()).await;
    w.mobile.react(&target, ReactionEmoji::Custom("party_parrot".into()), true).await.unwrap();
    until("ada2 sees custom reaction", || ada2.messages(&g, 5, None)[0].reactions.iter().any(|r| r.custom.is_some())).await;
    ada2.save_now();
    ada2.shutdown();
    let back = Client::start(Arc::new(w.net.link_device(&w.ada_b)), ClientOptions { data_dir: Some(dir.clone()), ..opts() }).await;
    assert!(back.messages(&g, 5, None)[0].reactions.iter().any(|r| r.label == ":party_parrot:"));
    let _ = std::fs::remove_dir_all(dir);
}

/// Disappearing messages across devices: a group's timer reaches what we
/// send; reading on one device starts the countdown and clears unread on
/// the other; when it runs out, both forget the message.
#[tokio::test]
async fn disappearing_messages_and_read_sync_across_devices() {
    let net = MockNetwork::new();
    let a_b = net.account("A");
    let b_b = net.account("B");
    let a = client(&a_b).await;
    let a2_b = net.link_device(&a_b);
    let a2 = client(&a2_b).await;
    let b = client(&b_b).await;
    let g = b_b.create_group("Ephemeral", "", &[a.me()]).await.unwrap();
    net.set_disappearing_timer(&g.id, Some(1));
    let timer_of = |c: &Client| c.channels(guild_core::HOME).categories[0].channels.iter().find(|ch| ch.name == "Ephemeral").and_then(|ch| ch.disappearing);
    until("everyone sees the timer", || timer_of(&a) == Some(1) && timer_of(&a2) == Some(1) && timer_of(&b) == Some(1)).await;

    let t = b.send_text(&g.id, "this will self-destruct", None).await.unwrap();
    until("both of A's devices get it", || a.messages(&g.id, 10, None).len() == 1 && a2.messages(&g.id, 10, None).len() == 1).await;
    let msg = &a.messages(&g.id, 10, None)[0];
    assert_eq!(msg.expires_in, Some(1), "the sender's client stamped the group's timer");
    assert_eq!(msg.expires_at, None, "not seen yet: not counting down");
    let unread = |c: &Client| c.channels(guild_core::HOME).categories[0].channels.iter().find(|ch| ch.name == "Ephemeral").map(|ch| ch.unread);
    assert_eq!(unread(&a2), Some(1));

    // B's own copy counts down from sending.
    assert!(b.messages(&g.id, 10, None)[0].expires_at.is_some());

    // Read on A's first device: the second hears about it.
    a.mark_read(&g.id);
    until("A's other device marks it read", || unread(&a2) == Some(0)).await;
    assert!(a2.messages(&g.id, 10, None)[0].expires_at.is_some(), "and starts its countdown");

    // A second later it's gone everywhere.
    until("gone on A", || a.messages(&g.id, 10, None).is_empty()).await;
    until("gone on A's other device", || a2.messages(&g.id, 10, None).is_empty()).await;
    until("gone on B", || b.messages(&g.id, 10, None).is_empty()).await;
    let _ = t;
}

/// A disappearing message that ran out here stays gone whatever brings a
/// copy back, before a restart and after: Ada's Retry under the same
/// timestamp (as the outbox retries, so whoever got it the first time drops
/// it), and a member's shared history (engine/erased.rs).
#[tokio::test]
async fn an_expired_message_stays_gone_when_it_comes_again() {
    use guild_core::history::{ChannelHistory, HistoryItem};
    let dir = std::env::temp_dir().join(format!("sg-erased-{}", uuid_like()));
    let w = world().await;
    let ch = w.owner.create_channel(&w.sid, "fleeting", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    let g = w.owner.manifest(&w.sid).unwrap().channel(&ch).unwrap().group.id;
    w.net.set_disappearing_timer(&g, Some(1));
    until("Ada sees the timer", || w.ada.group_info(&g).is_some_and(|i| i.disappearing_timer == Some(1))).await;
    // Mo's computer, which keeps its data across restarts.
    let start = || Client::start(Arc::new(w.net.link_device(&w.mobile_b)), ClientOptions { data_dir: Some(dir.clone()), ..opts() });
    let mo = start().await;
    until("Mo's computer has the channel", || mo.group_info(&g).is_some_and(|i| i.disappearing_timer == Some(1))).await;

    let text = "for your eyes only";
    let t = w.ada.send_text(&g, text, None).await.unwrap();
    let has = |c: &Client, at: u64| c.messages(&g, 10, None).iter().any(|m| m.sent_at == at);
    until("Mo's computer gets it, not counting down", || {
        mo.messages(&g, 10, None).iter().any(|m| m.sent_at == t && m.expires_in == Some(1) && m.expires_at.is_none())
    })
    .await;
    mo.mark_read(&g);
    until("read, it runs out", || !has(&mo, t)).await;

    let unread = |c: &Client| c.channels(w.sid.as_str()).categories.iter().flat_map(|k| k.channels.clone()).find(|v| v.id == ch.0).map(|v| v.unread);
    // Ada's Retry: the same message under the same timestamp. Her next
    // message, after it, says when Mo's computer has taken both.
    let retry = || w.ada_b.send(&g, OutgoingMessage { body: text.into(), sent_at: Some(t), expire_timer: Some(1), ..Default::default() });
    retry().await.unwrap();
    let after = w.ada.send_text(&g, "still there?", None).await.unwrap();
    until("Mo's computer gets the next one", || has(&mo, after)).await;
    assert!(!has(&mo, t), "Ada's Retry doesn't bring it back");
    assert_eq!(unread(&mo), Some(1), "nor makes it unread");

    mo.save_now();
    mo.shutdown();
    let mo = start().await;
    assert!(has(&mo, after) && !has(&mo, t));
    retry().await.unwrap();
    let again = w.ada.send_text(&g, "hello?", None).await.unwrap();
    until("after a restart, Mo's computer gets the next one", || has(&mo, again)).await;
    assert!(!has(&mo, t), "nor after a restart");
    assert_eq!(unread(&mo), Some(2));

    // A member's app changed to share disappearing messages (ours never
    // do): told that there's history, Mo's computer asks, and the owner's
    // other device answers with a copy, beside an older message that's
    // taken.
    w.mobile.shutdown();
    let spy = w.net.link_device(&w.owner_b);
    let control_g = w.owner.manifest(&w.sid).unwrap().control_group.id;
    w.owner.announce_history(&w.sid, vec![g]).await.unwrap();
    let re = std::cell::RefCell::new(control::Reassembler::default());
    let asked = std::cell::RefCell::new(None);
    until("the owner's device sees the ask", || {
        for ev in spy.drain() {
            if let BackendEvent::Message { author, body, .. } = ev {
                if let Ok(Some(ControlEvent::HistoryRequest { groups, id, key, before })) = re.borrow_mut().push(&author, &body, 0) {
                    if author == mo.me() && groups == [g] && before == u64::MAX {
                        *asked.borrow_mut() = Some((id, key));
                    }
                }
            }
        }
        asked.borrow().is_some()
    })
    .await;
    let (id, key) = asked.into_inner().unwrap();
    let items = vec![ChannelHistory {
        group: g,
        items: vec![
            HistoryItem { author: w.owner.me(), sent_at: 1, body: "from long ago".into(), ..Default::default() },
            HistoryItem { author: w.ada.me(), sent_at: t, body: text.into(), ..Default::default() },
        ],
    }];
    let (theirs, data) = guild_core::history::seal(&key, &id, &items).unwrap();
    let file = std::env::temp_dir().join(format!("sg-erased-answer-{}.bin", uuid_like()));
    std::fs::write(&file, &data).unwrap();
    let head = ControlEvent::HistoryRef { groups: vec![g], id, key: theirs, count: 2, sha256: control::sha256_hex(&data), all: vec![] };
    let body = control::encode_one(&head).unwrap();
    spy.send(&control_g, OutgoingMessage { body, attachments: vec![file.to_string_lossy().into_owned()], ..Default::default() }).await.unwrap();
    until("Mo's computer takes the rest of the share", || mo.messages(&g, 10, None).iter().any(|m| m.body == "from long ago" && m.imported)).await;
    assert!(!has(&mo, t), "a shared copy doesn't bring it back");

    mo.shutdown();
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What other people get doesn't depend on which call made it
/// (client/prepare_text.rs): an edit and a file's caption go out with their
/// :shortcodes: expanded, as a text does, and a file sent in reply quotes
/// what it answers. Linus, on official Signal, shows what went on the wire.
#[tokio::test]
async fn edits_captions_and_file_replies_go_out_as_texts_do() {
    let w = world().await;
    let g = general(&w);
    let file = std::env::temp_dir().join(format!("sg-caption-{}.txt", uuid_like()));
    std::fs::write(&file, b"minutes of the meeting").unwrap();
    let path = file.to_str().unwrap();

    let t = w.ada.send_text(&g, "on it", None).await.unwrap();
    w.ada.edit_message(&g, t, "done :white_check_mark:").await.unwrap();
    let c = w.ada.send_attachment(&g, path, ":fire: tonight").await.unwrap();
    let asked = MessageRef { group: g, author: w.ada.me(), sent_at: t };
    let r = w.mobile.start_attachment_reply(&g, path, "here :white_check_mark:", Some(&asked)).await.unwrap();
    w.mobile.send_outcome(&g, r).await.unwrap();

    let wire = std::sync::Mutex::new(vec![]);
    let got = |f: &dyn Fn(&BackendEvent) -> bool| wire.lock().unwrap().iter().any(f);
    let edit = |e: &BackendEvent| matches!(e, BackendEvent::Message { edit_of: Some(at), body, .. } if *at == t && body == "done ✅");
    let caption = |e: &BackendEvent| matches!(e, BackendEvent::Message { sent_at, body, attachments, .. } if *sent_at == c && body == "🔥 tonight" && attachments.len() == 1);
    let reply = |e: &BackendEvent| {
        matches!(e, BackendEvent::Message { sent_at, body, attachments, quote: Some(q), .. }
            if *sent_at == r && body == "here ✅" && attachments.len() == 1 && q.sent_at == t && q.author == w.ada.me())
    };
    until("Linus gets the edit, the caption and the reply as made", || {
        wire.lock().unwrap().extend(w.linus.drain());
        got(&edit) && got(&caption) && got(&reply)
    })
    .await;

    // And our apps show them so.
    until("the owner sees them", || {
        let ms = w.owner.messages(&g, 10, None);
        let at = |s| ms.iter().find(|m| m.sent_at == s).cloned();
        at(t).is_some_and(|m| m.edited && m.body == "done ✅")
            && at(c).is_some_and(|m| m.body == "🔥 tonight")
            && at(r).is_some_and(|m| m.quote.as_ref().is_some_and(|q| q.sent_at == t) && m.attachments.len() == 1)
    })
    .await;
    let _ = std::fs::remove_file(&file);
}

/// The @ list comes from core, the same in every app
/// (guild_core::mention): a private channel offers only who can read it,
/// a piece of a name finds them, group mentions come after people, and a
/// plain group offers its members.
#[tokio::test]
async fn mention_list_offers_only_who_can_read_the_channel() {
    let w = world().await;
    let gen = general(&w);
    let mods = w.owner.create_role(&w.sid, "Moderator", 0x2ECC71, Permissions(Permissions::KICK_MEMBERS.0), true).await.unwrap();
    let ch = w.owner.create_channel(&w.sid, "mod-chat", None, ChannelKind::Text, Visibility::Roles([mods.clone()].into())).await.unwrap();
    let private = w.owner.manifest(&w.sid).unwrap().channel(&ch).unwrap().group.id;
    w.owner.set_role(&w.sid, &w.ada.me(), &mods, true).await.unwrap();
    until("Ada in mod-chat, as the owner knows it", || w.owner.group_info(&private).is_some_and(|i| i.members.contains(&w.ada.me()))).await;

    let people = |g: &GroupId, q: &str| w.owner.mention_candidates(g, q, 12).into_iter().filter(|c| !c.is_group()).map(|c| c.name).collect::<Vec<_>>();
    assert_eq!(people(&gen, ""), ["Ada", "Linus", "Mo"], "everyone but us, by name");
    assert_eq!(people(&private, ""), ["Ada"], "Mo and Linus can't read mod-chat");
    assert_eq!(people(&private, "mo"), Vec::<String>::new());
    assert_eq!(people(&gen, "nus"), ["Linus"], "inside a name");

    let all = w.owner.mention_candidates(&gen, "", 12);
    let ada = all.iter().find(|c| c.name == "Ada").unwrap();
    assert_eq!((ada.aci.as_str(), ada.detail.as_str(), ada.color), (w.ada.me().0.as_str(), "Moderator", Some(0x2ECC71)));
    let groups: Vec<_> = all.iter().filter(|c| c.is_group()).map(|c| (c.name.as_str(), c.detail.as_str())).collect();
    assert_eq!(groups, [("everyone", "Notify everyone in this channel"), ("here", "Notify everyone here"), ("Moderator", "Notify this role")]);
    assert!(all.iter().position(|c| c.is_group()) == Some(3), "after the people");

    let pair = w.owner_b.create_group("Pair", "", &[w.ada.me()]).await.unwrap();
    until("the owner knows the group", || w.owner.group_info(&pair.id).is_some()).await;
    let home = w.owner.mention_candidates(&pair.id, "", 12);
    assert_eq!(home.iter().map(|c| (c.name.as_str(), c.is_group())).collect::<Vec<_>>(), [("Ada", false)], "a plain group: its members, no roles");

    // A 1:1 chat offers the person it's with, before a word's been said
    // (as Discord's DMs do); Note to Self offers no one.
    let dm = dm_group(&w.ada.me()).unwrap();
    assert!(w.owner.group_info(&dm).is_none(), "a chat not started yet");
    let names = |g: &GroupId| w.owner.mention_candidates(g, "", 12).into_iter().map(|c| (c.name, c.aci)).collect::<Vec<_>>();
    assert_eq!(names(&dm), [("Ada".to_string(), w.ada.me().0)]);
    assert!(names(&dm_group(&w.owner.me()).unwrap()).is_empty(), "Note to Self");
}

/// What each of us may do to one message comes from core
/// (`MessageView::actions`), and core holds to it: its author edits and
/// deletes it, a moderator (a Signal admin of the channel's group) deletes
/// it, anyone else may report it; a timeout takes reacting, pinning and
/// threads away; an edit can't strip a message's file. Grouping comes from
/// core too, one rule for a channel and a thread. See DESIGN.md, The
/// message view.
#[tokio::test]
async fn message_actions_differ_by_who_looks() {
    use guild_core::views::MessageActions;
    let w = world().await;
    let g = general(&w);
    let at = w.ada.send_text(&g, "hello owls", None).await.unwrap();
    let ada_ref = MessageRef { group: g, author: w.ada.me(), sent_at: at };
    let row = |c: &Client, r: &MessageRef| c.messages(&g, 30, None).into_iter().find(|m| m.sent_at == r.sent_at && m.author == r.author.0);
    until("everyone has it", || row(&w.mobile, &ada_ref).is_some() && row(&w.owner, &ada_ref).is_some()).await;
    let acts = |c: &Client| row(c, &ada_ref).unwrap().actions;

    let ada = acts(&w.ada);
    assert!(ada.can_reply && ada.can_edit && ada.can_delete && ada.can_pin && ada.can_react && ada.can_thread && !ada.can_report, "the author's: {ada:?}");
    let mo = acts(&w.mobile);
    assert!(mo.can_reply && !mo.can_edit && !mo.can_delete && mo.can_pin && mo.can_react && mo.can_thread && mo.can_report, "a member's: {mo:?}");
    let owner = acts(&w.owner);
    assert!(!owner.can_edit && owner.can_delete && owner.can_report, "the owner runs the group: {owner:?}");
    assert_eq!(w.mobile.can_delete(&ada_ref), mo.can_delete);
    let mo_text = w.mobile.send_text(&g, "Mo's own", None).await.unwrap();
    assert!(w.mobile.edit_message(&g, mo_text, "Mo's own, edited").await.is_ok(), "Mo edits his own");

    // A moderator: kicking makes Ada a Signal admin of #general, which
    // deleting others' messages takes.
    let mo_at = w.mobile.send_text(&g, "hi from Mo", None).await.unwrap();
    let mo_ref = MessageRef { group: g, author: w.mobile.me(), sent_at: mo_at };
    until("Ada has Mo's", || row(&w.ada, &mo_ref).is_some()).await;
    assert!(!row(&w.ada, &mo_ref).unwrap().actions.can_delete, "not hers, and she isn't an admin yet");
    let mods = w.owner.create_role(&w.sid, "Moderator", 0, Permissions(Permissions::KICK_MEMBERS.0), true).await.unwrap();
    w.owner.set_role(&w.sid, &w.ada.me(), &mods, true).await.unwrap();
    until("Ada moderates", || row(&w.ada, &mo_ref).unwrap().actions.can_delete).await;
    assert!(w.ada.can_delete(&mo_ref));
    w.ada.delete_for_everyone(&mo_ref).await.unwrap();
    until("gone for Mo too, with nothing left to do", || row(&w.mobile, &mo_ref).is_some_and(|m| m.deleted && m.actions == MessageActions::default())).await;

    // Timed out: reading and reporting are left. Core holds the rest.
    let cid = w.owner.manifest(&w.sid).unwrap().channels[0].id.clone();
    let chan = |c: &Client| c.channels(w.sid.as_str()).categories.iter().flat_map(|k| k.channels.clone()).find(|v| v.id == cid.0).unwrap();
    let thumb = || ReactionEmoji::Unicode("👍".into());
    w.mobile.react(&ada_ref, thumb(), true).await.unwrap();
    w.owner.timeout_member(&w.sid, &w.mobile.me(), Some(guild_core::ids::now_ms() + 60_000)).await.unwrap();
    until("Mo is held", || !acts(&w.mobile).can_react).await;
    let held = acts(&w.mobile);
    assert!(!held.can_reply && !held.can_react && !held.can_thread && !held.can_pin && held.can_report, "{held:?}");
    // One rule (Engine::channel_rights) for the channel list and the menu:
    // no Reply where the composer it goes in is closed.
    assert_eq!((held.can_react, held.can_thread, held.can_reply), (chan(&w.mobile).can_react, chan(&w.mobile).can_send, chan(&w.mobile).can_send), "as the channel's view says");
    assert!(w.mobile.pin(&ada_ref, true).await.is_err(), "pins are held, as reactions are");
    // Taking ours back is held too, so the apps' chips do nothing.
    assert!(row(&w.mobile, &ada_ref).unwrap().reactions.iter().any(|r| r.me));
    assert!(w.mobile.react(&ada_ref, thumb(), false).await.is_err(), "a timeout holds taking a reaction back");
    // And a notification offers no Reply while we couldn't post.
    let mut notes = w.mobile.notifications();
    let ask = w.ada.send_text(&g, "you there, Mo?", None).await.unwrap();
    until("Mo gets it", || row(&w.mobile, &MessageRef { group: g, author: w.ada.me(), sent_at: ask }).is_some()).await;
    let note = std::iter::from_fn(|| notes.try_recv().ok()).find(|n| n.sent_at == ask).expect("a notification for it");
    assert!(!note.can_send, "no Reply while held: {note:?}");
    assert!(acts(&w.ada).can_react && acts(&w.ada).can_pin, "Ada isn't held");
    w.owner.timeout_member(&w.sid, &w.mobile.me(), None).await.unwrap();
    until("lifted", || acts(&w.mobile).can_thread).await;

    // A thread: one a message, none inside one, grouped as a channel is.
    let id = w.ada.create_thread(&ada_ref, "Owls").await.unwrap();
    until("Mo sees the thread", || row(&w.mobile, &ada_ref).unwrap().thread.is_some()).await;
    assert!(!acts(&w.mobile).can_thread && !acts(&w.ada).can_thread, "one thread a message");
    w.ada.send_in_thread(&w.sid, &id, "first", None).await.unwrap();
    w.ada.send_in_thread(&w.sid, &id, "second", None).await.unwrap();
    let t = w.ada.thread_messages(&w.sid, &id);
    assert_eq!(t.iter().map(|m| m.body.as_str()).collect::<Vec<_>>(), ["hello owls", "first", "second"]);
    assert!(t.iter().all(|m| !m.actions.can_thread), "no threads in a thread");
    assert!(t[1].quote.is_none() && t[2].quote.is_none(), "a reply to the root says so by being here");
    assert_eq!(t.iter().map(|m| m.grouped).collect::<Vec<_>>(), [false, false, true], "the first reply starts afresh under the root");
    assert!(t[2].actions.can_edit, "edits in a thread too");
    assert!(t.iter().all(|m| m.actions.can_reply && m.actions.can_react), "{t:?}");

    // Archived, the thread is read-only until it's unarchived: no Reply
    // (its composer is closed), reaction or edit in it, on either side.
    // Taking a message back stays, and its root is still the channel's.
    w.owner.edit_thread(&w.sid, &id, None, Some(true)).await.unwrap();
    let in_thread = |c: &Client| c.thread_messages(&w.sid, &id);
    until("both see it archived", || [&w.ada, &w.mobile].iter().all(|c| in_thread(c).iter().all(|m| !m.actions.can_reply))).await;
    for c in [&w.ada, &w.mobile] {
        let t = in_thread(c);
        assert_eq!(t.len(), 3);
        assert!(t.iter().all(|m| !m.actions.can_reply && !m.actions.can_react && !m.actions.can_edit && !m.actions.can_thread), "{t:?}");
    }
    let t = in_thread(&w.ada);
    assert!(t[2].actions.can_delete && t[2].actions.can_pin, "Ada may still take hers back: {:?}", t[2].actions);
    assert!(acts(&w.mobile).can_react, "the root in the channel is the channel's");
    // But a reply to it would land in the archived thread (a reply to a
    // root is in its thread), so the channel offers none either, and core
    // refuses one (client/send_rules.rs).
    assert!(!acts(&w.mobile).can_reply, "a reply to the root goes in the thread");
    let j = serde_json::to_value(&t[2]).unwrap();
    assert_eq!(j["actions"]["can_reply"].as_bool(), Some(false), "the phone reads the same");
    w.owner.edit_thread(&w.sid, &id, None, Some(false)).await.unwrap();
    until("open again", || in_thread(&w.mobile).iter().all(|m| m.actions.can_reply && m.actions.can_react)).await;
    assert!(in_thread(&w.ada)[2].actions.can_edit);

    // In the channel: Ada's two in a row group; Mo's before them breaks it.
    let here = w.mobile.send_text(&g, "here", None).await.unwrap();
    until("Ada has Mo's answer", || row(&w.ada, &MessageRef { group: g, author: w.mobile.me(), sent_at: here }).is_some()).await;
    let one = w.ada.send_text(&g, "one", None).await.unwrap();
    let two = w.ada.send_text(&g, "two", None).await.unwrap();
    let ms = w.ada.messages(&g, 30, None);
    let grouped = |at: u64| ms.iter().find(|m| m.sent_at == at).unwrap().grouped;
    assert!(!grouped(one) && grouped(two), "after Mo's, then Ada again");

    // A file's caption can't be edited: the edit would go without it.
    let file = std::env::temp_dir().join(format!("sg-actions-{}.txt", uuid_like()));
    std::fs::write(&file, b"the map").unwrap();
    let f = w.ada.send_attachment(&g, file.to_str().unwrap(), "the map").await.unwrap();
    let with_file = w.ada.messages(&g, 30, None).into_iter().find(|m| m.sent_at == f).unwrap();
    assert!(!with_file.actions.can_edit && with_file.actions.can_delete, "{:?}", with_file.actions);
    assert!(w.ada.edit_message(&g, f, "a new caption").await.is_err());
    // The phone reads the same from the JSON, each file with its kind.
    let j = serde_json::to_value(&with_file).unwrap();
    assert_eq!((j["actions"]["can_edit"].as_bool(), j["attachments"][0]["kind"].as_str(), j["grouped"].as_bool()), (Some(false), Some("file"), Some(true)), "under Ada's two");
    let _ = std::fs::remove_file(&file);
}

/// Mentions and formatting: typed Discord's way, sent Signal's way (one
/// placeholder per mention, styles as ranges), shown with names and
/// styles, counted as unread mentions, and editable as typed.
#[tokio::test]
async fn mentions_and_formatting() {
    let net = MockNetwork::new();
    let a_b = net.account("Ada");
    let b_b = net.account("Bo");
    let a = client(&a_b).await;
    let b = client(&b_b).await;
    let g = b_b.create_group("Chat", "", &[a.me()]).await.unwrap();
    let chan = |c: &Client| c.channels(guild_core::HOME).categories[0].channels.iter().find(|ch| ch.name == "Chat").cloned();
    until("A sees the group", || chan(&a).is_some()).await;

    let typed = format!("hey <@{}>, **look** at ||this||", a.me().0);
    let t = b.send_text(&g.id, &typed, None).await.unwrap();
    until("A gets it", || a.messages(&g.id, 10, None).len() == 1).await;
    let m = &a.messages(&g.id, 10, None)[0];
    assert_eq!(m.body, "hey @Ada, look at this");
    assert!(m.mentions_me);
    assert_eq!(m.source, typed, "editable as typed");
    assert!(m.spans.iter().any(|s| s.mention.as_deref() == Some(a.me().0.as_str())));
    assert!(m.spans.iter().any(|s| s.style.bold));
    assert!(m.spans.iter().any(|s| s.style.spoiler));
    let c = chan(&a).unwrap();
    assert_eq!((c.unread, c.mentions), (1, 1));
    assert_eq!(a.servers()[0].mentions, 1, "the Signal home shows the badge too");

    // A message that doesn't mention A is unread but not a mention.
    b.send_text(&g.id, "*just* chatting", None).await.unwrap();
    until("A gets the second", || a.messages(&g.id, 10, None).len() == 2).await;
    let c = chan(&a).unwrap();
    assert_eq!((c.unread, c.mentions), (2, 1));

    a.mark_read(&g.id);
    let c = chan(&a).unwrap();
    assert_eq!((c.unread, c.mentions), (0, 0));

    // Editing keeps the mention; replies quote with names.
    b.edit_message(&g.id, t, &format!("hey <@{}>, ~~look~~", a.me().0)).await.unwrap();
    until("A sees the edit", || a.messages(&g.id, 10, None)[0].edited).await;
    let m = &a.messages(&g.id, 10, None)[0];
    assert_eq!(m.body, "hey @Ada, look");
    assert!(m.spans.iter().any(|s| s.style.strikethrough));
    let r = MessageRef { group: g.id, author: b.me(), sent_at: t };
    a.send_text(&g.id, "replying", Some(&r)).await.unwrap();
    until("B gets the reply", || b.messages(&g.id, 10, None).len() == 3).await;
    assert_eq!(b.messages(&g.id, 10, None)[2].quote.as_ref().unwrap().text, "hey @Ada, look");

    // Markers that don't pair up stay as typed.
    b.send_text(&g.id, "2 * 3 and snake_case_name", None).await.unwrap();
    until("A gets it", || a.messages(&g.id, 10, None).len() == 4).await;
    assert_eq!(a.messages(&g.id, 10, None)[3].body, "2 * 3 and snake_case_name");
}

/// With several choices, an option's share is of the people who voted, so
/// the shares can add up to more than 100: every app shows these.
#[tokio::test]
async fn poll_shares_with_several_choices() {
    let net = MockNetwork::new();
    let (a_b, b_b) = (net.account("Ada"), net.account("Bo"));
    let (a, b) = (client(&a_b).await, client(&b_b).await);
    let g = a_b.create_group("Club", "", &[b.me()]).await.unwrap();
    until("Bo has the group", || b.channels(guild_core::HOME).categories[0].channels.iter().any(|ch| ch.name == "Club")).await;
    let t = a.send_poll(&g.id, "Which nights?", &["Fri".into(), "Sat".into(), "Sun".into()], true).await.unwrap();
    let poll = MessageRef { group: g.id, author: a.me(), sent_at: t };
    until("Bo sees it", || b.messages(&g.id, 10, None).first().is_some_and(|m| m.poll.is_some())).await;
    a.vote(&poll, &[0, 1]).await.unwrap();
    b.vote(&poll, &[0]).await.unwrap();
    let shares = |x: &Client| x.messages(&g.id, 10, None)[0].poll.as_ref().unwrap().options.iter().map(|o| (o.votes, o.percent)).collect::<Vec<_>>();
    until("both see the shares", || [&a, &b].iter().all(|x| shares(x) == [(2, 100), (1, 50), (0, 0)])).await;
}

/// Polls (vote, change vote, multiple choice rules, close), pins (everyone
/// sees them, unpin), and deleting for everyone (admins only).
#[tokio::test]
async fn polls_pins_and_admin_delete() {
    let net = MockNetwork::new();
    let a_b = net.account("Ada");
    let b_b = net.account("Bo");
    let c_b = net.account("Cy");
    let a = client(&a_b).await;
    let b = client(&b_b).await;
    let c = client(&c_b).await;
    // Ada creates the group, so she is its admin.
    let g = a_b.create_group("Club", "", &[b.me(), c.me()]).await.unwrap();
    until("everyone has the group", || [&a, &b, &c].iter().all(|x| x.channels(guild_core::HOME).categories[0].channels.iter().any(|ch| ch.name == "Club"))).await;

    // A poll.
    assert!(b.send_poll(&g.id, "Lunch?", &["Tacos".into()], false).await.is_err(), "needs two options");
    // Signal's lengths (poll_words): 100 characters each.
    assert!(b.send_poll(&g.id, &"q".repeat(101), &["a".into(), "b".into()], false).await.is_err(), "question too long");
    assert!(b.send_poll(&g.id, "Lunch?", &["a".into(), "b".repeat(101)], false).await.is_err(), "answer too long");
    let t = b.send_poll(&g.id, "Lunch?", &["Tacos".into(), "Ramen".into(), " ".into(), "Pho".into()], false).await.unwrap();
    let poll = MessageRef { group: g.id, author: b.me(), sent_at: t };
    until("everyone sees it", || [&a, &c].iter().all(|x| x.messages(&g.id, 10, None).first().and_then(|m| m.poll.clone()).is_some())).await;
    let p = a.messages(&g.id, 10, None)[0].poll.clone().unwrap();
    assert_eq!(p.question, "Lunch?");
    assert_eq!(p.options.iter().map(|o| o.text.as_str()).collect::<Vec<_>>(), ["Tacos", "Ramen", "Pho"]);

    a.vote(&poll, &[0]).await.unwrap();
    c.vote(&poll, &[1]).await.unwrap();
    assert!(a.vote(&poll, &[0, 1]).await.is_err(), "one choice only");
    assert!(a.vote(&poll, &[7]).await.is_err());
    a.vote(&poll, &[1]).await.unwrap(); // changed her mind
    let tally = |x: &Client| x.messages(&g.id, 10, None)[0].poll.clone().unwrap().options.iter().map(|o| o.votes).collect::<Vec<_>>();
    until("the author sees the final tally", || tally(&b) == vec![0, 2, 0]).await;
    until("voters agree", || tally(&a) == vec![0, 2, 0] && tally(&c) == vec![0, 2, 0]).await;
    let p = b.messages(&g.id, 10, None)[0].poll.clone().unwrap();
    assert_eq!(p.voters, 2);
    assert_eq!(p.options[1].voters.len(), 2);
    assert_eq!(p.options.iter().map(|o| o.percent).collect::<Vec<_>>(), [0, 100, 0]);
    assert!(a.messages(&g.id, 10, None)[0].poll.as_ref().unwrap().options[1].me);
    // The card's words and buttons are core's (poll_words), the phone's too.
    let mine = a.messages(&g.id, 10, None)[0].poll.clone().unwrap();
    assert_eq!((mine.words.hint.as_str(), mine.words.tally.as_str()), ("Select one answer", "2 votes"));
    assert_eq!(mine.options.iter().map(|o| o.vote.clone()).collect::<Vec<_>>(), [vec![0], vec![], vec![2]], "her choice again withdraws it");
    assert_eq!(mine.options[0].tip, "No votes yet");

    b.end_poll(&g.id, t).await.unwrap();
    until("closed everywhere", || a.messages(&g.id, 10, None)[0].poll.as_ref().unwrap().ended).await;
    assert!(a.vote(&poll, &[2]).await.is_err(), "no votes after it ends");

    // Pins.
    let m = c.send_text(&g.id, "the address is 12 Elm St", None).await.unwrap();
    let addr = MessageRef { group: g.id, author: c.me(), sent_at: m };
    until("A has it", || a.messages(&g.id, 10, None).len() == 2).await;
    a.pin(&addr, true).await.unwrap();
    until("pinned for everyone", || [&a, &b, &c].iter().all(|x| x.pinned(&g.id).len() == 1)).await;
    assert_eq!(b.pinned(&g.id)[0].body, "the address is 12 Elm St");
    assert!(b.messages(&g.id, 10, None)[1].pinned);
    b.pin(&addr, false).await.unwrap();
    until("unpinned for everyone", || [&a, &b, &c].iter().all(|x| x.pinned(&g.id).is_empty())).await;

    // Deleting for everyone: an admin may delete anyone's; others only their own.
    assert!(!b.can_delete(&addr));
    assert!(b.delete_for_everyone(&addr).await.is_err());
    // A delete-for-everyone from a non-admin is refused, and ignored if
    // one arrives anyway (another client, or a forged one).
    c_b.admin_delete(&g.id, &poll).await.unwrap_err();
    b.apply(BackendEvent::AdminDelete { group: g.id, author: c.me(), target: poll.clone() }).await;
    assert!(!b.messages(&g.id, 10, None)[0].deleted);
    assert!(a.can_delete(&addr));
    a.delete_for_everyone(&addr).await.unwrap();
    until("deleted for everyone", || [&a, &b, &c].iter().all(|x| x.messages(&g.id, 10, None)[1].deleted)).await;
    assert!(!b.messages(&g.id, 10, None)[0].deleted, "the poll is untouched");
}

/// Our own copy of a message we sent with a file keeps the file, across a
/// restart.
#[tokio::test]
async fn sent_files_stay_on_our_copy() {
    let dir = std::env::temp_dir().join(format!("sg-sent-{}", uuid_like()));
    let file = std::env::temp_dir().join(format!("sg-sent-{}.txt", uuid_like()));
    std::fs::write(&file, b"minutes of the meeting").unwrap();
    let net = MockNetwork::new();
    let a_b = net.account("A");
    let b_b = net.account("B");
    let o = |d: &std::path::PathBuf| ClientOptions { data_dir: Some(d.clone()), ..opts() };
    let a = Client::start(Arc::new(a_b.clone()), o(&dir)).await;
    let g = a_b.create_group("Files", "", &[b_b.me()]).await.unwrap();
    let t = a.send_attachment(&g.id, file.to_str().unwrap(), "**notes**").await.unwrap();
    let mine = a.messages(&g.id, 5, None);
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].body, "notes");
    assert_eq!(mine[0].attachments.len(), 1);
    let id = mine[0].attachments[0].id.clone();
    a.save_now();
    a.shutdown();
    let back = Client::start(Arc::new(net.link_device(&a_b)), o(&dir)).await;
    let m = &back.messages(&g.id, 5, None)[0];
    assert_eq!((m.sent_at, m.attachments.len()), (t, 1));
    std::fs::remove_file(&file).unwrap();
    assert_eq!(back.attachment(&id).await.unwrap(), b"minutes of the meeting");
    back.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

/// A pack's stickers can be listed; an emoji pack whose emoji are all
/// removed leaves the server's pack list.
#[tokio::test]
async fn sticker_pack_listing_and_cleanup() {
    let w = world().await;
    with_emoji(&w).await;
    let pack = w.owner.manifest(&w.sid).unwrap().sticker_packs[0].pack.clone();
    let info = w.ada.sticker_pack(&pack).await.unwrap();
    assert_eq!(info.stickers.iter().map(|s| (s.id, s.emoji.as_str())).collect::<Vec<_>>(), [(0, "🦜"), (1, "⭐")]);
    w.owner.remove_emoji(&w.sid, "party_parrot").await.unwrap();
    assert_eq!(w.owner.manifest(&w.sid).unwrap().sticker_packs.len(), 1, "one emoji still uses it");
    w.owner.remove_emoji(&w.sid, "gold_star").await.unwrap();
    assert!(w.owner.manifest(&w.sid).unwrap().sticker_packs.is_empty());
}

/// Notifications follow Discord's and Signal's rules: everything by
/// default, mentions get through a mute, Nothing means nothing, a
/// channel's own level beats its server's, and muted channels don't count
/// towards the server's unread badge.
#[tokio::test]
async fn notifications_and_mute() {
    use guild_core::views::{NotifyLevel, NotifySetting};
    let w = world().await;
    let g = general(&w);
    let key = g.to_base64();
    let mut notes = w.ada.notifications();
    let mut drain = || drain_notes(&mut notes);
    let say = |text: String| {
        let owner = w.owner.clone();
        async move { owner.send_text(&g, &text, None).await.unwrap() }
    };
    let seen = |n: usize| {
        let ada = w.ada.clone();
        move || ada.messages(&g, 50, None).len() >= n
    };

    say("hello all".into()).await;
    until("ada gets it", seen(1)).await;
    let n = drain();
    assert_eq!(n.len(), 1);
    assert_eq!(n[0].title, "#general · Night Owls");
    assert_eq!((n[0].body.as_str(), n[0].author_name.as_str(), n[0].mention), ("hello all", "Owner", false));
    assert!(!n[0].direct && n[0].can_send, "a channel anyone can post in: the phone offers Reply");
    w.ada.send_text(&g, "my own", None).await.unwrap();
    assert!(drain().is_empty(), "never for our own messages");

    // Muted: only mentions, and no unread on the server badge.
    w.ada.mark_read(&g);
    w.ada.set_notify(&key, NotifySetting { muted_until: Some(u64::MAX), ..Default::default() });
    assert!(w.ada.channels(&w.sid.0).categories.iter().flat_map(|c| &c.channels).any(|c| c.name == "general" && c.muted));
    say("chatter".into()).await;
    say(format!("hey <@{}>", w.ada.me().0)).await;
    until("ada gets both", seen(4)).await;
    let n = drain();
    assert_eq!(n.len(), 1);
    assert!(n[0].mention && n[0].body == "hey @Ada", "{n:?}");
    let server = w.ada.servers().into_iter().find(|s| s.id == w.sid.0).unwrap();
    assert_eq!((server.unread, server.mentions), (0, 1), "muted: only the mention shows");

    // Nothing: not even mentions.
    w.ada.set_notify(&key, NotifySetting { level: NotifyLevel::Nothing, muted_until: None });
    say(format!("<@{}> again", w.ada.me().0)).await;
    until("ada gets it", seen(5)).await;
    assert!(drain().is_empty());

    // The channel inherits the server's level unless it has its own.
    w.ada.set_notify(&key, NotifySetting::default());
    w.ada.set_notify(&w.sid.0, NotifySetting { level: NotifyLevel::Mentions, muted_until: None });
    say("more chatter".into()).await;
    until("ada gets it", seen(6)).await;
    assert!(drain().is_empty(), "server says mentions only");
    w.ada.set_notify(&key, NotifySetting { level: NotifyLevel::All, muted_until: None });
    say("now this one".into()).await;
    until("ada gets it", seen(7)).await;
    assert_eq!(drain().len(), 1, "the channel's own level wins");
    assert_eq!(w.ada.notify_setting(&w.sid.0).level, NotifyLevel::Mentions);
}

/// A category's mute and level, as Discord's: muting it mutes the channels
/// in it (greyed, out of the server's unread count, mentions still let
/// through), its level is what its channels' Default follows before the
/// server's, and a channel's own level still wins.
#[tokio::test]
async fn a_categorys_mute_and_level_cover_its_channels() {
    use guild_core::notify_menu::category_target;
    use guild_core::views::{NotifyLevel, NotifySetting};
    let w = world().await;
    let g = general(&w);
    let tree = w.ada.channels(&w.sid.0);
    let cat = tree.categories.iter().find(|c| c.channels.iter().any(|ch| ch.name == "general")).and_then(|c| c.id.clone()).expect("general is in a category");
    let key = category_target(&w.sid.0, &cat);
    let mut notes = w.ada.notifications();
    let mut drain = || {
        let mut v = vec![];
        while let Ok(n) = notes.try_recv() {
            v.push(n);
        }
        v
    };
    let say = |text: String| {
        let owner = w.owner.clone();
        async move { owner.send_text(&g, &text, None).await.unwrap() }
    };
    let seen = |n: usize| {
        let ada = w.ada.clone();
        move || ada.messages(&g, 50, None).len() >= n
    };
    let general_muted = || w.ada.channels(&w.sid.0).categories.iter().flat_map(|c| &c.channels).any(|c| c.name == "general" && c.muted);

    w.ada.set_notify(&key, NotifySetting { muted_until: Some(u64::MAX), ..Default::default() });
    assert_eq!(w.ada.notify_setting(&key).muted_until, Some(u64::MAX), "kept under its own key");
    assert!(general_muted(), "its channels show muted");
    say("chatter".into()).await;
    say(format!("hey <@{}>", w.ada.me().0)).await;
    until("ada gets both", seen(2)).await;
    let n = drain();
    assert_eq!(n.len(), 1, "only the mention: {n:?}");
    assert!(n[0].mention);
    let server = w.ada.servers().into_iter().find(|s| s.id == w.sid.0).unwrap();
    assert_eq!((server.unread, server.mentions), (0, 1), "muted: only the mention counts");

    // Its level: Nothing quiets the mention too, until the channel's own
    // level says otherwise.
    w.ada.set_notify(&key, NotifySetting { level: NotifyLevel::Nothing, muted_until: None });
    assert!(!general_muted());
    say(format!("<@{}> again", w.ada.me().0)).await;
    until("ada gets it", seen(3)).await;
    assert!(drain().is_empty(), "the category says Nothing");
    w.ada.set_notify(&g.to_base64(), NotifySetting { level: NotifyLevel::All, muted_until: None });
    say("now this one".into()).await;
    until("ada gets it", seen(4)).await;
    assert_eq!(drain().len(), 1, "the channel's own level wins");

    // Forgotten with the server, when it's deleted.
    assert!(w.owner.delete_server(&w.sid).await.unwrap());
    until("the server is gone", || w.ada.manifest(&w.sid).is_none()).await;
    assert_eq!(w.ada.notify_setting(&key), NotifySetting::default());
}

/// Do Not Disturb, as core applies it where it emits notifications, so
/// every app is quiet: nothing comes, not even a mention or an event
/// reminder, while the unread and mention counts still change; and a
/// message AutoMod flagged never puts its text in one.
#[tokio::test]
async fn do_not_disturb_holds_back_notifications() {
    use guild_core::backend::{Backend, OutgoingMessage};
    use guild_core::presence::PresenceState;
    let w = world().await;
    let g = general(&w);
    let mut notes = w.ada.notifications();
    let mut drain = || {
        let mut v = vec![];
        while let Ok(n) = notes.try_recv() {
            v.push(n);
        }
        v
    };
    let seen = |n: usize| {
        let ada = w.ada.clone();
        move || ada.messages(&g, 50, None).len() >= n
    };
    w.ada.set_share_presence(true).await;
    w.ada.set_presence(PresenceState::Dnd).await;
    assert!(w.ada.my_presence_view().dnd);
    w.owner.send_text(&g, "chatter", None).await.unwrap();
    w.owner.send_text(&g, &format!("hey <@{}>", w.ada.me().0), None).await.unwrap();
    until("ada gets both", seen(2)).await;
    assert!(drain().is_empty(), "Do Not Disturb: not even a mention");
    let server = w.ada.servers().into_iter().find(|s| s.id == w.sid.0).unwrap();
    assert_eq!(server.mentions, 1, "the counts still change");

    // A Do Not Disturb left on with sharing off isn't in force (the
    // picker's off then, so nobody could see they'd chosen it).
    w.ada.set_share_presence(false).await;
    assert!(!w.ada.my_presence_view().dnd);
    w.owner.send_text(&g, "heard", None).await.unwrap();
    until("ada gets it", seen(3)).await;
    let n = drain();
    assert_eq!(n.len(), 1);
    assert!(n[0].read_up_to < n[0].sent_at, "it carries the chat's read marker, for notify_fold");
    w.ada.set_share_presence(true).await;
    w.ada.set_presence(PresenceState::Online).await;

    // AutoMod's words, sent from Signal's app (which doesn't filter): its
    // notification says it was flagged, never what it says.
    w.owner.set_automod(&w.sid, vec!["darn".into()], Default::default()).await.unwrap();
    until("Ada has the filter", || !w.ada.manifest(&w.sid).unwrap().automod.is_off()).await;
    w.mobile_b.send(&g, OutgoingMessage { body: "darn this".into(), ..Default::default() }).await.unwrap();
    until("ada gets it", seen(4)).await;
    let n = drain();
    assert_eq!(n.iter().map(|n| n.body.as_str()).collect::<Vec<_>>(), ["Flagged by AutoMod"]);
}

/// Search: words in any case, filters, scopes; history on disk and in
/// memory; an edit is found by its new text, not its old; deleted messages
/// aren't found.
#[tokio::test]
async fn search_history() {
    let dir = std::env::temp_dir().join(format!("sg-search-{}", uuid_like()));
    let net = MockNetwork::new();
    let a_b = net.account("Ada");
    let b_b = net.account("Bo");
    let small = ClientOptions {
        data_dir: Some(dir.clone()),
        limits: guild_core::engine::Limits { window: 5, budget: 10 },
        ..opts()
    };
    let a = Client::start(Arc::new(a_b.clone()), small).await;
    let b = client(&b_b).await;
    let pets = b_b.create_group("Pets", "", &[a.me()]).await.unwrap();
    let work = b_b.create_group("Work", "", &[a.me()]).await.unwrap();
    until("A has both", || a.channels(guild_core::HOME).categories[0].channels.len() == 2).await;
    let old = b.send_text(&pets.id, "My CAT knocked over the plant", None).await.unwrap();
    for i in 0..30 {
        b.send_text(&pets.id, &format!("filler {i}"), None).await.unwrap();
    }
    b.send_text(&work.id, "the cat picture is in https://example.com", None).await.unwrap();
    let typo = b.send_text(&work.id, "meeting at 3", None).await.unwrap();
    let gone = b.send_text(&work.id, "secret cat plans", None).await.unwrap();
    until("A has everything", || a.messages(&work.id, 10, None).len() == 3).await;
    a.save_now(); // the old ones are on disk only now
    b.edit_message(&work.id, typo, "meeting at 4, bring the cat").await.unwrap();
    b.delete_message(&work.id, gone).await.unwrap();
    until("A sees the delete", || a.messages(&work.id, 10, None).iter().any(|m| m.deleted)).await;

    let texts = |hits: Vec<guild_core::views::SearchHit>| hits.into_iter().map(|h| h.message.body).collect::<Vec<_>>();
    let all = texts(a.search("cat", None, 10).await);
    assert_eq!(all, ["meeting at 4, bring the cat", "the cat picture is in https://example.com", "My CAT knocked over the plant"]);
    let hit = &a.search("knocked", None, 10).await[0];
    assert_eq!((hit.message.sent_at, hit.title.as_str()), (old, "Pets"));
    assert!(a.search("meeting at 3", None, 10).await.is_empty(), "found by its new text only");
    assert!(a.search("secret", None, 10).await.is_empty(), "deleted");
    assert_eq!(texts(a.search("cat has:link", None, 10).await), ["the cat picture is in https://example.com"]);
    assert_eq!(texts(a.search("cat in:pets", None, 10).await), ["My CAT knocked over the plant"]);
    assert_eq!(a.search("cat", Some(&pets.id.to_base64()), 10).await.len(), 1);
    assert_eq!(a.search("from:bo filler", None, 100).await.len(), 30);
    assert!(a.search("from:ada filler", None, 100).await.is_empty());
    assert_eq!(a.search("filler", None, 7).await.len(), 7, "limit");
    a.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

/// 1:1 chats: started from a contact, listed under Signal by the other
/// person's name on each side, with replies, reactions, edits, typing,
/// read state, a disappearing timer either side can set, our other
/// devices in step, and Note to Self.
#[tokio::test]
async fn direct_messages() {
    let net = MockNetwork::new();
    let a_b = net.account("Ada");
    let b_b = net.account("Bo");
    let a = client(&a_b).await;
    let a2 = client(&net.link_device(&a_b)).await;
    let b = client(&b_b).await;
    let home = |c: &Client| c.channels(guild_core::HOME).categories[0].channels.clone();

    let dm = a.open_dm(&b.me()).unwrap();
    let chat = home(&a).into_iter().find(|c| c.kind == "dm").unwrap();
    assert_eq!(chat.name, "Bo");
    let mut bo_notes = b.notifications();
    let t = a.send_text(&dm, "hi **Bo**", None).await.unwrap();
    until("Bo gets it, named after Ada", || home(&b).iter().any(|c| c.kind == "dm" && c.name == "Ada" && c.unread == 1)).await;
    let n = bo_notes.try_recv().unwrap();
    assert!(n.direct && n.can_send && n.title == "Ada", "a 1:1's notification: {n:?}");
    let bo_side = guild_core::ids::dm_group(&a.me()).unwrap();
    let m = &b.messages(&bo_side, 10, None)[0];
    assert_eq!((m.body.as_str(), m.author_name.as_str()), ("hi Bo", "Ada"));
    until("Ada's other device has her copy", || a2.messages(&dm, 10, None).len() == 1).await;

    // Reply, react, edit, typing.
    let r = MessageRef { group: bo_side, author: a.me(), sent_at: t };
    b.send_text(&bo_side, "hey!", Some(&r)).await.unwrap();
    b.react(&r, ReactionEmoji::Unicode("❤️".into()), true).await.unwrap();
    until("Ada sees the reply and the reaction", || {
        let ms = a.messages(&dm, 10, None);
        ms.len() == 2 && ms[0].reactions.len() == 1 && ms[1].quote.as_ref().map(|q| q.text.as_str()) == Some("hi Bo")
    })
    .await;
    a.edit_message(&dm, t, "hi Bo!").await.unwrap();
    until("Bo sees the edit", || b.messages(&bo_side, 10, None)[0].body == "hi Bo!").await;
    b.typing_started(&bo_side, true).await;
    until("Ada sees Bo typing", || a.typing(&dm) == vec!["Bo".to_string()]).await;

    // Either side sets the timer; both see it, and it applies to what's sent.
    b.set_dm_timer(&bo_side, Some(3600)).await.unwrap();
    until("Ada sees the timer", || home(&a).iter().any(|c| c.kind == "dm" && c.disappearing == Some(3600))).await;
    a.send_text(&dm, "this one fades", None).await.unwrap();
    until("Bo gets it with the timer", || b.messages(&bo_side, 10, None).last().map(|m| m.expires_in) == Some(Some(3600))).await;

    // Reading on one of Ada's devices clears it on the other.
    until("a2 has Bo's reply", || a2.messages(&dm, 10, None).len() >= 2).await;
    a.mark_read(&dm);
    until("a2 agrees it's read", || home(&a2).iter().any(|c| c.kind == "dm" && c.unread == 0)).await;

    // Note to Self, and search finds DMs.
    let me = a.open_dm(&a.me()).unwrap();
    a.send_text(&me, "remember the milk", None).await.unwrap();
    assert!(home(&a).iter().any(|c| c.name == "Note to Self"));
    until("my other device has it", || a2.messages(&me, 10, None).len() == 1).await;
    let hits = a.search("milk", None, 10).await;
    assert_eq!(hits[0].title, "Note to Self");
    assert_eq!(a.search("fades", None, 10).await[0].title, "Bo");
}

/// A link code sent to Note to Self from the phone is told to the computer at
/// once, without its stamp; nobody else's ever is, nor one that has run out,
/// nor one sent from here.
#[tokio::test]
async fn a_link_code_of_our_own_is_told_at_once() {
    use guild_core::link_code::stamped;
    use guild_core::Change;
    let net = MockNetwork::new();
    let a_b = net.account("Ada");
    let phone = client(&a_b).await;
    let computer = client(&net.link_device(&a_b)).await;
    let bo = client(&net.account("Bo")).await;
    let mut heard = computer.subscribe();
    let mut codes = || {
        let mut all = vec![];
        while let Ok(c) = heard.try_recv() {
            if let Change::LinkCode { url, until } = c {
                all.push((url, until));
            }
        }
        all
    };
    let code = |n: u32| format!("sgnl://linkdevice?uuid=made-up-{n}&pub_key=none");
    let soon = guild_core::ids::now_ms() + 40_000;
    let me = phone.open_dm(&phone.me()).unwrap();
    let theirs = |c: &Client, g: &_, n: usize| c.messages(g, 10, None).len() == n;

    // Bo's, in the chat with him, and one that's over.
    bo.send_text(&bo.open_dm(&phone.me()).unwrap(), &stamped(&code(1), soon), None).await.unwrap();
    let bos = guild_core::ids::dm_group(&bo.me()).unwrap();
    until("Bo's code came", || theirs(&computer, &bos, 1)).await;
    phone.send_text(&me, &stamped(&code(2), soon - 60_000), None).await.unwrap();
    until("the old one came", || theirs(&computer, &me, 1)).await;
    assert_eq!(codes(), vec![]);

    phone.send_text(&me, &stamped(&code(3), soon), None).await.unwrap();
    until("the code came", || theirs(&computer, &me, 2)).await;
    assert_eq!(codes(), vec![(code(3), soon)]);
    // Ours to look at, not to be told of.
    computer.send_text(&me, &stamped(&code(4), soon), None).await.unwrap();
    until("sent", || theirs(&phone, &me, 3)).await;
    assert_eq!(codes(), vec![]);
}

/// Link previews reach the recipient and stay on our own copy.
#[tokio::test]
async fn link_previews() {
    let net = MockNetwork::new();
    let a_b = net.account("Ada");
    let b_b = net.account("Bo");
    let a = client(&a_b).await;
    let b = client(&b_b).await;
    let g = a_b.create_group("Links", "", &[b.me()]).await.unwrap();
    a.send_text(&g.id, "look https://example.com/page", None).await.unwrap();
    let mine = &a.messages(&g.id, 5, None)[0];
    assert_eq!(mine.previews.len(), 1);
    assert_eq!((mine.previews[0].url.as_str(), mine.previews[0].title.as_str()), ("https://example.com/page", "example.com"));
    until("Bo gets the preview", || b.messages(&g.id, 5, None).first().map(|m| m.previews.len()) == Some(1)).await;
    a.send_text(&g.id, "no links here", None).await.unwrap();
    assert!(a.messages(&g.id, 5, None)[1].previews.is_empty());
}

/// An edit is the whole message again: it keeps its link's card, here, for
/// others and on our other devices; a new link gets a new one, and no link
/// none.
#[tokio::test]
async fn edits_keep_link_cards() {
    let net = MockNetwork::new();
    let a_b = net.account("Ada");
    let (phone, a2_b) = (net.link_device(&a_b), net.link_device(&a_b));
    let b_b = net.account("Bo");
    let (a, a2, b) = (client(&a_b).await, client(&a2_b).await, client(&b_b).await);
    let g = a_b.create_group("Links", "", &[b.me()]).await.unwrap();
    // A card only its own page could give, so one made again would show.
    let card = LinkPreview { url: "https://example.com/page".into(), title: "The very page".into(), ..Default::default() };
    let msg = OutgoingMessage { body: "look https://example.com/page".into(), previews: vec![card.clone()], ..Default::default() };
    let at = phone.send(&g.id, msg).await.unwrap();
    let titles = |c: &Client, body: &str| c.messages(&g.id, 5, None).iter().find(|m| m.sent_at == at && m.body == body).map(|m| m.previews.iter().map(|p| p.title.clone()).collect::<Vec<_>>());
    let everywhere = |body: &'static str, want: &'static [&'static str]| {
        let (a, a2, b, titles) = (&a, &a2, &b, &titles);
        async move {
            for c in [a, a2, b] {
                until(body, || titles(c, body).is_some_and(|t| t == want)).await;
            }
        }
    };
    until("Ada's app has it", || titles(&a, "look https://example.com/page").is_some()).await;
    a.edit_message(&g.id, at, "look: https://example.com/page !").await.unwrap();
    everywhere("look: https://example.com/page !", &["The very page"]).await;
    a.edit_message(&g.id, at, "look https://example.org/other").await.unwrap();
    everywhere("look https://example.org/other", &["example.org"]).await;
    a.edit_message(&g.id, at, "never mind").await.unwrap();
    everywhere("never mind", &[]).await;
}

/// Message requests, blocking and deleting chats, across two devices.
#[tokio::test]
async fn message_requests_and_blocking() {
    use guild_core::backend::RequestAnswer;
    let net = MockNetwork::new();
    let (a_b, b_b, c_b) = (net.account("Ada"), net.account("Bo"), net.account("Cy"));
    let b2_b = net.link_device(&b_b);
    let (a, b, b2, c) = (client(&a_b).await, client(&b_b).await, client(&b2_b).await, client(&c_b).await);
    let home = |cl: &Client| cl.channels(guild_core::HOME).categories[0].channels.clone();
    let chat = |cl: &Client, with: &Client| {
        let g = guild_core::ids::dm_group(&with.me()).unwrap().to_base64();
        home(cl).into_iter().find(|ch| ch.group == g)
    };
    let (to_bo, from_ada) = (a.open_dm(&b.me()).unwrap(), guild_core::ids::dm_group(&a.me()).unwrap());
    let notes = std::cell::RefCell::new(b.notifications());

    // A stranger's first message is a request; not on the sender's side.
    a.send_text(&to_bo, "hello stranger", None).await.unwrap();
    until("Bo has a request from Ada", || chat(&b, &a).is_some_and(|c| c.request && !c.blocked)).await;
    assert!(!chat(&a, &b).unwrap().request);
    // No calling a request back until it's accepted (Signal's rule); the
    // sender may call.
    assert!(!chat(&b, &a).unwrap().can_call && chat(&a, &b).unwrap().can_call);
    // Nor setting its timer, which would tell them (Block and Delete stay).
    let r = chat(&b, &a).unwrap();
    assert!(!r.can_set_timer && r.can_block && r.can_delete_chat && chat(&a, &b).unwrap().can_set_timer);
    until("its notification says so", || notes.borrow_mut().try_recv().is_ok_and(|n| n.request && n.body == "hello stranger")).await;
    // No typing or read receipts until Bo accepts.
    b.typing_started(&from_ada, true).await;
    b.mark_read(&from_ada);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(a.typing(&to_bo).is_empty());

    // Accepting on one device accepts on the other.
    b.answer_request(&from_ada, RequestAnswer::Accept).await.unwrap();
    assert!(!chat(&b, &a).unwrap().request && chat(&b, &a).unwrap().can_call && chat(&b, &a).unwrap().can_set_timer);
    until("b2 agrees", || chat(&b2, &a).is_some_and(|c| !c.request)).await;
    b.typing_started(&from_ada, true).await;
    until("now Ada sees Bo typing", || a.typing(&to_bo) == vec!["Bo".to_string()]).await;

    // Blocking on b2: nothing from Ada shows on either device, in any chat.
    let g = a_b.create_group("Three", "", &[b.me(), c.me()]).await.unwrap();
    until("Bo and Cy have the group", || [&b, &b2, &c].iter().all(|cl| home(cl).iter().any(|ch| ch.group == g.id.to_base64()))).await;
    b2.set_blocked(&a.me(), true).await.unwrap();
    until("b knows Ada is blocked", || chat(&b, &a).is_some_and(|c| c.blocked) && b.blocked() == vec![a.me()]).await;
    assert!(!chat(&b, &a).unwrap().can_call, "nor someone blocked");
    assert!(!chat(&b, &a).unwrap().can_set_timer && chat(&b, &a).unwrap().can_block, "Unblock stays, the timer doesn't");
    a.send_text(&to_bo, "anyone?", None).await.unwrap();
    a.send_text(&g.id, "hi all", None).await.unwrap();
    c.send_text(&g.id, "hi from Cy", None).await.unwrap();
    for bo in [&b, &b2] {
        until("Bo has Cy's message", || bo.messages(&g.id, 5, None).iter().any(|m| m.body == "hi from Cy")).await;
        assert!(bo.messages(&g.id, 5, None).iter().all(|m| m.author != a.me().0));
        assert!(bo.messages(&from_ada, 5, None).iter().all(|m| m.body != "anyone?"));
    }
    // Unblocking (from b) lets Ada through again.
    b.set_blocked(&a.me(), false).await.unwrap();
    until("b2 has unblocked Ada too", || chat(&b2, &a).is_some_and(|c| !c.blocked)).await;
    a.send_text(&to_bo, "back?", None).await.unwrap();
    until("Bo hears Ada again", || b2.messages(&from_ada, 5, None).iter().any(|m| m.body == "back?")).await;

    // Block and delete: the chat goes, on both devices, and Cy is blocked.
    let to_bo_from_cy = c.open_dm(&b.me()).unwrap();
    c.send_text(&to_bo_from_cy, "buy my stuff", None).await.unwrap();
    until("b2 has Cy's request", || chat(&b2, &c).is_some_and(|ch| ch.request)).await;
    until("b has it", || chat(&b, &c).is_some()).await;
    b.answer_request(&guild_core::ids::dm_group(&c.me()).unwrap(), RequestAnswer::BlockAndDelete).await.unwrap();
    assert!(chat(&b, &c).is_none());
    until("gone on b2 as well", || chat(&b2, &c).is_none() && b2.blocked() == vec![c.me()]).await;
    assert!(b.messages(&guild_core::ids::dm_group(&c.me()).unwrap(), 5, None).is_empty());
}

/// Voice messages arrive marked as voice, on both sides, and their
/// notification says so, as Signal's do, rather than naming the file.
#[tokio::test]
async fn voice_messages() {
    let net = MockNetwork::new();
    let (a_b, b_b) = (net.account("Ada"), net.account("Bo"));
    let (a, b) = (client(&a_b).await, client(&b_b).await);
    let g = a_b.create_group("Voice", "", &[b.me()]).await.unwrap();
    let mut notes = b.notifications();
    let path = std::env::temp_dir().join(format!("sg-voice-{}.m4a", uuid_like()));
    std::fs::write(&path, b"not really audio").unwrap();
    a.send_voice(&g.id, path.to_str().unwrap()).await.unwrap();
    let mine = &a.messages(&g.id, 5, None)[0].attachments;
    assert!(mine.len() == 1 && mine[0].voice);
    until("Bo gets a voice message", || b.messages(&g.id, 5, None).first().is_some_and(|m| m.attachments.first().is_some_and(|x| x.voice))).await;
    assert_eq!(b.attachment(&b.messages(&g.id, 5, None)[0].attachments[0].id).await.unwrap(), b"not really audio");
    assert_eq!(notes.try_recv().expect("a notification").body, "🎤 Voice message");
    // An ordinary file isn't, and its notification names it.
    a.send_attachment(&g.id, path.to_str().unwrap(), "").await.unwrap();
    assert!(!a.messages(&g.id, 5, None)[1].attachments[0].voice);
    until("Bo gets the file", || b.messages(&g.id, 5, None).len() == 2).await;
    let name = path.file_name().unwrap().to_str().unwrap();
    assert_eq!(notes.try_recv().expect("a notification").body, format!("📎 {name}"));
    let _ = std::fs::remove_file(&path);
}

/// Timeouts stop posting and reacting until lifted; slowmode spaces posts
/// out, except for people who manage channels.
#[tokio::test]
async fn timeouts_and_slowmode() {
    use guild_core::client::ClientError;
    let w = world().await;
    let ch = w.owner.manifest(&w.sid).unwrap().channels[0].clone();
    let (g, cid) = (ch.group.id, ch.id.clone());
    let view = |c: &Client| c.channels(w.sid.as_str()).categories.iter().flat_map(|k| k.channels.clone()).find(|v| v.id == cid.0).unwrap();
    until("Ada can post", || view(&w.ada).can_send).await;
    w.ada.send_text(&g, "hi", None).await.unwrap();

    // Ada can't time anyone out; the owner can time her out.
    assert!(w.ada.timeout_member(&w.sid, &w.mobile.me(), Some(guild_core::ids::now_ms() + 60_000)).await.is_err());
    let until_t = guild_core::ids::now_ms() + 60_000;
    w.owner.timeout_member(&w.sid, &w.ada.me(), Some(until_t)).await.unwrap();
    until("Ada sees the timeout", || w.ada.channels(w.sid.as_str()).timed_out_until == Some(until_t)).await;
    assert!(!view(&w.ada).can_send);
    assert!(!view(&w.ada).can_react, "the apps hide reacting, as react refuses it");
    assert!(matches!(w.ada.send_text(&g, "let me speak", None).await, Err(ClientError::TimedOut { until }) if until == until_t));
    let hi = w.ada.messages(&g, 5, None).into_iter().find(|m| m.body == "hi").unwrap();
    let hi_ref = guild_core::ids::MessageRef { group: g, author: w.ada.me(), sent_at: hi.sent_at };
    assert!(matches!(w.ada.react(&hi_ref, ReactionEmoji::Unicode("👍".into()), true).await, Err(ClientError::TimedOut { .. })));
    let members = w.owner.members(w.sid.as_str());
    assert!(members.sections.iter().flat_map(|x| &x.members).any(|m| m.aci == w.ada.me().0 && m.timed_out_until == Some(until_t)));
    w.owner.timeout_member(&w.sid, &w.ada.me(), None).await.unwrap();
    until("lifted", || w.ada.channels(w.sid.as_str()).timed_out_until.is_none()).await;
    assert!(view(&w.ada).can_react);
    w.ada.react(&hi_ref, ReactionEmoji::Unicode("👍".into()), true).await.unwrap();

    // Slowmode: Ada just posted, so she waits; the owner doesn't.
    w.owner.edit_channel(&w.sid, &cid, ChannelEdit { slowmode: Some(30), ..Default::default() }).await.unwrap();
    until("Ada sees slowmode", || view(&w.ada).slowmode == 30).await;
    assert!(view(&w.ada).slowmode_wait > 0 && view(&w.ada).slowmode_wait <= 30);
    assert!(matches!(w.ada.send_text(&g, "again", None).await, Err(ClientError::Slowmode { wait }) if wait > 0 && wait <= 30));
    w.owner.send_text(&g, "one", None).await.unwrap();
    w.owner.send_text(&g, "two", None).await.unwrap();
    assert_eq!(view(&w.owner).slowmode_wait, 0);
    // The view says who it doesn't hold, so the apps needn't work it out.
    assert!(view(&w.owner).slowmode_exempt && !view(&w.ada).slowmode_exempt);
}

/// Scheduled events: created by people who manage events, seen by all,
/// with interest counted, cancelled and deleted.
#[tokio::test]
async fn scheduled_events() {
    use guild_core::client::EventSpec;
    let w = world().await;
    let ch = w.owner.manifest(&w.sid).unwrap().channels[0].clone();
    let now = guild_core::ids::now_ms();
    let spec = EventSpec { name: "Movie night".into(), description: "Bring snacks".into(), start: now + 3_600_000, end: None, channel: Some(ch.id.clone()), location: Some("ignored".into()) };
    assert!(w.ada.create_event(&w.sid, spec.clone()).await.is_err());
    let id = w.owner.create_event(&w.sid, spec).await.unwrap();
    until("Ada sees it", || w.ada.events(w.sid.as_str()).first().is_some_and(|e| e.id == id)).await;
    let e = &w.ada.events(w.sid.as_str())[0];
    assert_eq!((e.status.as_str(), e.channel_name.as_deref(), e.location.as_deref(), e.can_manage), ("scheduled", Some(ch.name.as_str()), None, false));
    assert_eq!(e.creator_name, "Owner");
    // Its channel's kind, for the card's icon (no "#" for a voice channel).
    assert_eq!(e.channel_kind.as_deref(), Some("text"));

    w.ada.set_interested(&w.sid, &id, true).await.unwrap();
    until("the owner sees Ada's interest", || w.owner.events(w.sid.as_str())[0].interested == 1).await;
    assert!(w.ada.events(w.sid.as_str())[0].me_interested);

    // One happening now, at a place.
    let live = EventSpec { name: "Hangout".into(), start: now - 60_000, end: Some(now + 60_000), location: Some("The park".into()), ..Default::default() };
    let live_id = w.owner.create_event(&w.sid, live).await.unwrap();
    until("Ada sees the live one first", || w.ada.events(w.sid.as_str()).first().is_some_and(|e| e.id == live_id && e.status == "live" && e.location.as_deref() == Some("The park"))).await;

    w.owner.cancel_event(&w.sid, &id, false).await.unwrap();
    until("cancelled for Ada", || w.ada.events(w.sid.as_str()).iter().any(|e| e.id == id && e.status == "cancelled")).await;
    w.owner.cancel_event(&w.sid, &id, true).await.unwrap();
    until("deleted for Ada", || w.ada.events(w.sid.as_str()).iter().all(|e| e.id != id)).await;
}

/// Safety numbers match on both sides; a changed identity key warns in the
/// 1:1 chat until acknowledged, and changes the number.
#[tokio::test]
async fn safety_numbers_and_identity_changes() {
    let net = MockNetwork::new();
    let (a_b, b_b) = (net.account("Ada"), net.account("Bo"));
    let (a, b) = (client(&a_b).await, client(&b_b).await);
    let dm = a.open_dm(&b.me()).unwrap();
    a.send_text(&dm, "hi", None).await.unwrap();
    let chat = |c: &Client| c.channels(guild_core::HOME).categories[0].channels.iter().find(|x| x.group == dm.to_base64()).cloned().unwrap();
    let n1 = a.safety_number(&b.me()).await.unwrap();
    assert_eq!(n1.len(), 60);
    assert_eq!(n1, b.safety_number(&a.me()).await.unwrap());

    // First sighting of Bo's key: nothing to warn about.
    net.new_identity(&b_b);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!chat(&a).safety_changed);
    // A different key: warn.
    net.new_identity(&b_b);
    until("Ada is warned", || chat(&a).safety_changed).await;
    assert_ne!(a.safety_number(&b.me()).await.unwrap(), n1);
    a.ack_safety(&b.me());
    assert!(!chat(&a).safety_changed);
}

/// Interested members are reminded once when an event starts; others,
/// muted servers and Do Not Disturb aren't.
#[tokio::test]
async fn event_reminders() {
    use guild_core::client::EventSpec;
    use guild_core::views::{NotifyLevel, NotifySetting};
    let w = world().await;
    let notes = |c: &Client| {
        let rx = std::sync::Arc::new(std::sync::Mutex::new(c.notifications()));
        move || {
            let mut v = vec![];
            while let Ok(n) = rx.lock().unwrap().try_recv() {
                v.push(n);
            }
            v
        }
    };
    let (ada_notes, mobile_notes, owner_notes) = (notes(&w.ada), notes(&w.mobile), notes(&w.owner));
    w.owner.set_share_presence(true).await;
    w.owner.set_presence(guild_core::presence::PresenceState::Dnd).await;
    let soon = guild_core::ids::now_ms() + 700;
    let id = w.owner.create_event(&w.sid, EventSpec { name: "Standup".into(), start: soon, location: Some("The kitchen".into()), ..Default::default() }).await.unwrap();
    until("Ada has the event", || !w.ada.events(w.sid.as_str()).is_empty()).await;
    w.ada.set_interested(&w.sid, &id, true).await.unwrap();
    w.mobile.set_notify(w.sid.as_str(), NotifySetting { level: NotifyLevel::Nothing, muted_until: None });
    until("mobile has the event", || !w.mobile.events(w.sid.as_str()).is_empty()).await;
    w.mobile.set_interested(&w.sid, &id, true).await.unwrap();
    w.owner.set_interested(&w.sid, &id, true).await.unwrap();

    let got = std::cell::RefCell::new(vec![]);
    until("Ada is reminded", || {
        got.borrow_mut().extend(ada_notes());
        got.borrow().iter().any(|n| n.event.as_deref() == Some(id.as_str()))
    })
    .await;
    assert!(got.borrow().iter().find(|n| n.event.is_some()).unwrap().body.contains("Standup"));
    // Only once.
    tokio::time::sleep(Duration::from_millis(1600)).await;
    assert!(ada_notes().iter().all(|n| n.event.is_none()));
    // Mobile turned notifications off for the server; the owner is on Do
    // Not Disturb.
    assert!(mobile_notes().iter().all(|n| n.event.is_none()));
    assert!(owner_notes().iter().all(|n| n.event.is_none()));
}

/// Threads: started on a message, their replies leave the channel for the
/// thread, replies to thread messages (as official clients send them) join
/// it, and deleting the thread puts them back.
#[tokio::test]
async fn threads() {
    let w = world().await;
    let g = w.owner.manifest(&w.sid).unwrap().channels[0].group.id;
    until("Ada and the owner can post", || {
        [&w.ada, &w.owner].iter().all(|c| c.channels(w.sid.as_str()).categories.iter().flat_map(|k| &k.channels).any(|v| v.group == g.to_base64() && v.can_send))
    })
    .await;
    let at = w.ada.send_text(&g, "who's up for a picnic?", None).await.unwrap();
    let root = guild_core::ids::MessageRef { group: g, author: w.ada.me(), sent_at: at };
    let id = w.ada.create_thread(&root, "Picnic").await.unwrap();
    assert!(w.ada.create_thread(&root, "Again").await.is_err());
    let first = w.ada.send_in_thread(&w.sid, &id, "Saturday?", None).await.unwrap();
    until("the owner has the thread and its message", || w.owner.thread_messages(&w.sid, &id).len() == 2).await;
    // A plain reply to a thread message is in the thread too.
    let first_ref = guild_core::ids::MessageRef { group: g, author: w.ada.me(), sent_at: first };
    w.owner.send_text(&g, "works for me", Some(&first_ref)).await.unwrap();
    w.owner.send_text(&g, "unrelated", None).await.unwrap();
    until("Ada sees three in the thread", || w.ada.thread_messages(&w.sid, &id).len() == 3).await;
    let msgs = w.ada.thread_messages(&w.sid, &id);
    assert_eq!(msgs.iter().map(|m| m.body.as_str()).collect::<Vec<_>>(), ["who's up for a picnic?", "Saturday?", "works for me"]);
    // The channel shows the root, with its thread, and not the replies.
    until("Ada's channel has the unrelated message", || w.ada.messages(&g, 50, None).iter().any(|m| m.body == "unrelated")).await;
    let chan = w.ada.messages(&g, 50, None);
    assert!(chan.iter().all(|m| m.body != "Saturday?" && m.body != "works for me"));
    let r = chan.iter().find(|m| m.sent_at == at).unwrap();
    assert_eq!(r.thread.as_ref().map(|t| (t.name.as_str(), t.count)), Some(("Picnic", 2)));
    assert_eq!(w.owner.threads(&g).len(), 1);

    // Mo didn't start it and can't manage channels: no renaming. The owner
    // can archive it.
    until("Mo has it", || !w.mobile.threads(&g).is_empty()).await;
    assert!(w.mobile.edit_thread(&w.sid, &id, Some("Mine".into()), None).await.is_err());
    // A blank name is refused, not passed over.
    assert!(w.owner.edit_thread(&w.sid, &id, Some("  ".into()), None).await.is_err());
    assert_eq!(w.owner.threads(&g)[0].name, "Picnic");
    w.owner.edit_thread(&w.sid, &id, None, Some(true)).await.unwrap();
    until("archived for Ada", || w.ada.threads(&g).first().is_some_and(|t| t.archived)).await;

    // Deleted: its messages are plain replies in the channel again.
    w.ada.delete_thread(&w.sid, &id).await.unwrap();
    until("back in the channel", || w.owner.messages(&g, 50, None).iter().any(|m| m.body == "Saturday?")).await;
    assert!(w.owner.threads(&g).is_empty());
}

/// The audit log records admin changes, by whom, on every member's client.
#[tokio::test]
async fn audit_log() {
    let w = world().await;
    let before = w.ada.audit_log(w.sid.as_str()).len();
    let ch = w.owner.create_channel(&w.sid, "plans", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    w.owner.edit_channel(&w.sid, &ch, ChannelEdit { name: Some("big-plans".into()), slowmode: Some(10), ..Default::default() }).await.unwrap();
    w.owner.create_role(&w.sid, "Mods", 0, Permissions::KICK_MEMBERS, false).await.unwrap();
    w.owner.timeout_member(&w.sid, &w.ada.me(), Some(guild_core::ids::now_ms() + 60_000)).await.unwrap();
    w.owner.kick(&w.sid, &w.mobile.me()).await.unwrap();
    let kinds = |c: &Client| c.audit_log(w.sid.as_str()).iter().map(|r| (r.kind.clone(), r.target.clone())).collect::<Vec<_>>();
    let want = [
        ("member_kick", "Mo"),
        ("member_timeout", "Ada"),
        ("role_create", "Mods"),
        ("channel_update", "#big-plans"),
        ("channel_create", "#plans"),
    ];
    let have = |c: &Client| {
        let k = kinds(c);
        want.iter().all(|(kind, target)| k.iter().any(|(a, b)| a == kind && b == target))
    };
    assert!(have(&w.owner), "{:?}", kinds(&w.owner));
    until("Ada's log has it all", || have(&w.ada)).await;
    let log = w.ada.audit_log(w.sid.as_str());
    assert!(log.len() >= before + want.len());
    // Newest first, all by the owner, with what changed.
    assert_eq!(log[0].kind, "member_kick");
    assert!(log.iter().take(want.len()).all(|r| r.by_name == "Owner"));
    let upd = log.iter().find(|r| r.kind == "channel_update").unwrap();
    assert!(upd.detail.contains("plans → big-plans") && upd.detail.contains("slowmode: 0s → 10s"), "{}", upd.detail);
}

/// Two members edit the server at once: one snapshot wins, and the other's
/// client redoes its edit on top, so both changes stick.
#[tokio::test]
async fn concurrent_edits_both_stick() {
    let w = world().await;
    let (ada, mo) = (w.ada.me(), w.mobile.me());
    for round in 0..3 {
        let (a, b) = (format!("Ada {round}"), format!("Mo {round}"));
        let (r1, r2) = tokio::join!(
            w.ada.set_member_nickname(&w.sid, &ada, Some(a.clone())),
            w.mobile.set_member_nickname(&w.sid, &mo, Some(b.clone())),
        );
        r1.unwrap();
        r2.unwrap();
        until("both nicknames, everywhere", || {
            [&w.owner, &w.ada, &w.mobile].iter().all(|c| {
                let m = c.manifest(&w.sid).unwrap();
                m.members.get(&w.ada.me()).and_then(|x| x.nickname.clone()) == Some(a.clone())
                    && m.members.get(&w.mobile.me()).and_then(|x| x.nickname.clone()) == Some(b.clone())
            })
        })
        .await;
    }
}

/// Forums: posts are titled threads with tags from the forum; plain
/// messages aren't posted there.
#[tokio::test]
async fn forums() {
    let w = world().await;
    let ch = w.owner.create_channel(&w.sid, "ideas", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    w.owner
        .edit_channel(&w.sid, &ch, ChannelEdit { forum: Some(true), tags: Some(vec!["idea".into(), "bug".into(), "idea".into()]), ..Default::default() })
        .await
        .unwrap();
    let g = w.owner.manifest(&w.sid).unwrap().channel(&ch).unwrap().group.id;
    let view = |c: &Client| c.channels(w.sid.as_str()).categories.iter().flat_map(|k| k.channels.clone()).find(|v| v.id == ch.0);
    until("Ada sees a forum she can post in", || view(&w.ada).is_some_and(|v| v.kind == "forum" && v.can_send && v.tags == ["idea", "bug"])).await;

    assert!(w.ada.send_text(&g, "just chatting", None).await.is_err());
    assert!(w.ada.create_post(&g, "Typo", "", &["nonsense".into()]).await.is_err());
    let post = w.ada.create_post(&g, "Dark mode", "please?", &["idea".into()]).await.unwrap();
    w.ada.send_in_thread(&w.sid, &post, "+1 from me too", None).await.unwrap();
    until("the owner sees the post with its reply", || {
        w.owner.threads(&g).first().is_some_and(|t| t.id == post && t.count == 1 && t.tags == ["idea"] && t.preview == "please?")
    })
    .await;
    w.owner.set_thread_tags(&w.sid, &post, &["idea".into(), "bug".into()]).await.unwrap();
    until("retagged for Ada", || w.ada.threads(&g).first().is_some_and(|t| t.tags == ["bug", "idea"])).await;
}

/// Every post counts its own replies, however they came in between each
/// other's: a reply to a reply too, and one deleted no more. The list says
/// the same of each as its root message does.
#[tokio::test]
async fn posts_count_their_own_replies() {
    let w = world().await;
    let ch = w.owner.create_channel(&w.sid, "ideas", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    w.owner.edit_channel(&w.sid, &ch, ChannelEdit { forum: Some(true), ..Default::default() }).await.unwrap();
    let g = w.owner.manifest(&w.sid).unwrap().channel(&ch).unwrap().group.id;
    let mut posts = vec![];
    for name in ["Moths", "Owls", "Bats", "Newts"] {
        posts.push(w.owner.create_post(&g, name, "", &[]).await.unwrap());
    }
    let mut last = [0; 4];
    // Newts gets none.
    for (i, post) in [0, 1, 2, 1, 0, 1].into_iter().enumerate() {
        last[post] = w.owner.send_in_thread(&w.sid, &posts[post], &format!("reply {i}"), None).await.unwrap();
    }
    let to = MessageRef { group: g, author: w.owner.me(), sent_at: last[2] };
    last[2] = w.owner.send_in_thread(&w.sid, &posts[2], "to that one", Some(&to)).await.unwrap();
    let gone = w.owner.send_in_thread(&w.sid, &posts[1], "not this", None).await.unwrap();
    w.owner.delete_message(&g, gone).await.unwrap();

    let list = w.owner.threads(&g);
    let of = |i: usize| list.iter().find(|t| t.id == posts[i]).unwrap();
    assert_eq!([0, 1, 2, 3].map(|i| of(i).count), [2, 3, 2, 0]);
    assert_eq!([0, 1, 2].map(|i| of(i).last_at), [last[0], last[1], last[2]]);
    assert_eq!(list.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Bats", "Owls", "Moths", "Newts"], "the last active first");
    let roots = w.owner.messages(&g, 50, None);
    for t in &list {
        let root = roots.iter().find(|m| m.sent_at == t.root_sent_at).and_then(|m| m.thread.as_ref()).unwrap();
        assert_eq!(serde_json::to_value(root).unwrap(), serde_json::to_value(t).unwrap());
    }
}

/// AutoMod: our apps won't send blocked words, and flag them when another
/// app sends them anyway; managers and exempt roles aren't filtered. Rules
/// screening holds posting until a member agrees, and again after changes.
#[tokio::test]
async fn automod_and_rules() {
    use guild_core::backend::{Backend, OutgoingMessage};
    use guild_core::client::ClientError;
    let w = world().await;
    let g = w.owner.manifest(&w.sid).unwrap().channels[0].group.id;
    until("Ada can post", || w.ada.channels(w.sid.as_str()).categories.iter().flat_map(|k| &k.channels).any(|v| v.group == g.to_base64() && v.can_send)).await;

    w.owner.set_automod(&w.sid, vec!["darn".into(), "spam*".into()], Default::default()).await.unwrap();
    until("Ada has the filter", || !w.ada.manifest(&w.sid).unwrap().automod.is_off()).await;
    assert!(matches!(w.ada.send_text(&g, "Darn it!", None).await, Err(ClientError::AutoMod { reason }) if reason.to_string() == "darn"));
    assert!(w.ada.send_text(&g, "spammy offer", None).await.is_err());
    w.ada.send_text(&g, "darning socks is fine", None).await.unwrap();
    // The owner manages the server: not filtered.
    w.owner.send_text(&g, "darn, I'm exempt", None).await.unwrap();
    // As if from the official app (no filter): it arrives, flagged.
    w.ada_b.send(&g, OutgoingMessage { body: "darn you".into(), ..Default::default() }).await.unwrap();
    until("the owner sees it flagged", || w.owner.messages(&g, 10, None).iter().any(|m| m.body == "darn you" && m.flagged)).await;
    assert!(w.owner.messages(&g, 10, None).iter().any(|m| m.body.starts_with("darn, I'm") && !m.flagged));
    assert!(w.ada.channels(w.sid.as_str()).automod_words.is_empty());
    assert_eq!(w.owner.channels(w.sid.as_str()).automod_words, ["darn", "spam*"]);

    // Rules: Ada must agree before posting, and again when they change.
    w.owner.set_rules(&w.sid, vec!["Be kind".into(), "No spam".into()]).await.unwrap();
    until("Ada is asked to agree", || w.ada.channels(w.sid.as_str()).must_agree).await;
    assert!(matches!(w.ada.send_text(&g, "hello", None).await, Err(ClientError::RulesFirst)));
    assert!(!w.owner.channels(w.sid.as_str()).must_agree);
    w.ada.agree_to_rules(&w.sid).await.unwrap();
    assert!(!w.ada.channels(w.sid.as_str()).must_agree);
    w.ada.send_text(&g, "hello", None).await.unwrap();
    w.owner.set_rules(&w.sid, vec!["Be kind".into()]).await.unwrap();
    until("asked again", || w.ada.channels(w.sid.as_str()).must_agree).await;
    let log = w.owner.audit_log(w.sid.as_str());
    assert!(log.iter().any(|r| r.kind == "automod_update") && log.iter().any(|r| r.kind == "rules_update"));
}

/// Discord's many invites: codes riding on the one Signal link. Someone
/// coming with a good code is let in by its maker's app, counting a use;
/// a used-up or expired code leaves them asking, as the plain link does.
#[tokio::test]
async fn invite_codes() {
    let w = world().await;
    let codes = |c: &Client| c.channels(w.sid.as_str()).invite_codes;
    let member = |who: &Client| w.owner.manifest(&w.sid).is_some_and(|m| m.is_member(&who.me()));
    let asking = |who: &Client| w.owner.join_requests(w.sid.as_str()).iter().any(|r| r.aci == who.me().0);
    assert!(w.owner.create_invite_code(&w.sid, None, None).await.is_err(), "the server's link has to be on");
    w.owner.set_invites(&w.sid, InviteMode::Approval).await.unwrap();
    until("the owner has a link", || w.owner.channels(w.sid.as_str()).invite_link.is_some()).await;
    let plain = w.owner.channels(w.sid.as_str()).invite_link.unwrap();

    let once = w.owner.create_invite_code(&w.sid, None, Some(1)).await.unwrap();
    assert_ne!(once, plain);
    let (back, carried) = guild_core::invite_code::split(&once);
    assert_eq!(back, plain, "the server's own link underneath");
    assert_eq!(carried.unwrap().by, w.owner.me());
    let v = codes(&w.owner);
    assert_eq!(v.len(), 1);
    assert!(v[0].mine && v[0].live && v[0].uses == 0 && v[0].max_uses == Some(1) && v[0].url.as_deref() == Some(once.as_str()));
    assert!(codes(&w.mobile).is_empty() || w.mobile.channels(w.sid.as_str()).permissions.iter().any(|p| p == "invite_members"));

    // Zed comes with it: the owner's app lets him in at once.
    let zed = client(&w.net.account("Zed")).await;
    let p = zed.preview_invite(&once).await.unwrap();
    assert!(p.approval && p.title == "Night Owls", "{p:?}");
    assert!(zed.join_by_link(&once).await.unwrap().requested);
    until("Zed is let in with the code", || member(&zed)).await;
    until("the use is counted", || codes(&w.owner)[0].uses == 1 && !codes(&w.owner)[0].live).await;
    until("Zed has the server", || zed.manifest(&w.sid).is_some()).await;
    assert!(zed.messages(&guild_core::ids::dm_group(&w.owner.me()).unwrap(), 10, None).is_empty(), "the note to the maker isn't a chat line");

    // Used up: Yan stays asking, for someone to let in by hand.
    let yan = client(&w.net.account("Yan")).await;
    assert!(yan.join_by_link(&once).await.unwrap().requested);
    until("the owner sees Yan asking", || asking(&yan)).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!member(&yan) && asking(&yan));

    // Expired: the same.
    let soon = w.owner.create_invite_code(&w.sid, Some(guild_core::ids::now_ms() + 150), None).await.unwrap();
    tokio::time::sleep(Duration::from_millis(250)).await;
    let xi = client(&w.net.account("Xi")).await;
    assert!(xi.join_by_link(&soon).await.unwrap().requested);
    until("the owner sees Xi asking", || asking(&xi)).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!member(&xi));

    // A good code still lets in the next person; others' links unaffected.
    let open = w.owner.create_invite_code(&w.sid, None, None).await.unwrap();
    let vic = client(&w.net.account("Vic")).await;
    vic.join_by_link(&open).await.unwrap();
    until("Vic is in", || member(&vic)).await;
    assert_eq!(codes(&w.owner).iter().find(|c| c.url.as_deref() == Some(open.as_str())).unwrap().uses, 1);

    // Only its maker, or someone who manages the server, deletes one.
    let code = codes(&w.owner).iter().find(|c| c.url.as_deref() == Some(open.as_str())).unwrap().code.clone();
    if !w.ada.channels(w.sid.as_str()).permissions.iter().any(|p| p == "manage_server") {
        assert!(w.ada.delete_invite_code(&w.sid, &code).await.is_err());
    }
    w.owner.delete_invite_code(&w.sid, &code).await.unwrap();
    assert!(codes(&w.owner).iter().all(|c| c.code != code));
    let log = w.owner.audit_log(w.sid.as_str());
    assert!(log.iter().any(|r| r.kind == "invite_create") && log.iter().any(|r| r.kind == "invite_delete"));

    // Resetting the server's link retires every code's link with it.
    w.owner.reset_invite_link(&w.sid).await.unwrap();
    until("new link", || w.owner.channels(w.sid.as_str()).invite_link.is_some_and(|l| l != plain)).await;
    let wes = client(&w.net.account("Wes")).await;
    assert!(wes.join_by_link(&soon).await.is_err(), "the old link is gone");
}

/// Invite links ride on the control group's Signal link. With approval,
/// someone who may invite lets askers in or turns them down; an open link
/// lets in everyone but the banned; a reset retires the old link.
#[tokio::test]
async fn invite_links() {
    let w = world().await;
    let control = w.owner.manifest(&w.sid).unwrap().control_group.id;
    let link = |c: &Client| c.channels(w.sid.as_str()).invite_link;
    let asking = |c: &Client, who: &Client| c.join_requests(w.sid.as_str()).iter().any(|r| r.aci == who.me().0);
    assert!(link(&w.owner).is_none());
    w.owner.set_invites(&w.sid, InviteMode::Approval).await.unwrap();
    until("the owner has a link", || link(&w.owner).is_some()).await;
    let url = link(&w.owner).unwrap();

    let zed = client(&w.net.account("Zed")).await;
    let p = zed.preview_invite(&url).await.unwrap();
    assert!(p.approval && !p.joined && !p.requested && p.title == "Night Owls" && p.description.is_empty(), "{p:?}");
    assert!(zed.join_by_link(&url).await.unwrap().requested);
    until("the owner sees Zed asking", || asking(&w.owner, &zed)).await;
    assert_eq!(w.owner.channels(w.sid.as_str()).join_requests, 1);
    w.owner.approve_join(&w.sid, &zed.me(), true).await.unwrap();
    until("Zed is in, with the server and its channels", || {
        zed.manifest(&w.sid).is_some_and(|m| m.members.contains_key(&zed.me())) && members_of(&w.net, &general(&w)).contains(&zed.me())
    })
    .await;
    assert!(w.owner.join_requests(w.sid.as_str()).is_empty());

    // Let in as an official-app user: channels, not the control group,
    // and the request doesn't linger.
    let ola = client(&w.net.account("Ola")).await;
    ola.join_by_link(&url).await.unwrap();
    until("the owner sees Ola asking", || asking(&w.owner, &ola)).await;
    w.owner.approve_join(&w.sid, &ola.me(), false).await.unwrap();
    until("Ola is in the channels only", || {
        let c = w.net.group(&control).unwrap();
        members_of(&w.net, &general(&w)).contains(&ola.me()) && !c.members.contains(&ola.me()) && !c.requesting.contains(&ola.me())
    })
    .await;

    let lou = client(&w.net.account("Lou")).await;
    lou.join_by_link(&url).await.unwrap();
    until("the owner sees Lou asking", || asking(&w.owner, &lou)).await;
    w.owner.deny_join(&w.sid, &lou.me()).await.unwrap();
    until("Lou is turned down", || w.owner.join_requests(w.sid.as_str()).is_empty()).await;
    assert!(!lou.preview_invite(&url).await.unwrap().requested);

    // Open: in on sight, except the banned.
    let eve = client(&w.net.account("Eve")).await;
    w.owner.ban(&w.sid, &eve.me()).await.unwrap();
    w.owner.set_invites(&w.sid, InviteMode::Open).await.unwrap();
    let kim = client(&w.net.account("Kim")).await;
    kim.join_by_link(&url).await.unwrap();
    eve.join_by_link(&url).await.unwrap();
    until("Kim is let in", || kim.manifest(&w.sid).is_some_and(|m| m.members.contains_key(&kim.me()))).await;
    until("Eve is turned down", || !w.net.group(&control).unwrap().requesting.contains(&eve.me())).await;
    assert!(!w.owner.manifest(&w.sid).unwrap().members.contains_key(&eve.me()));

    // Reset, then off.
    w.owner.reset_invite_link(&w.sid).await.unwrap();
    until("a new link", || link(&w.owner).is_some_and(|l| l != url)).await;
    assert!(lou.preview_invite(&url).await.is_err());
    let before_off = link(&w.owner).unwrap();
    w.owner.set_invites(&w.sid, InviteMode::Off).await.unwrap();
    until("the link is off", || w.net.group(&control).unwrap().invite_link.is_none()).await;
    assert!(link(&w.owner).is_none());
    assert!(w.owner.audit_log(w.sid.as_str()).iter().any(|r| r.kind == "invites_update"));

    // On again, it's the link it was: Signal keeps its password.
    w.owner.set_invites(&w.sid, InviteMode::Approval).await.unwrap();
    until("the link is on", || w.net.group(&control).unwrap().invite_link.is_some()).await;
    assert_eq!(w.net.group(&control).unwrap().invite_link.unwrap().url, before_off);
}

/// Channel permission overrides: a #rules channel only mods post in, and a
/// member who can't react somewhere.
#[tokio::test]
async fn channel_permission_overrides() {
    use guild_core::client::ClientError;
    let w = world().await;
    let ch = w.owner.create_channel(&w.sid, "rules", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    let g = w.owner.manifest(&w.sid).unwrap().channel(&ch).unwrap().group.id;
    let mods = w.owner.create_role(&w.sid, "Mods", 0x3366ff, Permissions::NONE, false).await.unwrap();
    w.owner.set_channel_override(&w.sid, &ch, OverrideTarget::Everyone, Permissions::NONE, Permissions::SEND_MESSAGES).await.unwrap();
    w.owner.set_channel_override(&w.sid, &ch, OverrideTarget::Role(mods.clone()), Permissions::SEND_MESSAGES, Permissions::NONE).await.unwrap();
    w.owner
        .set_channel_override(&w.sid, &ch, OverrideTarget::Member(w.ada.me()), Permissions::NONE, Permissions::ADD_REACTIONS)
        .await
        .unwrap();
    let view = |c: &Client| c.channels(w.sid.as_str()).categories.iter().flat_map(|k| k.channels.clone()).find(|v| v.id == ch.0);
    until("Ada sees a channel she can't post or react in", || view(&w.ada).is_some_and(|v| v.joined && !v.can_send && !v.can_react)).await;
    assert!(matches!(w.ada.send_text(&g, "hi", None).await, Err(ClientError::NoSend)));
    assert_eq!(view(&w.ada).unwrap().send_refusal.as_deref(), Some("You don't have permission to send messages in this channel."));
    let t = w.owner.send_text(&g, "Be kind.", None).await.unwrap();
    let r = MessageRef { group: g, author: w.owner.me(), sent_at: t };
    until("Ada gets the rule", || w.ada.messages(&g, 5, None).iter().any(|m| m.sent_at == t)).await;
    assert!(w.ada.react(&r, ReactionEmoji::Unicode("👍".into()), true).await.is_err());
    // The view lists them by name.
    let ov = w.owner.channel_overrides(&w.sid, &ch);
    assert_eq!(ov.len(), 3);
    assert!(ov.iter().any(|o| o.kind == "role" && o.name == "Mods" && o.allow == ["send_messages"]));

    // A Mod may post there.
    w.owner.set_role(&w.sid, &w.ada.me(), &mods, true).await.unwrap();
    until("Ada can post now", || view(&w.ada).is_some_and(|v| v.can_send && !v.can_react)).await;
    assert_eq!(view(&w.ada).unwrap().send_refusal, None);
    w.ada.send_text(&g, "Mods here.", None).await.unwrap();
    // Removing her override lets her react.
    w.owner.set_channel_override(&w.sid, &ch, OverrideTarget::Member(w.ada.me()), Permissions::NONE, Permissions::NONE).await.unwrap();
    until("Ada can react", || view(&w.ada).is_some_and(|v| v.can_react)).await;
    w.ada.react(&r, ReactionEmoji::Unicode("👍".into()), true).await.unwrap();
    assert!(w.owner.audit_log(w.sid.as_str()).iter().any(|a| a.kind == "channel_update" && a.detail.contains("permissions")));
}

/// @Role and @everyone: typed text that pings when its author may use it.
#[tokio::test]
async fn role_and_everyone_mentions() {
    use guild_core::client::RoleEdit;
    let w = world().await;
    let g = general(&w);
    let shift = w.owner.create_role(&w.sid, "Night Shift", 0xaa00ff, Permissions::NONE, false).await.unwrap();
    w.owner.edit_role(&w.sid, &shift, RoleEdit { mentionable: Some(true), ..Default::default() }).await.unwrap();
    w.owner.set_role(&w.sid, &w.ada.me(), &shift, true).await.unwrap();
    until("Mo can mention the role", || w.mobile.group_mention_names(&w.sid).contains(&"Night Shift".to_string())).await;
    assert!(!w.mobile.group_mention_names(&w.sid).contains(&"everyone".to_string()));
    assert_eq!(w.owner.group_mention_names(&w.sid)[..2], ["everyone".to_string(), "here".to_string()]);
    let pings = |c: &Client| c.channels(w.sid.as_str()).categories.iter().flat_map(|k| k.channels.clone()).find(|v| v.group == g.to_base64()).map(|v| v.mentions).unwrap_or(0);

    w.mobile.send_text(&g, "@Night Shift wake up", None).await.unwrap();
    until("Ada is pinged", || pings(&w.ada) == 1).await;
    let m = w.ada.messages(&g, 5, None).into_iter().find(|m| m.body.starts_with("@Night")).unwrap();
    assert!(m.mentions_me && m.group_mentions[0].name == "Night Shift" && m.group_mentions[0].color == Some(0xaa00ff));
    // Ada may not ping everyone; the owner may.
    w.ada.send_text(&g, "@everyone look", None).await.unwrap();
    w.owner.send_text(&g, "@everyone meeting", None).await.unwrap();
    until("Mo is pinged by the owner only", || {
        w.mobile.messages(&g, 10, None).iter().any(|m| m.body == "@everyone meeting") && w.mobile.messages(&g, 10, None).iter().any(|m| m.body == "@everyone look")
    })
    .await;
    assert_eq!(pings(&w.mobile), 1);
    let look = w.mobile.messages(&g, 10, None).into_iter().find(|m| m.body == "@everyone look").unwrap();
    assert!(!look.mentions_me && look.group_mentions.is_empty());
}

/// Server templates: the structure without the people.
#[tokio::test]
async fn server_templates() {
    let w = world().await;
    let o = &w.owner;
    let mods = o.create_role(&w.sid, "Mods", 0x3366ff, Permissions::KICK_MEMBERS, true).await.unwrap();
    let staff = o.create_category(&w.sid, "Staff").await.unwrap();
    let gated = o.create_channel(&w.sid, "mods-only", Some(staff.clone()), ChannelKind::Text, Visibility::Roles([mods.clone()].into())).await.unwrap();
    let ideas = o.create_channel(&w.sid, "ideas", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    o.edit_channel(&w.sid, &ideas, ChannelEdit { forum: Some(true), tags: Some(vec!["bug".into()]), slowmode: Some(30), ..Default::default() }).await.unwrap();
    o.set_channel_override(&w.sid, &ideas, OverrideTarget::Role(mods.clone()), Permissions::NONE, Permissions::ADD_REACTIONS).await.unwrap();
    o.set_channel_override(&w.sid, &ideas, OverrideTarget::Member(w.ada.me()), Permissions::NONE, Permissions::SEND_MESSAGES).await.unwrap();
    o.set_automod(&w.sid, vec!["darn".into()], [mods.clone()].into()).await.unwrap();
    o.set_rules(&w.sid, vec!["Be kind".into()]).await.unwrap();
    o.set_role(&w.sid, &w.ada.me(), &mods, true).await.unwrap();

    assert!(w.mobile.export_template(&w.sid).is_err(), "needs manage_server");
    let json = o.export_template(&w.sid).unwrap();
    assert!(!json.contains(&w.ada.me().0), "no people in a template");
    assert!(w.ada.create_server_from_template("{}", None).await.is_err());

    let copy = w.ada.create_server_from_template(&json, Some("Night Owls II")).await.unwrap();
    let (a, b) = (o.manifest(&w.sid).unwrap(), w.ada.manifest(&copy).unwrap());
    assert_eq!((b.name.as_str(), &b.owner), ("Night Owls II", &w.ada.me()));
    assert_eq!(b.members.len(), 1);
    assert_ne!(a.control_group.id, b.control_group.id);
    assert_eq!(b.roles.iter().map(|r| &r.name).collect::<Vec<_>>(), a.roles.iter().map(|r| &r.name).collect::<Vec<_>>());
    let names = |m: &Manifest| m.channels.iter().map(|c| c.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&a), names(&b));
    for (x, y) in a.channels.iter().zip(b.channels.iter()) {
        assert_ne!(x.group.id, y.group.id, "every channel gets its own new group");
        assert_eq!((&x.visibility, x.category.as_ref(), x.forum, &x.tags, x.slowmode), (&y.visibility, y.category.as_ref(), y.forum, &y.tags, y.slowmode));
    }
    let id = b.channels.iter().find(|c| c.name == "ideas").unwrap();
    assert_eq!(id.overrides, vec![Override { target: OverrideTarget::Role(mods.clone()), allow: Permissions::NONE, deny: Permissions::ADD_REACTIONS }]);
    assert!(b.channels.iter().any(|c| c.name == "mods-only" && c.category == Some(staff.clone())));
    assert_eq!((b.rules.clone(), b.rules_rev), (vec!["Be kind".to_string()], 1));
    assert_eq!(b.automod.words, ["darn"]);
    let _ = gated;
    // Its groups are real and ours to run.
    until("Ada is in each new group", || b.channels.iter().all(|c| members_of(&w.net, &c.group.id).contains(&w.ada.me()))).await;
}

/// Profile cards: Signal's About, its emoji and photo.
#[tokio::test]
async fn profiles_and_photos() {
    let w = world().await;
    let photo = draw_emoji(64, 0x335577, Face::Eyes);
    w.net.set_profile(&w.ada_b, Some("Night owl"), Some("🦉"), Some(photo.clone()));
    let p = w.owner.profile(&w.ada.me()).await;
    assert_eq!((p.name.as_str(), p.profile_name.as_str(), p.about.as_str(), p.about_emoji.as_str(), p.has_avatar), ("Ada", "Ada", "Night owl", "🦉", true));
    assert_eq!(w.owner.avatar(&w.ada.me()).await.as_deref(), Some(&photo));
    let mo = w.owner.profile(&w.mobile.me()).await;
    assert!(!mo.has_avatar && mo.about.is_empty());
    assert!(w.owner.avatar(&w.mobile.me()).await.is_none());
    // Server nicknames win for the name; the profile name stays.
    w.owner.set_member_nickname(&w.sid, &w.ada.me(), Some("Captain".into())).await.unwrap();
    assert_eq!(w.owner.profile(&w.ada.me()).await.profile_name, "Ada");
}

/// "My Profile": we set our own Signal profile. Others see the new name
/// and photo, our other device is told to fetch it again (Signal's "fetch
/// latest: local profile") and does, and Signal's rules are checked first.
#[tokio::test]
async fn setting_my_own_profile() {
    use guild_core::my_profile::{jpeg_info, MyProfileView, PhotoEdit, ProfileEdit, SquareCrop};
    let w = world().await;
    // Our profile unread (here: a backend without profiles): no form to
    // fill, rather than an empty one that would save blanks.
    let offline = Client::start(Arc::new(Offline(Aci::new("offline-me"))), opts()).await;
    assert!(offline.my_profile().await.is_err());
    let ada2_b = w.net.link_device(&w.ada_b);
    let ada2 = client(&ada2_b).await;
    let mut ada2_changes = ada2.subscribe();
    // The owner has Ada's old profile, photo and all.
    w.net.set_profile(&w.ada_b, Some("Night owl"), Some("🦉"), Some(draw_emoji(64, 0x335577, Face::Eyes)));
    assert_eq!(w.owner.profile(&w.ada.me()).await.profile_name, "Ada");
    assert!(w.owner.avatar(&w.ada.me()).await.is_some());

    let picture = draw_emoji(900, 0xAA3366, Face::Smile);
    let edit = ProfileEdit {
        given_name: " Ada ".into(),
        family_name: "Lovelace".into(),
        about: "Analytical engines".into(),
        about_emoji: "⚙️".into(),
        photo: PhotoEdit::Set { image: picture, crop: Some(SquareCrop { x: 0.1, y: 0.1, size: 0.8 }) },
    };
    w.ada.set_my_profile(edit).await.unwrap();
    assert_eq!(w.net.profile_writes(), 1);

    // Here, at once: our name everywhere, the photo Signal got, the form.
    assert_eq!(w.ada.display_name(&w.ada.me()), "Ada Lovelace");
    let in_list = |c: &Client, who: &Aci| c.members(w.sid.as_str()).sections.iter().flat_map(|s| s.members.clone()).find(|m| m.aci == who.0).map(|m| m.name);
    assert_eq!(in_list(&w.ada, &w.ada.me()).as_deref(), Some("Ada Lovelace"));
    let mine = w.ada.my_profile().await.unwrap();
    let want = MyProfileView { given_name: "Ada".into(), family_name: "Lovelace".into(), about: "Analytical engines".into(), about_emoji: "⚙️".into(), has_avatar: true };
    assert_eq!(mine, want);
    let photo = w.ada.avatar(&w.ada.me()).await.unwrap();
    let info = jpeg_info(&photo).unwrap();
    assert_eq!((info.width, info.height, info.clean), (640, 640, true), "720 px of crop, scaled to 640, metadata-free");

    // Someone else: the new name (in their member list too) and photo,
    // though they had the old ones.
    until("the owner sees Ada's new name", || w.owner.display_name(&w.ada.me()) == "Ada Lovelace").await;
    assert_eq!(in_list(&w.owner, &w.ada.me()).as_deref(), Some("Ada Lovelace"));
    let p = w.owner.profile(&w.ada.me()).await;
    assert_eq!((p.profile_name.as_str(), p.about.as_str(), p.about_emoji.as_str(), p.has_avatar), ("Ada Lovelace", "Analytical engines", "⚙️", true));
    assert_eq!(w.owner.avatar(&w.ada.me()).await.as_deref(), Some(&*photo));
    // On the official app it's simply a new profile.
    assert!(w.linus.drain().iter().any(|e| matches!(e, BackendEvent::Contact { contact } if contact.aci == w.ada.me() && contact.name == "Ada Lovelace")));

    // Ada's other device fetches it again and says so.
    until("Ada's other device has her new name", || ada2.display_name(&ada2.me()) == "Ada Lovelace").await;
    assert_eq!(ada2.my_profile().await.unwrap(), want);
    assert_eq!(ada2.avatar(&ada2.me()).await.as_deref(), Some(&*photo));
    let mut told = false;
    while let Ok(c) = ada2_changes.try_recv() {
        told |= c == guild_core::Change::Profile { who: ada2.me() };
    }
    assert!(told, "the other device's apps hear to drop our old photo");

    // Keep the photo while changing the rest; then remove it.
    w.ada.set_my_profile(ProfileEdit { given_name: "Ada".into(), about: "Notes on the engine".into(), ..Default::default() }).await.unwrap();
    assert_eq!(w.ada.display_name(&w.ada.me()), "Ada");
    let kept = w.ada.my_profile().await.unwrap();
    assert_eq!((kept.family_name.as_str(), kept.about.as_str(), kept.about_emoji.as_str(), kept.has_avatar), ("", "Notes on the engine", "", true));
    w.ada.set_my_profile(ProfileEdit { given_name: "Ada".into(), photo: PhotoEdit::Remove, ..Default::default() }).await.unwrap();
    assert!(w.ada.avatar(&w.ada.me()).await.is_none());
    until("Ada's other device drops the photo", || ada2.display_name(&ada2.me()) == "Ada").await;
    until_async("…and has no photo", || async { ada2.avatar(&ada2.me()).await.is_none() }).await;
    assert_eq!(w.net.profile_writes(), 3);

    // Signal's rules: nothing is written when they aren't met.
    let bad = [
        (ProfileEdit::default(), "Enter a first name: Signal needs one."),
        (ProfileEdit { given_name: "A".repeat(27), ..Default::default() }, "First name is too long: Signal allows 26 characters."),
        (ProfileEdit { given_name: "Ada".into(), about: "x".repeat(141), ..Default::default() }, "About is too long: Signal allows 140 characters."),
        (ProfileEdit { given_name: "Ada".into(), about_emoji: "ok".into(), ..Default::default() }, "About's emoji must be a single emoji."),
        (
            ProfileEdit { given_name: "Ada".into(), photo: PhotoEdit::Set { image: b"%PDF-1.7".to_vec(), crop: None }, ..Default::default() },
            "That picture isn't a JPEG, PNG, WebP or GIF.",
        ),
    ];
    for (edit, why) in bad {
        let err = w.ada.set_my_profile(edit).await.unwrap_err();
        assert!(matches!(err, guild_core::ClientError::Invalid(_)), "{err:?}");
        assert_eq!(err.to_string(), why);
    }
    assert_eq!(w.net.profile_writes(), 3);
    assert_eq!(w.ada.display_name(&w.ada.me()), "Ada");
}

/// Presence (opt-in) and custom status over the control group.
#[tokio::test]
async fn presence_and_custom_status() {
    use guild_core::presence::PresenceState;
    let w = world().await;
    let seen = |c: &Client, who: &Client| {
        c.members(w.sid.as_str()).sections.iter().flat_map(|s| s.members.clone()).find(|m| m.aci == who.me().0).unwrap()
    };
    assert_eq!(seen(&w.owner, &w.ada).presence, "", "not shared by default");
    w.ada.set_share_presence(true).await;
    until("the owner sees Ada online", || seen(&w.owner, &w.ada).presence == "online").await;
    w.ada.set_presence(PresenceState::Dnd).await;
    w.ada.set_custom_status(Some("Coding".into()), Some("🧑‍💻".into()), Some(now_ms() + 3_600_000)).await;
    until("busy, coding", || {
        let m = seen(&w.owner, &w.ada);
        m.presence == "dnd" && m.status_text.as_deref() == Some("Coding") && m.status_emoji.as_deref() == Some("🧑‍💻")
    })
    .await;
    assert_eq!(seen(&w.ada, &w.ada).presence, "dnd", "we see our own");
    // A status without sharing presence.
    w.mobile.set_custom_status(Some("On a train".into()), None, None).await;
    until("Mo's status, no presence", || {
        let m = seen(&w.owner, &w.mobile);
        m.presence.is_empty() && m.status_text.as_deref() == Some("On a train")
    })
    .await;
    // Closing the app: offline, while the choice stays.
    w.ada.go_offline().await;
    until("Ada offline", || seen(&w.owner, &w.ada).presence == "offline").await;
    assert_eq!(w.ada.my_presence().state, PresenceState::Dnd);
    // Clearing the status and stopping sharing.
    w.ada.set_custom_status(None, None, None).await;
    w.ada.set_share_presence(false).await;
    until("nothing shown", || {
        let m = seen(&w.owner, &w.ada);
        m.presence.is_empty() && m.status_text.is_none()
    })
    .await;
}

/// Animated emoji: APNG or animated WebP stickers, flagged for players.
#[tokio::test]
async fn animated_emoji() {
    let w = world().await;
    let png = draw_emoji(32, 0x884422, Face::Eyes);
    let chunk = |t: &[u8], d: &[u8]| [&(d.len() as u32).to_be_bytes()[..], t, d, &[0; 4]].concat();
    let apng = [&png[..8], &chunk(b"IHDR", &[0; 13]), &chunk(b"acTL", &[0; 8]), &png[8..]].concat();
    let gif = b"GIF89a\x01\x00\x01\x00".to_vec();
    let e = |name: &str, image: Vec<u8>| NewEmoji { name: name.into(), image, fallback: "🦉".into() };
    assert!(w.owner.upload_emoji(&w.sid, vec![e("gif", gif)]).await.is_err(), "GIFs need converting");
    w.owner.upload_emoji(&w.sid, vec![e("spin", apng), e("still", png)]).await.unwrap();
    until("Ada knows which one moves", || w.ada.animated_emoji(&w.sid).into_iter().collect::<Vec<_>>() == ["spin"]).await;
}

/// History for new members: a channel's past, shared by its admin and
/// readable only by the newcomer, marked as imported.
#[tokio::test]
async fn history_for_new_members() {
    use guild_core::backend::{Backend, OutgoingMessage};
    let w = world().await;
    let g = general(&w);
    for i in 0..3 {
        w.owner.send_text(&g, &format!("old {i}"), None).await.unwrap();
    }
    w.ada_b.send(&g, OutgoingMessage { body: "gone soon".into(), expire_timer: Some(3600), ..Default::default() }).await.unwrap();
    until("the owner has all four", || w.owner.messages(&g, 10, None).len() >= 4).await;

    let zed = client(&w.net.account("Zed")).await;
    w.owner.invite(&w.sid, &zed.me(), true).await.unwrap();
    until("Zed gets the old messages, marked as shared", || {
        zed.messages(&g, 10, None).iter().filter(|m| m.body.starts_with("old ") && m.imported).count() == 3
    })
    .await;
    assert!(!zed.messages(&g, 10, None).iter().any(|m| m.body == "gone soon"), "disappearing messages aren't shared");
    w.owner.send_text(&g, "new", None).await.unwrap();
    until("new ones come through Signal", || zed.messages(&g, 10, None).iter().any(|m| m.body == "new" && !m.imported)).await;
    assert!(zed.channels(w.sid.as_str()).categories.iter().flat_map(|k| &k.channels).all(|c| c.unread <= 1), "history isn't unread");
    assert!(w.ada.messages(&g, 10, None).iter().all(|m| !m.imported), "Ada had it all already");
}

/// A newly linked device gets the channels' past too, and our own devices
/// answer each other even where we run no channel.
#[tokio::test]
async fn history_on_a_newly_linked_device() {
    use guild_core::backend::{Backend, OutgoingMessage};
    let w = world().await;
    let g = general(&w);
    for i in 0..3 {
        w.ada.send_text(&g, &format!("mine {i}"), None).await.unwrap();
    }
    until("the owner has them", || w.owner.messages(&g, 10, None).len() >= 3).await;
    let ada2 = client(&w.net.link_device(&w.ada_b)).await;
    until("the new device gets the channel's past", || ada2.messages(&g, 10, None).iter().filter(|m| m.imported).count() == 3).await;

    // With the owner gone, Ada's first device still answers her own. (The
    // second goes too: with no data folders, both would write the answer
    // to the same temp file.)
    w.owner_b.close();
    ada2.shutdown();
    let dev3 = w.net.link_device(&w.ada_b);
    let (secret, key) = guild_core::history::new_key().unwrap();
    let control_g = w.ada.manifest(&w.sid).unwrap().control_group.id;
    // Named apart from other test processes' answers in the temp folder.
    let asked = format!("own-device-{}", uuid_like());
    let ask = ControlEvent::HistoryRequest { groups: vec![g], id: asked.clone(), key, before: u64::MAX };
    for body in control::encode(&ask) {
        dev3.send(&control_g, OutgoingMessage { body, ..Default::default() }).await.unwrap();
    }
    let re = std::cell::RefCell::new(control::Reassembler::default());
    let answer = std::cell::RefCell::new(None);
    until("an answer", || {
        for ev in dev3.drain() {
            if let BackendEvent::Message { author, body, attachments, .. } = ev {
                if let Ok(Some(ControlEvent::HistoryRef { groups, id, key, .. })) = re.borrow_mut().push(&author, &body, 0) {
                    *answer.borrow_mut() = Some((author, groups, id, key, attachments));
                }
            }
        }
        answer.borrow().is_some()
    })
    .await;
    let (from, groups, id, theirs, atts) = answer.into_inner().unwrap();
    assert_eq!((from, groups, &id), (w.ada.me(), vec![g], &asked));
    let bytes = dev3.attachment(&atts[0].id).await.unwrap();
    let chans = guild_core::history::open(&secret, &theirs, &id, &bytes).unwrap();
    let bodies: Vec<&str> = chans[0].items.iter().map(|i| i.body.as_str()).collect();
    assert_eq!(bodies, ["mine 0", "mine 1", "mine 2"]);
}

/// Media channels: a forum of image and video posts, shown with a cover.
/// Age-restricted channels: each app asks once before showing them.
#[tokio::test]
async fn media_and_age_restricted_channels() {
    let w = world().await;
    let ch = w.owner.create_channel(&w.sid, "art", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    w.owner.edit_channel(&w.sid, &ch, ChannelEdit { media: Some(true), tags: Some(vec!["sketch".into()]), ..Default::default() }).await.unwrap();
    let g = w.owner.manifest(&w.sid).unwrap().channel(&ch).unwrap().group.id;
    let view = |c: &Client, id: &ChannelId| c.channels(w.sid.as_str()).categories.iter().flat_map(|k| k.channels.clone()).find(|v| v.id == id.0);
    until("Ada sees a media channel", || view(&w.ada, &ch).is_some_and(|v| v.kind == "media" && v.can_send)).await;
    assert!(w.ada.create_post(&g, "Words only", "", &[]).await.is_err(), "media posts need media");
    assert!(w.ada.send_text(&g, "hi", None).await.is_err());
    let dir = std::env::temp_dir().join(format!("sg-media-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let png = dir.join("owl.png");
    std::fs::write(&png, draw_emoji(64, 0x3D5AFE, Face::Star)).unwrap();
    let txt = dir.join("notes.txt");
    std::fs::write(&txt, "not a picture").unwrap();
    assert!(w.ada.create_media_post(&g, "Notes", "", &[], txt.to_str().unwrap()).await.is_err());
    let post = w.ada.create_media_post(&g, "Owl", "first try", &["sketch".into()], png.to_str().unwrap()).await.unwrap();
    until("the owner sees it with its cover", || {
        w.owner.threads(&g).first().is_some_and(|t| t.id == post && t.tags == ["sketch"] && t.cover.as_ref().is_some_and(|a| a.content_type == "image/png"))
    })
    .await;

    let late = w.owner.create_channel(&w.sid, "late-night", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    w.owner.edit_channel(&w.sid, &late, ChannelEdit { age_restricted: Some(true), ..Default::default() }).await.unwrap();
    let lg = w.owner.manifest(&w.sid).unwrap().channel(&late).unwrap().group.id;
    until("Ada is in it, behind the gate", || view(&w.ada, &late).is_some_and(|v| v.joined && v.age_restricted && v.age_gate)).await;
    // The owner is behind it too until they say they're old enough: the
    // gate shows instead of the composer, and core refuses as it does.
    assert!(matches!(w.owner.send_text(&lg, "too soon", None).await, Err(guild_core::client::ClientError::AgeGate)));
    w.owner.confirm_age();
    w.owner.send_text(&lg, "grown-up talk", None).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(w.ada.messages(&lg, 10, None).is_empty(), "nothing shows before she confirms");
    w.ada.confirm_age();
    assert!(view(&w.ada, &late).is_some_and(|v| !v.age_gate));
    until("then it shows", || w.ada.messages(&lg, 10, None).iter().any(|m| m.body == "grown-up talk")).await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// Invite link limits: it stops letting people in after its uses or its
/// expiry, and goes off on Signal too.
#[tokio::test]
async fn invite_link_expiry_and_max_uses() {
    let w = world().await;
    let control = w.owner.manifest(&w.sid).unwrap().control_group.id;
    let tree = |c: &Client| c.channels(w.sid.as_str());
    w.owner.set_invites(&w.sid, InviteMode::Open).await.unwrap();
    assert!(w.owner.set_invite_limits(&w.sid, None, Some(0)).await.is_err());
    assert!(w.owner.set_invite_limits(&w.sid, Some(1), None).await.is_err());
    w.owner.set_invite_limits(&w.sid, None, Some(1)).await.unwrap();
    until("the owner has a live link", || tree(&w.owner).invite_link.is_some() && tree(&w.owner).invite_live).await;
    let url = tree(&w.owner).invite_link.unwrap();

    let kim = client(&w.net.account("Kim")).await;
    kim.join_by_link(&url).await.unwrap();
    until("Kim is let in", || kim.manifest(&w.sid).is_some_and(|m| m.members.contains_key(&kim.me()))).await;
    until("one use and it's spent", || {
        let t = tree(&w.owner);
        t.invite_uses == 1 && !t.invite_live && t.invite_link.is_none() && w.net.group(&control).unwrap().invite_link.is_none()
    })
    .await;
    assert!(kim.manifest(&w.sid).unwrap().invite_limits.used_up());

    // A fresh limit, by time this once: it runs out. (Wall-clock time, with
    // no clock to wind on: long enough to see the link back first, even on
    // a busy machine.)
    let soon = guild_core::ids::now_ms() + 2_000;
    w.owner.set_invite_limits(&w.sid, Some(soon), None).await.unwrap();
    until("the link is back", || w.net.group(&control).unwrap().invite_link.is_some() && tree(&w.owner).invite_live).await;
    until("past its time, it's off on Signal", || w.net.group(&control).unwrap().invite_link.is_none() && !tree(&w.owner).invite_live).await;
    assert_eq!(tree(&w.owner).invites, "open", "the mode stays; the link doesn't");
}

/// Onboarding: questions whose answers give roles and follow channels;
/// required ones hold posting. Answers can't give powers.
#[tokio::test]
async fn onboarding_questions() {
    use guild_core::client::ClientError;
    let w = world().await;
    let g = general(&w);
    let artist = w.owner.create_role(&w.sid, "Artist", 0xFF6B6B, Permissions::NONE, false).await.unwrap();
    let helper = w.owner.create_role(&w.sid, "Helper", 0x3D5AFE, Permissions::KICK_MEMBERS, false).await.unwrap();
    let club = w.owner.create_channel_opt_in(&w.sid, "art-club", None, ChannelKind::Text, Visibility::Everyone, true).await.unwrap();
    let q = |roles: Vec<RoleId>| {
        vec![OnboardingQuestion {
            id: "why".into(),
            title: "What brings you here?".into(),
            multiple: true,
            required: true,
            options: vec![
                OnboardingOption { id: "art".into(), label: "Art".into(), roles, channels: vec![club.clone()], ..Default::default() },
                OnboardingOption { id: "chat".into(), label: "Just chatting".into(), ..Default::default() },
            ],
        }]
    };
    assert!(w.owner.set_onboarding(&w.sid, q(vec![helper.clone()])).await.is_err(), "no picking moderation powers");
    w.owner.set_onboarding(&w.sid, q(vec![artist.clone()])).await.unwrap();
    until("Ada must answer first", || w.ada.channels(w.sid.as_str()).must_onboard).await;
    assert!(matches!(w.ada.send_text(&g, "hi", None).await, Err(ClientError::OnboardFirst)));
    assert!(w.ada.answer_onboarding(&w.sid, Default::default()).await.is_err(), "required");

    w.ada.answer_onboarding(&w.sid, [("why".to_string(), vec!["art".to_string()])].into()).await.unwrap();
    let has = |c: &Client, r: &RoleId| c.manifest(&w.sid).unwrap().members[&w.ada.me()].roles.contains(r);
    let follows = |c: &Client| c.manifest(&w.sid).unwrap().members[&w.ada.me()].follows.contains(&club);
    until("the owner sees Ada as an artist in the art club", || has(&w.owner, &artist) && follows(&w.owner)).await;
    let o = w.ada.onboarding(&w.sid);
    assert!(o.done && o.questions[0].options[0].selected && o.questions[0].options[0].roles == ["Artist"]);
    w.ada.send_text(&g, "hi", None).await.unwrap();

    // Changing answers takes the role and the channel back.
    w.ada.answer_onboarding(&w.sid, [("why".to_string(), vec!["chat".to_string()])].into()).await.unwrap();
    until("Artist and the club are gone", || !has(&w.owner, &artist) && !follows(&w.owner)).await;
    // Answers don't let her take other roles.
    assert!(w.ada.set_role(&w.sid, &w.ada.me(), &helper, true).await.is_err());
}

/// Following an announcement channel into another server: the follower's
/// app passes new posts on, headed by where they came from.
#[tokio::test]
async fn follow_announcements_into_another_server() {
    let w = world().await;
    let news = w.owner.create_channel(&w.sid, "news", None, ChannelKind::Announcement, Visibility::Everyone).await.unwrap();
    let ng = w.owner.manifest(&w.sid).unwrap().channel(&news).unwrap().group.id;
    let g = general(&w);
    let place = w.ada.create_server("Ada's Place", None).await.unwrap();
    w.ada.invite(&place, &w.mobile.me(), true).await.unwrap();
    let pg = w.ada.manifest(&place).unwrap().channels[0].group.id;
    let pc = w.ada.manifest(&place).unwrap().channels[0].id.clone();
    until("Ada is in #news and Mo in Ada's Place", || {
        members_of(&w.net, &ng).contains(&w.ada.me()) && members_of(&w.net, &pg).contains(&w.mobile.me())
    })
    .await;
    // The network has them in; Ada's app knows a moment later.
    let targets = |g: &GroupId| w.ada.follow_targets(g).iter().map(|t| t.2.clone()).collect::<Vec<_>>();
    until("Ada can follow #news into her place", || targets(&ng) == ["Ada's Place #general"]).await;
    assert!(w.ada.follow_targets(&g).is_empty(), "only announcement channels");
    // Core decides where Follow shows; the apps only ask (no check of their own).
    assert!(w.ada.follow_targets(&GroupId([7; 32])).is_empty(), "nor a chat outside our servers (Home's)");
    assert!(w.ada.follow_into(&g, &place, &pc).await.is_err());
    w.owner.send_text(&ng, "Before the follow", None).await.unwrap();
    until("Ada has it", || w.ada.messages(&ng, 10, None).iter().any(|m| m.body == "Before the follow")).await;
    let id = w.ada.follow_into(&ng, &place, &pc).await.unwrap();
    assert!(w.ada.follow_into(&ng, &place, &pc).await.is_err(), "once per channel pair");
    assert!(w.ada.follow_targets(&ng).is_empty(), "already followed there");
    until("Mo sees the follow", || w.mobile.channel_follows(&place).iter().any(|f| f.id == id && f.source == "Night Owls #news" && f.by == "Ada")).await;

    let big = w.owner.send_text(&ng, "Big news!", None).await.unwrap();
    until("Mo gets it in Ada's Place, headed by its source", || {
        w.mobile.messages(&pg, 10, None).iter().any(|m| m.body == "Big news!" && m.crosspost.as_deref() == Some("Night Owls #news · Owner"))
    })
    .await;
    assert!(!w.mobile.messages(&pg, 10, None).iter().any(|m| m.body.contains("Before the follow")), "only posts after the follow");
    // One in the same millisecond comes after it too.
    let since = w.ada.manifest(&place).unwrap().channel_follows[0].since;
    w.owner_b.send(&ng, OutgoingMessage { body: "On the dot".into(), sent_at: Some(since), ..Default::default() }).await.unwrap();
    until("that one's passed on", || w.mobile.messages(&pg, 10, None).iter().any(|m| m.body == "On the dot")).await;

    // Edits and deletes of the post follow it, as on Discord.
    w.owner.edit_message(&ng, big, "Bigger news!").await.unwrap();
    until("Mo sees the copy edited", || {
        w.mobile.messages(&pg, 10, None).iter().any(|m| m.body == "Bigger news!" && m.edited && m.crosspost.as_deref() == Some("Night Owls #news · Owner"))
    })
    .await;
    assert!(!w.mobile.messages(&pg, 10, None).iter().any(|m| m.body == "Big news!"));
    let oops = w.owner.send_text(&ng, "Wrong channel, sorry", None).await.unwrap();
    until("passed on", || w.mobile.messages(&pg, 10, None).iter().any(|m| m.body == "Wrong channel, sorry")).await;
    w.owner.delete_message(&ng, oops).await.unwrap();
    until("Mo sees the copy deleted", || {
        let ms = w.mobile.messages(&pg, 10, None);
        !ms.iter().any(|m| m.body == "Wrong channel, sorry") && ms.iter().any(|m| m.deleted && m.author == w.ada.me().0)
    })
    .await;
    assert!(w.mobile.messages(&pg, 10, None).iter().any(|m| m.body == "Bigger news!"), "only that one");

    // The announcer following their own channel: their own app passes it on.
    let other = w.owner.create_server("Owl Annex", None).await.unwrap();
    w.owner.invite(&other, &w.mobile.me(), true).await.unwrap();
    let (og, oc) = {
        let m = w.owner.manifest(&other).unwrap();
        (m.channels[0].group.id, m.channels[0].id.clone())
    };
    until("Mo is in the annex", || members_of(&w.net, &og).contains(&w.mobile.me())).await;
    w.owner.follow_into(&ng, &other, &oc).await.unwrap();
    w.owner.send_text(&ng, "From the top", None).await.unwrap();
    until("Mo gets the owner's own post in the annex", || {
        w.mobile.messages(&og, 10, None).iter().any(|m| m.body == "From the top" && m.crosspost.as_deref() == Some("Night Owls #news · Owner"))
    })
    .await;

    // Deleted while the copy is still uploading: the change finds no copy
    // yet, so the copy is deleted once it's sent.
    w.net.set_upload_delay(Duration::from_millis(400));
    let file = std::env::temp_dir().join(format!("sg-follow-{}.txt", uuid_like()));
    std::fs::write(&file, b"slides").unwrap();
    let slow = w.owner.send_attachment(&ng, file.to_str().unwrap(), "Slides attached").await.unwrap();
    until("Ada's app has the post (and is passing it on)", || w.ada.messages(&ng, 10, None).iter().any(|m| m.body == "Slides attached")).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    w.owner.delete_message(&ng, slow).await.unwrap();
    until("the copy arrives", || w.net.log().iter().any(|(g, _, b)| *g == pg && b.ends_with("\nSlides attached"))).await;
    until("and is deleted", || w.mobile.messages(&pg, 10, None).iter().any(|m| m.deleted && m.author == w.ada.me().0 && m.sent_at > slow)).await;
    assert!(!w.mobile.messages(&pg, 10, None).iter().any(|m| m.body == "Slides attached"));
    w.net.set_upload_delay(Duration::ZERO);
    let _ = std::fs::remove_file(&file);

    w.ada.unfollow(&place, &id).await.unwrap();
    w.owner.send_text(&ng, "After unfollowing", None).await.unwrap();
    until("Ada has that one", || w.ada.messages(&ng, 10, None).iter().any(|m| m.body == "After unfollowing")).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!w.mobile.messages(&pg, 10, None).iter().any(|m| m.body.contains("After unfollowing")));
}

/// A follower with our app on two devices: the follow's own device passes
/// each post on, and the other only covers for it while it's away, so the
/// post arrives once. Coming back, the first device doesn't repeat what the
/// other covered.
#[tokio::test]
async fn follows_pass_on_once_across_devices() {
    let w = world().await;
    let dir = std::env::temp_dir().join(format!("sg-test-follow-{}", uuid_like()));
    let fay_b = w.net.account("Fay");
    let fay_opts = || ClientOptions { data_dir: Some(dir.clone()), ..opts() };
    let fay = Client::start(Arc::new(fay_b.clone()), fay_opts()).await;
    let news = w.owner.create_channel(&w.sid, "news", None, ChannelKind::Announcement, Visibility::Everyone).await.unwrap();
    let ng = w.owner.manifest(&w.sid).unwrap().channel(&news).unwrap().group.id;
    w.owner.invite(&w.sid, &fay.me(), true).await.unwrap();
    until("Fay has the Night Owls manifest", || fay.manifest(&w.sid).is_some_and(|m| m.channel(&news).is_some())).await;
    let den = fay.create_server("Fay's Den", None).await.unwrap();
    fay.invite(&den, &w.mobile.me(), true).await.unwrap();
    let (dg, dc) = {
        let m = fay.manifest(&den).unwrap();
        (m.channels[0].group.id, m.channels[0].id.clone())
    };
    until("Fay is in #news and Mo in the den", || members_of(&w.net, &ng).contains(&fay.me()) && members_of(&w.net, &dg).contains(&w.mobile.me())).await;
    until("Fay can follow #news", || !fay.follow_targets(&ng).is_empty()).await;
    let id = fay.follow_into(&ng, &den, &dc).await.unwrap();
    let fay2 = client(&w.net.link_device(&fay_b)).await;
    until("Fay's second device knows both servers and the follow", || {
        fay2.manifest(&w.sid).is_some() && fay2.channel_follows(&den).iter().any(|f| f.id == id)
    })
    .await;
    let copies = |text: &str| w.mobile.messages(&dg, 50, None).iter().filter(|m| m.body == text && m.crosspost.is_some()).count();
    let settled = || tokio::time::sleep(Duration::from_millis(1200));

    w.owner.send_text(&ng, "Both devices on", None).await.unwrap();
    until("Mo gets it", || copies("Both devices on") == 1).await;
    settled().await;
    assert_eq!(copies("Both devices on"), 1, "the second device saw the first's copy and held back");

    // The first device goes away: the second covers, once.
    fay.shutdown();
    drop(fay);
    w.owner.send_text(&ng, "Laptop asleep", None).await.unwrap();
    until("the second device covers", || copies("Laptop asleep") == 1).await;
    // A post fixed while the cover waits goes out as it is by then.
    let typo = w.owner.send_text(&ng, "Fixed in tine", None).await.unwrap();
    w.owner.edit_message(&ng, typo, "Fixed in time").await.unwrap();
    until("the second device passes on the fixed post", || copies("Fixed in time") == 1).await;
    assert_eq!(copies("Fixed in tine"), 0);
    let gone = w.owner.send_text(&ng, "Never mind", None).await.unwrap();
    w.owner.delete_message(&ng, gone).await.unwrap();
    // Back again (the same install): it hears the post late, sees the
    // other device's copy and leaves it.
    let fay = Client::start(Arc::new(fay_b.clone()), fay_opts()).await;
    until("the first device caught up", || fay.messages(&dg, 50, None).iter().any(|m| m.body == "Laptop asleep")).await;
    settled().await;
    assert_eq!(copies("Laptop asleep"), 1, "not passed on twice");
    assert_eq!(copies("Fixed in time"), 1);
    assert_eq!(copies("Never mind"), 0, "deleted, so not passed on (or deleted again)");
    let normal = w.owner.send_text(&ng, "Back to normal", None).await.unwrap();
    until("Mo gets the next one", || copies("Back to normal") == 1).await;
    settled().await;
    assert_eq!(copies("Back to normal"), 1);

    // An edit and a delete with both devices on: each done once.
    w.owner.edit_message(&ng, normal, "Back to normal, mostly").await.unwrap();
    until("Mo sees the copy edited", || copies("Back to normal, mostly") == 1).await;
    settled().await;
    let edits = w.net.log().iter().filter(|(g, _, b)| *g == dg && b.ends_with("\nBack to normal, mostly")).count();
    assert_eq!(edits, 1, "the other device saw the edit done and held back");
    w.owner.delete_message(&ng, normal).await.unwrap();
    until("Mo sees the copy deleted", || copies("Back to normal, mostly") == 0).await;

    // Both away: the follow's own device passes on what it missed when
    // it's back (Signal kept the post for it).
    fay.shutdown();
    fay2.shutdown();
    drop((fay, fay2));
    w.owner.send_text(&ng, "Nobody home", None).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(copies("Nobody home"), 0);
    let fay = Client::start(Arc::new(fay_b.clone()), fay_opts()).await;
    until("passed on once it's back", || copies("Nobody home") == 1).await;
    settled().await;
    assert_eq!(copies("Nobody home"), 1);
    fay.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

/// Incoming webhooks: a member's app hosts them; posts with the right token
/// show in the channel under the webhook's name, at most 30 a minute.
#[tokio::test]
async fn incoming_webhooks() {
    use guild_core::webhook::WebhookPayload;
    let w = world().await;
    let g = general(&w);
    let gc = w.owner.manifest(&w.sid).unwrap().channels[0].id.clone();
    w.ada.host_webhooks("https://hooks.example.org/").await.unwrap();
    until("the owner knows Ada hosts webhooks", || {
        w.owner.webhook_hosts(&w.sid).iter().any(|h| h.aci == w.ada.me().0 && h.base_url == "https://hooks.example.org")
    })
    .await;
    assert!(w.mobile.create_webhook(&w.sid, &gc, "CI", &w.ada.me()).await.is_err(), "needs manage_webhooks");
    let (id, token) = w.owner.create_webhook(&w.sid, &gc, "Builds", &w.ada.me()).await.unwrap();
    until("Ada has it", || w.ada.webhooks(&w.sid).iter().any(|x| x.id == id && x.base_url.as_deref() == Some("https://hooks.example.org"))).await;
    // Its line, the same on both apps.
    let v = w.ada.webhooks(&w.sid).into_iter().find(|x| x.id == id).unwrap();
    assert_eq!((v.line.as_str(), v.made_by.as_str()), ("Posts in #general · Hosted by Ada", "Made by Owner"));

    let post = |content: &str, user: Option<&str>| WebhookPayload { content: Some(content.into()), username: user.map(Into::into), ..Default::default() };
    assert!(w.ada.webhook_post(&id, "wrong", &post("x", None)).await.is_err());
    assert!(w.owner.webhook_post(&id, &token, &post("x", None)).await.is_err(), "only its host posts");
    w.ada.webhook_post(&id, &token, &post("Build passed", Some("CI"))).await.unwrap();
    w.ada.webhook_post(&id, &token, &post("Deployed", None)).await.unwrap();
    until("the owner sees them under the webhook's names", || {
        let ms = w.owner.messages(&g, 10, None);
        // A webhook's post isn't bridged from anywhere (its card says so).
        ms.iter().any(|m| m.body == "Build passed" && m.webhook.as_deref() == Some("CI") && m.bridged_from.is_none())
            && ms.iter().any(|m| m.body == "Deployed" && m.webhook.as_deref() == Some("Builds"))
    })
    .await;
    for i in 2..30 {
        w.ada.webhook_post(&id, &token, &post(&format!("n{i}"), None)).await.unwrap();
    }
    assert!(w.ada.webhook_post(&id, &token, &post("one too many", None)).await.is_err(), "30 a minute");

    w.owner.delete_webhook(&w.sid, &id).await.unwrap();
    until("Ada sees it gone", || w.ada.webhooks(&w.sid).is_empty()).await;
    assert!(w.ada.webhook_post(&id, &token, &post("after", None)).await.is_err());
}

/// Finding someone by Signal username, then messaging them.
#[tokio::test]
async fn find_by_username() {
    let w = world().await;
    w.net.set_username(&w.linus, "linus.42");
    assert_eq!(w.owner.find_by_username("@Linus.42").await.unwrap(), Some(w.linus.me()));
    assert_eq!(w.owner.find_by_username("nobody.11").await.unwrap(), None);
    for bad in ["linus", "li.42", "4linus.42", "linus.4", "linus!.42"] {
        assert!(w.owner.find_by_username(bad).await.is_err(), "{bad}");
    }
    let dm = w.owner.open_dm(&w.linus.me()).unwrap();
    w.owner.send_text(&dm, "found you", None).await.unwrap();
}

/// Encrypted backups: a fresh install of the same account gets its servers
/// and history back from one, with the recovery key and only then.
#[tokio::test]
async fn encrypted_backups() {
    let root = std::env::temp_dir().join(format!("sg-backup-{}-{}", std::process::id(), guild_core::ids::now_ms()));
    let (a, b, file) = (root.join("a"), root.join("b"), root.join("night-owls.sgbackup"));
    let net = MockNetwork::new();
    let me_b = net.account("Owner");
    let with_dir = |d: &std::path::Path| ClientOptions { data_dir: Some(d.to_path_buf()), ..opts() };
    let me = Client::start(Arc::new(me_b.clone()), with_dir(&a)).await;
    let sid = me.create_server("Night Owls", None).await.unwrap();
    let g = me.manifest(&sid).unwrap().channels[0].group.id;
    for i in 0..5 {
        me.send_text(&g, &format!("kept {i}"), None).await.unwrap();
    }
    let key = me.export_backup(&file).await.unwrap();
    me.shutdown();
    assert!(!std::fs::read(&file).unwrap().windows(6).any(|w| w == b"kept 0"), "encrypted");

    let other = net.account("Eve");
    let (wrong, _) = guild_core::backup::new_key().unwrap();
    assert!(Client::restore_backup(&file, &wrong, &b, &me_b.me(), &Default::default()).is_err(), "wrong key");
    assert!(Client::restore_backup(&file, &key, &b, &other.me(), &Default::default()).is_err(), "another account");
    assert!(Client::restore_backup(&file, &key, &a, &me_b.me(), &Default::default()).is_err(), "not over existing data");
    Client::restore_backup(&file, &key.to_uppercase(), &b, &me_b.me(), &Default::default()).unwrap();
    let again = Client::start(Arc::new(net.link_device(&me_b)), with_dir(&b)).await;
    assert!(again.manifest(&sid).is_some(), "the server is back");
    let bodies: Vec<String> = again.messages(&g, 10, None).into_iter().map(|m| m.body).collect();
    assert_eq!(bodies, (0..5).map(|i| format!("kept {i}")).collect::<Vec<_>>());
    again.shutdown();
    let _ = std::fs::remove_dir_all(&root);
}

/// Super reactions: counted apart, alongside ordinary ones.
#[tokio::test]
async fn super_reactions() {
    let w = world().await;
    let g = general(&w);
    let at = w.owner.send_text(&g, "shipped it", None).await.unwrap();
    let r = MessageRef { group: g, author: w.owner.me(), sent_at: at };
    until("Ada has it", || w.ada.messages(&g, 10, None).iter().any(|m| m.sent_at == at)).await;
    let fire = ReactionEmoji::Unicode("🔥".into());
    w.ada.super_react(&r, fire.clone(), true).await.unwrap();
    w.ada.react(&r, fire.clone(), true).await.unwrap();
    let view = |c: &Client| c.messages(&g, 10, None).into_iter().find(|m| m.sent_at == at).and_then(|m| m.reactions.into_iter().find(|x| x.emoji == fire));
    until("the owner sees one of each", || view(&w.owner).is_some_and(|v| v.count == 2 && v.burst_count == 1 && v.burst_users == ["Ada"] && !v.me_burst)).await;
    assert!(view(&w.ada).is_some_and(|v| v.me_burst && v.me));
    w.ada.super_react(&r, fire.clone(), false).await.unwrap();
    until("the super one is gone", || view(&w.owner).is_some_and(|v| v.count == 1 && v.burst_count == 0)).await;
    let dm = w.owner.open_dm(&w.ada.me()).unwrap();
    let dat = w.owner.send_text(&dm, "hi", None).await.unwrap();
    assert!(w.owner.super_react(&MessageRef { group: dm, author: w.owner.me(), sent_at: dat }, fire, true).await.is_err(), "server channels only");
}

/// AutoMod's mention limit, alerts and timeouts: our apps won't send mention
/// spam; when Signal's app does, the responder alerts and times out.
#[tokio::test]
async fn automod_mention_spam_alerts_and_timeouts() {
    use guild_core::backend::{Backend, OutgoingMessage};
    use guild_core::client::ClientError;
    let w = world().await;
    let g = general(&w);
    let log = w.owner.create_channel(&w.sid, "mod-log", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    let lg = w.owner.manifest(&w.sid).unwrap().channel(&log).unwrap().group.id;
    w.owner.set_automod(&w.sid, vec!["darn".into()], Default::default()).await.unwrap();
    assert!(w.owner.set_automod_actions(&w.sid, Some(0), None, None, None).await.is_err());
    assert!(w.owner.set_automod_actions(&w.sid, Some(51), None, None, None).await.is_err(), "Discord's most is 50");
    w.owner.set_automod_actions(&w.sid, Some(2), Some(log.clone()), Some(600), None).await.unwrap();
    until("Ada has the limits", || w.ada.manifest(&w.sid).unwrap().automod.mention_limit == Some(2)).await;
    let three = format!("hey <@{}> <@{}> <@{}>", w.owner.me().0, w.mobile.me().0, w.linus.me().0);
    assert!(matches!(w.ada.send_text(&g, &three, None).await, Err(ClientError::AutoMod { reason }) if reason.to_string() == "3 mentions"));
    w.ada.send_text(&g, &format!("hey <@{}> <@{}>", w.owner.me().0, w.mobile.me().0), None).await.unwrap();

    // From Signal's app, unfiltered: flagged, alerted, timed out.
    w.ada_b.send(&g, OutgoingMessage { body: "darn this".into(), ..Default::default() }).await.unwrap();
    until("an alert in #mod-log", || {
        w.owner.messages(&lg, 10, None).iter().any(|m| m.body.contains("AutoMod flagged a message from Ada in #general (darn)"))
    })
    .await;
    until("Ada is timed out", || w.ada.manifest(&w.sid).unwrap().members[&w.ada.me()].timeout_until.is_some()).await;
    assert!(w.owner.messages(&g, 10, None).iter().any(|m| m.body == "darn this" && m.flagged));
}

/// Slash commands: registered for a member's bot, offered as people type,
/// and handed to that bot's app when used; it answers by quoting them.
#[tokio::test]
async fn slash_commands() {
    let w = world().await;
    let g = general(&w);
    let cmd = |n: &str| vec![(n.to_string(), "Get the weather".to_string(), "<city>".to_string())];
    assert!(w.owner.register_commands(&w.sid, &w.ada.me(), cmd("Bad Name!")).await.is_err());
    w.owner.register_commands(&w.sid, &w.ada.me(), cmd("weather")).await.unwrap();
    assert!(w.owner.register_commands(&w.sid, &w.mobile.me(), cmd("weather")).await.is_err(), "one bot per name");
    until("Mo is offered /weather", || w.mobile.commands(&w.sid, "/we").iter().any(|c| c.name == "weather" && c.bot_name == "Ada" && c.usage == "<city>")).await;
    until("Ada's app knows it answers it", || !w.ada.commands(&w.sid, "").is_empty()).await;
    let mut asked = w.ada.interactions();
    w.mobile.send_text(&g, "/weather  Paris ", None).await.unwrap();
    w.mobile.send_text(&g, "/unknown thing", None).await.unwrap();
    let i = tokio::time::timeout(WAIT, asked.recv()).await.unwrap().unwrap();
    assert_eq!((i.command.as_str(), i.args.as_str(), i.author_name.as_str(), i.channel.as_str()), ("weather", "Paris", "Mo", "general"));
    w.ada.reply_to(&i, "Paris: 18°C, clear").await.unwrap();
    until("the answer quotes the question", || {
        w.owner.messages(&g, 10, None).iter().any(|m| m.body == "Paris: 18°C, clear" && m.quote.as_ref().is_some_and(|q| q.text.starts_with("/weather")))
    })
    .await;
    // At most 5 a minute per person: our app says so instead of sending.
    for _ in 0..4 {
        w.mobile.send_text(&g, "/weather Oslo", None).await.unwrap();
    }
    assert!(w.mobile.send_text(&g, "/weather Oslo", None).await.is_err(), "a 6th is refused");
    w.mobile.send_text(&g, "/notacommand still sends", None).await.unwrap();
    for _ in 0..4 {
        assert_eq!(tokio::time::timeout(WAIT, asked.recv()).await.unwrap().unwrap().args, "Oslo");
    }
    assert!(tokio::time::timeout(Duration::from_millis(300), asked.recv()).await.is_err(), "1 earlier + 4 more makes 5");
}

/// View-once: sent without a caption; ours keeps nothing to reopen.
#[tokio::test]
async fn send_view_once() {
    let w = world().await;
    let g = general(&w);
    let dir = std::env::temp_dir().join(format!("sg-vo-{}", uuid_like()));
    std::fs::create_dir_all(&dir).unwrap();
    let photo = dir.join("p.jpg");
    std::fs::write(&photo, b"\xff\xd8\xff\xda\0\x02 not really a jpeg\xff\xd9").unwrap();
    let doc = dir.join("d.pdf");
    std::fs::write(&doc, b"%PDF").unwrap();
    assert!(w.ada.send_view_once(&g, doc.to_str().unwrap()).await.is_err());
    let at = w.ada.send_view_once(&g, photo.to_str().unwrap()).await.unwrap();
    until("Mo gets a view-once with no files shown", || {
        w.mobile.messages(&g, 10, None).iter().any(|m| m.sent_at == at && m.view_once && m.attachments.is_empty())
    })
    .await;
    let mine = w.ada.messages(&g, 10, None).into_iter().find(|m| m.sent_at == at).unwrap();
    assert!(mine.view_once && mine.attachments.is_empty(), "{mine:?}");
    assert_eq!(mine.once, Some(OnceView::new(false, OnceState::Sent)), "ours shows as a photo");
    assert_eq!(mine.once.as_ref().unwrap().label, "Photo", "the words every app shows");
    let r = MessageRef { group: g, author: w.ada.me(), sent_at: at };
    assert!(w.ada.open_view_once(&r).await.is_err(), "the sender never sees it again");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A photo for view-once tests, and where it lives.
fn once_photo(bytes: &[u8]) -> (std::path::PathBuf, String) {
    let dir = std::env::temp_dir().join(format!("sg-vo-{}", uuid_like()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("secret-holiday.jpg");
    std::fs::write(&p, bytes).unwrap();
    (dir, p.to_string_lossy().into_owned())
}

fn once_of(c: &Client, g: &GroupId, at: u64) -> Option<OnceView> {
    c.messages(g, 50, None).into_iter().find(|m| m.sent_at == at).and_then(|m| m.once)
}

fn unopened() -> Option<OnceView> {
    Some(OnceView::new(false, OnceState::Unopened))
}
fn viewed() -> Option<OnceView> {
    Some(OnceView::new(false, OnceState::Viewed))
}

/// Signal's view-once, received (see DESIGN.md, View-once media): its
/// pointer waits, nothing downloaded, until it's opened, once. Then it's
/// viewed, the pointer gone, our other devices told, and a second open
/// refused.
#[tokio::test]
async fn view_once_opens_once() {
    let w = world().await;
    let g = general(&w);
    let (dir, photo) = once_photo(b"\xff\xd8\xff\xda\0\x02 the one look\xff\xd9");
    let at = w.ada.send_view_once(&g, &photo).await.unwrap();
    let r = MessageRef { group: g, author: w.ada.me(), sent_at: at };
    until("Mo has it, unopened", || once_of(&w.mobile, &g, at) == unopened()).await;
    let m = w.mobile.messages(&g, 50, None).into_iter().find(|m| m.sent_at == at).unwrap();
    assert!(m.attachments.is_empty() && m.body.is_empty() && m.previews.is_empty(), "nothing of it shows: {m:?}");
    let fetched = |who: &Aci| w.net.fetch_log().iter().filter(|(a, _)| a == who).count();
    assert_eq!(fetched(&w.mobile.me()), 0, "kept as a pointer, not downloaded");

    let opened = w.mobile.open_view_once(&r).await.unwrap();
    assert_eq!(opened.bytes, b"\xff\xd8\xff\xda\0\x02 the one look\xff\xd9");
    assert!(!opened.video && opened.path.is_none(), "a photo shows from memory");
    assert_eq!(once_of(&w.mobile, &g, at), viewed());
    assert_eq!(fetched(&w.mobile.me()), 1);
    until("our other devices are told", || w.net.once_log() == vec![(w.mobile.me(), w.ada.me(), at)]).await;

    let again = w.mobile.open_view_once(&r).await.unwrap_err().to_string();
    assert!(again.contains("viewed"), "{again}");
    assert_eq!(fetched(&w.mobile.me()), 1, "nothing downloaded the second time");
    w.mobile.close_view_once();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Our phone (another of our devices) opened it: viewed here too, its
/// pointer gone, and it can't be opened here.
#[tokio::test]
async fn view_once_opened_on_another_device() {
    let w = world().await;
    let g = general(&w);
    let mo2 = client(&w.net.link_device(&w.mobile_b)).await;
    let (dir, photo) = once_photo(b"\xff\xd8\xff\xda\0\x02\xff\xd9");
    let at = w.ada.send_view_once(&g, &photo).await.unwrap();
    let r = MessageRef { group: g, author: w.ada.me(), sent_at: at };
    until("both of Mo's devices have it", || once_of(&w.mobile, &g, at) == unopened() && once_of(&mo2, &g, at) == unopened()).await;
    mo2.open_view_once(&r).await.unwrap();
    until("the sync marks it viewed here", || once_of(&w.mobile, &g, at) == viewed()).await;
    assert!(w.mobile.open_view_once(&r).await.is_err());
    // Both devices are Mo's account: one download between them.
    assert_eq!(w.net.fetch_log().iter().filter(|(a, _)| a == &w.mobile.me()).count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Unopened for 30 days from arriving, it's gone, as Signal's apps erase
/// it; a disappearing timer still applies before that.
#[tokio::test]
async fn view_once_expires_unopened() {
    let w = world().await;
    let g = general(&w);
    let (dir, photo) = once_photo(b"\xff\xd8\xff\xda\0\x02\xff\xd9");
    let at = w.ada.send_view_once(&g, &photo).await.unwrap();
    let r = MessageRef { group: g, author: w.ada.me(), sent_at: at };
    until("Mo has it", || once_of(&w.mobile, &g, at) == unopened()).await;
    w.mobile.expire_at(now_ms() + 29 * 86_400_000);
    assert_eq!(once_of(&w.mobile, &g, at), unopened(), "not yet");
    w.mobile.expire_at(now_ms() + 30 * 86_400_000 + 60_000);
    assert_eq!(once_of(&w.mobile, &g, at), viewed());
    assert!(w.mobile.open_view_once(&r).await.unwrap_err().to_string().contains("viewed"));
    assert!(!w.net.fetch_log().iter().any(|(a, _)| a == &w.mobile.me()), "never downloaded");

    // With the group's disappearing timer, it goes with its message.
    w.net.set_disappearing_timer(&g, Some(1));
    let at2 = w.ada.send_view_once(&g, &photo).await.unwrap();
    until("Mo has the second", || once_of(&w.mobile, &g, at2) == unopened()).await;
    w.mobile.mark_read(&g);
    w.mobile.expire_at(now_ms() + 5_000);
    assert!(!w.mobile.messages(&g, 50, None).iter().any(|m| m.sent_at == at2), "gone with its timer");
    let r2 = MessageRef { group: g, author: w.ada.me(), sent_at: at2 };
    assert!(w.mobile.open_view_once(&r2).await.is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Replies, search and notifications never show it.
#[tokio::test]
async fn view_once_never_shows_in_quotes_search_or_notifications() {
    let w = world().await;
    let g = general(&w);
    let mut notes = w.mobile.notifications();
    let (dir, photo) = once_photo(b"\xff\xd8\xff\xda\0\x02\xff\xd9");
    let at = w.ada.send_view_once(&g, &photo).await.unwrap();
    let r = MessageRef { group: g, author: w.ada.me(), sent_at: at };
    until("Mo has it", || once_of(&w.mobile, &g, at) == unopened()).await;
    let n = notes.try_recv().expect("a notification");
    assert_eq!(n.body, "View-once photo");

    let reply = w.ada.send_text(&g, "did you see it?", Some(&r)).await.unwrap();
    until("Mo has the reply", || w.mobile.messages(&g, 50, None).iter().any(|m| m.sent_at == reply)).await;
    let m = w.mobile.messages(&g, 50, None).into_iter().find(|m| m.sent_at == reply).unwrap();
    assert_eq!(m.quote.map(|q| q.text).as_deref(), Some("View-once media"));

    for q in ["holiday", "secret-holiday.jpg", "has:image", "has:file", "from:Ada"] {
        let hits = w.mobile.search(q, None, 50).await;
        assert!(!hits.iter().any(|h| h.message.sent_at == at), "{q} found it");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A view-once video is written for the player under the app's private
/// data, only we can read it, and it goes when the view closes, or at the
/// next start if the app died first.
#[tokio::test]
async fn view_once_video_file_is_private_and_goes() {
    let net = MockNetwork::new();
    let ada_b = net.account("Ada");
    let mo_b = net.account("Mo");
    let data = std::env::temp_dir().join(format!("sg-vo-data-{}", uuid_like()));
    let ada = client(&ada_b).await;
    let mo = Client::start(Arc::new(mo_b.clone()), ClientOptions { data_dir: Some(data.clone()), ..opts() }).await;
    let g = ada_b.create_group("Pair", "", &[mo.me()]).await.unwrap().id;
    let src = std::env::temp_dir().join(format!("sg-vo-{}", uuid_like()));
    std::fs::create_dir_all(&src).unwrap();
    let clip = src.join("clip.mp4");
    std::fs::write(&clip, b"\0\0\0\x20ftypmp42\0\0\0\0a moving picture\0\0\0\x08moov").unwrap();
    let send = || ada.send_view_once(&g, clip.to_str().unwrap());
    let at = send().await.unwrap();
    let video = Some(OnceView::new(true, OnceState::Unopened));
    until("Mo has the video", || once_of(&mo, &g, at) == video).await;
    let opened = mo.open_view_once(&MessageRef { group: g, author: ada.me(), sent_at: at }).await.unwrap();
    assert!(opened.video);
    let path = std::path::PathBuf::from(opened.path.clone().expect("a file for the player"));
    assert!(path.starts_with(data.join("view-once")), "{path:?}");
    assert_eq!(std::fs::read(&path).unwrap(), std::fs::read(&clip).unwrap());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }
    mo.close_view_once();
    assert!(!path.exists(), "closing the view deletes it");

    // The app dies while one is open: the next start deletes it.
    let at2 = send().await.unwrap();
    until("Mo has another", || once_of(&mo, &g, at2).is_some_and(|o| o.state == OnceState::Unopened)).await;
    let left = mo.open_view_once(&MessageRef { group: g, author: ada.me(), sent_at: at2 }).await.unwrap().path.unwrap();
    mo.save_now();
    mo.shutdown();
    assert!(std::path::Path::new(&left).exists());
    let mo2 = Client::start(Arc::new(net.link_device(&mo_b)), ClientOptions { data_dir: Some(data.clone()), ..opts() }).await;
    assert!(!std::path::Path::new(&left).exists(), "swept at start");
    assert_eq!(once_of(&mo2, &g, at2).map(|o| o.state), Some(OnceState::Viewed), "and it stays viewed");
    let _ = std::fs::remove_dir_all(&data);
    let _ = std::fs::remove_dir_all(&src);
}

/// Reordering channels and categories, as dragging them would.
#[tokio::test]
async fn reorder_channels() {
    let w = world().await;
    let names = |c: &guild_core::Client| -> Vec<(Option<String>, Vec<String>)> {
        c.manifest(&w.sid).unwrap().channel_tree().into_iter().map(|(k, ch)| (k.map(|k| k.name.clone()), ch.iter().map(|c| c.name.clone()).collect())).collect()
    };
    let a = w.owner.create_channel(&w.sid, "alpha", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    let b = w.owner.create_channel(&w.sid, "beta", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    let k1 = w.owner.create_category(&w.sid, "One").await.unwrap();
    let k2 = w.owner.create_category(&w.sid, "Two").await.unwrap();
    let before = names(&w.owner);
    let top = before.iter().find(|(k, _)| k.is_none()).map(|(_, c)| c.clone()).unwrap_or_default();
    // beta first, then into category One, then One after Two.
    w.owner.move_channel(&w.sid, &b, None, 0).await.unwrap();
    assert_eq!(names(&w.owner).into_iter().find(|(k, _)| k.is_none()).unwrap().1[0], "beta");
    w.owner.move_channel(&w.sid, &a, Some(k1.clone()), 0).await.unwrap();
    w.owner.move_category(&w.sid, &k1, 9).await.unwrap();
    let after = names(&w.owner);
    let cats: Vec<_> = after.iter().filter_map(|(k, _)| k.clone()).collect();
    assert_eq!(cats.iter().rev().take(2).cloned().collect::<Vec<_>>(), vec!["One".to_string(), "Two".to_string()]);
    assert_eq!(after.iter().find(|(k, _)| k.as_deref() == Some("One")).unwrap().1, vec!["alpha".to_string()]);
    assert_eq!(after.iter().find(|(k, _)| k.is_none()).unwrap().1.len(), top.len() - 1);
    until("Ada sees the same order", || names(&w.ada) == after).await;
    assert!(w.ada.move_channel(&w.sid, &b, Some(k1.clone()), 0).await.is_err(), "needs manage_channels");
    let _ = k2;
}

/// Renaming and deleting categories: a deleted category's channels stay,
/// at the end of the uncategorised ones, in their order.
#[tokio::test]
async fn rename_and_delete_categories() {
    let w = world().await;
    let names = |c: &guild_core::Client| -> Vec<(Option<String>, Vec<String>)> {
        c.manifest(&w.sid).unwrap().channel_tree().into_iter().map(|(k, ch)| (k.map(|k| k.name.clone()), ch.iter().map(|c| c.name.clone()).collect())).collect()
    };
    let k = w.owner.create_category(&w.sid, "Projects").await.unwrap();
    let x = w.owner.create_channel(&w.sid, "x-ray", Some(k.clone()), ChannelKind::Text, Visibility::Everyone).await.unwrap();
    let y = w.owner.create_channel(&w.sid, "yankee", Some(k.clone()), ChannelKind::Text, Visibility::Everyone).await.unwrap();
    w.owner.move_channel(&w.sid, &y, Some(k.clone()), 0).await.unwrap();
    assert!(w.owner.rename_category(&w.sid, &k, "  ").await.is_err(), "needs a name");
    w.owner.rename_category(&w.sid, &k, " Work ").await.unwrap();
    assert!(names(&w.owner).iter().any(|(c, ch)| c.as_deref() == Some("Work") && ch == &vec!["yankee".to_string(), "x-ray".to_string()]));
    until("Ada sees the new name", || names(&w.ada).iter().any(|(c, _)| c.as_deref() == Some("Work"))).await;
    assert!(w.ada.rename_category(&w.sid, &k, "Mine").await.is_err(), "needs manage_channels");
    assert!(w.ada.delete_category(&w.sid, &k).await.is_err(), "needs manage_channels");
    let top = names(&w.owner).into_iter().find(|(c, _)| c.is_none()).map(|(_, ch)| ch).unwrap_or_default();
    w.owner.delete_category(&w.sid, &k).await.unwrap();
    let after = names(&w.owner);
    assert!(after.iter().all(|(c, _)| c.as_deref() != Some("Work")));
    let mut want = top;
    want.extend(["yankee".to_string(), "x-ray".to_string()]);
    assert_eq!(after.iter().find(|(c, _)| c.is_none()).unwrap().1, want);
    assert!(w.owner.delete_category(&w.sid, &k).await.is_err(), "already gone");
    until("Ada sees it gone, channels kept", || names(&w.ada) == after).await;
    let m = w.ada.manifest(&w.sid).unwrap();
    assert!(m.channel(&x).is_some() && m.channel(&y).is_some());
    let log = w.owner.audit_log(w.sid.as_str());
    assert!(log.iter().any(|e| e.kind == "category_update") && log.iter().any(|e| e.kind == "category_delete"));
}

/// Username links, as Signal's apps share them, find people like usernames.
#[tokio::test]
async fn username_links() {
    let w = world().await;
    let link = format!("https://signal.me/#eu/{}", "A".repeat(43) + &"b_-".repeat(7));
    w.net.set_username_link(&w.linus, &link);
    assert_eq!(w.mobile.find_by_username(&link.replace("https://", "")).await.unwrap(), Some(w.linus.me()));
    assert_eq!(w.mobile.find_by_username(&format!("https://signal.me/#eu/{}", "Z".repeat(64))).await.unwrap(), None);
    assert!(w.mobile.find_by_username("https://signal.me/#eu/short").await.is_err());
    assert!(guild_core::client::username_link("https://signal.me/#p/+15551234567").is_none());
}

/// A new member gets the last 200 messages per channel on joining, and
/// older pages as they scroll up.
#[tokio::test]
async fn older_history_by_page() {
    let w = world().await;
    let g = general(&w);
    for i in 0..230 {
        w.owner.send_text(&g, &format!("m {i}"), None).await.unwrap();
    }
    let zed = client(&w.net.account("Zed")).await;
    w.owner.invite(&w.sid, &zed.me(), true).await.unwrap();
    let shared = |z: &guild_core::Client| z.messages(&g, 500, None).iter().filter(|m| m.body.starts_with("m ") && m.imported).count();
    until("Zed gets the latest 200", || shared(&zed) == 200).await;
    let oldest = zed.messages(&g, 500, None).into_iter().find(|m| m.body.starts_with("m ")).unwrap();
    assert_eq!(oldest.body, "m 30");
    assert_eq!(zed.above(&g), Above::More);
    assert_eq!(zed.reached_top(&g), Above::Asking);
    until("and the 30 before them", || shared(&zed) == 230).await;
    assert_eq!(zed.messages(&g, 500, None).into_iter().find(|m| m.body.starts_with("m ")).unwrap().body, "m 0");
}

/// Two apps editing the server at the same moment: neither edit is lost
/// (the loser rebases), and neither call fails.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn simultaneous_edits_both_land() {
    use guild_core::client::EventSpec;
    let w = world().await;
    let now = guild_core::now_ms();
    let ev = w
        .owner
        .create_event(&w.sid, EventSpec { name: "Meet".into(), description: String::new(), start: now + 3_600_000, end: None, channel: None, location: Some("roof".into()) })
        .await
        .unwrap();
    until("Ada has the event", || w.ada.manifest(&w.sid).unwrap().events.iter().any(|e| e.id == ev)).await;
    for round in 0..20 {
        let on = round % 2 == 0;
        let (a, b) = tokio::join!(w.owner.set_interested(&w.sid, &ev, on), w.ada.set_interested(&w.sid, &ev, on));
        a.unwrap();
        b.unwrap();
        let both = |c: &guild_core::Client| {
            let m = c.manifest(&w.sid).unwrap();
            [w.owner.me(), w.ada.me()].iter().all(|x| m.members[x].interested.contains(&ev) == on)
        };
        until(&format!("round {round}: both apps see both choices"), || both(&w.owner) && both(&w.ada) && both(&w.mobile)).await;
    }
}

/// AutoMod's preset word lists (with allowed words) and spam rule:
/// duplicates across channels, flooding and new members' links.
#[tokio::test]
async fn automod_presets_and_spam() {
    use guild_core::backend::{Backend, OutgoingMessage};
    use guild_core::client::ClientError;
    let w = world().await;
    let g = general(&w);
    let mut chans = vec![g];
    for n in ["two", "three", "mod-log"] {
        let c = w.owner.create_channel(&w.sid, n, None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
        chans.push(w.owner.manifest(&w.sid).unwrap().channel(&c).unwrap().group.id);
    }
    let log = w.owner.manifest(&w.sid).unwrap().channels.iter().find(|c| c.name == "mod-log").unwrap().id.clone();
    assert!(w.owner.set_automod_filters(&w.sid, ["slurs".to_string()].into(), vec![], false).await.is_err(), "no such preset");
    w.owner.set_automod_filters(&w.sid, ["profanity".to_string()].into(), vec!["dickhead".into()], true).await.unwrap();
    w.owner.set_automod_actions(&w.sid, None, Some(log.clone()), Some(600), None).await.unwrap();
    until("Ada has the filters", || w.ada.manifest(&w.sid).unwrap().automod.spam).await;
    let blocked = |r: Result<u64, ClientError>| match r {
        Err(ClientError::AutoMod { reason }) => reason.to_string(),
        other => panic!("not blocked: {other:?}"),
    };

    assert_eq!(blocked(w.ada.send_text(&g, "this is fucking great", None).await), "fuck*");
    w.ada.send_text(&g, "you dickhead", None).await.expect("allowed word");
    // The same text in a third channel.
    let ad = "Join my server, it's the best one around";
    w.ada.send_text(&chans[0], ad, None).await.unwrap();
    w.ada.send_text(&chans[1], ad, None).await.unwrap();
    assert_eq!(blocked(w.ada.send_text(&chans[2], ad, None).await), "the same message in 3 channels");
    w.ada.send_text(&chans[2], "something else entirely", None).await.unwrap();

    // A brand-new member's link.
    let zed = client(&w.net.account("Zed")).await;
    w.owner.invite(&w.sid, &zed.me(), true).await.unwrap();
    until("Zed is in", || zed.manifest(&w.sid).is_some_and(|m| m.is_member(&zed.me())) && members_of(&w.net, &g).contains(&zed.me())).await;
    assert_eq!(blocked(zed.send_text(&g, "free stuff at https://example.com", None).await), "a link from a new member");
    zed.send_text(&g, "hi all", None).await.unwrap();

    // Flooding from Signal's own app: flagged everywhere, alerted, timed out.
    for i in 0..8 {
        w.ada_b.send(&chans[1], OutgoingMessage { body: format!("flood {i}"), ..Default::default() }).await.unwrap();
    }
    until("the 8th is flagged in Mo's app too", || w.mobile.messages(&chans[1], 20, None).iter().any(|m| m.body == "flood 7" && m.flagged)).await;
    // Her earlier messages count too: flagging starts at her 8th in 10 s.
    assert!(w.mobile.messages(&chans[1], 20, None).iter().any(|m| m.body == "flood 0" && !m.flagged));
    until("an alert", || w.owner.messages(&chans[3], 10, None).iter().any(|m| m.body.contains("(flooding)"))).await;
    until("Ada is timed out", || w.ada.manifest(&w.sid).unwrap().members[&w.ada.me()].timeout_until.is_some()).await;
    // Managers are exempt.
    for _ in 0..9 {
        w.owner.send_text(&chans[1], "owner says hi there!", None).await.unwrap();
    }
}

/// A bot's buttons: under its answer in every app, pressed by anyone who
/// can see the channel, handed to the bot as an interaction.
#[tokio::test]
async fn bot_buttons() {
    let w = world().await;
    let g = general(&w);
    w.owner.register_commands(&w.sid, &w.ada.me(), vec![("vote".into(), "Vote on it".into(), "<question>".into())]).await.unwrap();
    until("Ada's app knows", || !w.ada.commands(&w.sid, "").is_empty()).await;
    let mut asked = w.ada.interactions();
    w.mobile.send_text(&g, "/vote pizza tonight?", None).await.unwrap();
    let i = tokio::time::timeout(WAIT, asked.recv()).await.unwrap().unwrap();
    let b = |id: &str, label: &str| (id.to_string(), label.to_string(), "primary".to_string());
    assert!(w.ada.reply_with_buttons(&i, "x", (0..11).map(|n| b(&n.to_string(), "x")).collect()).await.is_err(), "ten at most");
    let at = w.ada.reply_with_buttons(&i, "Pizza tonight? (or reply /vote yes)", vec![b("yes", "Yes"), b("no", "No")]).await.unwrap();
    until("Mo sees the buttons", || {
        w.mobile.messages(&g, 10, None).iter().any(|m| m.sent_at == at && m.buttons.iter().map(|x| x.label.as_str()).collect::<Vec<_>>() == ["Yes", "No"])
    })
    .await;
    assert!(w.mobile.press_button(&g, &w.ada.me(), at, "maybe").await.is_err(), "no such button");
    w.mobile.press_button(&g, &w.ada.me(), at, "yes").await.unwrap();
    let p = tokio::time::timeout(WAIT, asked.recv()).await.unwrap().unwrap();
    assert_eq!((p.button.as_str(), p.author_name.as_str(), p.command.as_str(), p.sent_at), ("yes", "Mo", "", at));
    w.ada.reply_to(&p, "Mo voted yes").await.unwrap();
    until("the answer quotes the bot's message", || {
        w.owner.messages(&g, 10, None).iter().any(|m| m.body == "Mo voted yes" && m.quote.as_ref().is_some_and(|q| q.text.starts_with("Pizza tonight")))
    })
    .await;
    // Only a bot puts buttons under its own messages.
    let mine = w.mobile.send_text(&g, "fake buttons", None).await.unwrap();
    let fake = guild_core::views::Interaction { group: g.to_base64(), author: w.mobile.me().0, sent_at: mine, ..Default::default() };
    assert!(w.mobile.reply_with_buttons(&fake, "x", vec![b("a", "A")]).await.is_err());
}

/// Discord's message and user commands (from a message's or a member's
/// Apps menu) and select menus. A message command is `/name` replying to
/// the message; a user command is `/name @them`. The bot learns what it
/// was used on.
#[tokio::test]
async fn app_commands_and_select_menus() {
    use guild_core::control::{Button, SelectOption};
    use guild_core::manifest::{CommandKind, SlashCommand};
    let w = world().await;
    let g = general(&w);
    let cmd = |name: &str, kind| SlashCommand { name: name.into(), description: format!("{name} it"), kind, ..Default::default() };
    w.owner
        .register_command_list(&w.sid, &w.ada.me(), vec![cmd("translate", CommandKind::Message), cmd("whois", CommandKind::User), cmd("lunch", CommandKind::Chat)])
        .await
        .unwrap();
    until("Mo's app lists them with their kinds", || {
        let mut k: Vec<(String, String)> = w.mobile.commands(&w.sid, "").into_iter().map(|c| (c.name, c.kind)).collect();
        k.sort();
        k == [("lunch".into(), "chat".into()), ("translate".into(), "message".into()), ("whois".into(), "user".into())]
    })
    .await;
    let mut asked = w.ada.interactions();
    macro_rules! next {
        () => {
            tokio::time::timeout(WAIT, asked.recv()).await.unwrap().unwrap()
        };
    }

    // On a message: the bot gets the message (as it is now).
    let said = w.owner.send_text(&g, "Bonjour <@x> tout le monde", None).await.unwrap();
    until("Mo has it", || w.mobile.messages(&g, 10, None).iter().any(|m| m.sent_at == said)).await;
    let target = MessageRef { group: g, author: w.owner.me(), sent_at: said };
    w.owner.edit_message(&g, said, "Bonjour tout le monde").await.unwrap();
    until("Ada's app has the edit", || w.ada.messages(&g, 10, None).iter().any(|m| m.sent_at == said && m.edited)).await;
    w.mobile.use_on_message(&target, "translate").await.unwrap();
    let mut i = next!();
    let got = (i.command.as_str(), i.kind.as_str(), i.target_author.as_str(), i.target_author_name.as_str(), i.target_sent_at, i.target_text.as_str());
    assert_eq!(got, ("translate", "message", w.owner.me().0.as_str(), "Owner", said, "Bonjour tout le monde"));

    // On a member: the first one mentioned, by name in the arguments too.
    w.mobile.send_text(&g, &format!("/whois <@{}>", w.owner.me().0), None).await.unwrap();
    i = next!();
    assert_eq!((i.kind.as_str(), i.target_user.as_str(), i.target_user_name.as_str(), i.args.as_str()), ("user", w.owner.me().0.as_str(), "Owner", "@Owner"));
    assert!(i.target_author.is_empty());

    // A select menu beside a button: pick one or two.
    w.mobile.send_text(&g, "/lunch", None).await.unwrap();
    i = next!();
    let opt = |v: &str| SelectOption { value: v.into(), label: v.to_uppercase(), description: String::new() };
    let menu = Button { id: "where".into(), label: "Where to?".into(), options: vec![opt("tacos"), opt("ramen"), opt("salad")], min: 1, max: 2, ..Default::default() };
    let skip = Button { id: "skip".into(), label: "Skip".into(), ..Default::default() };
    let bad = Button { options: vec![opt("x"), opt("x")], ..menu.clone() };
    assert!(w.ada.reply_with_components(&i, "x", vec![bad]).await.is_err(), "choices need their own values");
    let too_many = Button { max: 4, ..menu.clone() };
    assert!(w.ada.reply_with_components(&i, "x", vec![too_many]).await.is_err(), "max is at most the choices");
    let at = w.ada.reply_with_components(&i, "Lunch? (or reply /lunch tacos)", vec![menu, skip]).await.unwrap();
    until("Mo sees the menu", || {
        w.mobile.messages(&g, 10, None).iter().any(|m| m.sent_at == at && m.buttons.first().is_some_and(|b| b.is_select() && b.options.len() == 3 && b.max_picks() == 2))
    })
    .await;
    let pick = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert!(w.mobile.pick(&g, &w.ada.me(), at, "where", pick(&[])).await.is_err(), "at least one");
    assert!(w.mobile.pick(&g, &w.ada.me(), at, "where", pick(&["tacos", "ramen", "salad"])).await.is_err(), "two at most");
    assert!(w.mobile.pick(&g, &w.ada.me(), at, "where", pick(&["pizza"])).await.is_err(), "not a choice");
    assert!(w.mobile.pick(&g, &w.ada.me(), at, "skip", pick(&["tacos"])).await.is_err(), "a button has no choices");
    // A modified app sending what the menu doesn't offer is ignored by
    // the bot's app.
    let control_g = w.mobile.manifest(&w.sid).unwrap().control_group.id;
    let forged = ControlEvent::ButtonPress { target: MessageRef { group: g, author: w.ada.me(), sent_at: at }, id: "where".into(), values: pick(&["pizza"]) };
    for body in control::encode(&forged) {
        w.mobile.backend().send(&control_g, OutgoingMessage { body, ..Default::default() }).await.unwrap();
    }
    w.mobile.pick(&g, &w.ada.me(), at, "where", pick(&["ramen", "tacos"])).await.unwrap();
    i = next!();
    assert_eq!((i.button.as_str(), i.selected.clone(), i.sent_at), ("where", pick(&["ramen", "tacos"]), at));
    w.mobile.press_button(&g, &w.ada.me(), at, "skip").await.unwrap();
    i = next!();
    assert_eq!((i.button.as_str(), i.selected.len()), ("skip", 0));
}

/// Discord's App Directory: a bot lists itself in a directory channel;
/// someone who runs a server adds it there. Its account is asked 1:1 to
/// join through the link, let in if the link needs approval, and given the
/// Apps role, so it can register its commands.
#[tokio::test]
async fn app_directory() {
    use guild_core::client::{parse_app_invite, parse_app_listing};
    let w = world().await;
    let gen_ch = w.owner.manifest(&w.sid).unwrap().channels[0].id.clone();
    let g = general(&w);
    w.owner.set_directory(&w.sid, &gen_ch, true).await.unwrap();
    until("Ada sees the directory", || !w.ada.directories().is_empty()).await;
    assert!(w.ada.post_app_listing(&g, "", &["weather".into()]).await.is_err(), "says what it does");
    w.ada.post_app_listing(&g, "Tonight's sky, for owl spotting", &["weather".into(), "moon".into()]).await.unwrap();
    // Posting again replaces it.
    w.ada.post_app_listing(&g, "Tonight's sky and the moon", &["weather".into(), "moon".into()]).await.unwrap();

    // Ola runs her own server (Mo's test account can't make Signal groups).
    let ola = client(&w.net.account("Ola")).await;
    w.owner.invite(&w.sid, &ola.me(), true).await.unwrap();
    until("Ola is in Night Owls", || ola.manifest(&w.sid).is_some_and(|m| m.is_member(&ola.me()))).await;
    let den = ola.create_server("Mo's Den", None).await.unwrap();
    until("Ola sees Ada's listing", || ola.app_directory("moon").len() == 1).await;
    let l = ola.app_directory("").into_iter().find(|l| l.bot == w.ada.me().0).unwrap();
    assert_eq!((l.description.as_str(), l.commands.clone(), l.added.clone()), ("Tonight's sky and the moon", vec!["weather".to_string(), "moon".into()], vec!["Night Owls".to_string()]));
    assert_eq!(l.addable.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Mo's Den"], "only where Ola manages the server");
    assert_eq!(ola.messages(&g, 50, None).iter().filter(|m| parse_app_listing(&m.body).is_some() && !m.deleted).count(), 1);

    assert!(ola.add_app(&den, &w.ada.me()).await.unwrap_err().to_string().contains("invite link"));
    assert!(ola.add_app(&w.sid, &w.ada.me()).await.is_err(), "Ola doesn't manage Night Owls");
    ola.set_invites(&den, InviteMode::Approval).await.unwrap();
    until("the link is on", || ola.manifest(&den).is_some_and(|m| m.invite_live(guild_core::now_ms())) && ola.channels(den.as_str()).invite_link.is_some()).await;
    let mut asked = w.ada.app_invites();
    ola.add_app(&den, &w.ada.me()).await.unwrap();
    let inv = tokio::time::timeout(WAIT, asked.recv()).await.unwrap().unwrap();
    assert_eq!((inv.from.as_str(), inv.server_name.as_str()), (ola.me().0.as_str(), "Mo's Den"));
    assert_eq!(parse_app_invite(&format!("🤖 Add to Mo's Den: {}", inv.url)).unwrap().1, inv.url);
    // What guild-admind --accept-apps does.
    w.ada.join_by_link(&inv.url).await.unwrap();
    until("Ada is in, with the Apps role", || {
        ola.manifest(&den).is_some_and(|m| m.is_member(&w.ada.me()) && m.permissions_of(&w.ada.me()).contains(Permissions::MANAGE_WEBHOOKS))
    })
    .await;
    until("Ada's app knows", || w.ada.manifest(&den).is_some_and(|m| m.permissions_of(&w.ada.me()).contains(Permissions::MANAGE_WEBHOOKS))).await;
    w.ada.register_commands(&den, &w.ada.me(), vec![("weather".into(), "Tonight's sky".into(), String::new())]).await.unwrap();
    until("Ola has /weather in the den", || ola.commands(&den, "").len() == 1).await;
    until("listed as added", || ola.app_directory("").iter().any(|l| l.bot == w.ada.me().0 && l.added.len() == 2 && l.addable.is_empty())).await;
    let added = ola.app_directory("").into_iter().find(|l| l.bot == w.ada.me().0).unwrap().added;
    assert!(added.is_sorted(), "its servers by name, not as they come: {added:?}");
}

/// Discord's user-installed apps: a bot that works anywhere says so in its
/// listing; Mo installs it, and its commands work in any chat. A use where
/// the app isn't goes to it 1:1; its answer is posted there under Mo's name,
/// headed with the app and the use, or shown to Mo alone if private.
#[tokio::test]
async fn user_installed_apps() {
    use guild_core::client::parse_app_listing;
    use guild_core::manifest::{CommandKind, SlashCommand};
    let w = world().await;
    let gen_ch = w.owner.manifest(&w.sid).unwrap().channels[0].id.clone();
    let g = general(&w);
    w.owner.set_directory(&w.sid, &gen_ch, true).await.unwrap();
    until("Ada sees the directory", || !w.ada.directories().is_empty()).await;
    // First listed for servers only: it can't be installed.
    w.ada.post_app_listing(&g, "Tonight's sky", &["weather".into()]).await.unwrap();
    until("Mo sees it", || w.mobile.app_directory("").iter().any(|l| l.bot == w.ada.me().0)).await;
    assert!(w.mobile.install_app(&w.ada.me()).unwrap_err().to_string().contains("only in servers"));
    // Ada answers /weather in 1:1 chats, and says so.
    let weather = SlashCommand { name: "weather".into(), description: "Tonight's sky".into(), bot: w.ada.me(), kind: CommandKind::Chat, ..Default::default() };
    assert!(w.ada.set_dm_commands(vec![SlashCommand { kind: CommandKind::Message, ..weather.clone() }]).is_err(), "chat commands only");
    w.ada.set_dm_commands(vec![weather]).unwrap();
    w.ada.post_app_listing(&g, "Tonight's sky", &["weather".into()]).await.unwrap();
    until("listed as working anywhere", || w.mobile.app_directory("").iter().any(|l| l.bot == w.ada.me().0 && l.installable)).await;
    let mut asked = w.ada.interactions();
    let ada = w.ada.clone();
    tokio::spawn(async move {
        while let Ok(i) = asked.recv().await {
            let r = if i.args == "secret" { ada.reply_privately(&i, "Only for you: the moon").await } else { ada.reply_to(&i, &format!("Clear skies over {}", i.args)).await };
            r.unwrap();
        }
    });
    w.mobile.install_app(&w.ada.me()).unwrap();
    assert_eq!(w.mobile.installed_apps().iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Ada"]);
    assert!(w.mobile.app_directory("").iter().any(|l| l.bot == w.ada.me().0 && l.installed));

    // Mo's 1:1 with the owner: Ada isn't there, so /weather goes to her.
    let dm = w.mobile.open_dm(&w.owner.me()).unwrap();
    let cmds = bots_in(&w.mobile, &dm, "we");
    assert_eq!((cmds.len(), cmds[0].app.as_str(), cmds[0].description.as_str()), (1, "Ada", ""), "{cmds:?}");
    assert_eq!(w.mobile.command_hint(&dm, "/weather Par").map(|h| h.app), Some("Ada".into()));
    w.mobile.send_text(&dm, "/weather Paris", None).await.unwrap();
    let owner_side = guild_core::ids::dm_group(&w.mobile.me()).unwrap();
    let answer = "🤖 Ada · /weather Paris\nClear skies over Paris";
    until("the owner sees Ada's answer, from Mo", || w.owner.messages(&owner_side, 10, None).iter().any(|m| m.body == answer && m.author == w.mobile.me().0)).await;
    assert!(!w.owner.messages(&owner_side, 10, None).iter().any(|m| m.body.starts_with("/weather")), "the use itself went to Ada");
    assert!(parse_app_listing(answer).is_none());
    let mo_ada = guild_core::ids::dm_group(&w.ada.me()).unwrap();
    assert!(w.mobile.messages(&mo_ada, 10, None).iter().any(|m| m.body == "/weather Paris"), "Mo's 1:1 with Ada keeps the use");
    let chat = |g: &guild_core::GroupId| w.mobile.channels(guild_core::HOME).categories.iter().flat_map(|k| k.channels.clone()).find(|c| c.group == g.to_base64());
    assert_eq!(chat(&mo_ada).map(|c| c.unread), Some(0), "Ada's answer, posted in the owner's chat, isn't unread in Mo's 1:1 with her");

    // A private answer shows in the 1:1 with the owner, to Mo alone.
    w.mobile.send_text(&dm, "/weather secret", None).await.unwrap();
    until("Mo sees the private answer", || w.mobile.messages(&dm, 10, None).iter().any(|m| m.ephemeral && m.body == "Only for you: the moon")).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!w.owner.messages(&owner_side, 10, None).iter().any(|m| m.body.contains("moon")));

    // In Night Owls, where Ada is a member, it isn't Mo's app's command.
    assert!(bots_in(&w.mobile, &g, "we").is_empty());
    assert!(w.mobile.app_use_target(&g, "/weather x").is_none());
    // In the 1:1 with Ada herself, the use goes as is.
    assert!(w.mobile.app_use_target(&mo_ada, "/weather x").is_none());
    assert_eq!(bots_in(&w.mobile, &mo_ada, "").len(), 1);

    w.mobile.uninstall_app(&w.ada.me()).unwrap();
    assert!(bots_in(&w.mobile, &dm, "").is_empty());
    w.mobile.send_text(&dm, "/weather Oslo", None).await.unwrap();
    until("now it's plain text", || w.owner.messages(&owner_side, 10, None).iter().any(|m| m.body == "/weather Oslo")).await;
}

/// Typed options (Discord's application command options): the apps hint
/// at what a command takes while it's typed, and the bot's app gets the
/// values by name, with members, channels and roles as ids. A use that
/// doesn't fit (typed in Signal's apps) still reaches the bot, marked.
#[tokio::test]
async fn command_options() {
    use guild_core::options::{CommandOption, OptionKind};
    let w = world().await;
    let g = general(&w);
    let o = |name: &str, kind, required, choices: &[&str]| CommandOption { name: name.into(), kind, required, choices: choices.iter().map(|c| c.to_string()).collect(), ..Default::default() };
    let thank = SlashCommand {
        name: "thank".into(),
        description: "Thank someone".into(),
        options: vec![
            o("who", OptionKind::User, true, &[]),
            CommandOption { suggestions: vec!["for the help".into(), "for the snacks".into()], ..o("why", OptionKind::String, false, &[]) },
            o("size", OptionKind::String, false, &["small", "big"]),
        ],
        ..Default::default()
    };
    let mut bad = thank.clone();
    bad.options.push(o("who", OptionKind::String, false, &[]));
    assert!(w.owner.register_command_list(&w.sid, &w.ada.me(), vec![bad]).await.is_err(), "two options named who");
    w.owner.register_command_list(&w.sid, &w.ada.me(), vec![thank]).await.unwrap();
    until("Mo's app knows", || w.mobile.commands(&w.sid, "").first().is_some_and(|c| c.options.len() == 3)).await;
    assert_eq!(w.mobile.commands(&w.sid, "")[0].usage, "<who> [why] [size]");

    let owner_aci = w.owner.me().0;
    assert!(w.mobile.command_hint(&g, "/thank").is_none(), "not until a space");
    let h = w.mobile.command_hint(&g, "/thank ").unwrap();
    assert_eq!((h.name.as_str(), h.hint.current.as_str(), h.hint.problem.as_str()), ("thank", "who", "who is needed"));
    // The bot's suggestions, filtered here as it's typed.
    let h = w.mobile.command_hint(&g, &format!("/thank <@{owner_aci}> why: sna")).unwrap();
    assert_eq!((h.hint.current.as_str(), h.hint.choices.clone()), ("why", vec!["for the snacks".to_string()]));
    let h = w.mobile.command_hint(&g, &format!("/thank <@{owner_aci}> for the server size: b")).unwrap();
    assert_eq!((h.hint.current.as_str(), h.hint.choices.clone(), h.hint.problem.as_str()), ("size", vec!["big".to_string()], "size is one of: small, big"));

    let mut asked = w.ada.interactions();
    w.mobile.send_text(&g, &format!("/thank <@{owner_aci}> for the server size: BIG"), None).await.unwrap();
    let i = tokio::time::timeout(WAIT, asked.recv()).await.unwrap().unwrap();
    assert_eq!(i.invalid, "");
    assert_eq!((i.options["who"].as_str(), i.options["why"].as_str(), i.options["size"].as_str()), (owner_aci.as_str(), "for the server", "big"));
    assert_eq!(i.option_labels["who"], "Owner");
    // Typed by name, as someone on Signal's app might.
    w.mobile.send_text(&g, "/thank who: Owner", None).await.unwrap();
    let i = tokio::time::timeout(WAIT, asked.recv()).await.unwrap().unwrap();
    assert_eq!((i.options["who"].as_str(), i.invalid.as_str()), (owner_aci.as_str(), ""));
    w.mobile.send_text(&g, "/thank nobody", None).await.unwrap();
    let i = tokio::time::timeout(WAIT, asked.recv()).await.unwrap().unwrap();
    assert!(i.options.is_empty() && i.invalid == "who: there's no member nobody", "{i:?}");
}

/// Discord's per-command permissions: a command limited to some roles or
/// channels isn't offered elsewhere, and the bot's app ignores uses from
/// anyone else. Registering again keeps the limits.
#[tokio::test]
async fn commands_limited_to_roles_and_channels() {
    use std::collections::BTreeSet;
    let w = world().await;
    let g = general(&w);
    w.owner.register_commands(&w.sid, &w.ada.me(), vec![("secret".into(), "Staff only".into(), String::new())]).await.unwrap();
    let staff = w.owner.create_role(&w.sid, "Staff", 0x3498DB, Permissions(0), false).await.unwrap();
    let m = w.owner.manifest(&w.sid).unwrap();
    let general_id = m.channels[0].id.clone();
    let other = w.owner.create_channel(&w.sid, "bots", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();

    assert!(w.mobile.set_command_access(&w.sid, "secret", [staff.clone()].into(), BTreeSet::new()).await.is_err(), "Mo can't manage commands");
    w.owner.set_command_access(&w.sid, "secret", [staff.clone()].into(), BTreeSet::new()).await.unwrap();
    assert_eq!(w.owner.commands(&w.sid, "")[0].access, "Staff");
    let limited = |c: &Client| c.commands(&w.sid, "").first().is_some_and(|c| !c.roles.is_empty());
    until("everyone's apps know", || limited(&w.ada) && limited(&w.mobile)).await;
    let mut asked = w.ada.interactions();
    assert!(bots_in(&w.mobile, &g, "").is_empty(), "not offered to Mo");
    assert_eq!(bots_in(&w.owner, &g, "").len(), 1, "the owner manages commands");
    w.mobile.send_text(&g, "/secret please", None).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(asked.try_recv().is_err(), "Ada's app ignores Mo");

    // Mo gets the role.
    w.owner.set_role(&w.sid, &w.mobile.me(), &staff, true).await.unwrap();
    until("Mo is offered /secret", || bots_in(&w.mobile, &g, "").len() == 1).await;
    until("Ada's app knows Mo is staff", || w.ada.manifest(&w.sid).unwrap().members.get(&w.mobile.me()).is_some_and(|m| m.roles.contains(&staff))).await;
    w.mobile.send_text(&g, "/secret now", None).await.unwrap();
    let i = tokio::time::timeout(WAIT, asked.recv()).await.unwrap().unwrap();
    assert_eq!((i.command.as_str(), i.args.as_str()), ("secret", "now"));

    // Only in #bots now, and registering again keeps that.
    w.owner.set_command_access(&w.sid, "secret", [staff.clone()].into(), [other.clone()].into()).await.unwrap();
    w.owner.register_commands(&w.sid, &w.ada.me(), vec![("secret".into(), "Staff only, in #bots".into(), String::new())]).await.unwrap();
    let c = &w.owner.commands(&w.sid, "")[0];
    assert_eq!((c.description.as_str(), c.access.as_str()), ("Staff only, in #bots", "Staff · #bots"));
    until("Mo isn't offered it in #general", || bots_in(&w.mobile, &g, "").is_empty()).await;
    until("Ada's app knows", || w.ada.commands(&w.sid, "").first().is_some_and(|c| !c.channels.is_empty())).await;
    w.mobile.send_text(&g, "/secret here?", None).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(asked.try_recv().is_err(), "not in #general");
    let bots = w.owner.manifest(&w.sid).unwrap().channel(&other).unwrap().group.id;
    until("Mo is offered it in #bots", || bots_in(&w.mobile, &bots, "").len() == 1).await;
    assert_ne!(general_id, other);
}

/// Discord's ephemeral replies: a bot answers one person 1:1, headed with
/// the channel, and their app shows it in that channel, marked as theirs
/// alone, until dismissed. Not a 1:1 chat, and nobody else sees it.
#[tokio::test]
async fn bot_answers_only_you_can_see() {
    let w = world().await;
    let g = general(&w);
    w.owner.register_commands(&w.sid, &w.ada.me(), vec![("secret".into(), "Tell me a secret".into(), String::new())]).await.unwrap();
    until("Ada's app knows", || !w.ada.commands(&w.sid, "").is_empty()).await;
    let mut asked = w.ada.interactions();
    w.mobile.send_text(&g, "/secret", None).await.unwrap();
    let i = tokio::time::timeout(WAIT, asked.recv()).await.unwrap().unwrap();
    let at = w.ada.reply_privately(&i, "The owls are not what they seem").await.unwrap();
    until("Mo sees it in #general, as his alone", || {
        w.mobile.messages(&g, 10, None).iter().any(|m| m.ephemeral && m.sent_at == at && m.body == "The owls are not what they seem" && m.author == w.ada.me().0)
    })
    .await;
    let home = |c: &Client| c.channels(guild_core::HOME).categories.iter().flat_map(|k| k.channels.iter().map(|ch| ch.name.clone())).collect::<Vec<_>>();
    assert!(!home(&w.mobile).iter().any(|n| n == "Ada"), "not a 1:1 chat: {:?}", home(&w.mobile));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!w.owner.messages(&g, 10, None).iter().any(|m| m.body.contains("owls are not")), "nobody else sees it");
    // In the page of its time, as a list that isn't at the newest reads it.
    let page = |before: u64| w.mobile.messages(&g, 10, Some(before)).iter().any(|m| m.ephemeral);
    assert!(page(at + 1) && !page(at));
    w.mobile.dismiss_ephemeral(&g, &w.ada.me(), at);
    assert!(!w.mobile.messages(&g, 10, None).iter().any(|m| m.ephemeral));

    // The same header from someone who isn't a bot here stays a 1:1 message.
    let dm = guild_core::ids::dm_group(&w.mobile.me()).unwrap();
    w.owner.send_text(&dm, &format!("{}Night Owls #general\nfake", guild_core::EPHEMERAL_HEAD), None).await.unwrap();
    until("Mo has it as a 1:1 message", || home(&w.mobile).iter().any(|n| n == "Owner")).await;
    assert!(!w.mobile.messages(&g, 10, None).iter().any(|m| m.ephemeral));

    // And so does Ada's, for a channel she isn't in.
    let staff = w.owner.create_role(&w.sid, "Staff", 0x3498DB, Permissions(0), false).await.unwrap();
    let ch = w.owner.create_channel(&w.sid, "staff", None, ChannelKind::Text, Visibility::Roles([staff.clone()].into())).await.unwrap();
    let sg = w.owner.manifest(&w.sid).unwrap().channel(&ch).unwrap().group.id;
    w.owner.set_role(&w.sid, &w.mobile.me(), &staff, true).await.unwrap();
    until("Mo is in #staff", || members_of(&w.net, &sg).contains(&w.mobile.me()) && w.mobile.messages(&sg, 1, None).len() < 2).await;
    until("Mo's app knows", || w.mobile.channels(w.sid.as_str()).categories.iter().flat_map(|k| k.channels.iter()).any(|c| c.name == "staff")).await;
    w.ada.send_text(&dm, &format!("{}Night Owls #staff\nsneaky", guild_core::EPHEMERAL_HEAD), None).await.unwrap();
    until("Mo has Ada's as a 1:1 message", || home(&w.mobile).iter().any(|n| n == "Ada")).await;
    assert!(!w.mobile.messages(&sg, 10, None).iter().any(|m| m.ephemeral));
}

/// A bot's form: shown to the one person it's for, answered, and read
/// only by the bot's app.
#[tokio::test]
async fn bot_forms() {
    use guild_core::modal::ModalField;
    let w = world().await;
    let g = general(&w);
    w.owner.register_commands(&w.sid, &w.ada.me(), vec![("report".into(), "Report a problem".into(), String::new())]).await.unwrap();
    until("Ada's app knows", || !w.ada.commands(&w.sid, "").is_empty()).await;
    let mut asked = w.ada.interactions();
    let mut forms = w.mobile.modal_requests();
    let mut owner_forms = w.owner.modal_requests();
    w.mobile.send_text(&g, "/report", None).await.unwrap();
    let i = tokio::time::timeout(WAIT, asked.recv()).await.unwrap().unwrap();
    let field = |id: &str, required: bool| ModalField { id: id.into(), label: id.into(), required, long: id == "what", ..Default::default() };
    assert!(w.ada.open_modal(&i, "", vec![field("what", true)]).await.is_err(), "needs a title");
    let id = w.ada.open_modal(&i, "Report a problem", vec![field("what", true), field("where", false)]).await.unwrap();
    let f = tokio::time::timeout(WAIT, forms.recv()).await.unwrap().unwrap();
    assert_eq!((f.id.as_str(), f.title.as_str(), f.bot_name.as_str(), f.channel.as_str(), f.fields.len()), (id.as_str(), "Report a problem", "Ada", "general", 2));
    assert_eq!(w.mobile.modals().len(), 1);
    assert!(f.expires_at > guild_core::now_ms() + 14 * 60_000);
    assert!(tokio::time::timeout(Duration::from_millis(200), owner_forms.recv()).await.is_err(), "only Mo's app shows it");
    assert!(w.owner.modals().is_empty());
    let vals = |pairs: &[(&str, &str)]| Some(pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
    assert!(w.mobile.submit_modal(&id, vals(&[("where", "#general")])).await.is_err(), "what is required");
    w.mobile.submit_modal(&id, vals(&[("what", "Someone is spamming"), ("where", "#general")])).await.unwrap();
    assert!(w.mobile.modals().is_empty());
    let a = tokio::time::timeout(WAIT, asked.recv()).await.unwrap().unwrap();
    assert_eq!((a.modal.as_str(), a.author_name.as_str(), a.values["what"].as_str()), (id.as_str(), "Mo", "Someone is spamming"));
    w.ada.reply_to(&a, "Thanks, the mods will look.").await.unwrap();
    until("the answer arrives", || w.mobile.messages(&g, 10, None).iter().any(|m| m.body == "Thanks, the mods will look." && m.quote.is_none())).await;
    // Not a bot: no forms.
    let mine = w.mobile.send_text(&g, "hi", None).await.unwrap();
    let fake = guild_core::views::Interaction { group: g.to_base64(), author: w.ada.me().0, sent_at: mine, ..Default::default() };
    assert!(w.mobile.open_modal(&fake, "Phish", vec![field("password", true)]).await.is_err());
}

/// Calls show as lines in the chat, as in Signal Desktop: ringing (answer
/// here), missed, answered elsewhere, our phone's log, group calls.
#[tokio::test]
async fn call_lines() {
    use guild_core::backend::CallUpdate;
    use guild_core::ids::dm_group;
    let w = world().await;
    let now = guild_core::now_ms();
    let to_mo = dm_group(&w.mobile.me()).unwrap();
    let mo_ada = dm_group(&w.ada.me()).unwrap();
    let line = |at: u64| w.mobile.messages(&mo_ada, 20, None).into_iter().find(|m| m.sent_at == at).and_then(|m| m.call);
    // A stranger can't ring us until we accept their request.
    w.net.call(&w.ada_b, &to_mo, now - 5_000, 6, CallUpdate::Ringing { video: false });
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(line(now - 5_000).is_none());
    w.mobile.answer_request(&mo_ada, guild_core::backend::RequestAnswer::Accept).await.unwrap();
    let mut notes = w.mobile.notifications();
    w.net.call(&w.ada_b, &to_mo, now, 7, CallUpdate::Ringing { video: false });
    until("ringing", || line(now).is_some_and(|c| c.state == "ringing" && c.text == "📞 Incoming voice call")).await;
    let n = tokio::time::timeout(WAIT, notes.recv()).await.unwrap().unwrap();
    assert!(n.body.contains("Incoming voice call"), "{n:?}");
    w.net.call(&w.ada_b, &to_mo, now + 5_000, 7, CallUpdate::Ended { accepted: false });
    until("missed", || line(now).is_some_and(|c| c.state == "missed" && c.text == "📞 Missed voice call")).await;
    // Answered on the phone.
    w.net.call(&w.ada_b, &to_mo, now + 10_000, 8, CallUpdate::Ringing { video: true });
    w.net.call(&w.ada_b, &to_mo, now + 12_000, 8, CallUpdate::Ended { accepted: true });
    until("answered", || line(now + 10_000).is_some_and(|c| c.state == "answered" && c.video)).await;
    // Our phone's log of a call we made.
    w.net.sync_call(&w.mobile_b, &w.ada.me(), now + 20_000, 9, CallUpdate::Logged { video: false, outgoing: true, accepted: false });
    until("our unanswered call", || {
        w.mobile.messages(&mo_ada, 20, None).iter().any(|m| m.sent_at == now + 20_000 && m.author == w.mobile.me().0 && m.call.as_ref().is_some_and(|c| c.text == "📞 Outgoing voice call · no answer"))
    })
    .await;
    // A group call, once however many join.
    let g = general(&w);
    w.net.call(&w.ada_b, &g, now + 30_000, 42, CallUpdate::GroupCall);
    w.net.call(&w.owner_b, &g, now + 31_000, 42, CallUpdate::GroupCall);
    until("Ada started a group call", || w.mobile.messages(&g, 20, None).iter().any(|m| m.call.as_ref().is_some_and(|c| c.text == "📞 Ada started a group call"))).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(w.mobile.messages(&g, 20, None).iter().filter(|m| m.call.is_some()).count(), 1);
    // Ringing with no word for a minute reads as missed.
    let stale = guild_core::backend::CallInfo { state: "ringing".into(), ..Default::default() };
    assert_eq!(stale.state_at(now + 61_000, now), "missed");
}

/// Favourite GIFs: save one someone sent, list it, send it again (flagged
/// as a GIF), forget it.
#[tokio::test]
async fn favourite_gifs() {
    let w = world().await;
    let g = general(&w);
    let dir = std::env::temp_dir().join(format!("sg-gif-{}", uuid_like()));
    std::fs::create_dir_all(&dir).unwrap();
    let gif = dir.join("owl.gif");
    std::fs::write(&gif, b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;").unwrap();
    let png = dir.join("owl.png");
    std::fs::write(&png, b"not really a png").unwrap();
    let at = w.ada.send_attachment(&g, gif.to_str().unwrap(), "").await.unwrap();
    let still = w.ada.send_attachment(&g, png.to_str().unwrap(), "").await.unwrap();
    let ada = w.ada.me();
    until("both arrive", || w.mobile.messages(&g, 30, None).iter().filter(|m| m.sent_at == at || m.sent_at == still).count() == 2).await;
    let r = |sent_at| MessageRef { group: g, author: ada.clone(), sent_at };
    assert!(w.mobile.save_gif(&r(still), 0).await.unwrap_err().to_string().contains("isn't a GIF"));
    assert!(w.mobile.save_gif(&r(at), 1).await.is_err());
    let saved = w.mobile.save_gif(&r(at), 0).await.unwrap();
    assert_eq!(saved.content_type, "image/gif");
    assert!(std::path::Path::new(&saved.path).exists());
    // Saving it again keeps one.
    w.mobile.save_gif(&r(at), 0).await.unwrap();
    assert_eq!(w.mobile.gifs().len(), 1);
    // Send it again: it arrives flagged as a GIF.
    let sent = w.mobile.send_gif(&g, &saved.id).await.unwrap();
    until("Ada gets the GIF", || {
        w.ada.messages(&g, 30, None).iter().any(|m| m.sent_at == sent && m.attachments.len() == 1 && m.attachments[0].gif && m.attachments[0].content_type == "image/gif")
    })
    .await;
    w.mobile.remove_gif(&saved.id).unwrap();
    assert!(w.mobile.gifs().is_empty());
    assert!(!std::path::Path::new(&saved.path).exists());
    assert!(w.mobile.send_gif(&g, &saved.id).await.is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Vanity names (join by a member's Signal username) and discovery
/// (directory channels listing servers).
#[tokio::test]
async fn vanity_names_and_discovery() {
    let w = world().await;
    w.net.set_username(&w.ada_b, "nightowls.01");
    let zed_b = w.net.account("Zed");
    w.net.set_username(&zed_b, "zed.42");
    assert!(w.owner.set_vanity(&w.sid, Some("nobody.99")).await.is_err());
    assert!(w.owner.set_vanity(&w.sid, Some("zed.42")).await.unwrap_err().to_string().contains("isn't in this server"));
    assert!(w.owner.set_vanity(&w.sid, Some("no dots")).await.is_err());
    assert!(w.mobile.set_vanity(&w.sid, Some("nightowls.01")).await.is_err(), "needs manage_server");
    w.owner.set_vanity(&w.sid, Some("@NightOwls.01")).await.unwrap();
    until("Ada hosts the name", || w.ada.manifest(&w.sid).is_some_and(|m| m.vanity.as_ref().is_some_and(|v| v.host == w.ada.me() && v.name == "nightowls.01"))).await;
    // With the link off, the name says so.
    let zed = client(&zed_b).await;
    let e = zed.resolve_vanity("nightowls.01").await.unwrap_err().to_string();
    assert!(e.contains("isn't taking new members"), "{e}");
    // With it on, the name gives the link, and the link lets you in.
    let control = w.owner.manifest(&w.sid).unwrap().control_group.id;
    w.owner.set_invites(&w.sid, InviteMode::Open).await.unwrap();
    until("the link is on", || w.net.group(&control).unwrap().invite_link.is_some()).await;
    let url = w.owner.channels(w.sid.as_str()).invite_link.unwrap();
    until("Ada's app has the link to give", || w.ada.channels(w.sid.as_str()).invite_link.as_deref() == Some(url.as_str())).await;
    let ola = client(&w.net.account("Ola")).await;
    assert_eq!(ola.resolve_vanity("@nightowls.01").await.unwrap(), url);
    // An open server's link previews as one you just join.
    until("the preview says open", || {
        w.net.group(&control).is_some_and(|g| g.description.contains(guild_core::planner::OPEN_LINE))
    })
    .await;
    let p = ola.preview_invite(&url).await.unwrap();
    assert!(p.server && !p.approval && p.title == "Night Owls" && p.description.is_empty(), "{p:?}");
    ola.join_by_link(&url).await.unwrap();
    until("Ola is in", || w.owner.manifest(&w.sid).is_some_and(|m| m.is_member(&ola.me()))).await;
    assert!(ola.resolve_vanity("nobody.99").await.is_err());

    // Discovery: list the server, make #general a directory, post it.
    let gen_ch = w.owner.manifest(&w.sid).unwrap().channels[0].id.clone();
    let g = general(&w);
    assert!(w.owner.post_listing(&w.sid, &g).await.unwrap_err().to_string().contains("listing first"));
    w.owner.set_listing(&w.sid, Some(("Night owls who build things", &["Builds".into(), "owls".into(), "#owls".into()]))).await.unwrap();
    assert_eq!(w.owner.manifest(&w.sid).unwrap().listing.unwrap().tags, vec!["builds", "owls"]);
    assert!(w.owner.post_listing(&w.sid, &g).await.unwrap_err().to_string().contains("isn't a directory"));
    assert!(w.mobile.set_directory(&w.sid, &gen_ch, true).await.is_err(), "needs manage_channels");
    w.owner.set_directory(&w.sid, &gen_ch, true).await.unwrap();
    until("Mo has the directory", || w.mobile.manifest(&w.sid).is_some_and(|m| m.directories.contains(&gen_ch))).await;
    assert_eq!(w.mobile.directories().iter().map(|d| (d.server.as_str(), d.channel.as_str())).collect::<Vec<_>>(), [("Night Owls", "general")]);
    w.owner.post_listing(&w.sid, &g).await.unwrap();
    let listed = |c: &Client| {
        c.discover("").iter().any(|l| {
            l.name == "Night Owls" && l.url == url && l.tags == ["builds", "owls"] && l.vanity.as_deref() == Some("nightowls.01") && l.description == "Night owls who build things" && l.channel == "general"
        })
    };
    until("Mo discovers it", || listed(&w.mobile)).await;
    assert_eq!(w.mobile.discover("BUILD").len(), 1);
    assert!(w.mobile.discover("cats").is_empty());
    // Posting it again replaces the old post.
    w.owner.post_listing(&w.sid, &g).await.unwrap();
    until("one post", || w.owner.messages(&g, 50, None).iter().filter(|m| m.body.starts_with("🧭 Night Owls")).count() == 1).await;
    assert_eq!(w.owner.discover("").len(), 1);
    // A new link: the poster's app re-posts the listing with it.
    w.owner.reset_invite_link(&w.sid).await.unwrap();
    until("the listing has the new link", || {
        let now = w.owner.channels(w.sid.as_str()).invite_link;
        now.as_deref().is_some_and(|u| u != url) && w.mobile.discover("").iter().any(|l| l.name == "Night Owls" && Some(&l.url) == now.as_ref())
    })
    .await;
    assert_eq!(w.owner.messages(&g, 50, None).iter().filter(|m| m.body.starts_with("🧭 Night Owls")).count(), 1);
    // A link posted by hand is listed too.
    w.ada.send_text(&g, "come hang out https://signal.group/#mock-elsewhere", None).await.unwrap();
    until("the hand-posted link", || w.mobile.discover("hang").iter().any(|l| l.name.is_empty() && l.description == "come hang out" && l.url == "https://signal.group/#mock-elsewhere")).await;
    assert!(w.mobile.post_listing(&w.sid, &g).await.unwrap_err().to_string().contains("manage_server"));
}

#[test]
fn usernames_and_listings() {
    use guild_core::client::{find_invite_url, parse_listing};
    use guild_core::manifest::valid_username;
    for ok in ["nightowls.01", "ada_l.42", "Owl.123456789"] {
        assert!(valid_username(ok), "{ok}");
    }
    for bad in ["ow.01", "1owl.01", "owl.1", "owl.00", "owl.0123", "owl", "owl.12345678901", "ow-l.01", "owl.01.02"] {
        assert!(!valid_username(bad), "{bad}");
    }
    assert_eq!(find_invite_url("join (https://signal.group/#abc).").as_deref(), Some("https://signal.group/#abc"));
    assert!(parse_listing("no link here").is_none());
    let l = parse_listing("🧭 Owls\nWe build.\nAt night.\nTags: a, b\nJoin: https://signal.group/#x\nJoin by name: owls.01").unwrap();
    assert_eq!((l.name.as_str(), l.description.as_str(), l.tags.len(), l.vanity.as_deref()), ("Owls", "We build.\nAt night.", 2, Some("owls.01")));
}

/// A call's end finds its line however the line is kept: with a data
/// folder it may still be waiting to be written.
#[tokio::test]
async fn call_lines_with_a_data_folder() {
    use guild_core::backend::{CallUpdate, RequestAnswer};
    use guild_core::ids::dm_group;
    let dir = std::env::temp_dir().join(format!("sg-calls-{}", uuid_like()));
    let net = MockNetwork::new();
    let a_b = net.account("A");
    let grace_b = net.account("Grace");
    let a = Client::start(Arc::new(a_b.clone()), ClientOptions { data_dir: Some(dir.clone()), ..opts() }).await;
    let dm = dm_group(&grace_b.me()).unwrap();
    a.answer_request(&dm, RequestAnswer::Accept).await.unwrap();
    let to_a = dm_group(&a.me()).unwrap();
    let now = guild_core::now_ms();
    net.call(&grace_b, &to_a, now, 1, CallUpdate::Ringing { video: false });
    net.call(&grace_b, &to_a, now + 1, 1, CallUpdate::Ended { accepted: false });
    until("missed", || a.messages(&dm, 20, None).iter().any(|m| m.call.as_ref().is_some_and(|c| c.state == "missed"))).await;
    a.save_now();
    a.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// GIF search with the user's own GIPHY key: off without one, only GIPHY's
/// hosts, found GIFs sent flagged and saved as favourites.
#[tokio::test]
async fn gif_search_with_your_own_key() {
    let w = world().await;
    let g = general(&w);
    assert!(!w.mobile.gif_search_on());
    assert!(w.mobile.search_gifs("owl", 0).await.unwrap_err().to_string().contains("GIPHY API key"));
    assert!(w.mobile.set_gif_search_key(Some("not a key")).is_err());
    let key = "abcDEF1234567890xyz";
    w.mobile.set_gif_search_key(Some(key)).unwrap();
    assert!(w.mobile.gif_search_on());
    let owl = guild_core::demo::blinking_owl_gif();
    // The app names the file it sends after the GIF's id, in the temp
    // folder other test processes share: an id of this run's own.
    let owl_id = format!("owl{}", uuid_like());
    let answer = serde_json::json!({"data": [
        {"id": owl_id, "title": "Blinking owl", "images": {
            "fixed_width": {"url": "https://media.giphy.com/media/owl1/200w.gif", "width": "32", "height": "32", "size": owl.len().to_string()},
            "fixed_width_small": {"url": "https://media.giphy.com/media/owl1/100w.gif"}}},
        {"id": "bad", "title": "elsewhere", "images": {"fixed_width": {"url": "https://evil.example/bad.gif"}}}],
        "meta": {"status": 200, "msg": "OK"}});
    w.net.set_http("https://api.giphy.com/v1/gifs/", answer.to_string().into_bytes());
    w.net.set_http("https://media.giphy.com/media/owl1/", owl.clone());
    let found = w.mobile.search_gifs("owl at night", 0).await.unwrap();
    assert_eq!(found.len(), 1, "only GIPHY's hosts: {found:?}");
    assert!(w.net.http_log().iter().any(|u| u.contains("/search?") && u.contains(&format!("api_key={key}")) && u.contains("q=owl%20at%20night")));
    assert!(!w.mobile.search_gifs("", 0).await.unwrap().is_empty());
    assert!(w.net.http_log().iter().any(|u| u.contains("/trending?")));
    assert_eq!(w.mobile.gif_bytes(&found[0].preview_url).await.unwrap(), owl);
    assert!(w.mobile.gif_bytes("https://evil.example/x.gif").await.is_err());
    assert!(!w.net.http_log().iter().any(|u| u.contains("evil")));
    // Send one: it arrives flagged as a GIF.
    let at = w.mobile.send_found_gif(&g, &found[0]).await.unwrap();
    let mo = w.mobile.me().0;
    until("Ada gets the GIF", || w.ada.messages(&g, 30, None).iter().any(|m| m.sent_at == at && m.author == mo && m.attachments.first().is_some_and(|a| a.gif && a.content_type == "image/gif"))).await;
    // Save one as a favourite.
    let fav = w.mobile.save_found_gif(&found[0]).await.unwrap();
    assert!(w.mobile.gifs().iter().any(|f| f.id == fav.id));
    w.mobile.remove_gif(&fav.id).unwrap();
    // A refused key reads as such.
    w.net.set_http("https://api.giphy.com/v1/gifs/search", br#"{"data":[],"meta":{"status":401,"msg":"Unauthorized"}}"#.to_vec());
    assert!(w.mobile.search_gifs("owl", 0).await.unwrap_err().to_string().contains("401"));
    w.mobile.set_gif_search_key(None).unwrap();
    assert!(!w.mobile.gif_search_on());

    // The key is kept in the data folder.
    let dir = std::env::temp_dir().join(format!("sg-giphy-{}", uuid_like()));
    let z_b = w.net.account("Zed");
    {
        let z = Client::start(Arc::new(z_b.clone()), ClientOptions { data_dir: Some(dir.clone()), ..opts() }).await;
        z.set_gif_search_key(Some(key)).unwrap();
        z.shutdown();
    }
    let z = Client::start(Arc::new(z_b.clone()), ClientOptions { data_dir: Some(dir.clone()), ..opts() }).await;
    assert!(z.gif_search_on());
    z.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Call signaling is carried for a calling engine: it arrives with who sent
/// it and from which device, never from someone we've blocked, and leaves
/// no trace in chats.
#[tokio::test]
async fn call_signaling_is_carried() {
    use guild_core::backend::{CallSignal, HangupKind};
    let w = world().await;
    let mut signals = w.mobile.call_signals();
    let offer = CallSignal::Offer { id: 9, video: true, opaque: vec![1, 2, 3] };
    // Not while Ada is a message request we haven't accepted. (Mo's app
    // takes events in order: once it has Ada's next post, it has dealt with
    // the offer, so accepting can't let a late one through.)
    w.ada.send_call_signal(&w.mobile.me(), None, offer.clone()).await.unwrap();
    let g = general(&w);
    let after = w.ada.send_text(&g, "after the offer", None).await.unwrap();
    until("Mo's app has dealt with the offer", || w.mobile.messages(&g, 10, None).iter().any(|m| m.sent_at == after)).await;
    assert!(signals.try_recv().is_err());
    let dm = guild_core::ids::dm_group(&w.ada.me()).unwrap();
    w.mobile.answer_request(&dm, RequestAnswer::Accept).await.unwrap();
    w.ada.send_call_signal(&w.mobile.me(), None, offer.clone()).await.unwrap();
    let got = tokio::time::timeout(WAIT, signals.recv()).await.unwrap().unwrap();
    assert_eq!((got.peer, got.device, got.to_device, got.signal), (w.ada.me(), 1, None, offer));
    let hangup = CallSignal::Hangup { id: 9, kind: HangupKind::Accepted, device: 2 };
    w.ada.send_call_signal(&w.mobile.me(), Some(2), hangup.clone()).await.unwrap();
    let got = tokio::time::timeout(WAIT, signals.recv()).await.unwrap().unwrap();
    assert_eq!((got.to_device, got.signal), (Some(2), hangup));
    assert!(w.mobile.messages(&guild_core::ids::dm_group(&w.ada.me()).unwrap(), 10, None).is_empty());
    // Nothing from someone we've blocked.
    w.mobile.set_blocked(&w.ada.me(), true).await.unwrap();
    w.ada.send_call_signal(&w.mobile.me(), None, CallSignal::Busy { id: 10 }).await.unwrap();
    assert!(tokio::time::timeout(Duration::from_millis(300), signals.recv()).await.is_err());
    assert!(w.ada.send_call_signal(&guild_core::ids::Aci("00000000-0000-4000-8000-0000000000ff".into()), None, CallSignal::Busy { id: 1 }).await.is_err());
}

/// The demo's calls act a call out, and leave its line in the chat.
#[tokio::test]
async fn demo_calls_act_it_out() {
    use guild_core::calls::{CallControl, CallEvent, CallPhase, DemoCalls};
    let w = world().await;
    let mut calls = DemoCalls::new(w.mobile.clone());
    calls.answer_after = Duration::from_millis(50);
    let mut ev = calls.events();
    async fn phase(ev: &mut tokio::sync::mpsc::UnboundedReceiver<CallEvent>) -> CallPhase {
        loop {
            if let CallEvent::Phase { phase, .. } = tokio::time::timeout(WAIT, ev.recv()).await.unwrap().unwrap() {
                return phase;
            }
        }
    }
    calls.place(&w.ada.me()).await.unwrap();
    assert!(calls.place(&w.linus.me()).await.is_err(), "one call at a time");
    assert_eq!(phase(&mut ev).await, CallPhase::Outgoing { video: false });
    assert_eq!(phase(&mut ev).await, CallPhase::Ringing);
    assert_eq!(phase(&mut ev).await, CallPhase::Connected);
    calls.hangup();
    assert_eq!(phase(&mut ev).await, CallPhase::Ended("LocalHangup".into()));
    let dm = guild_core::ids::dm_group(&w.ada.me()).unwrap();
    until("the call's line", || w.mobile.messages(&dm, 5, None).iter().any(|m| m.call.as_ref().is_some_and(|c| c.outgoing && c.state == "answered"))).await;

    // Someone calls us; we don't answer.
    let id = calls.ring(&w.linus.me());
    assert_eq!(phase(&mut ev).await, CallPhase::Concluded);
    assert_eq!(phase(&mut ev).await, CallPhase::Incoming { video: false });
    calls.accept(id + 1);
    calls.hangup();
    let dm = guild_core::ids::dm_group(&w.linus.me()).unwrap();
    until("a missed call", || w.mobile.messages(&dm, 5, None).iter().any(|m| m.call.as_ref().is_some_and(|c| !c.outgoing && c.state == "missed"))).await;

    // No answer; and from any thread.
    calls.answer_after = Duration::from_secs(60);
    let calls = Arc::new(calls);
    calls.place(&w.owner.me()).await.unwrap();
    let c2 = calls.clone();
    std::thread::spawn(move || c2.remote_end("Timeout")).join().unwrap();
    // (Past the last call's end, still queued.)
    while phase(&mut ev).await != CallPhase::Ended("Timeout".into()) {}
    let dm = guild_core::ids::dm_group(&w.owner.me()).unwrap();
    until("an unanswered call", || w.mobile.messages(&dm, 5, None).iter().any(|m| m.call.as_ref().is_some_and(|c| c.outgoing && c.state == "unanswered"))).await;
}

/// A voice channel is a channel like any other underneath (an open Signal
/// group, chat included), marked so the apps offer its call.
#[tokio::test]
async fn voice_channels() {
    let w = world().await;
    let lounge = w.owner.create_channel(&w.sid, "Lounge", None, ChannelKind::Voice, Visibility::Everyone).await.unwrap();
    let v = w.owner.manifest(&w.sid).unwrap().version;
    until("ada has it", || w.ada.manifest(&w.sid).is_some_and(|m| m.version == v)).await;
    let m = w.ada.manifest(&w.sid).unwrap();
    let ch = m.channels.iter().find(|c| c.id == lounge).unwrap();
    assert_eq!(ch.kind, ChannelKind::Voice);
    // Voice channels keep their names as typed; text channels are slugs.
    assert_eq!(ch.name, "Lounge");
    assert!(serde_json::to_string(&m).unwrap().contains("\"voice\""));
    let study = w.owner.create_channel(&w.sid, "  Study   Hall ", None, ChannelKind::Voice, Visibility::Everyone).await.unwrap();
    let name = |id: &ChannelId| w.owner.manifest(&w.sid).unwrap().channels.iter().find(|c| &c.id == id).unwrap().name.clone();
    assert_eq!(name(&study), "Study Hall");
    w.owner.edit_channel(&w.sid, &study, guild_core::client::ChannelEdit { kind: Some(ChannelKind::Text), ..Default::default() }).await.unwrap();
    assert_eq!(name(&study), "study-hall");
    // "#" isn't a name, for a new channel or an old one.
    assert!(w.owner.create_channel(&w.sid, "#", None, ChannelKind::Text, Visibility::Everyone).await.is_err());
    assert!(w.owner.edit_channel(&w.sid, &study, guild_core::client::ChannelEdit { name: Some(" # ".into()), ..Default::default() }).await.is_err());
    assert_eq!(name(&study), "study-hall");
    let tree = w.ada.channels(&w.sid.0);
    let view = tree.categories.iter().flat_map(|c| &c.channels).find(|c| c.id == lounge.0).unwrap();
    assert_eq!(view.kind, "voice");
    // Its chat works as any channel's.
    let g = ch.group.id;
    until("ada is in its group", || members_of(&w.net, &g).contains(&w.ada.me())).await;
    w.ada.send_text(&g, "brb, grabbing headphones", None).await.unwrap();
    until("owner sees it", || w.owner.messages(&g, 5, None).iter().any(|m| m.body == "brb, grabbing headphones")).await;
}

/// The demo's group calls: join, others come and go, peeks see who's in.
#[tokio::test]
async fn demo_group_calls() {
    use guild_core::calls::{CallControl, CallEvent, CallPerson, DemoCalls, GroupCallPhase};
    let w = world().await;
    let calls = DemoCalls::new(w.mobile.clone());
    let g = general(&w);
    calls.seat(&g, &w.ada.me());
    assert_eq!(calls.peek_group(&g).await.unwrap(), vec![w.ada.me()]);
    let mut ev = calls.events();
    calls.join_group(&g).await.unwrap();
    assert!(calls.join_group(&g).await.is_err());
    let mut phases = vec![];
    while phases.last() != Some(&GroupCallPhase::Joined) {
        if let CallEvent::Group { phase, .. } = ev.recv().await.unwrap() {
            phases.push(phase);
        }
    }
    assert_eq!(phases, [GroupCallPhase::Connecting, GroupCallPhase::Joining, GroupCallPhase::Joined]);
    // Ada was already sitting in it.
    async fn people(ev: &mut tokio::sync::mpsc::UnboundedReceiver<CallEvent>) -> Vec<CallPerson> {
        loop {
            if let CallEvent::GroupPeople { people, .. } = ev.recv().await.unwrap() {
                break people;
            }
        }
    }
    let who = |p: Vec<CallPerson>| p.into_iter().map(|p| (p.who, p.muted, p.video)).collect::<Vec<_>>();
    assert_eq!(who(people(&mut ev).await), vec![(w.ada.me(), false, false)]);
    calls.group_join_by(&w.ada.me(), true);
    assert_eq!(who(people(&mut ev).await), vec![(w.ada.me(), true, false)]);
    // Ada's camera: GroupPeople says so, and frames come for her device.
    let (tx, mut frames) = tokio::sync::mpsc::unbounded_channel();
    calls.set_video_sink(Some(Arc::new(move |from, f: guild_core::calls::VideoFrame| {
        let _ = tx.send((from, f.width, f.height, f.rgba.len()));
    })));
    calls.group_video_by(&w.ada.me(), true, false);
    let ada = people(&mut ev).await.remove(0);
    assert!(ada.video && !ada.presenting && ada.demux != 0);
    let (from, fw, fh, len) = frames.recv().await.unwrap();
    assert_eq!(from, guild_core::calls::VideoFrom::Device(ada.demux));
    assert_eq!(len, (fw * fh * 4) as usize);
    calls.react("🎉");
    loop {
        if let CallEvent::Reactions { reactions, .. } = ev.recv().await.unwrap() {
            assert_eq!(reactions, vec![(w.mobile.me(), "🎉".to_string())]);
            break;
        }
    }
    assert!(calls.peek_group(&g).await.unwrap().contains(&w.mobile.me()));
    calls.leave_group();
    loop {
        if let CallEvent::Group { phase, .. } = ev.recv().await.unwrap() {
            assert_eq!(phase, GroupCallPhase::Left);
            break;
        }
    }
    calls.join_group(&g).await.unwrap();
}

/// Demo mode's call links: made, read back, joined as a group call under
/// the link's room; nonsense isn't a link.
#[tokio::test]
async fn demo_call_links() {
    use guild_core::calls::{CallControl, CallEvent, DemoCalls, GroupCallPhase};
    let w = world().await;
    let calls = DemoCalls::new(w.mobile.clone());
    let made = calls.create_call_link("  Book club ").await.unwrap();
    assert!(made.link.starts_with("https://signal.link/call/#key="), "{}", made.link);
    assert_eq!(made.name, "Book club");
    assert!(made.expires_at > guild_core::ids::now_ms());
    assert_eq!(calls.read_call_link(&made.link).await.unwrap(), made);
    assert!(calls.read_call_link("https://example.com").await.unwrap_err().to_string().contains("isn't"));
    let mut ev = calls.events();
    assert_eq!(calls.join_call_link(&made.link).await.unwrap(), made.room);
    assert!(calls.join_call_link(&made.link).await.is_err(), "one call at a time");
    loop {
        if let CallEvent::Group { group, phase: GroupCallPhase::Joined } = ev.recv().await.unwrap() {
            assert_eq!(group, made.room);
            break;
        }
    }
    calls.leave_group();
    // Another's link (well formed, not made here) still joins.
    let other = "https://signal.link/call/#key=bcdf-ghkm-npqr-stxz-bcdf-ghkm-npqr-stxz";
    assert!(calls.read_call_link(other).await.is_err());
    calls.join_call_link(other).await.unwrap();
}

/// Stage channels: moderators bring people up and send them down, anyone
/// steps down alone, nobody else climbs up; the call side raises hands and
/// asks unmuted listeners to mute.
#[tokio::test]
async fn stage_channels() {
    use guild_core::calls::{stage_to_mute, CallControl, CallEvent, CallPerson, DemoCalls};
    let w = world().await;
    let ch = w.owner.create_channel(&w.sid, "  Town   Hall ", None, ChannelKind::Stage, Visibility::Everyone).await.unwrap();
    let view = |c: &Client| {
        c.channels(&w.sid.0).categories.into_iter().flat_map(|k| k.channels).find(|x| x.id == ch.0).unwrap()
    };
    let v = w.owner.manifest(&w.sid).unwrap().version;
    until("ada has it", || w.ada.manifest(&w.sid).is_some_and(|m| m.version >= v)).await;
    let v = view(&w.owner);
    assert_eq!((v.name.as_str(), v.kind.as_str(), v.stage_moderator), ("Town Hall", "stage", true));
    assert!(v.speakers.is_empty());

    // The owner brings Ada up; everyone sees it.
    w.owner.set_speaker(&w.sid, &ch, &w.ada.me(), true).await.unwrap();
    until("ada on stage", || view(&w.ada).speakers == vec![w.ada.me().0.clone()]).await;
    assert!(!view(&w.ada).stage_moderator);
    // Ada can't bring the mobile account up, or send someone else down...
    assert!(w.ada.set_speaker(&w.sid, &ch, &w.mobile.me(), true).await.is_err());
    // ...but steps down herself.
    w.ada.set_speaker(&w.sid, &ch, &w.ada.me(), false).await.unwrap();
    until("ada off stage", || view(&w.owner).speakers.is_empty()).await;
    // Only stage channels have stages.
    let general = w.owner.manifest(&w.sid).unwrap().channels.iter().find(|c| c.kind == ChannelKind::Text).unwrap().id.clone();
    assert!(w.owner.set_speaker(&w.sid, &general, &w.ada.me(), true).await.is_err());
    // Ending the stage sends everyone down.
    w.owner.set_speaker(&w.sid, &ch, &w.ada.me(), true).await.unwrap();
    w.owner.set_speaker(&w.sid, &ch, &w.owner.me(), true).await.unwrap();
    assert_eq!(view(&w.owner).speakers.len(), 2);
    w.owner.end_stage(&w.sid, &ch).await.unwrap();
    until("stage ended", || view(&w.ada).speakers.is_empty()).await;

    // Whom a moderator's app asks to mute: unmuted listeners only.
    let p = |a: &Aci, muted| CallPerson { who: a.clone(), muted, ..Default::default() };
    let speakers = vec![w.ada.me().0.clone()];
    let people = [p(&w.ada.me(), false), p(&w.mobile.me(), false), p(&w.owner.me(), true)];
    assert_eq!(stage_to_mute(&speakers, &people), vec![w.mobile.me()]);

    // The call side, in the demo: hands go up in order, a remote mute mutes.
    let calls = DemoCalls::new(w.owner.clone());
    let room = view(&w.owner).group;
    let group = GroupId::from_base64(&room).unwrap();
    let mut ev = calls.events();
    calls.join_group(&group).await.unwrap();
    calls.group_join_by(&w.mobile.me(), false);
    calls.group_hand_by(&w.mobile.me(), true);
    calls.raise_hand(true);
    calls.remote_mute(&w.mobile.me());
    calls.group_mute_me_by(&w.ada.me());
    let (mut hands, mut muted, mut told) = (vec![], false, None);
    while hands.len() < 2 || !muted || told.is_none() {
        match ev.recv().await.unwrap() {
            CallEvent::RaisedHands { hands: h, .. } => hands = h,
            CallEvent::GroupPeople { people, .. } => muted = people.iter().any(|x| x.who == w.mobile.me() && x.muted),
            CallEvent::MutedBy { by, .. } => told = Some(by),
            _ => {}
        }
    }
    assert_eq!(hands, vec![w.mobile.me(), w.owner.me()]);
    assert_eq!(told, Some(w.ada.me()));
}

/// A stage's call as both apps run it (core's GroupCallState driving the
/// demo's calls): the audience joins with the microphone off and can't
/// send video, a speaker taken down is muted at once, and a ring from
/// someone blocked never shows.
#[tokio::test]
async fn stage_calls_follow_core() {
    use guild_core::calls::{Around, CallAction, CallControl, CallInput, DemoCalls, GroupCallState, Stage};
    let w = world().await;
    let ch = w.owner.create_channel(&w.sid, "Town Hall", None, ChannelKind::Stage, Visibility::Everyone).await.unwrap();
    let view = |c: &Client| c.channels(&w.sid.0).categories.into_iter().flat_map(|k| k.channels).find(|x| x.id == ch.0);
    w.owner.set_speaker(&w.sid, &ch, &w.ada.me(), true).await.unwrap();
    until("the mobile account sees Ada on the stage", || view(&w.mobile).is_some_and(|v| v.speakers == vec![w.ada.me().0.clone()])).await;
    let group = GroupId::from_base64(&view(&w.mobile).unwrap().group).unwrap();

    // The mobile account's app: its call state, the demo's engine.
    let calls = DemoCalls::new(w.mobile.clone());
    let mut ev = calls.events();
    let mut s = GroupCallState::new(w.mobile.me());
    let around = || Around { blocked: w.mobile.blocked(), ..Default::default() };
    let now = || guild_core::ids::now_ms();
    let mut said: Vec<CallAction> = vec![];
    // What each app does with the actions.
    async fn act(calls: &DemoCalls, actions: Vec<CallAction>, said: &mut Vec<CallAction>) {
        for a in actions {
            match &a {
                CallAction::Join { group, muted } => {
                    calls.begin(*muted);
                    calls.join_group(group).await.unwrap()
                }
                CallAction::SetMuted { muted } => calls.set_muted(*muted),
                CallAction::Leave => calls.leave_group(),
                _ => {}
            }
            said.push(a);
        }
    }

    let stage = Stage::of(&view(&w.mobile).unwrap());
    assert!(stage.as_ref().is_some_and(|s| !s.moderator));
    act(&calls, s.on_input(CallInput::Join { group, stage, ring: false }, &around(), now()), &mut said).await;
    assert!(said.contains(&CallAction::Join { group, muted: true }), "{said:?}");
    assert!(!calls.mic_on(), "the audience's microphone is never on");
    while !s.live.as_ref().is_some_and(|l| l.phase == guild_core::calls::GroupCallPhase::Joined) {
        let e = tokio::time::timeout(WAIT, ev.recv()).await.unwrap().unwrap();
        act(&calls, s.on_event(&e, &around(), now()), &mut said).await;
    }
    assert!(!calls.mic_on() && s.listener() && !s.can_send_video());
    act(&calls, s.on_input(CallInput::ToggleMute, &around(), now()), &mut said).await;
    assert!(!calls.mic_on(), "pressing Mute doesn't open it");

    // Brought up: may talk and send video.
    w.owner.set_speaker(&w.sid, &ch, &w.mobile.me(), true).await.unwrap();
    until("up on the stage", || view(&w.mobile).is_some_and(|v| v.speakers.contains(&w.mobile.me().0))).await;
    act(&calls, s.on_input(CallInput::StageChanged { stage: Stage::of(&view(&w.mobile).unwrap()) }, &around(), now()), &mut said).await;
    assert!(s.can_send_video());
    act(&calls, s.on_input(CallInput::ToggleMute, &around(), now()), &mut said).await;
    assert!(calls.mic_on());

    // Taken down: muted at once, video stopped.
    said.clear();
    w.owner.set_speaker(&w.sid, &ch, &w.mobile.me(), false).await.unwrap();
    until("down again", || view(&w.mobile).is_some_and(|v| !v.speakers.contains(&w.mobile.me().0))).await;
    act(&calls, s.on_input(CallInput::StageChanged { stage: Stage::of(&view(&w.mobile).unwrap()) }, &around(), now()), &mut said).await;
    assert_eq!(said, vec![CallAction::StopVideo, CallAction::SetMuted { muted: true }]);
    assert!(!calls.mic_on());

    // Rings: someone blocked's never shows; Ada's does, while we're in a call.
    let lounge = general(&w);
    w.mobile.set_blocked(&w.linus.me(), true).await.unwrap();
    calls.ring_from(&lounge, &w.linus.me());
    calls.ring_from(&lounge, &w.ada.me());
    let mut rang = vec![];
    while rang.len() < 2 {
        let e = tokio::time::timeout(WAIT, ev.recv()).await.unwrap().unwrap();
        if let guild_core::calls::CallEvent::GroupRing { from, .. } = &e {
            rang.push(from.clone());
            act(&calls, s.on_event(&e, &around(), now()), &mut said).await;
        }
    }
    assert_eq!(s.rings.iter().map(|r| r.from.clone()).collect::<Vec<_>>(), vec![w.ada.me()]);
    assert!(said.contains(&CallAction::Ringing { group: lounge, from: w.ada.me() }));
    assert!(!said.iter().any(|a| matches!(a, CallAction::Ringing { from, .. } if *from == w.linus.me())));
}

/// A 1:1 call as both apps run it (core's call state driving the demo's
/// calls): placed, rung, answered and over, its words; a ring on Do Not
/// Disturb is silent; one call at a time, as Signal: a ring during a group
/// call is turned away busy and left as missed, and joining a group call
/// declines a 1:1 call ringing us.
#[tokio::test]
async fn direct_calls_follow_core() {
    use guild_core::calls::{Around, CallAction, CallControl, CallEvent, CallInput, Card, DemoCalls, DirectPhase, GroupCallState};
    let w = world().await;
    let mut calls = DemoCalls::new(w.mobile.clone());
    calls.answer_after = Duration::from_millis(50);
    let calls = Arc::new(calls);
    let mut ev = calls.events();
    let mut s = GroupCallState::new(w.mobile.me());
    let quiet = Around::default();
    let dnd = Around { dnd: true, ..Default::default() };
    let now = || guild_core::ids::now_ms();
    let mut said: Vec<CallAction> = vec![];
    // What each app does with the actions.
    async fn act(calls: &DemoCalls, actions: Vec<CallAction>, said: &mut Vec<CallAction>) -> Option<CallInput> {
        let mut back = None;
        for a in actions {
            match &a {
                CallAction::Place { peer } => {
                    if let Err(why) = calls.place(peer).await {
                        back = Some(CallInput::PlaceFailed { peer: peer.clone(), why });
                    }
                }
                CallAction::Accept { call } => calls.accept(*call),
                CallAction::Hangup => calls.hangup(),
                CallAction::Busy { peer, call } => calls.busy(peer, *call),
                CallAction::Join { group, muted } => {
                    calls.begin(*muted);
                    calls.join_group(group).await.unwrap()
                }
                CallAction::Leave => calls.leave_group(),
                _ => {}
            }
            said.push(a);
        }
        back
    }
    // The engine's events until `done` (each through core, as the apps do).
    async fn until_state(s: &mut GroupCallState, ev: &mut tokio::sync::mpsc::UnboundedReceiver<CallEvent>, calls: &DemoCalls, around: &Around, said: &mut Vec<CallAction>, done: impl Fn(&GroupCallState) -> bool) {
        while !done(s) {
            let e = tokio::time::timeout(WAIT, ev.recv()).await.unwrap().unwrap();
            let out = s.on_event(&e, around, guild_core::ids::now_ms());
            act(calls, out, said).await;
        }
    }
    let phase = |s: &GroupCallState| s.direct.live.as_ref().map(|l| l.phase);

    // We call Ada: Calling…, Ringing…, then she picks up.
    act(&calls, s.on_input(CallInput::Place { peer: w.ada.me() }, &quiet, now()), &mut said).await;
    assert_eq!(said, vec![CallAction::Place { peer: w.ada.me() }]);
    assert_eq!(s.direct.live.as_ref().unwrap().status(now()), "Calling…");
    until_state(&mut s, &mut ev, &calls, &quiet, &mut said, |s| phase(s) == Some(DirectPhase::Connected)).await;
    assert!(s.direct.live.as_ref().unwrap().status(now()).starts_with("Connected · 0:0"));
    // A second call while in this one: refused before the engine's asked.
    said.clear();
    act(&calls, s.on_input(CallInput::Place { peer: w.linus.me() }, &quiet, now()), &mut said).await;
    assert!(matches!(said.as_slice(), [CallAction::Note { .. }]), "{said:?}");
    // Someone calls meanwhile: the engine turns it away (RingRTC does).
    calls.ring(&w.linus.me());
    act(&calls, s.on_input(CallInput::Hangup, &quiet, now()), &mut said).await;
    until_state(&mut s, &mut ev, &calls, &quiet, &mut said, |s| s.direct.live.is_none()).await;
    assert_eq!(s.direct.ended.as_ref().unwrap().words("Ada").text, "Call ended");
    assert!(said.contains(&CallAction::DirectOver { peer: w.ada.me() }));
    let dm = |a: &guild_core::ids::Aci| guild_core::ids::dm_group(a).unwrap();
    until("the call's line", || w.mobile.messages(&dm(&w.ada.me()), 5, None).iter().any(|m| m.call.as_ref().is_some_and(|c| c.outgoing && c.state == "answered"))).await;
    until("the busy call's line", || w.mobile.messages(&dm(&w.linus.me()), 5, None).iter().any(|m| m.call.as_ref().is_some_and(|c| !c.outgoing && c.state == "missed"))).await;

    // Owner calls on Do Not Disturb: the card, silently; we answer.
    said.clear();
    calls.ring(&w.owner.me());
    until_state(&mut s, &mut ev, &calls, &dnd, &mut said, |s| s.card() == Some(Card::Incoming)).await;
    assert!(s.notice().is_none() && !s.alerting);
    assert!(!said.iter().any(|a| matches!(a, CallAction::IncomingCall { .. })), "{said:?}");
    act(&calls, s.on_input(CallInput::Accept, &dnd, now()), &mut said).await;
    until_state(&mut s, &mut ev, &calls, &dnd, &mut said, |s| phase(s) == Some(DirectPhase::Connected)).await;
    act(&calls, s.on_input(CallInput::Hangup, &dnd, now()), &mut said).await;
    until_state(&mut s, &mut ev, &calls, &dnd, &mut said, |s| s.direct.live.is_none()).await;

    // Ada calls out loud; we join a group call instead: hers is declined.
    let lounge = general(&w);
    said.clear();
    calls.ring(&w.ada.me());
    until_state(&mut s, &mut ev, &calls, &quiet, &mut said, |s| s.card() == Some(Card::Incoming)).await;
    assert!(s.alerting && s.notice() == Some(Card::Incoming));
    assert!(said.contains(&CallAction::IncomingCall { peer: w.ada.me(), video: false }));
    act(&calls, s.on_input(CallInput::Join { group: lounge, stage: None, ring: false }, &quiet, now()), &mut said).await;
    until_state(&mut s, &mut ev, &calls, &quiet, &mut said, |s| s.in_group(&lounge) && s.direct.live.is_none()).await;
    assert!(said.contains(&CallAction::StopRinging) && !s.alerting);

    // Linus calls during the group call: busy, no card, no ringtone; his
    // call's left as missed.
    said.clear();
    let id = calls.ring(&w.linus.me());
    while !said.iter().any(|a| matches!(a, CallAction::Busy { call, .. } if *call == id)) {
        let e = tokio::time::timeout(WAIT, ev.recv()).await.unwrap().unwrap();
        act(&calls, s.on_event(&e, &quiet, now()), &mut said).await;
    }
    assert_eq!(said, vec![CallAction::Busy { peer: w.linus.me(), call: id }]);
    assert!(s.card().is_none() && !s.alerting && s.in_group(&lounge));
    until("the second missed call", || w.mobile.messages(&dm(&w.linus.me()), 5, None).iter().filter(|m| m.call.as_ref().is_some_and(|c| !c.outgoing && c.state == "missed")).count() == 2).await;
    // Hang up leaves the group call.
    act(&calls, s.on_input(CallInput::Hangup, &quiet, now()), &mut said).await;
    assert_eq!(said.last(), Some(&CallAction::Leave));
}

/// Who's talking: heard within the linger, sorted; the demo says so on
/// change.
#[tokio::test]
async fn speaking() {
    use guild_core::calls::{speaking_now, CallControl, CallEvent, DemoCalls, SPEAKING_LINGER};
    use std::time::Instant;
    let w = world().await;
    let now = Instant::now();
    let mut heard = std::collections::HashMap::new();
    heard.insert(w.owner.me(), now);
    heard.insert(w.ada.me(), now - SPEAKING_LINGER - Duration::from_millis(1));
    assert_eq!(speaking_now(&heard, now), vec![w.owner.me()]);
    heard.insert(w.ada.me(), now);
    let mut both = vec![w.owner.me(), w.ada.me()];
    both.sort();
    assert_eq!(speaking_now(&heard, now), both);

    let calls = DemoCalls::new(w.mobile.clone());
    let g = general(&w);
    let mut ev = calls.events();
    calls.join_group(&g).await.unwrap();
    calls.group_speaking_by(&w.ada.me(), true);
    calls.group_speaking_by(&w.ada.me(), false);
    let mut seen = vec![];
    while seen.len() < 2 {
        if let CallEvent::Speaking { who, .. } = ev.recv().await.unwrap() {
            seen.push(who);
        }
    }
    assert_eq!(seen, vec![vec![w.ada.me()], vec![]]);
}

/// Deafen in the demo: it can, it's only in a call, others still show
/// talking while we're deafened, and the next call starts heard.
#[tokio::test]
async fn demo_deafen() {
    use guild_core::calls::{CallControl, CallEvent, DemoCalls, MuteState};
    let w = world().await;
    let calls = DemoCalls::new(w.mobile.clone());
    assert!(calls.can_deafen());
    calls.set_deafened(true);
    assert!(!calls.deafened(), "not in a call: nothing to deafen");

    let g = general(&w);
    let mut ev = calls.events();
    calls.join_group(&g).await.unwrap();
    // As an app does: one MuteState, the engine told what changed.
    let mut ours = MuteState::default();
    let before = ours;
    ours.toggle_deafen();
    let (mic, ears) = before.changes(&ours);
    assert_eq!(mic, Some(true), "deafening mutes the microphone");
    calls.set_muted(mic.unwrap());
    calls.set_deafened(ears.unwrap());
    assert!(calls.deafened());
    calls.group_speaking_by(&w.ada.me(), true);
    loop {
        if let CallEvent::Speaking { who, .. } = ev.recv().await.unwrap() {
            assert_eq!(who, vec![w.ada.me()], "who's talking still shows");
            break;
        }
    }
    calls.leave_group();
    assert!(!calls.deafened(), "a call's over");
    calls.begin(false);
    calls.join_group(&g).await.unwrap();
    assert!(!calls.deafened(), "the next one starts heard");
}

// ------------------------------------------------------ plain Signal chats

fn names(v: &[guild_core::views::ChannelView]) -> Vec<String> {
    v.iter().map(|c| c.name.clone()).collect()
}

/// The messages notified of so far; not the chats read (read_elsewhere.rs).
fn drain_notes(rx: &mut tokio::sync::broadcast::Receiver<guild_core::views::Notification>) -> Vec<guild_core::views::Notification> {
    std::iter::from_fn(|| rx.try_recv().ok()).filter(|n| n.read.is_none()).collect()
}

/// Signal's own organisation of plain chats, as the phone keeps it in
/// Signal's storage service: folders, pins, archive, mutes and "marked
/// unread". Every device of the account reads it; none writes it.
#[tokio::test]
async fn signal_chat_folders_pins_archive_and_mutes() {
    use guild_core::chats::*;
    let net = MockNetwork::new();
    let (a_b, b_b, c_b) = (net.account("Ada"), net.account("Bo"), net.account("Cy"));
    let a2_b = net.link_device(&a_b);
    let (a, a2, b, c) = (client(&a_b).await, client(&a2_b).await, client(&b_b).await, client(&c_b).await);
    let fam = b_b.create_group("Family", "", &[a.me(), c.me()]).await.unwrap();
    let work = c_b.create_group("Work", "", &[a.me()]).await.unwrap();
    let (to_bo, to_cy) = (a.open_dm(&b.me()).unwrap(), a.open_dm(&c.me()).unwrap());
    a.send_text(&to_bo, "hi", None).await.unwrap();
    a.send_text(&to_cy, "hi", None).await.unwrap();
    until("Ada has her four chats", || a.channels(guild_core::HOME).categories[0].channels.len() == 4).await;
    assert!(a.home(ALL, false, None).folders.is_empty(), "no folders yet: no tabs");

    net.set_chat_organisation(
        &a_b,
        ChatOrganisation {
            folders: vec![
                ChatFolder { id: "fam".into(), name: "Family".into(), position: 2, include: vec![fam.id], show_muted: true, ..Default::default() },
                ChatFolder { id: "people".into(), name: "People".into(), position: 1, all_dms: true, ..Default::default() },
                ChatFolder { id: "x".into(), all: true, ..Default::default() },
            ],
            pinned: vec![work.id, to_bo],
            chats: [
                (fam.id, ChatMarks { muted_until: u64::MAX, ..Default::default() }),
                (to_cy, ChatMarks { archived: true, ..Default::default() }),
                (to_bo, ChatMarks { marked_unread: true, ..Default::default() }),
            ]
            .into(),
            ..Default::default()
        },
    );
    until("both of Ada's devices read it", || [&a, &a2].iter().all(|x| x.home(ALL, false, None).folders.len() == 3)).await;

    let home = a.home(ALL, false, None);
    assert_eq!(home.folders.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["All", "People", "Family"], "Signal's order");
    assert_eq!(names(&home.chats), ["Work", "Bo", "Family"], "pinned first, in Signal's order");
    assert_eq!(names(&home.archived), ["Cy"], "archived: behind its own entry");
    assert!(home.chats.iter().any(|c| c.name == "Family" && c.muted));
    assert!(home.chats.iter().any(|c| c.name == "Bo" && c.pinned && c.marked_unread));
    assert_eq!(home.folders[1].unread, 1, "People: Bo, marked unread");
    assert_eq!(names(&a.home("people", false, None).chats), ["Bo"], "1:1 chats, archived ones aside");
    assert_eq!(names(&a.home("fam", false, None).chats), ["Family"], "shows muted chats");
    assert_eq!(a.channels(guild_core::HOME).categories[0].channels.len(), 4, "every chat can still be opened");

    // Muted in Signal: quiet and off the badge, but a mention gets
    // through, as Signal lets it by default.
    let mut notes = a.notifications();
    b.send_text(&fam.id, "dinner?", None).await.unwrap();
    b.send_text(&fam.id, &format!("<@{}> are you coming", a.me().0), None).await.unwrap();
    until("Ada has both", || a.messages(&fam.id, 10, None).len() == 2).await;
    let got = drain_notes(&mut notes);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].mention);
    assert_eq!(a.servers().into_iter().find(|s| s.id == guild_core::HOME).unwrap().unread, 0, "muted: not on the badge");

    // Read here, the mark goes; Signal still has it (we never write).
    a.mark_read(&to_bo);
    assert!(!a.home(ALL, false, None).chats.iter().any(|c| c.marked_unread));
    assert!(a_b.chat_organisation().await.unwrap().unwrap().marks(&to_bo).marked_unread);
    a.refresh_chat_organisation().await.unwrap();
    assert!(!a.home(ALL, false, None).chats.iter().any(|c| c.marked_unread), "until Signal drops the mark");

    // The phone changes things: the folders go, Cy comes out of the archive,
    // and Family's mentions are muted too.
    net.set_chat_organisation(
        &a_b,
        ChatOrganisation { chats: [(fam.id, ChatMarks { muted_until: u64::MAX, mentions_muted: true, ..Default::default() })].into(), ..Default::default() },
    );
    a.refresh_chat_organisation().await.unwrap();
    let home = a.home("people", false, None);
    assert!(home.folders.is_empty() && home.archived.is_empty());
    assert_eq!((home.folder.as_str(), home.chats.len()), (ALL, 4), "a folder that's gone shows everything");
    b.send_text(&fam.id, &format!("<@{}> hello?", a.me().0), None).await.unwrap();
    until("Ada has it", || a.messages(&fam.id, 10, None).len() == 3).await;
    assert!(drain_notes(&mut notes).is_empty(), "Signal says mentions stay quiet too");
}

/// "Hide and mute plain Signal chats": a setting on this device. Plain
/// chats leave Home (until asked for), never notify and never count
/// towards a badge; servers are untouched. Signal never hears of it.
#[tokio::test]
async fn hide_and_mute_plain_chats() {
    let w = world().await;
    let g = general(&w);
    let friends = w.owner_b.create_group("Friends", "", &[w.ada.me()]).await.unwrap();
    let dm = w.owner.open_dm(&w.ada.me()).unwrap();
    until("Ada has the group", || w.ada.channels(guild_core::HOME).categories[0].channels.iter().any(|c| c.name == "Friends")).await;
    let mut notes = w.ada.notifications();
    let sent = w.net.log().len();
    w.ada.set_hide_plain_chats(true);
    assert!(w.ada.hide_plain_chats());
    assert_eq!(w.net.log().len(), sent, "nothing goes to Signal");

    w.owner.send_text(&dm, "psst", None).await.unwrap();
    w.owner.send_text(&friends.id, &format!("<@{}> look", w.ada.me().0), None).await.unwrap();
    w.owner.send_text(&g, "in the server", None).await.unwrap();
    until("Ada has all three", || {
        [dm_group(&w.owner.me()).unwrap(), friends.id, g].iter().all(|x| !w.ada.messages(x, 5, None).is_empty())
    })
    .await;
    let got = drain_notes(&mut notes);
    assert_eq!(got.iter().map(|n| n.body.as_str()).collect::<Vec<_>>(), ["in the server"], "not even the mention");
    let home = w.ada.servers().into_iter().find(|s| s.id == guild_core::HOME).unwrap();
    assert_eq!((home.unread, home.mentions, home.muted), (0, 0, true), "nothing on the badge");

    let v = w.ada.home(guild_core::chats::ALL, false, None);
    assert!(v.hidden && v.chats.is_empty() && v.hide_plain);
    assert_eq!(v.hidden_count, 2);
    let v = w.ada.home(guild_core::chats::ALL, true, None);
    assert!(!v.hidden && v.chats.len() == 2 && v.chats.iter().all(|c| c.muted), "shown when asked, still muted");

    w.ada.set_hide_plain_chats(false);
    let home = w.ada.servers().into_iter().find(|s| s.id == guild_core::HOME).unwrap();
    assert!(home.unread >= 2 && home.mentions == 1 && !home.muted, "{home:?}");
    w.owner.send_text(&friends.id, "and now?", None).await.unwrap();
    until("Ada has it", || w.ada.messages(&friends.id, 5, None).len() == 2).await;
    assert!(drain_notes(&mut notes).iter().any(|n| n.body == "and now?"), "it notifies again");

    // Kept across restarts, with Signal's organisation as last read.
    let dir = std::env::temp_dir().join(format!("sg-hide-{}", uuid_like()));
    let a_b = w.net.account("Al");
    let o = || ClientOptions { data_dir: Some(dir.clone()), ..opts() };
    let a = Client::start(Arc::new(a_b.clone()), o()).await;
    a.set_hide_plain_chats(true);
    let pinned = guild_core::chats::ChatOrganisation { pinned: vec![friends.id], ..Default::default() };
    w.net.set_chat_organisation(&a_b, pinned.clone());
    until("read", || a.chat_organisation() == pinned).await;
    a.shutdown();
    let a = Client::start(Arc::new(a_b.clone()), o()).await;
    assert!(a.hide_plain_chats());
    assert_eq!(a.chat_organisation(), pinned);
    a.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// When Signal's chat organisation is read: at start, when the phone says
/// it changed, and otherwise only every `chats_every` (half an hour).
#[tokio::test]
async fn chat_organisation_reads() {
    let net = MockNetwork::new();
    let a_b = net.account("Ada");
    let _a = client(&a_b).await;
    until("read at start", || net.chat_organisation_reads(&a_b) == 1).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(net.chat_organisation_reads(&a_b), 1, "nothing changed: no more reads");
    net.set_chat_organisation(&a_b, guild_core::chats::ChatOrganisation { pinned: vec![GroupId([1; 32])], ..Default::default() });
    until("read when the phone says so", || net.chat_organisation_reads(&a_b) == 2).await;
    let quick = ClientOptions { chats_every: Duration::from_millis(50), ..opts() };
    let _a2 = Client::start(Arc::new(net.link_device(&a_b)), quick).await;
    until("a short interval looks again by itself", || net.chat_organisation_reads(&a_b) >= 6).await;
}

/// A newly linked device, with no history: the phone's pinned 1:1 chats
/// show at once (no messages yet), and people the phone accepted aren't
/// message requests here, as in Signal Desktop.
#[tokio::test]
async fn a_new_device_lists_pinned_dms_and_knows_who_is_accepted() {
    use guild_core::chats::ChatOrganisation;
    let net = MockNetwork::new();
    let (a_b, b_b, c_b) = (net.account("Ada"), net.account("Bo"), net.account("Cy"));
    let (b, c) = (client(&b_b).await, client(&c_b).await);
    let a2 = client(&net.link_device(&a_b)).await;
    let home = |cl: &Client| cl.channels(guild_core::HOME).categories[0].channels.clone();
    let dm = |with: &Client| guild_core::ids::dm_group(&with.me()).unwrap();
    let (to_bo, to_cy) = (dm(&b), dm(&c));
    let from_ada = c.open_dm(&a2.me()).unwrap();
    // Cy writes: on this new device, a request until Signal's storage says.
    c.send_text(&from_ada, "hi again", None).await.unwrap();
    until("Ada's new device has Cy's chat", || home(&a2).iter().any(|ch| ch.group == to_cy.to_base64() && ch.request)).await;
    assert!(!home(&a2).iter().any(|ch| ch.group == to_bo.to_base64()), "no chat with Bo yet");

    net.set_chat_organisation(&a_b, ChatOrganisation { pinned: vec![to_bo], accepted: vec![to_bo, to_cy], ..Default::default() });
    until("Bo's pinned chat shows, with no messages", || home(&a2).iter().any(|ch| ch.group == to_bo.to_base64())).await;
    until("Cy isn't a request any more", || home(&a2).iter().any(|ch| ch.group == to_cy.to_base64() && !ch.request)).await;
    assert!(home(&a2).iter().all(|ch| !ch.request));
    assert!(a2.messages(&to_bo, 10, None).is_empty());
    assert_eq!(names(&a2.home(guild_core::chats::ALL, false, None).chats)[0], "Bo", "pinned first");
}

// ------------------------------------------------------------- friend map

fn quick_map() -> guild_core::friend_map::Timings {
    guild_core::friend_map::Timings {
        heartbeat_ms: 400,
        move_min_ms: 0,
        live_ms: 60,
        watch_lapse_ms: 600,
        watch_renew_ms: 200,
        bump_ms: 300,
        buzz_gap_ms: 200,
        tick_ms: 20,
        ..Default::default()
    }
}

/// Two people who've accepted each other's chats.
async fn friends(a: &Client, b: &Client) {
    a.open_dm(&b.me()).unwrap();
    b.open_dm(&a.me()).unwrap();
    a.answer_request(&dm_group(&b.me()).unwrap(), RequestAnswer::Accept).await.unwrap();
    b.answer_request(&dm_group(&a.me()).unwrap(), RequestAnswer::Accept).await.unwrap();
}

fn here(lat: f64, lon: f64, battery: u8) -> guild_core::friend_map::Fix {
    guild_core::friend_map::Fix { lat, lon, acc: 5.0, at: now_ms(), speed: Some(0.8), heading: None, battery: Some(battery), charging: false }
}

/// Two friends share with each other through NullMessage payloads on
/// the mock network: invisible until each opts in, then pins, a watch
/// that turns on live updates and lapses, a buzz, a bump, and a stop.
#[tokio::test]
async fn friend_map_sharing_watching_buzzing_bumping() {
    use guild_core::friend_map::{Capture, MapEvent, Share, ShareMode};
    let net = MockNetwork::new();
    let (ada_b, bea_b, linus) = (net.account("Ada"), net.account("Bea"), net.account("Linus"));
    let ada = client(&ada_b).await;
    let bea = client(&bea_b).await;
    // Ada's laptop, linked to her account, runs the app too (as a Mac, not
    // her location source).
    let ada2 = client(&net.link_device(&ada_b)).await;
    ada2.map_set_default_source(false);
    for c in [&ada, &bea, &ada2] {
        c.map_set_timings(quick_map());
    }
    // They talk on Signal (strangers' payloads, message requests, are dropped).
    friends(&ada, &bea).await;
    let people = ada.map_people();
    assert!(people.iter().any(|p| p.aci == bea.me() && p.name == "Bea"));
    assert!(!people.iter().any(|p| p.aci == linus.me() || p.aci == ada.me()));
    let precise = Share { mode: Some(ShareMode::Precise), ..Default::default() };

    // Off by default: nothing is sent, whatever happens.
    ada.map_fix(here(37.8020, -122.4477, 80)).await;
    assert_eq!(ada.map_capture(), Capture::Off);
    ada.map_share(&bea.me(), precise.clone()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(net.app_log().is_empty(), "the map is off");

    // Ada opts in; Bea hasn't, so she sees nothing yet.
    ada.map_enable(true).await;
    ada.map_fix(here(37.8020, -122.4477, 80)).await;
    until("Ada's location goes out", || !net.app_log().is_empty()).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(bea.map_view().friends.is_empty(), "Bea hasn't turned the map on");
    let mut bea_events = bea.map_events();
    bea.map_enable(true).await;
    until("Bea sees Ada on the next heartbeat", || bea.map_view().friends.iter().any(|f| f.aci == ada.me() && f.lat.is_some())).await;
    let f = bea.map_view().friends.into_iter().find(|f| f.aci == ada.me()).unwrap();
    assert_eq!((f.mode.as_str(), f.battery, f.name.as_str()), ("precise", Some(80), "Ada"));
    assert!((f.lat.unwrap() - 37.8020).abs() < 1e-4);

    // Bea opens Ada's pin: Ada goes live while she looks.
    let mut ada_events = ada.map_events();
    bea.map_watch(&ada.me(), true).await;
    until("Ada knows Bea is watching", || ada.map_view().watchers.iter().any(|p| p.aci == bea.me())).await;
    assert_eq!(ada.map_capture(), Capture::Live);
    for i in 0..10 {
        ada.map_fix(here(37.8020 + i as f64 * 0.00002, -122.4477, 80)).await;
        tokio::time::sleep(Duration::from_millis(70)).await;
    }
    until("Bea sees Ada live", || bea.map_view().friends.iter().any(|f| f.aci == ada.me() && f.live)).await;
    // Closing the pin stops it at once; ignoring it, it lapses.
    bea.map_watch(&ada.me(), false).await;
    until("Ada stops being watched", || ada.map_view().watchers.is_empty()).await;
    assert_eq!(ada.map_capture(), Capture::Background);

    // A buzz.
    bea.map_buzz(&ada.me()).await.unwrap();
    assert!(bea.map_buzz(&ada.me()).await.is_err(), "not twice in a row");
    let buzzed = tokio::time::timeout(WAIT, async {
        loop {
            if let Ok(MapEvent::Buzz { from }) = ada_events.recv().await {
                return from;
            }
        }
    })
    .await
    .expect("Ada's phone buzzes");
    assert_eq!(buzzed, bea.me());

    // Both of Ada's devices hear Bea (Signal delivers to each device).
    ada2.map_enable(true).await;
    bea.map_share(&ada.me(), precise.clone()).await.unwrap();
    bea.map_fix(here(37.80215, -122.44775, 55)).await;
    until("both Ada devices see Bea", || {
        [&ada, &ada2].iter().all(|c| c.map_view().friends.iter().any(|f| f.aci == bea.me()))
    })
    .await;

    // Together, both sharing precisely: a bump on both sides.
    let start = std::time::Instant::now();
    while !(ada.map_view().friends.iter().any(|f| f.together) && bea.map_view().friends.iter().any(|f| f.together)) {
        assert!(start.elapsed() < WAIT, "timed out waiting for: a bump");
        ada.map_fix(here(37.8020, -122.4477, 79)).await;
        bea.map_fix(here(37.80215, -122.44775, 55)).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let count = |c: &Client, who: &Aci| c.map_view().friends.iter().find(|f| &f.aci == who).map_or(0, |f| f.bumps);
    assert_eq!((count(&ada, &bea.me()), count(&bea, &ada.me())), (1, 1));
    let bumped = tokio::time::timeout(WAIT, async {
        loop {
            if let Ok(MapEvent::Bump { with, count, .. }) = bea_events.recv().await {
                return (with, count);
            }
        }
    })
    .await
    .expect("Bea hears she's with Ada");
    assert_eq!(bumped, (ada.me(), 1));

    // Ada stops sharing: Bea's pin of her goes.
    ada.map_share(&bea.me(), Share::default()).await.unwrap();
    until("Bea no longer sees Ada", || !bea.map_view().friends.iter().any(|f| f.aci == ada.me())).await;

    // Every payload was padded to one size, and nothing went to anyone
    // outside the map (Linus only has the official app).
    let log = net.app_log();
    assert!(log.iter().all(|(_, _, n)| *n == 512), "{log:?}");
    assert!(log.iter().all(|(_, to, _)| *to != linus.me()));
    assert!(linus.drain().iter().all(|e| !matches!(e, BackendEvent::AppPayload { .. })));
}

/// Bea shares with Ada, who doesn't share back: Bea can buzz her, Ada is
/// told by name, and a buzz that doesn't go says so and may be sent again.
#[tokio::test]
async fn friend_map_blocking_ends_sharing() {
    use guild_core::friend_map::{Share, ShareMode};
    let net = MockNetwork::new();
    let (ada_b, bea_b) = (net.account("Ada"), net.account("Bea"));
    let (ada, bea) = (client(&ada_b).await, client(&bea_b).await);
    for c in [&ada, &bea] {
        c.map_set_timings(quick_map());
        c.map_enable(true).await;
    }
    friends(&ada, &bea).await;
    let precise = Share { mode: Some(ShareMode::Precise), ..Default::default() };
    ada.map_fix(here(37.8020, -122.4477, 80)).await;
    ada.map_share(&bea.me(), precise.clone()).await.unwrap();
    until("Bea sees Ada", || bea.map_view().friends.iter().any(|f| f.aci == ada.me())).await;

    ada.set_blocked(&bea.me(), true).await.unwrap();
    until("Ada's pin leaves Bea's map", || bea.map_view().friends.is_empty()).await;
    assert!(ada.map_view().shares.iter().all(|s| s.aci != bea.me()), "the share is gone");
    ada.map_fix(here(37.8120, -122.4377, 79)).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(bea.map_view().friends.is_empty(), "moving tells Bea nothing");
    assert!(ada.map_share(&bea.me(), precise).await.is_err(), "and it can't be turned on again while blocked");

    ada.set_blocked(&bea.me(), false).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(bea.map_view().friends.is_empty(), "unblocking doesn't bring it back");
}

#[tokio::test]
async fn friend_map_buzzing_someone_who_doesnt_share_back() {
    use guild_core::friend_map::{MapEvent, Share, ShareMode};
    let net = MockNetwork::new();
    let (ada_b, bea_b) = (net.account("Ada"), net.account("Bea"));
    let (ada, bea) = (client(&ada_b).await, client(&bea_b).await);
    for c in [&ada, &bea] {
        // The buzz's gap stays as it is: 10 s.
        c.map_set_timings(guild_core::friend_map::Timings { buzz_gap_ms: 10_000, ..quick_map() });
    }
    friends(&ada, &bea).await;
    ada.map_enable(true).await;
    bea.map_enable(true).await;
    bea.map_share(&ada.me(), Share { mode: Some(ShareMode::Ghost), ..Default::default() }).await.unwrap();
    until("Ada sees Bea", || ada.map_view().friends.iter().any(|f| f.aci == bea.me())).await;

    let v = bea.map_view();
    assert!(v.friends.is_empty(), "Ada doesn't share back");
    assert_eq!(v.shares.iter().map(|s| (s.name.as_str(), s.can_buzz)).collect::<Vec<_>>(), [("Ada", true)]);

    let mut events = ada.map_events();
    net.set_payloads_fail(&bea.me(), true);
    assert_eq!(bea.map_buzz(&ada.me()).await.unwrap_err().to_string(), "Couldn't buzz Ada. Check your connection and try again.");
    net.set_payloads_fail(&bea.me(), false);
    bea.map_buzz(&ada.me()).await.expect("the failed one doesn't count");
    assert!(bea.map_buzz(&ada.me()).await.is_err(), "the one that went does");
    let e = tokio::time::timeout(WAIT, async {
        loop {
            if let Ok(e @ MapEvent::Buzz { .. }) = events.recv().await {
                return e;
            }
        }
    })
    .await
    .expect("Ada hears it");
    assert_eq!(ada.map_moment(&e).unwrap().0, "Bea buzzed you");
    // Do Not Disturb counts only while we share our presence.
    ada.set_share_presence(true).await;
    ada.set_presence(guild_core::presence::PresenceState::Dnd).await;
    assert!(ada.map_moment(&e).is_none(), "no notification or vibration under Do Not Disturb");
    ada.set_presence(guild_core::presence::PresenceState::Online).await;
    assert!(ada.map_moment(&e).is_some());

    // The other way: Bea, who gets nothing from Ada, hears who it was.
    let mut events = bea.map_events();
    ada.map_buzz(&bea.me()).await.unwrap();
    let e = tokio::time::timeout(WAIT, async {
        loop {
            if let Ok(e @ MapEvent::Buzz { .. }) = events.recv().await {
                return e;
            }
        }
    })
    .await
    .expect("Bea hears it");
    assert_eq!(bea.map_moment(&e).unwrap().0, "Ada buzzed you");
}

/// Ada's phone sends her location to Bea, who doesn't share back. Bea's buzz
/// is heard on Ada's computer too, which sends nothing itself.
#[tokio::test]
async fn friend_map_a_buzz_reaches_the_computer_too() {
    use guild_core::friend_map::{MapEvent, Share, ShareMode};
    let net = MockNetwork::new();
    let (ada_b, bea_b) = (net.account("Ada"), net.account("Bea"));
    let (phone, mac, bea) = (client(&ada_b).await, client(&net.link_device(&ada_b)).await, client(&bea_b).await);
    mac.map_set_default_source(false);
    for c in [&phone, &mac, &bea] {
        c.map_set_timings(quick_map());
        c.map_enable(true).await;
    }
    friends(&phone, &bea).await;
    phone.map_share(&bea.me(), Share { mode: Some(ShareMode::Ghost), ..Default::default() }).await.unwrap();
    let can_buzz = |who: &Aci| mac.member_actions(&ServerId(guild_core::HOME.into()), who).rows.iter().any(|r| r.key == "buzz");
    until("Bea has Ada on her map, and the computer knows", || bea.map_view().friends.len() == 1 && can_buzz(&bea.me())).await;
    let mut heard = [phone.map_events(), mac.map_events()];
    bea.map_buzz(&phone.me()).await.unwrap();
    for events in &mut heard {
        tokio::time::timeout(WAIT, async { while !matches!(events.recv().await, Ok(MapEvent::Buzz { .. })) {} }).await.expect("each of Ada's hears it");
    }
}

/// The computer takes the location over with no network: the phone hears of
/// it once there is one, and shares no more.
#[tokio::test]
async fn friend_map_a_lost_claim_is_made_again() {
    use guild_core::friend_map::{Share, ShareMode, Timings};
    let net = MockNetwork::new();
    let (ada_b, bea_b) = (net.account("Ada"), net.account("Bea"));
    let (phone, mac, bea) = (client(&ada_b).await, client(&net.link_device(&ada_b)).await, client(&bea_b).await);
    mac.map_set_default_source(false);
    for c in [&phone, &mac, &bea] {
        c.map_set_timings(Timings { retry_ms: 100, ..quick_map() });
        c.map_enable(true).await;
    }
    friends(&phone, &bea).await;
    phone.map_share(&bea.me(), Share { mode: Some(ShareMode::Precise), ..Default::default() }).await.unwrap();
    net.set_payloads_fail(&phone.me(), true);
    // Of two claims from one millisecond neither is the later.
    let claimed = guild_core::ids::now_ms();
    until("a later moment than the phone's claim", || guild_core::ids::now_ms() > claimed).await;
    mac.map_set_source(true).await;
    assert!(phone.map_view().source && mac.map_view().source, "both think it's theirs");
    net.set_payloads_fail(&phone.me(), false);
    until("the phone hands over", || !phone.map_view().source && mac.map_view().shares.iter().any(|s| s.aci == bea.me())).await;
}

/// Asked for, given, burst at, muted and shaken, over the network; and "How
/// Bea sees you" sends nothing.
#[tokio::test]
async fn friend_map_asks_bursts_and_shakes() {
    use guild_core::backend::Carry;
    use guild_core::friend_map::shape::{Answer, AskKind, BurstArt};
    use guild_core::friend_map::{wire, MapEvent, Share, ShareMode};
    let net = MockNetwork::new();
    let (ada_b, bea_b, linus) = (net.account("Ada"), net.account("Bea"), net.account("Linus"));
    let (ada, bea) = (client(&ada_b).await, client(&bea_b).await);
    friends(&ada, &bea).await;
    let precise = Share { mode: Some(ShareMode::Precise), ..Default::default() };
    for c in [&ada, &bea] {
        c.map_set_timings(guild_core::friend_map::Timings { tick_ms: 20, ..Default::default() });
        c.map_enable(true).await;
        c.map_fix(here(37.8020, -122.4477, 80)).await;
    }
    // A location is asked only of someone we talk to, and once.
    assert!(ada.map_ask(&linus.me(), AskKind::Location).await.is_err());
    assert_eq!(ada.map_ask_pick("").iter().map(|p| p.aci.clone()).collect::<Vec<_>>(), [bea.me()]);
    let mut events = ada.map_events();
    ada.map_ask(&bea.me(), AskKind::Location).await.unwrap();
    assert!(ada.map_ask(&bea.me(), AskKind::Location).await.is_err() && ada.map_ask_pick("").is_empty());
    until("Bea is asked", || bea.map_view().asks.iter().any(|a| a.aci == ada.me() && a.answers.len() == 3)).await;
    assert!(bea.map_answer(&ada.me(), AskKind::Location, Answer::Yes).await.unwrap().open_share);
    assert!(ada.map_view().friends.is_empty(), "yes shares nothing by itself");
    bea.map_share(&ada.me(), precise.clone()).await.unwrap();
    until("Ada sees her", || ada.map_view().friends.len() == 1).await;
    let mut said = vec![];
    while let Ok(e) = events.try_recv() {
        said.push(e);
    }
    assert!(said.contains(&MapEvent::Answered { by: bea.me(), kind: AskKind::Location, yes: true }), "{said:?}");
    ada.map_share(&bea.me(), precise).await.unwrap();
    until("Bea sees Ada", || bea.map_view().friends.len() == 1).await;

    // A preview sends nothing and starts no capture.
    let (log, capture) = (net.app_log().len(), ada.map_capture());
    for mode in [ShareMode::Precise, ShareMode::Approximate, ShareMode::Ghost] {
        let v = ada.map_seen_as(&bea.me(), Some((&Share { mode: Some(mode), weather: true, ..Default::default() }, None)));
        assert_eq!((v.title.as_str(), v.pin.unwrap().mode.as_str()), ("How Bea sees you", mode.as_str()));
    }
    assert_eq!((net.app_log().len(), ada.map_capture()), (log, capture));

    // A burst: the count on both sides, and only its first wakes anyone.
    let bursts = || -> Vec<(u32, Carry)> { net.app_carries().iter().filter_map(|(b, c)| if let Some(wire::Payload::Burst(w)) = wire::decode(b) { Some((w.n, *c)) } else { None }).collect() };
    let wave = BurstArt::Emoji("👋".into());
    assert_eq!(ada.map_burst(&bea.me(), wave.clone(), 3).await.unwrap().counter, "×3");
    assert_eq!(ada.map_burst(&bea.me(), wave.clone(), 4).await.unwrap().count, 7);
    ada.map_burst_end(&bea.me()).await;
    until("Bea sees all seven", || bea.map_view().bursts.iter().any(|b| !b.mine && b.count == 7 && !b.going)).await;
    until("both went", || bursts().len() == 2).await;
    assert!(bursts().contains(&(3, Carry::Urgent)) && bursts().contains(&(7, Carry::Quiet)), "{:?}", bursts());
    // Muted: nothing comes, and Ada can't tell.
    bea.map_mute(&ada.me(), true);
    ada.map_burst(&bea.me(), BurstArt::Buzz, 2).await.unwrap();
    until("it went", || bursts().len() >= 3).await;
    ada.map_ask(&bea.me(), AskKind::Hang).await.unwrap();
    until("the ask is there to answer all the same", || bea.map_view().asks.iter().any(|a| a.kind == AskKind::Hang)).await;
    assert!(bea.map_view().bursts.iter().all(|b| b.mine));

    // Shaken together: they've met, at once.
    assert_eq!(ada.map_shake().await.unwrap().near.len(), 1);
    until("Bea's shake counts", || net.app_carries().iter().any(|(b, c)| wire::decode(b) == Some(wire::Payload::Shake) && *c == Carry::Now)).await;
    bea.map_shake().await.unwrap();
    until("both met", || [&ada, &bea].iter().all(|c| c.map_view().friends[0].bumps == 1 && c.map_view().friends[0].together)).await;
}

/// Together already, and then they shake: both see it, whoever was first,
/// and it isn't another meeting.
#[tokio::test]
async fn friend_map_a_shake_shows_on_both_phones() {
    use guild_core::friend_map::{MapEvent, Share, ShareMode, Timings};
    let net = MockNetwork::new();
    let (ada, bea) = (client(&net.account("Ada")).await, client(&net.account("Bea")).await);
    friends(&ada, &bea).await;
    let both = [(&ada, &bea), (&bea, &ada)];
    for (c, to) in both {
        c.map_set_timings(Timings { tick_ms: 20, bump_ms: 100, ..Default::default() });
        c.map_enable(true).await;
        c.map_fix(here(37.8020, -122.4477, 80)).await;
        c.map_share(&to.me(), Share { mode: Some(ShareMode::Precise), ..Default::default() }).await.unwrap();
    }
    let met = || both.iter().all(|(c, _)| c.map_view().friends.first().is_some_and(|f| f.together && f.bumps == 1));
    until("they're together", met).await;
    let events = std::cell::RefCell::new(both.map(|(c, _)| (c.map_events(), vec![])));
    ada.map_shake().await.unwrap();
    bea.map_shake().await.unwrap();
    until("both see the shake", || {
        events.borrow_mut().iter_mut().all(|(rx, seen)| {
            while let Ok(e) = rx.try_recv() {
                // (The meeting itself may still be on its way.)
                if let MapEvent::Bump { count, shaken: true, .. } = e {
                    seen.push(count);
                }
            }
            !seen.is_empty()
        })
    })
    .await;
    for (_, seen) in events.borrow().iter() {
        assert_eq!(seen[..], [1]);
    }
    assert!(met(), "still the one meeting");
}

/// Ways Ada's location might never have reached Bea. The heartbeat stays at
/// 15 minutes, so whatever shows came for a reason of its own.
#[tokio::test]
async fn friend_map_a_share_arrives() {
    use guild_core::friend_map::{Share, ShareMode, Timings};
    let timings = Timings { heartbeat_ms: 15 * 60_000, retry_ms: 100, ..quick_map() };
    let dir = std::env::temp_dir().join(format!("sg-map-{}", uuid_like()));
    let net = MockNetwork::new();
    let (ada_b, bea_b) = (net.account("Ada"), net.account("Bea"));
    let start_ada = || async {
        let c = Client::start(Arc::new(ada_b.clone()), ClientOptions { data_dir: Some(dir.clone()), ..opts() }).await;
        c.map_set_timings(timings);
        c
    };
    let ada = start_ada().await;
    let bea = client(&bea_b).await;
    // Bea's laptop is linked too, and isn't her location's source.
    let laptop = client(&net.link_device(&bea_b)).await;
    laptop.map_set_default_source(false);
    for c in [&bea, &laptop] {
        c.map_set_timings(timings);
    }
    friends(&ada, &bea).await;
    let (a, b) = (ada_b.me(), bea_b.me());
    let sees = |c: &Client| c.map_view().friends.into_iter().find(|f| f.aci == a).map(|f| f.mode);
    let went = |c: &Client| c.map_view().shares.into_iter().find(|s| s.aci == b).and_then(|s| s.went).unwrap_or_default();
    let mode = |m| Share { mode: Some(m), until: Some(now_ms() + 3_600_000), ..Default::default() };

    // Shared before the first fix, for an hour, roughly.
    bea.map_enable(true).await;
    ada.map_enable(true).await;
    ada.map_share(&b, mode(ShareMode::Approximate)).await.unwrap();
    assert_eq!(went(&ada), "Not sent yet: waiting for this device's location");
    // The first send fails: it says so, and is tried again.
    net.set_payloads_fail(&a, true);
    ada.map_fix(here(37.8020, -122.4477, 80)).await;
    assert_eq!(went(&ada), "Hasn't gone through yet: trying again");
    assert_eq!(sees(&bea), None);
    net.set_payloads_fail(&a, false);
    until("Bea sees Ada once it goes", || sees(&bea).as_deref() == Some("approximate")).await;
    until("Ada's row says so", || went(&ada) == "Sent just now").await;

    // Bea turns her map off and on, sharing with Ada; her laptop's is on
    // only now.
    bea.map_share(&a, mode(ShareMode::Ghost)).await.unwrap();
    until("Ada sees Bea", || ada.map_view().friends.len() == 1).await;
    bea.map_enable(false).await;
    until("Ada no longer does", || ada.map_view().friends.is_empty()).await;
    assert_eq!(sees(&bea), None);
    laptop.map_enable(true).await;
    bea.map_enable(true).await;
    until("both of Bea's devices see Ada", || sees(&bea).is_some() && sees(&laptop).is_some()).await;

    // Ada's app restarts (an update) while Bea's map has lost her.
    ada.shutdown();
    bea.map_enable(false).await;
    bea.map_enable(true).await;
    assert_eq!(sees(&bea), None);
    let ada = start_ada().await;
    until("Bea sees Ada again", || sees(&bea).is_some()).await;
    ada.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A device of Ada's that used to be the source says stop: she's off Bea's
/// map until the phone's next heartbeat, not for good. And Bea hears
/// nothing from someone whose request she hasn't accepted, until she does.
#[tokio::test]
async fn friend_map_stops_and_requests_pass() {
    use guild_core::friend_map::{wire, Share, ShareMode};
    use guild_core::Backend;
    let net = MockNetwork::new();
    let (ada_b, bea_b) = (net.account("Ada"), net.account("Bea"));
    let old = net.link_device(&ada_b);
    let (ada, bea) = (client(&ada_b).await, client(&bea_b).await);
    for c in [&ada, &bea] {
        c.map_set_timings(quick_map());
        c.map_enable(true).await;
    }
    // They've a chat, but Bea hasn't accepted it.
    ada.open_dm(&bea.me()).unwrap();
    bea.open_dm(&ada.me()).unwrap();
    ada.map_fix(here(37.77, -122.45, 80)).await;
    ada.map_share(&bea.me(), Share { mode: Some(ShareMode::Precise), ..Default::default() }).await.unwrap();
    let sees = || bea.map_view().friends.iter().any(|f| f.aci == ada.me());
    let heard = net.app_log().len();
    until("a few heartbeats", || net.app_log().len() > heard + 2).await;
    assert!(!sees(), "a request can't put themselves on the map");
    bea.answer_request(&dm_group(&ada.me()).unwrap(), RequestAnswer::Accept).await.unwrap();
    until("accepted, Ada shows", sees).await;

    let slow = guild_core::friend_map::Timings { heartbeat_ms: 2_000, ..quick_map() };
    ada.map_set_timings(slow);
    old.send_app_payload(&bea.me(), wire::encode(&wire::Payload::Stop).unwrap()).await.unwrap();
    until("the stop counts", || !sees()).await;
    until("the heartbeat puts her back", sees).await;
}

/// A frozen spot and a ghost go once, and still show when Bea accepts Ada's
/// chat, and when her map has been off: Ada's asked nothing.
#[tokio::test]
async fn friend_map_what_stands_is_said_once() {
    use guild_core::friend_map::{wire, Share, ShareMode};
    let net = MockNetwork::new();
    let (ada_b, bea_b) = (net.account("Ada"), net.account("Bea"));
    let (ada, bea) = (client(&ada_b).await, client(&bea_b).await);
    for c in [&ada, &bea] {
        c.map_set_timings(quick_map());
        c.map_enable(true).await;
    }
    ada.open_dm(&bea.me()).unwrap();
    bea.open_dm(&ada.me()).unwrap();
    let told = || net.app_carries().iter().filter(|(b, _)| matches!(wire::decode(b), Some(wire::Payload::Loc(_) | wire::Payload::Ghost))).count();
    let mode = || bea.map_view().friends.first().map(|f| f.mode.clone());
    ada.map_share(&bea.me(), Share { mode: Some(ShareMode::Frozen), frozen: Some((37.77, -122.45)), ..Default::default() }).await.unwrap();
    until("it went", || told() == 1).await;
    assert_eq!(mode(), None, "a request can't put themselves on the map");
    bea.answer_request(&dm_group(&ada.me()).unwrap(), RequestAnswer::Accept).await.unwrap();
    until("accepted, Ada shows", || mode().as_deref() == Some("frozen")).await;
    bea.map_enable(false).await;
    assert_eq!(mode(), None);
    ada.map_share(&bea.me(), Share { mode: Some(ShareMode::Ghost), ..Default::default() }).await.unwrap();
    until("the ghost went", || told() == 2).await;
    bea.map_enable(true).await;
    until("Ada's a ghost", || mode().as_deref() == Some("ghost")).await;
    assert_eq!(told(), 2, "nothing more, either way");
}

/// Only one of our devices sends our location. The phone does by default;
/// when the Mac opts in, the phone stops and hands over what it shared,
/// and Bea only ever sees where the source is.
#[tokio::test]
async fn friend_map_one_location_source() {
    use guild_core::friend_map::{Capture, Share, ShareMode};
    let net = MockNetwork::new();
    let (ada_b, bea_b) = (net.account("Ada"), net.account("Bea"));
    let phone = client(&ada_b).await;
    let mac = client(&net.link_device(&ada_b)).await;
    mac.map_set_default_source(false);
    let bea = client(&bea_b).await;
    for c in [&phone, &mac, &bea] {
        c.map_set_timings(quick_map());
        c.map_enable(true).await;
    }
    friends(&phone, &bea).await;
    assert!(phone.map_view().source && !mac.map_view().source);
    assert_eq!(mac.map_capture(), Capture::Off, "a Mac never looks unless chosen");
    let precise = Share { mode: Some(ShareMode::Precise), ..Default::default() };
    phone.map_share(&bea.me(), precise.clone()).await.unwrap();
    let at = |c: &Client| c.map_view().friends.into_iter().find(|f| f.aci == ada_b.me()).and_then(|f| f.lat);
    phone.map_fix(here(37.8020, -122.4477, 80)).await;
    until("Bea sees the phone's location", || at(&bea).is_some_and(|l| (l - 37.8020).abs() < 1e-4)).await;
    // The Mac's own choices don't go anywhere while it isn't the source.
    mac.map_fix(here(37.7000, -122.4000, 50)).await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(at(&bea).is_some_and(|l| (l - 37.8020).abs() < 1e-4));

    // The Mac opts in: the phone stops, and the Mac carries on sharing with Bea.
    mac.map_set_source(true).await;
    until("the phone hands over", || !phone.map_view().source && mac.map_view().shares.iter().any(|s| s.aci == bea.me())).await;
    assert_eq!(phone.map_capture(), Capture::Off);
    mac.map_fix(here(37.7000, -122.4000, 50)).await;
    until("Bea sees the Mac's location", || at(&bea).is_some_and(|l| (l - 37.7000).abs() < 1e-4)).await;
    // The phone's fixes no longer go out.
    for _ in 0..5 {
        phone.map_fix(here(37.9000, -122.3000, 80)).await;
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
    assert!(at(&bea).is_some_and(|l| (l - 37.7000).abs() < 1e-4), "only the source is heard");
    assert!(bea.map_view().friends.iter().any(|f| f.aci == ada_b.me()), "the handover didn't tell Bea to forget Ada");

    // And back: the phone opts in again, the Mac stops.
    phone.map_set_source(true).await;
    until("the Mac hands back", || !mac.map_view().source && phone.map_view().source).await;
    phone.map_fix(here(37.8100, -122.4100, 80)).await;
    until("Bea sees the phone again", || at(&bea).is_some_and(|l| (l - 37.8100).abs() < 1e-4)).await;
    // Friends' payloads stay small; only the handovers between Ada's own
    // devices may be bigger.
    let log = net.app_log();
    assert!(log.iter().filter(|(from, to, _)| from != to).all(|(_, _, n)| *n == 512), "{log:?}");
    assert!(log.iter().any(|(from, to, _)| from == to), "the devices told each other");
}

/// A protected area and a close friend, set on the Mac, are kept by the phone
/// that sends the location, and by the Mac once it does: Bea never gets the
/// spot, Cy does, and neither is told of any rule.
#[tokio::test]
async fn friend_map_protected_areas_across_devices() {
    use guild_core::friend_map::gates::{Instead, Spot};
    use guild_core::friend_map::{Share, ShareMode};
    let home = (37.80195, -122.44770);
    let net = MockNetwork::new();
    let (ada_b, bea_b, cy_b) = (net.account("Ada"), net.account("Bea"), net.account("Cy"));
    let phone = client(&ada_b).await;
    let mac = client(&net.link_device(&ada_b)).await;
    mac.map_set_default_source(false);
    let (bea, cy) = (client(&bea_b).await, client(&cy_b).await);
    for c in [&phone, &mac, &bea, &cy] {
        c.map_set_timings(quick_map());
        c.map_enable(true).await;
    }
    friends(&phone, &bea).await;
    friends(&phone, &cy).await;
    mac.map_area(&Spot::New { name: "Home".into(), lat: home.0, lon: home.1 }, None, Some(Instead::Approximate)).await.unwrap();
    mac.map_close(&cy.me(), true).await;
    until("the phone keeps the Mac's rules, and says so", || {
        let v = phone.map_view().gates;
        v.areas.iter().any(|a| a.show == "approximate") && v.close.len() == 1 && mac.map_view().gates.note.is_none()
    })
    .await;
    let precise = Share { mode: Some(ShareMode::Precise), ..Default::default() };
    phone.map_fix(here(home.0, home.1, 80)).await;
    phone.map_share(&bea.me(), precise.clone()).await.unwrap();
    phone.map_share(&cy.me(), precise).await.unwrap();
    let pin = |c: &Client| c.map_view().friends.into_iter().find(|f| f.aci == ada_b.me());
    until("each sees what they may", || pin(&bea).is_some_and(|f| f.mode == "approximate") && pin(&cy).is_some_and(|f| f.mode == "precise")).await;
    assert_eq!(phone.map_seen_as(&bea.me(), None).pin.map(|p| (p.lat, p.lon, p.battery)), pin(&bea).map(|p| (p.lat, p.lon, p.battery)));
    // Out and about, exactly.
    phone.map_fix(here(37.7500, -122.4000, 80)).await;
    until("Bea sees Ada in town", || pin(&bea).is_some_and(|f| f.mode == "precise")).await;
    // The Mac takes over, at home. Whatever goes out, it isn't that.
    mac.map_set_source(true).await;
    until("the phone hands over", || !phone.map_view().source && mac.map_view().shares.len() == 2).await;
    for i in 0..10 {
        mac.map_fix(here(home.0 + f64::from(i) * 1e-5, home.1, 50)).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
        let f = pin(&bea).unwrap();
        assert!(f.mode == "approximate" || (f.lat.unwrap() - 37.7500).abs() < 1e-4, "{f:?}");
    }
    until("Cy sees Ada at home", || pin(&cy).is_some_and(|f| f.mode == "precise" && (f.lat.unwrap() - home.0).abs() < 1e-3)).await;
    let log = net.app_log();
    assert!(log.iter().filter(|(from, to, _)| from != to).all(|(_, _, n)| *n == 512), "nothing to tell a rule by: {log:?}");
}

/// The map's state survives a restart, and a share that ran out while the
/// app was closed is ended (with word to the friend) when it opens.
#[tokio::test]
async fn friend_map_persists_and_expires_while_closed() {
    use guild_core::friend_map::{Share, ShareMode};
    let dir = std::env::temp_dir().join(format!("sg-map-{}", uuid_like()));
    let net = MockNetwork::new();
    let (ada_b, bea_b) = (net.account("Ada"), net.account("Bea"));
    let bea = client(&bea_b).await;
    bea.map_set_timings(quick_map());
    bea.map_enable(true).await;
    let ada = Client::start(Arc::new(ada_b.clone()), ClientOptions { data_dir: Some(dir.clone()), ..opts() }).await;
    ada.map_set_timings(quick_map());
    friends(&ada, &bea).await;
    ada.map_enable(true).await;
    ada.map_fix(here(37.80, -122.45, 50)).await;
    ada.map_add_place("Home", guild_core::friend_map::places::PlaceKind::Home, 37.80, -122.45).unwrap();
    let until_ms = now_ms() + 1_500;
    ada.map_share(&bea.me(), Share { mode: Some(ShareMode::Precise), until: Some(until_ms), place_names: true, ..Default::default() }).await.unwrap();
    until("Bea sees Ada at home", || bea.map_view().friends.iter().any(|f| f.place.as_deref() == Some("Home"))).await;
    ada.shutdown();
    // Closed past the end of the share.
    tokio::time::sleep(Duration::from_millis(1_600)).await;
    let ada = Client::start(Arc::new(ada_b.clone()), ClientOptions { data_dir: Some(dir.clone()), ..opts() }).await;
    ada.map_set_timings(quick_map());
    let v = ada.map_view();
    assert!(v.enabled && v.places.len() == 1 && v.me.is_some() && v.footprint.cells >= 1, "kept: {v:?}");
    assert_eq!(v.shares.iter().find(|s| s.aci == bea.me()).map(|s| s.mode.as_str()), Some("off"));
    until("Bea is told it's over", || bea.map_view().friends.is_empty()).await;
    ada.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The demo's map: Ada and Grace share made-up locations with You (Ada
/// with the weather, Grace on her way somewhere), You have places, a
/// visit and a footprint, and Ada next to You soon counts as together. The
/// others are in the states a friend can be in.
#[tokio::test]
async fn friend_map_demo_world() {
    guild_core::ids::steady_clock();
    let demo = guild_core::demo::start(None, false).await.unwrap();
    let you = &demo.you;
    let (ada, grace) = (demo.bots[0].me(), demo.bots[1].me());
    until("the demo's friends are on the map", || {
        let v = you.map_view();
        let a = v.friends.iter().find(|f| f.aci == ada);
        let g = v.friends.iter().find(|f| f.aci == grace);
        a.is_some_and(|a| a.weather.is_some() && a.together && a.bumps == 1) && g.is_some_and(|g| g.trip.is_some() && g.mode == "precise")
    })
    .await;
    let v = you.map_view();
    assert!(v.enabled && v.me.as_ref().and_then(|m| m.place.as_deref()) == Some("Studio"));
    assert!([&ada, &grace].iter().all(|a| v.shares.iter().any(|s| &s.aci == *a && s.on)));
    assert!(v.footprint.cells >= 2);
    // The others: two together, one far off, one roughly here, one unheard.
    let says = |name: &str| you.map_view().friends.into_iter().find(|f| f.name == name).map(|f| (f.status.unwrap(), f.story.count));
    until("Mara and Theo are together", || says("Mara").is_some_and(|(s, _)| s.line == "At Dolores Park, with Theo")).await;
    for (name, line, moments) in [("Theo", "With Mara", 3), ("Linus", "At the viewpoint", 5), ("Ines", "Somewhere around here", 0), ("Kofi", "Out of reach", 3)] {
        let (status, count) = says(name).unwrap_or_else(|| panic!("no {name}"));
        assert!(status.line == line && count >= moments, "{name}: {status:?}, {count}");
    }
    until("Linus asks to see You", || you.map_view().asks.iter().any(|a| a.name == "Linus" && !a.answers.is_empty())).await;
    assert!(says("Ada").unwrap().1 >= 4 && says("Grace").unwrap().1 >= 4 && !you.map_story(None).items.is_empty());
    assert!(you.map_visits(10).iter().any(|v| v.place.as_deref() == Some("Mountain Lake") && v.end.is_some()));
    let g = v.friends.iter().find(|f| f.aci == grace).unwrap();
    let tr = g.trip.as_ref().unwrap();
    assert_eq!(tr.n, "Palace of Fine Arts");
    assert!(tr.dm.is_some() && tr.eta.is_some(), "{tr:?}");
    // Stickers: one from each of them, and one of Yours for them.
    until("the demo's stickers are up", || {
        let v = you.map_view().stickers;
        v.len() == 3 && [&demo.bots[0], &demo.bots[1]].iter().all(|b| b.map_view().stickers.iter().any(|s| s.from == Some(you.me())))
    })
    .await;
    let v = you.map_view();
    let of = |a: &Aci| v.stickers.iter().find(|s| s.from.as_ref() == Some(a)).unwrap().clone();
    assert!(of(&ada).detail.starts_with("By your pin") && of(&ada).lat == v.me.as_ref().map(|m| m.lat));
    assert!(of(&grace).detail.starts_with("At this spot") && !of(&grace).movable);
}

/// Ada's side of the demo has You from the start, so she answers a shake
/// made the moment it opens.
#[tokio::test]
async fn friend_map_demo_answers_a_shake() {
    use guild_core::friend_map::MapEvent;
    guild_core::ids::steady_clock();
    let demo = guild_core::demo::start(None, true).await.unwrap();
    let (you, ada, grace) = (&demo.you, &demo.bots[0], &demo.bots[1]);
    let mut events = you.map_events();
    let shaken = you.map_shake().await.unwrap();
    assert!(shaken.near.iter().any(|p| p.aci == ada.me()), "{shaken:?}");
    let has = |c: &Client| c.map_view().friends.into_iter().find(|f| f.aci == you.me()).map(|f| f.mode);
    assert_eq!((has(ada).as_deref(), has(grace).as_deref()), (Some("precise"), Some("approximate")), "each has what You share");
    let met = async {
        loop {
            if let MapEvent::Bump { with, shaken: true, .. } = events.recv().await.unwrap() {
                break with;
            }
        }
    };
    assert_eq!(tokio::time::timeout(Duration::from_secs(20), met).await.expect("Ada shakes back"), ada.me());
}

/// Stickers over the mock network: a Signal pack's at a spot for one
/// friend, moved and taken down from the maker's other device; a person
/// who isn't chosen, a stranger and someone blocked get and put up nothing.
#[tokio::test]
async fn friend_map_stickers() {
    use guild_core::friend_map::stickers::{Art, At};
    use std::collections::BTreeSet;
    use guild_core::friend_map::{MapEvent, Share, ShareMode};
    let net = MockNetwork::new();
    let (ada_b, bea_b, cy_b) = (net.account("Ada"), net.account("Bea"), net.account("Cy"));
    let (ada, bea, cy) = (client(&ada_b).await, client(&bea_b).await, client(&cy_b).await);
    let mac = client(&net.link_device(&ada_b)).await;
    mac.map_set_default_source(false);
    let quick = guild_core::friend_map::Timings { sticker_every_ms: 50, ..quick_map() };
    for c in [&ada, &bea, &cy, &mac] {
        c.map_set_timings(quick);
        c.map_enable(true).await;
    }
    friends(&ada, &bea).await;
    friends(&ada, &cy).await;
    // Ghosts: a sticker needs nobody's location.
    let ghost = Share { mode: Some(ShareMode::Ghost), ..Default::default() };
    for f in [&bea, &cy] {
        ada.map_share(&f.me(), ghost.clone()).await.unwrap();
        until("they have Ada on their map", || f.map_view().friends.iter().any(|x| x.aci == ada.me())).await;
    }
    let mut events = bea.map_events();

    // A pack goes on the map once it's one of ours in Signal.
    let png = guild_core::png::encode_rgba(2, 2, &[200; 16]);
    let up = StickerUpload { title: "Doodles".into(), author: "Ada".into(), stickers: vec![(png.clone(), "🦉".into())], cover: None };
    let pack = ada_b.upload_sticker_pack(up).await.unwrap();
    let art = Art::Sticker(Sticker { pack: pack.clone(), sticker_id: 0, emoji: "🦉".into() });
    let at = At::Spot(37.802_345_6, -122.447_654_3);
    let to = || BTreeSet::from([bea.me()]);
    let e = ada.map_place_sticker(at.clone(), art.clone(), to(), 100).await.unwrap_err().to_string();
    assert!(e.contains("Add its pack"), "{e}");
    ada.install_sticker_pack(&pack, true).await.unwrap();
    let shelf = ada.map_sticker_shelf("").await;
    assert_eq!(shelf.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["Emoji", "Doodles"]);
    assert_eq!(shelf[1].art[0].art(), art);
    assert!(shelf[0].art.len() == 120 && !shelf[0].art[0].files.is_empty());
    let found = ada.map_sticker_shelf("owl").await;
    assert_eq!(found.iter().map(|s| (s.title.as_str(), s.art[0].emoji.as_str())).collect::<Vec<_>>(), [("Emoji", "🦉"), ("Stickers", "🦉")]);
    assert!(ada.map_sticker_shelf("zzqx").await.is_empty());
    let id = ada.map_place_sticker(at, art, to(), 100).await.unwrap();

    until("Bea has it", || bea.map_view().stickers.len() == 1).await;
    let s = bea.map_view().stickers[0].clone();
    assert_eq!((s.lat, s.lon, s.title.as_str(), s.movable), (Some(37.8023), Some(-122.4477), "From Ada", false), "rounded, as Ada sees it");
    assert_eq!(ada.map_view().stickers[0].lat, s.lat);
    // The picture comes from Signal by the pack's key, and Bea can keep the pack.
    let st = s.sticker.unwrap();
    assert_eq!(bea.sticker_image(&st.pack, st.sticker_id).await.unwrap(), png);
    bea.install_sticker_pack(&st.pack, true).await.unwrap();
    let told = async {
        loop {
            if let MapEvent::Sticker { from, emoji, by_pin } = events.recv().await.unwrap() {
                break (from, emoji, by_pin);
            }
        }
    };
    assert_eq!(tokio::time::timeout(Duration::from_secs(20), told).await.expect("Bea is told"), (ada.me(), "🦉".into(), false));

    // Ada's Mac has it too, and moves it.
    until("Ada's Mac has it", || mac.map_view().stickers.iter().any(|s| s.mine && s.id == id)).await;
    mac.map_move_sticker(id, 37.81, -122.44).await.unwrap();
    until("Bea sees it moved", || bea.map_view().stickers.iter().any(|s| s.lat == Some(37.81))).await;
    until("so does Ada's phone", || ada.map_view().stickers.iter().any(|s| s.lat == Some(37.81))).await;
    mac.map_remove_sticker(id).await.unwrap();
    until("it's down everywhere", || [&ada, &mac, &bea].iter().all(|c| c.map_view().stickers.is_empty())).await;
    assert!(cy.map_view().stickers.is_empty());

    // A stranger with the map on isn't on hers, so has nobody to send to.
    let dee = client(&net.account("Dee")).await;
    dee.map_enable(true).await;
    assert!(dee.map_place_sticker(At::Friend(bea.me()), Art::Emoji("🎉".into()), BTreeSet::new(), 100).await.is_err());
    // One that sends all the same is ignored, and so is someone blocked.
    let raw = |v: u32| {
        let s = serde_json::json!({"t": "st", "id": v, "v": 1, "at": now_ms(), "z": 100, "e": "🎉"});
        guild_core::friend_map::wire::encode(&serde_json::from_value(s).unwrap()).unwrap()
    };
    dee.backend().send_app_payload(&bea.me(), raw(1)).await.unwrap();
    ada.map_place_sticker(At::Friend(bea.me()), Art::Emoji("🎈".into()), BTreeSet::new(), 100).await.unwrap();
    until("Ada's by-pin sticker is there", || bea.map_view().stickers.len() == 1).await;
    assert_eq!(bea.map_view().stickers[0].from, Some(ada.me()), "not the stranger's");
    bea.set_blocked(&ada.me(), true).await.unwrap();
    assert!(bea.map_view().stickers.is_empty(), "a blocked friend's go at once");
    ada.backend().send_app_payload(&bea.me(), raw(2)).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(bea.map_view().stickers.is_empty(), "nor does another of theirs come up");
    // Everything a friend was sent is one size, whatever it was.
    assert!(net.app_log().iter().filter(|(from, to, _)| from != to).all(|(_, _, n)| *n == 512));
}

/// Discord's quick switcher: servers, channels, voice channels, threads and
/// people, narrowed by `#`, `!`, `*` and `@`; nothing typed lists what was
/// open lately, then what's unread.
#[tokio::test]
async fn quick_switcher() {
    use guild_core::switcher::SwitchKind;
    let w = world().await;
    let g = general(&w);
    w.owner.create_channel(&w.sid, "Lounge", None, ChannelKind::Voice, Visibility::Everyone).await.unwrap();
    until("the owner can post", || w.owner.channels(w.sid.as_str()).categories.iter().flat_map(|k| &k.channels).any(|v| v.group == g.to_base64() && v.can_send)).await;
    let at = w.owner.send_text(&g, "owls at dusk", None).await.unwrap();
    let thread = w.owner.create_thread(&MessageRef { group: g, author: w.owner.me(), sent_at: at }, "Dusk sightings").await.unwrap();
    let dm = w.owner.open_dm(&w.ada.me()).unwrap();
    let first = |q: &str| w.owner.quick_switch(q, &[], 10).into_iter().next().unwrap_or_else(|| panic!("nothing for {q:?}"));
    let kinds = |q: &str| w.owner.quick_switch(q, &[], 50).into_iter().map(|i| i.kind).collect::<std::collections::BTreeSet<_>>();

    let gen = first("#gen");
    assert_eq!((gen.kind, gen.name.as_str(), gen.group.clone()), (SwitchKind::Channel, "general", Some(g.to_base64())));
    assert_eq!(gen.server.as_deref(), Some(w.sid.as_str()));
    assert_eq!(gen.context, "Night Owls");
    assert_eq!(kinds("!"), [SwitchKind::Voice].into());
    assert_eq!(first("!lou").name, "Lounge");
    assert_eq!(kinds("*"), [SwitchKind::Server].into());
    let owls = first("*owl");
    assert_eq!((owls.name.as_str(), owls.icon.as_deref()), ("Night Owls", Some("🦉")));
    // A thread opens in its channel.
    let t = first("#dusk");
    assert_eq!((t.kind, t.id.as_str(), t.group.clone()), (SwitchKind::Thread, thread.as_str(), Some(g.to_base64())));
    assert_eq!(t.context, "#general · Night Owls");
    // People once each: Ada through her 1:1 chat, Mo through the server.
    let ada = w.owner.quick_switch("@ada", &[], 10);
    assert_eq!(ada.len(), 1);
    assert_eq!((ada[0].kind, ada[0].id.as_str(), ada[0].group.clone()), (SwitchKind::Person, w.ada.me().0.as_str(), Some(dm.to_base64())));
    let mo = first("@mo");
    assert_eq!((mo.kind, mo.group), (SwitchKind::Person, None));
    assert!(!kinds("@").contains(&SwitchKind::Channel));

    // Nothing typed: nothing recent or unread, nothing listed; then Ada
    // posts, and general is listed, after what was open last.
    assert!(w.owner.quick_switch("", &[], 10).is_empty());
    w.ada.send_text(&g, "hoot", None).await.unwrap();
    until("unread for the owner", || w.owner.quick_switch("", &[], 10).iter().any(|i| i.name == "general")).await;
    // The client keeps what was opened: a thread from anywhere counts, and
    // what's open now is left out, so the top is where we were before.
    w.owner.note_visit(&dm.to_base64());
    let listed: Vec<String> = w.owner.quick_switch("", &[], 10).into_iter().map(|i| i.name).collect();
    assert_eq!(listed[..2], ["Ada".to_string(), "general".to_string()]);
    w.owner.note_visit(&thread);
    let listed: Vec<String> = w.owner.quick_switch("", &[&g.to_base64()], 10).into_iter().map(|i| i.name).collect();
    assert_eq!(listed[..3], ["Dusk sightings", "Ada", "general"], "general is open: not recent, but still unread");
}

// --------------------------------------------- unread marker and jumping

fn unread_of(c: &Client, sid: &ServerId, g: &GroupId) -> u32 {
    c.channels(sid.as_str()).categories.iter().flat_map(|k| &k.channels).find(|v| v.group == g.to_base64()).map(|v| v.unread).unwrap_or(0)
}

/// Discord's "NEW" line goes above the first message from someone else
/// after where we'd read to; our own messages and thread replies don't
/// count, and reading moves it away.
#[tokio::test]
async fn unread_marker_is_the_first_unread_message() {
    let w = world().await;
    let g = general(&w);
    until("Ada and the owner can post", || {
        [&w.ada, &w.owner].iter().all(|c| c.channels(w.sid.as_str()).categories.iter().flat_map(|k| &k.channels).any(|v| v.group == g.to_base64() && v.can_send))
    })
    .await;
    let old = w.owner.send_text(&g, "already read", None).await.unwrap();
    until("Ada has it", || w.ada.messages(&g, 10, None).iter().any(|m| m.sent_at == old)).await;
    w.ada.mark_read(&g);
    assert_eq!(w.ada.unread_marker(&g), None, "nothing unread");

    let one = w.owner.send_text(&g, "one", None).await.unwrap();
    w.ada.send_text(&g, "mine", None).await.unwrap();
    w.owner.send_text(&g, "two", None).await.unwrap();
    w.mobile.send_text(&g, "three", None).await.unwrap();
    until("Ada has 3 unread", || unread_of(&w.ada, &w.sid, &g) == 3).await;
    let m = w.ada.unread_marker(&g).expect("a marker");
    assert_eq!((m.author.as_str(), m.sent_at), (w.owner.me().0.as_str(), one));
    assert_eq!((m.count, m.more, m.depth), (3, false, 4), "our own message shows but isn't unread");
    let shown = w.ada.messages(&g, m.depth, None);
    assert_eq!(shown.iter().map(|v| v.body.as_str()).collect::<Vec<_>>(), ["one", "mine", "two", "three"]);
    w.ada.mark_read(&g);
    assert_eq!(w.ada.unread_marker(&g), None, "read");

    // A reply in a thread is unread, but the channel doesn't show it.
    let root = MessageRef { group: g, author: w.owner.me(), sent_at: one };
    let id = w.owner.create_thread(&root, "Ones").await.unwrap();
    until("Ada has the thread", || w.ada.threads(&g).iter().any(|t| t.id == id)).await;
    let reply = w.owner.send_in_thread(&w.sid, &id, "in the thread", None).await.unwrap();
    let after = w.mobile.send_text(&g, "after", None).await.unwrap();
    until("Ada has 2 unread", || unread_of(&w.ada, &w.sid, &g) == 2).await;
    let m = w.ada.unread_marker(&g).expect("a marker");
    assert_eq!((m.sent_at, m.count, m.depth), (after, 1, 1), "the thread reply stays in its thread");
    // Jumps in the channel: the root is there; the reply isn't.
    assert_eq!(w.ada.message_depth(&root), Some(5));
    assert_eq!(w.ada.message_depth(&MessageRef { group: g, author: w.owner.me(), sent_at: reply }), None);
}

/// A list that has let go of its newest messages gets them back a page at
/// a time, without a gap or one twice; a thread's replies aren't in it, and
/// those of one moment aren't parted.
#[tokio::test]
async fn the_page_after_a_message() {
    let page = guild_core::limits::MESSAGE_PAGE;
    let w = world().await;
    let g = general(&w);
    let first = w.owner.send_text(&g, "first", None).await.unwrap();
    let root = MessageRef { group: g, author: w.owner.me(), sent_at: first };
    let id = w.owner.create_thread(&root, "Ones").await.unwrap();
    until("Ada has the thread", || w.ada.threads(&g).iter().any(|t| t.id == id)).await;
    w.owner.send_in_thread(&w.sid, &id, "in the thread", None).await.unwrap();
    for i in 0..page * 2 + 9 {
        let who = if i % 3 == 0 { &w.ada } else { &w.owner };
        who.send_text(&g, &format!("n {i}"), None).await.unwrap();
    }
    let all = || w.ada.messages(&g, page * 4, None);
    until("Ada has them", || all().iter().filter(|m| m.body.starts_with("n ")).count() == page * 2 + 9).await;
    let all = all();
    let from = all.iter().position(|m| m.sent_at == first).unwrap();
    // A page back from the newest it's all there is.
    let last = |v: &[guild_core::views::MessageView]| v.last().unwrap().sent_at;
    let n = w.ada.newer_than(&g, last(&all));
    assert_eq!((n.count, n.before, n.others), (0, None, 0));
    // From the first on, page by page.
    let (mut held, mut pages) = (all[..=from].to_vec(), 0);
    loop {
        let n = w.ada.newer_than(&g, last(&held));
        assert_eq!(n.others, all[held.len()..].iter().filter(|m| !m.is_me).count());
        held.extend(w.ada.messages(&g, n.count, n.before));
        pages += 1;
        if n.before.is_none() {
            break;
        }
        assert!(n.count >= page);
    }
    assert_eq!(pages, 3);
    assert_eq!(held.iter().map(|m| (m.sent_at, m.body.clone())).collect::<Vec<_>>(), all.iter().map(|m| (m.sent_at, m.body.clone())).collect::<Vec<_>>());
}

/// The marker and jumps reach history that's only on disk, so the apps
/// can show enough of the chat to scroll there; a message that's gone or
/// was never here has nowhere to jump to.
#[tokio::test]
async fn unread_marker_and_jumps_reach_back_past_memory() {
    let dir = std::env::temp_dir().join(format!("sg-unread-{}", uuid_like()));
    let w = world().await;
    let g = general(&w);
    // A tiny window, so most of the chat is only on disk.
    let opts = ClientOptions { data_dir: Some(dir.clone()), limits: guild_core::engine::Limits { window: 5, budget: 10 }, ..opts() };
    let ada2 = Client::start(Arc::new(w.net.link_device(&w.ada_b)), opts).await;
    let v = w.owner.manifest(&w.sid).unwrap().version;
    until("ada2 synced", || ada2.manifest(&w.sid).map(|m| m.version == v).unwrap_or(false)).await;
    let mut sent = vec![];
    for i in 0..30 {
        sent.push(w.owner.send_text(&g, &format!("n {i}"), None).await.unwrap());
    }
    until("ada2 has 30 unread", || unread_of(&ada2, &w.sid, &g) == 30).await;
    ada2.save_now();
    let m = ada2.unread_marker(&g).expect("a marker");
    assert_eq!((m.sent_at, m.count, m.depth, m.more), (sent[0], 30, 30, false));
    assert_eq!(ada2.messages(&g, m.depth, None)[0].body, "n 0");

    // A reply's original, 27 back.
    let target = MessageRef { group: g, author: w.owner.me(), sent_at: sent[3] };
    let d = ada2.message_depth(&target).expect("it's here");
    assert_eq!(d, 27);
    assert_eq!(ada2.messages(&g, d, None)[0].body, "n 3");
    // Deleted for everyone: still a line ("This message was deleted.").
    w.owner.delete_message(&g, sent[5]).await.unwrap();
    let gone = MessageRef { group: g, author: w.owner.me(), sent_at: sent[5] };
    until("ada2 sees the delete", || ada2.message_depth(&gone).is_some_and(|d| ada2.messages(&g, d, None)[0].deleted)).await;
    // Never here.
    assert_eq!(ada2.message_depth(&MessageRef { group: g, author: w.owner.me(), sent_at: 1 }), None);
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------- the inbox

/// Discord's inbox: Ada's recent mentions across servers and chats, newest
/// first, with where they were (thread replies in their thread); the
/// mention badges count what it lists as unread; Mark all read reads them.
#[tokio::test]
async fn inbox_lists_mentions_and_replies_as_the_badges_count_them() {
    use guild_core::client::RoleEdit;
    use guild_core::engine::inbox::MentionKind;
    let w = world().await;
    let g = general(&w);
    let can_send = |c: &Client| c.channels(w.sid.as_str()).categories.iter().flat_map(|k| &k.channels).any(|v| v.group == g.to_base64() && v.can_send);
    until("all can post", || [&w.ada, &w.owner, &w.mobile].iter().all(|c| can_send(c))).await;
    let shift = w.owner.create_role(&w.sid, "Night Shift", 0xaa00ff, Permissions::NONE, false).await.unwrap();
    w.owner.edit_role(&w.sid, &shift, RoleEdit { mentionable: Some(true), ..Default::default() }).await.unwrap();
    w.owner.set_role(&w.sid, &w.ada.me(), &shift, true).await.unwrap();
    until("Mo can mention the role", || w.mobile.group_mention_names(&w.sid).contains(&"Night Shift".to_string())).await;
    let pings = |c: &Client| c.channels(w.sid.as_str()).categories.iter().flat_map(|k| &k.channels).find(|v| v.group == g.to_base64()).map(|v| v.mentions).unwrap_or(0);

    // Ada starts a thread on her question; replying to its root is just
    // talking in the thread, but a reply to her message in it is a reply.
    let ask = w.ada.send_text(&g, "who's up?", None).await.unwrap();
    let pizza = w.ada.send_text(&g, "pizza?", None).await.unwrap();
    let id = w.ada.create_thread(&MessageRef { group: g, author: w.ada.me(), sent_at: ask }, "Up late").await.unwrap();
    until("the owner has the thread", || w.owner.threads(&g).iter().any(|t| t.id == id)).await;
    w.owner.send_in_thread(&w.sid, &id, "me, in here", None).await.unwrap();
    let hers = w.ada.send_in_thread(&w.sid, &id, "good", None).await.unwrap();
    until("the owner has it in the thread", || w.owner.thread_messages(&w.sid, &id).iter().any(|m| m.sent_at == hers)).await;
    let in_thread = w.owner.send_in_thread(&w.sid, &id, "good?", Some(&MessageRef { group: g, author: w.ada.me(), sent_at: hers })).await.unwrap();
    // The channel: a reply, @Role, @everyone (from someone allowed, and
    // not), @Ada, and someone else's mention.
    let reply = w.mobile.send_text(&g, "yes!", Some(&MessageRef { group: g, author: w.ada.me(), sent_at: pizza })).await.unwrap();
    let role = w.mobile.send_text(&g, "@Night Shift wake up", None).await.unwrap();
    w.mobile.send_text(&g, "@everyone look", None).await.unwrap();
    let all = w.owner.send_text(&g, "@everyone meeting", None).await.unwrap();
    let direct = w.mobile.send_text(&g, &format!("thanks <@{}>", w.ada.me().0), None).await.unwrap();
    w.mobile.send_text(&g, &format!("and <@{}>", w.owner.me().0), None).await.unwrap();
    until("Ada has them all", || w.ada.messages(&g, 20, None).iter().any(|m| m.body.starts_with("and "))).await;
    until("Ada's badge", || pings(&w.ada) == 5).await;

    let items = w.ada.inbox(50).await;
    let got: Vec<(u64, MentionKind, Option<&str>, bool)> = items.iter().map(|i| (i.message.sent_at, i.kind, i.thread.as_deref(), i.unread)).collect();
    assert_eq!(
        got,
        [
            (direct, MentionKind::Me, None, true),
            (all, MentionKind::Everyone, None, true),
            (role, MentionKind::Role, None, true),
            (reply, MentionKind::Reply, None, true),
            (in_thread, MentionKind::Reply, Some(id.as_str()), true),
        ]
    );
    let first = &items[0];
    assert_eq!((first.server.as_deref(), first.server_name.as_deref(), first.chat.as_str(), first.chat_kind.as_str()), (Some(w.sid.as_str()), Some("Night Owls"), "general", "text"));
    assert_eq!(items[4].thread_name.as_deref(), Some("Up late"));
    assert_eq!(items.iter().filter(|i| i.unread).count() as u32, pings(&w.ada), "the badge counts what's unread here");
    // Each jumps: the channel's by depth, the thread's in its thread.
    assert!(w.ada.message_depth(&MessageRef { group: g, author: w.mobile.me(), sent_at: reply }).is_some());
    assert_eq!(w.ada.message_depth(&MessageRef { group: g, author: w.owner.me(), sent_at: in_thread }), None);

    assert_eq!(w.ada.mark_inbox_read().await, 1, "one chat");
    assert_eq!(pings(&w.ada), 0);
    let items = w.ada.inbox(50).await;
    assert_eq!(items.len(), 5, "still listed");
    assert!(items.iter().all(|i| !i.unread));
    assert_eq!(w.ada.mark_inbox_read().await, 0);
}

// ------------------------------------------------- messaging-only networks

/// On a messaging-only network (an airplane's), Signal's file servers fail
/// while messages go through (see DESIGN.md, Slow networks). Texts still
/// send and arrive; after a few failures downloads fail at once, and a
/// file send fails at once, kept to retry; the history and the server's
/// snapshot sent meanwhile arrive once files work again.
#[tokio::test]
async fn files_blocked_on_a_messaging_only_network() {
    use guild_core::mock::FilesMode;
    let w = world().await;
    let g = general(&w);
    for i in 0..3 {
        w.owner.send_text(&g, &format!("before {i}"), None).await.unwrap();
    }
    let on_plane = |net: &MockNetwork, b: &MockBackend| net.block_files(&b.me(), FilesMode::FailAfter(Duration::from_millis(20)));
    let opts = || ClientOptions { files_retry: Duration::from_millis(200), ..opts() };
    let imported = |c: &Client| c.messages(&g, 500, None).iter().filter(|m| m.imported && m.body.starts_with("before ")).count();

    // Zed joins in the air: the server comes inline, its history as a file.
    let zed_b = w.net.account("Zed");
    on_plane(&w.net, &zed_b);
    let zed = Client::start(Arc::new(zed_b.clone()), opts()).await;
    w.owner.invite(&w.sid, &zed.me(), true).await.unwrap();
    until("Zed has the server", || zed.manifest(&w.sid).is_some()).await;
    until("the history's file failed enough to pause downloads", || zed.files_paused()).await;
    assert_eq!(imported(&zed), 0);

    // Texts go both ways all the while.
    let dm = zed.open_dm(&w.owner.me()).unwrap();
    zed.send_text(&dm, "hi from the plane", None).await.unwrap();
    let owner_side = guild_core::ids::dm_group(&zed.me()).unwrap();
    until("the owner gets it", || w.owner.messages(&owner_side, 10, None).iter().any(|m| m.body == "hi from the plane")).await;
    w.owner.send_text(&owner_side, "welcome aboard", None).await.unwrap();
    until("Zed gets the answer", || zed.messages(&dm, 10, None).iter().any(|m| m.body == "welcome aboard")).await;

    // Paused: a picture fails at once, and so does sending one.
    let t = std::time::Instant::now();
    assert!(matches!(zed.attachment("some-photo").await, Err(guild_core::client::ClientError::Backend(BackendError::Unreachable))));
    let png = std::env::temp_dir().join(format!("plane-{}.png", std::process::id()));
    std::fs::write(&png, draw_emoji(32, 0x3D5AFE, Face::Star)).unwrap();
    assert!(zed.send_attachment(&dm, &png.to_string_lossy(), "").await.is_err());
    assert!(t.elapsed() < Duration::from_secs(2), "no waiting on the file servers: {:?}", t.elapsed());
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(imported(&zed), 0, "still failing");

    // Landed: the connection comes back, and the history arrives at once.
    w.net.block_files(&zed.me(), FilesMode::Open);
    w.net.set_connected(&zed_b, true);
    until("Zed gets the history", || imported(&zed) == 3).await;
    assert!(!zed.files_paused());

    // A server too big to send inline goes as a file: Yan, joining in the
    // air, gets it once files work again, here without a reconnect. Its
    // rules as long as Discord allows (25 of 300 characters, limits.rs)
    // and many AutoMod words make it so.
    let id = || uuid::Uuid::new_v4().simple().to_string();
    let rules: Vec<String> = (0..25).map(|_| (0..10).map(|_| id()).collect::<String>()[..guild_core::limits::MAX_RULE_CHARS].to_string()).collect();
    w.owner.set_rules(&w.sid, rules.clone()).await.unwrap();
    let words: Vec<String> = (0..800).map(|_| id() + &id()).collect();
    w.owner.set_automod(&w.sid, words.clone(), Default::default()).await.unwrap();
    let yan_b = w.net.account("Yan");
    on_plane(&w.net, &yan_b);
    let yan = Client::start(Arc::new(yan_b.clone()), opts()).await;
    w.owner.invite(&w.sid, &yan.me(), true).await.unwrap();
    until("the snapshot's file failed enough to pause downloads", || yan.files_paused()).await;
    assert!(yan.manifest(&w.sid).is_none());
    let dm = yan.open_dm(&w.owner.me()).unwrap();
    yan.send_text(&dm, "still here", None).await.unwrap();
    w.net.block_files(&yan.me(), FilesMode::Open);
    yan.retry_files();
    until("Yan gets the server, rules and all", || yan.manifest(&w.sid).is_some_and(|m| m.rules == rules && m.automod.words == words)).await;
    until("and its history", || imported(&yan) == 3).await;
    let _ = std::fs::remove_file(&png);
}

/// What two members may do to each other, and the audit log's words, as
/// each of them sees it: the same answers core gives both apps
/// (admin_view.rs). A moderator acts only below their rank; an
/// administrator may time people out though no role says moderate_members,
/// but nobody times out an administrator.
#[tokio::test]
async fn member_actions_and_audit_words_as_two_members_see_them() {
    let w = world().await;
    let modp = Permissions(Permissions::MANAGE_ROLES.0 | Permissions::KICK_MEMBERS.0 | Permissions::BAN_MEMBERS.0 | Permissions::MODERATE_MEMBERS.0);
    let mods = w.owner.create_role(&w.sid, "Moderator", 0x2ECC71, modp, true).await.unwrap();
    let admins = w.owner.create_role(&w.sid, "Admin", 0xE74C3C, Permissions::ADMINISTRATOR, true).await.unwrap();
    w.owner.edit_role(&w.sid, &mods, guild_core::client::RoleEdit { position: Some(10), emoji: Some(Some("🛡".into())), ..Default::default() }).await.unwrap();
    w.owner.edit_role(&w.sid, &admins, guild_core::client::RoleEdit { position: Some(20), ..Default::default() }).await.unwrap();
    w.owner.set_role(&w.sid, &w.ada.me(), &mods, true).await.unwrap();
    w.owner.set_role(&w.sid, &w.mobile.me(), &admins, true).await.unwrap();
    let v = w.owner.manifest(&w.sid).unwrap().version;
    until("Ada and Mo have the roles", || {
        [&w.ada, &w.mobile].iter().all(|c| c.manifest(&w.sid).is_some_and(|m| m.version >= v))
    })
    .await;
    let (ada, mo, linus) = (w.ada.me(), w.mobile.me(), w.linus.me());

    // Ada, a moderator: nothing over Mo (an admin, above her), everything over Linus.
    let over_mo = w.ada.member_actions(&w.sid, &mo);
    assert!(!over_mo.kick && !over_mo.ban && !over_mo.timeout && !over_mo.nickname, "{over_mo:?}");
    let over_linus = w.ada.member_actions(&w.sid, &linus);
    assert!(over_linus.kick && over_linus.ban && over_linus.timeout && over_linus.nickname, "{over_linus:?}");
    // Kick and Ban ask first, by name; nothing to ask about Mo.
    let server = w.ada.manifest(&w.sid).unwrap().name;
    assert_eq!(over_linus.kick_confirm.as_ref().unwrap().title, format!("Kick Linus from {server}?"));
    assert_eq!(over_linus.ban_confirm.as_ref().unwrap().action, "Ban");
    assert!(over_mo.kick_confirm.is_none() && over_mo.ban_confirm.is_none());
    assert!(w.ada.channels(w.sid.as_str()).can.timeout);
    // Mo, an administrator: may time Ada out, though no role of Mo's names it.
    let mo_tree = w.mobile.channels(w.sid.as_str());
    assert!(mo_tree.can.timeout && mo_tree.can.kick && mo_tree.caps.onboarding && !mo_tree.permissions.contains(&"moderate_members".to_string()));
    assert!(w.mobile.member_actions(&w.sid, &ada).timeout);
    // The owner: anyone, but no timeout for an administrator.
    let over_admin = w.owner.member_actions(&w.sid, &mo);
    assert!(over_admin.kick && over_admin.ban && !over_admin.timeout && over_admin.transfer);
    // Ada's card for Linus offers roles below hers; Mo's card offers Ada none
    // above Mo but shows hers.
    assert!(over_linus.roles.iter().all(|r| r.name != "Moderator" && r.name != "Admin"));
    let on_ada = w.ada.member_actions(&w.sid, &ada);
    assert!(on_ada.roles.iter().any(|r| r.name == "Moderator" && r.has && !r.toggle), "{on_ada:?}");
    // The member list: the badge by the name, the role and app under it.
    let members = w.mobile.members(w.sid.as_str());
    let row = members.sections.iter().flat_map(|s| &s.members).find(|m| m.aci == ada.0).unwrap();
    assert_eq!(row.badge_emoji.as_deref(), Some("🛡"));
    assert_eq!(row.sub_line, "Moderator · sigcord");

    // What core refuses, the actions didn't offer: Ada can't kick Mo.
    assert!(w.ada.kick(&w.sid, &mo).await.is_err());
    // Ada kicks Linus; the owner adds a webhook to #general.
    w.ada.kick(&w.sid, &linus).await.unwrap();
    let general = w.owner.manifest(&w.sid).unwrap().channels[0].id.clone();
    w.owner.create_webhook(&w.sid, &general, "CI bot", &w.owner.me()).await.unwrap();
    let words = |c: &Client, kind: &str| {
        c.audit_log(w.sid.as_str()).into_iter().find(|r| r.kind == kind).map(|r| (r.line.plain(), r.detail_label, r.group))
    };
    for c in [&w.owner, &w.ada] {
        until("the kick and the webhook in the log", || words(c, "member_kick").is_some() && words(c, "webhook_create").is_some()).await;
        assert_eq!(words(c, "member_kick").unwrap(), ("Ada kicked Linus".into(), String::new(), "members".into()));
        // The channel's id, named.
        assert_eq!(words(c, "webhook_create").unwrap(), ("Owner created webhook CI bot".into(), "In #general".into(), "integrations".into()));
        let role = c.audit_log(w.sid.as_str()).into_iter().find(|r| r.kind == "role_create" && r.target == "Admin").unwrap();
        assert_eq!((role.line.plain().as_str(), role.group.as_str()), ("Owner created role Admin", "roles"));
    }
}

// ------------------------------------------------------- the app's own groups

/// The update group is the app's own (see DESIGN.md, "Updates"): once its
/// watcher has used the link, no list shows it and it never notifies, as a
/// plain group with the same people and posts does; its posts become the
/// offer.
#[tokio::test]
async fn the_update_group_is_listed_nowhere_and_its_posts_are_offers() {
    use guild_core::updates::{Build, Config, Phase, Platform, Timing, Watch, Watcher};
    let net = MockNetwork::new();
    let publisher = net.account("Publisher");
    let tester_b = net.account("Tester");
    let tester = client(&tester_b).await;
    let updates = publisher.create_group("sigcord updates", "", &[]).await.unwrap();
    publisher.update_group(&updates.id, GroupChange { invite_link: Some(true), ..Default::default() }).await.unwrap();
    let link = net.group(&updates.id).unwrap().invite_link.unwrap().url;
    let friends = publisher.create_group("Friends", "", &[tester.me()]).await.unwrap();

    let config = Config { link, publishers: [publisher.me().0.to_lowercase()].into() };
    let dir = std::env::temp_dir().join(format!("sg-stages-update-{}", std::process::id()));
    let watch = Watch { config, platform: Platform::Android, installed: Build::code(2001), dir: Some(dir.clone()), fetch: false };
    let watcher = Watcher::start(&tester, watch, Timing::default());
    // The link needs approval: the watcher asks, and hides the group from then.
    until("the watcher asked to join", || net.group(&updates.id).unwrap().requesting.contains(&tester.me())).await;
    until("the group is the app's", || tester.app_groups() == vec![updates.id]).await;
    publisher.update_group(&updates.id, GroupChange { add_members: vec![tester.me()], ..Default::default() }).await.unwrap();
    until("the tester is in", || tester.group_info(&updates.id).is_some_and(|g| g.members.contains(&tester.me()))).await;

    let mut notes = tester.notifications();
    std::fs::create_dir_all(&dir).unwrap();
    let apk = dir.join("app-arm64-v8a-release.apk");
    std::fs::write(&apk, b"PK\x03\x04 not really an apk").unwrap();
    publisher
        .send(&updates.id, OutgoingMessage { body: "sigcord update 1.2.3 (2045)".into(), attachments: vec![apk.to_string_lossy().into()], ..Default::default() })
        .await
        .unwrap();
    // The same mention in each: the inbox, search and notifications would show both.
    let mention = |g: &GroupId| {
        let ranges = vec![guild_core::rich::BodyRange { start: 0, length: 1, kind: guild_core::rich::RangeKind::Mention { aci: tester.me() } }];
        let g = *g;
        let publisher = publisher.clone();
        async move { publisher.send(&g, OutgoingMessage { body: "\u{fffc} heads up".into(), ranges, ..Default::default() }).await.unwrap() }
    };
    mention(&updates.id).await;
    mention(&friends.id).await;
    until("both posts are in", || tester.messages(&updates.id, 50, None).len() == 2 && tester.messages(&friends.id, 50, None).len() == 1).await;

    let (u, f) = (updates.id.to_base64(), friends.id.to_base64());
    let home: Vec<String> = tester.home("", false, None).chats.into_iter().map(|c| c.group).collect();
    assert!(home.contains(&f) && !home.contains(&u), "{home:?}");
    let listed: Vec<String> = tester.channels(guild_core::HOME).categories.into_iter().flat_map(|c| c.channels).map(|c| c.group).collect();
    assert!(listed.contains(&f) && !listed.contains(&u), "{listed:?}");
    let badge = tester.servers().into_iter().find(|s| s.id == guild_core::HOME).unwrap();
    assert_eq!((badge.unread, badge.mentions), (1, 1), "only Friends counts: {badge:?}");
    until_async("the inbox has Friends' mention", || async { !tester.inbox(50).await.is_empty() }).await;
    let inbox: Vec<String> = tester.inbox(50).await.into_iter().map(|i| i.message.group).collect();
    assert_eq!(inbox, [f.clone()]);
    let found: Vec<String> = tester.search("heads", None, 20).await.into_iter().map(|h| h.message.group).collect();
    assert_eq!(found, [f.clone()]);
    assert!(tester.search("sigcord", None, 20).await.is_empty());
    let switch = |q: &str| tester.quick_switch(q, &[], 20).into_iter().filter_map(|i| i.group).collect::<Vec<_>>();
    assert_eq!(switch("Friends"), [f.clone()]);
    assert!(switch("sigcord updates").is_empty());
    let common = tester.groups_in_common(&publisher.me());
    assert_eq!(common.groups.iter().map(|g| g.group.clone()).collect::<Vec<_>>(), [f.clone()]);
    let n = within("Friends' notification", notes.recv()).await.unwrap();
    assert_eq!(n.group, f);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(notes.try_recv().is_err(), "the update group never notifies");

    // Its posts are the offer, waiting for the app to ask for it.
    until("the offer", || watcher.state().offer.is_some()).await;
    let v = watcher.state();
    let o = v.offer.unwrap();
    assert_eq!((v.phase, o.name.as_str(), o.code, v.group.as_deref()), (Phase::Idle, "1.2.3", Some(2045), Some(u.as_str())));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The app's own groups are kept with the state: after a restart the
/// update group is hidden from the first view, before the watcher has said
/// so again; a build with updates off lists it again.
#[tokio::test]
async fn the_apps_own_groups_stay_hidden_across_a_restart() {
    let dir = std::env::temp_dir().join(format!("sg-app-groups-{}", uuid_like()));
    let net = MockNetwork::new();
    let publisher = net.account("Publisher");
    let tester_b = net.account("Tester");
    let updates = publisher.create_group("sigcord updates", "", &[tester_b.me()]).await.unwrap().id;
    let friends = publisher.create_group("Friends", "", &[tester_b.me()]).await.unwrap().id;
    {
        let t = Client::start(Arc::new(tester_b.clone()), ClientOptions { data_dir: Some(dir.clone()), ..opts() }).await;
        until("both groups", || t.group_info(&updates).is_some() && t.group_info(&friends).is_some()).await;
        t.set_app_groups(&[updates]);
        t.save_now();
        t.shutdown();
    }
    let t = Client::start(Arc::new(net.link_device(&tester_b)), ClientOptions { data_dir: Some(dir.clone()), ..opts() }).await;
    let (u, f) = (updates.to_base64(), friends.to_base64());
    let lists = |t: &Client| {
        let home: Vec<String> = t.home("", false, None).chats.into_iter().map(|c| c.group).collect();
        let listed: Vec<String> = t.channels(guild_core::HOME).categories.into_iter().flat_map(|c| c.channels).map(|c| c.group).collect();
        let switch: Vec<String> = ["Friends", "sigcord updates"].iter().flat_map(|q| t.quick_switch(q, &[], 20)).filter_map(|i| i.group).collect();
        (home, listed, switch)
    };
    // The first view, as it starts: nothing has said which are the app's yet.
    assert_eq!(t.app_groups(), [updates]);
    let (home, listed, switch) = lists(&t);
    for l in [&home, &listed, &switch] {
        assert!(l.contains(&f) && !l.contains(&u), "{l:?}");
    }
    // update.json empty in this build: a group again.
    guild_core::updates::off(&t);
    let (home, listed, switch) = lists(&t);
    for l in [&home, &listed, &switch] {
        assert!(l.contains(&f) && l.contains(&u), "{l:?}");
    }
    t.save_now();
    t.shutdown();
    let t = Client::start(Arc::new(net.link_device(&tester_b)), ClientOptions { data_dir: Some(dir.clone()), ..opts() }).await;
    assert!(t.app_groups().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

/// Discord's optional reason: a moderator bans and times out with one,
/// and other members' audit logs end the line with it, in core's words.
/// A change from an app that predates reasons (sent here as that app
/// sends it, with no reason field) still lands, and logs with none.
#[tokio::test]
async fn moderation_reasons_reach_other_members_audit_logs() {
    let w = world().await;
    let modp = Permissions(Permissions::KICK_MEMBERS.0 | Permissions::BAN_MEMBERS.0 | Permissions::MODERATE_MEMBERS.0);
    let mods = w.owner.create_role(&w.sid, "Moderator", 0x2ECC71, modp, true).await.unwrap();
    w.owner.set_role(&w.sid, &w.ada.me(), &mods, true).await.unwrap();
    let v = w.owner.manifest(&w.sid).unwrap().version;
    until("everyone has Ada's role", || [&w.ada, &w.mobile].iter().all(|c| c.manifest(&w.sid).is_some_and(|m| m.version >= v))).await;
    let (ada, mo, linus) = (w.ada.me(), w.mobile.me(), w.linus.me());
    // The dialogs ask for one, with core's limit.
    let asks = w.ada.member_actions(&w.sid, &linus);
    assert_eq!(asks.ban_confirm.unwrap().reason.map(|r| (r.label, r.max)), Some(("Reason".into(), 512)));
    assert!(asks.timeout_reason.is_some());

    // Ada bans Linus, saying why (trimmed, made one line).
    w.ada.ban_with_reason(&w.sid, &linus, "  spamming\ninvite links ").await.unwrap();
    let line = |c: &Client, kind: &str| {
        c.audit_log(w.sid.as_str()).into_iter().find(|r| r.kind == kind).map(|r| r.line.plain())
    };
    for c in [&w.mobile, &w.owner] {
        until("the ban in the log", || line(c, "member_ban").is_some()).await;
        assert_eq!(line(c, "member_ban").unwrap(), "Ada banned Linus: spamming invite links");
    }
    // Banned, not kicked as well; and the ban list keeps no reason.
    assert!(line(&w.mobile, "member_kick").is_none());
    assert!(!serde_json::to_string(&w.mobile.manifest(&w.sid).unwrap()).unwrap().contains("spamming"));

    // A timeout's reason sits beside its time.
    let until_t = guild_core::ids::now_ms() + 3_600_000;
    w.ada.timeout_with_reason(&w.sid, &mo, Some(until_t), "cool off").await.unwrap();
    until("the timeout in the owner's log", || line(&w.owner, "member_timeout").is_some()).await;
    let t = w.owner.audit_log(w.sid.as_str()).into_iter().find(|r| r.kind == "member_timeout").unwrap();
    assert_eq!((t.line.plain().as_str(), t.detail_label.as_str(), t.until), ("Ada timed out Mo: cool off", "", Some(until_t)));

    // An older app's kick: Ada's other device, from before reasons, sends
    // the change as it always has. It lands, with no reason.
    let cur = w.ada.manifest(&w.sid).unwrap();
    let mut next = cur.next_version(&ada);
    next.members.remove(&mo);
    next.removed.insert(mo.clone());
    let ev = ControlEvent::Delta { delta: guild_core::delta::diff(&cur, &next) };
    assert!(serde_json::to_value(&ev).unwrap()["delta"].get("reason").is_none(), "as an older app writes it");
    for body in control::encode(&ev) {
        w.ada_b.send(&cur.control_group.id, OutgoingMessage { body, ..Default::default() }).await.unwrap();
    }
    until("the old-style kick in the owner's log", || line(&w.owner, "member_kick").is_some()).await;
    assert_eq!(line(&w.owner, "member_kick").unwrap(), "Ada kicked Mo");
    let k = w.owner.audit_log(w.sid.as_str()).into_iter().find(|r| r.kind == "member_kick").unwrap();
    assert!(k.reason.is_empty());
    assert!(!w.owner.manifest(&w.sid).unwrap().is_member(&mo));
}

/// The rest of a chat's menu, from core for every app: Mark As Read only
/// with something to read, Note to Self drawn as a note (in Home and the
/// quick switcher), and a timer we can't change here saying what would let
/// us (accept the request, unblock them, or Signal's app for a group).
#[tokio::test]
async fn mark_read_note_to_self_and_timer_words_come_from_core() {
    use guild_core::backend::RequestAnswer;
    let net = MockNetwork::new();
    let (a_b, b_b) = (net.account("Ada"), net.account("Bo"));
    let (a, b) = (client(&a_b).await, client(&b_b).await);
    let chat = |g: &GroupId| b.channels(guild_core::HOME).categories[0].channels.iter().find(|c| c.group == g.to_base64()).cloned();
    let from_ada = dm_group(&a.me()).unwrap();
    let to_bo = a.open_dm(&b.me()).unwrap();

    // A request with a timer: unread, so Mark As Read; the timer waits for
    // Accept.
    a.set_dm_timer(&to_bo, Some(3_600)).await.unwrap();
    a.send_text(&to_bo, "hello stranger", None).await.unwrap();
    until("Bo has the request, timer and all", || chat(&from_ada).is_some_and(|c| c.request && c.unread == 1 && c.disappearing == Some(3_600))).await;
    let c = chat(&from_ada).unwrap();
    assert!(c.can_mark_read && !c.note_to_self && !c.can_set_timer);
    assert_eq!(
        c.timer_note.as_deref(),
        Some("Disappearing messages are on: each message disappears 1 hour after it's seen. Accept the message request to change it.")
    );
    b.mark_read(&from_ada);
    assert!(!chat(&from_ada).unwrap().can_mark_read, "nothing left to read");
    // Accepted: ours to change, so no words for it.
    b.answer_request(&from_ada, RequestAnswer::Accept).await.unwrap();
    assert_eq!(chat(&from_ada).unwrap().timer_note, None);
    // Blocked: unblock first.
    b.set_blocked(&a.me(), true).await.unwrap();
    assert!(chat(&from_ada).unwrap().timer_note.unwrap().ends_with("Unblock Ada to change it."));

    // Note to Self: a note, in Home and the switcher; nobody else is.
    let me = b.open_dm(&b.me()).unwrap();
    b.send_text(&me, "milk", None).await.unwrap();
    until("Note to Self shows", || chat(&me).is_some()).await;
    assert!(chat(&me).unwrap().note_to_self && !chat(&from_ada).unwrap().note_to_self);
    let found = b.quick_switch("Note", &[], 10);
    assert!(found.iter().any(|i| i.group.as_deref() == Some(me.to_base64().as_str()) && i.note_to_self), "{found:?}");
    let ada = b.quick_switch("Ada", &[], 10);
    assert!(!ada.is_empty() && ada.iter().all(|i| !i.note_to_self), "{ada:?}");

    // A plain group's timer is changed in Signal's app.
    let g = a_b.create_group("Book club", "", &[b.me()]).await.unwrap();
    net.set_disappearing_timer(&g.id, Some(86_400));
    until("Bo has the group's timer", || chat(&g.id).is_some_and(|c| c.disappearing == Some(86_400))).await;
    assert!(chat(&g.id).unwrap().timer_note.unwrap().ends_with("1 day after it's seen. Change it in the Signal app."));
}

/// A 1:1 call we turn away busy (another call has us) is missed in its
/// chat at once, not when its ringing line runs out a minute later: core
/// writes it as the busy goes out, whichever engine sends it. The demo's
/// calls do the same (see docs/design/calls.md, One call at a time).
#[tokio::test]
async fn a_call_turned_away_busy_is_missed_at_once() {
    use guild_core::backend::{CallSignal, CallUpdate, RequestAnswer};
    use guild_core::calls::{CallControl, CallEvent, CallPhase, DemoCalls};
    let net = MockNetwork::new();
    let (a_b, b_b) = (net.account("Ada"), net.account("Bo"));
    let (a, b) = (client(&a_b).await, client(&b_b).await);
    let from_ada = dm_group(&a.me()).unwrap();
    b.answer_request(&from_ada, RequestAnswer::Accept).await.unwrap();
    let lines = || b.messages(&from_ada, 20, None).into_iter().filter_map(|m| m.call).collect::<Vec<_>>();
    let mut heard = a.call_signals();

    // Ada rings; Bo's engine is busy and says so.
    let now = guild_core::now_ms();
    net.call(&a_b, &dm_group(&b.me()).unwrap(), now, 7, CallUpdate::Ringing { video: false });
    until("Bo's chat rings", || lines().iter().any(|c| c.state == "ringing")).await;
    b.send_call_signal(&a.me(), None, CallSignal::Busy { id: 7 }).await.unwrap();
    let l = lines();
    assert_eq!((l.len(), l[0].state.as_str(), l[0].text.as_str()), (1, "missed", "📞 Missed voice call"), "at once: {l:?}");
    let got = tokio::time::timeout(WAIT, heard.recv()).await.unwrap().unwrap();
    assert_eq!(got.signal, CallSignal::Busy { id: 7 }, "Ada hears busy");
    // Sent again (to another of Ada's devices): still one line.
    b.send_call_signal(&a.me(), Some(2), CallSignal::Busy { id: 7 }).await.unwrap();
    assert_eq!(lines().len(), 1);
    // A busy before the ring's line got here: missed, and the late ring
    // doesn't bring it back.
    b.send_call_signal(&a.me(), None, CallSignal::Busy { id: 8 }).await.unwrap();
    net.call(&a_b, &dm_group(&b.me()).unwrap(), now + 1, 8, CallUpdate::Ringing { video: false });
    tokio::time::sleep(Duration::from_millis(200)).await;
    let l = lines();
    assert_eq!((l.len(), l.iter().all(|c| c.state == "missed")), (2, true), "{l:?}");

    // The demo's calls: a ring during a 1:1 call, and during a group call
    // (the app's busy, as core's call state says).
    let calls = DemoCalls::new(b.clone());
    let mut ev = calls.events();
    let c = net.account("Cy");
    let cy = client(&c).await;
    let missed = |who: &Client| b.messages(&dm_group(&who.me()).unwrap(), 5, None).iter().filter(|m| m.call.as_ref().is_some_and(|c| c.state == "missed")).count();
    calls.place(&a.me()).await.unwrap();
    calls.ring(&cy.me());
    until("Cy's call, missed", || missed(&cy) == 1).await;
    calls.hangup();
    calls.join_group(&GroupId([9; 32])).await.unwrap();
    let id = calls.ring(&cy.me());
    calls.busy(&cy.me(), id);
    until("and again", || missed(&cy) == 2).await;
    let mut ended = false;
    while let Ok(Some(e)) = tokio::time::timeout(Duration::from_millis(200), ev.recv()).await {
        ended |= matches!(e, CallEvent::Phase { call, phase: CallPhase::Ended(ref r), .. } if call == id && r == "AppDroppedCall");
    }
    assert!(ended, "the demo drops it, as RingRTC does");
}

// -------------------------------------------------------- deleting a server

/// A server's Signal groups, its control group first.
fn server_groups(c: &Client, sid: &ServerId) -> Vec<GroupId> {
    let m = c.manifest(sid).unwrap();
    std::iter::once(m.control_group.id).chain(m.channels.iter().map(|c| c.group.id)).collect()
}

/// Nobody left in any of them, invited or asking, and no link.
fn emptied(net: &MockNetwork, groups: &[GroupId]) -> bool {
    groups.iter().all(|g| net.group(g).is_some_and(|i| i.members.is_empty() && i.pending.is_empty() && i.requesting.is_empty() && i.invite_link.is_none()))
}

/// Delete Server (see DESIGN.md, Deleting a server). The deletion
/// reaches members' sigcord, which drops the server and its messages and
/// says who deleted it (the owner's other device too); then everyone is
/// taken out of every group (members, the invited, those asking through
/// the link), the link goes off and the owner leaves. Linus, on the
/// official app, only sees himself removed.
#[tokio::test]
async fn the_owner_deletes_a_server() {
    let w = world().await;
    let groups = server_groups(&w.owner, &w.sid);
    let gen = general(&w);
    let owner_phone = client(&w.net.link_device(&w.owner_b)).await;
    until("the owner's phone has the server", || owner_phone.manifest(&w.sid).is_some()).await;
    w.owner.send_text(&gen, "last orders", None).await.unwrap();
    until("everyone has it", || [&w.ada, &w.mobile, &owner_phone].iter().all(|c| c.messages(&gen, 10, None).len() == 1)).await;
    // Someone invited who hasn't accepted, and someone asking to join.
    let zed = w.net.account("Zed");
    w.net.invite_pending(&gen, &zed.me());
    w.owner.set_invites(&w.sid, InviteMode::Approval).await.unwrap();
    until("the owner has a link", || w.owner.channels(w.sid.as_str()).invite_link.is_some()).await;
    let url = w.owner.channels(w.sid.as_str()).invite_link.unwrap();
    let rae = client(&w.net.account("Rae")).await;
    assert!(rae.join_by_link(&url).await.unwrap().requested);
    until("the owner sees Rae asking", || !w.owner.join_requests(w.sid.as_str()).is_empty()).await;
    assert!(w.net.group(&gen).unwrap().pending.contains(&zed.me()));
    let mut saw: Vec<_> = [&w.owner, &w.ada, &w.mobile, &owner_phone].iter().map(|c| c.subscribe()).collect();
    w.linus.drain();

    assert!(w.owner.delete_server(&w.sid).await.unwrap(), "finished");
    assert!(w.owner.manifest(&w.sid).is_none() && w.owner.servers().iter().all(|s| s.id != w.sid.0));
    assert!(emptied(&w.net, &groups), "{:?}", groups.iter().map(|g| w.net.group(g)).collect::<Vec<_>>());
    assert!(w.owner.deleted_server(&w.sid).is_some_and(|d| d.name == "Night Owls" && d.finishing.is_none()));
    assert_eq!(notices(&mut saw[0]), Vec::<String>::new(), "the owner just did it");
    for (i, (c, by)) in [(&w.ada, "Owner"), (&w.mobile, "Owner"), (&owner_phone, "You")].into_iter().enumerate() {
        until("the server is gone", || c.manifest(&w.sid).is_none() && c.servers().iter().all(|s| s.id != w.sid.0)).await;
        assert!(c.messages(&gen, 10, None).is_empty(), "nothing of it kept, as in Discord");
        assert_eq!(notices(&mut saw[i + 1]), vec![format!("{by} deleted Night Owls.")]);
        let home: Vec<String> = c.channels(guild_core::HOME).categories.iter().flat_map(|k| k.channels.iter().map(|x| x.group.clone())).collect();
        assert!(groups.iter().all(|g| !home.contains(&g.to_base64())), "none of its groups in Home");
    }
    let his = w.linus.drain();
    assert!(his.iter().any(|e| matches!(e, BackendEvent::GroupLeft { group } if *group == gen)), "Linus was removed");
    assert!(!his.iter().any(|e| matches!(e, BackendEvent::Message { body, .. } if control::is_control_body(body))));
    assert!(rae.manifest(&w.sid).is_none(), "Rae was turned down");
}

/// Deleting meets others' changes. One landing between the owner's fetch
/// of #general and its write (Signal's 409) is tried again; it let Zed
/// in, and Zed is taken out too. A change that keeps meeting others
/// says so in core's words, and the deletion carries on when asked again.
#[tokio::test]
async fn deleting_a_server_meets_others_changes() {
    let w = world().await;
    let groups = server_groups(&w.owner, &w.sid);
    let gen = general(&w);
    let zed = w.net.account("Zed");
    w.net.interpose(&gen, &w.ada.me(), GroupChange { add_members: vec![zed.me()], ..Default::default() });
    let mut seen = w.owner.subscribe();
    assert!(w.owner.delete_server(&w.sid).await.unwrap());
    assert_eq!(w.net.group_conflicts(), 1);
    assert!(emptied(&w.net, &groups), "{:?}", w.net.group(&gen));
    assert_eq!(notices(&mut seen), Vec::<String>::new());

    let w = world().await;
    let groups = server_groups(&w.owner, &w.sid);
    let gen = general(&w);
    // Every try in every round meets another change.
    for i in 0..guild_core::group_retry::ATTEMPTS * 5 {
        w.net.interpose(&gen, &w.ada.me(), GroupChange { description: Some(format!("busy {i}")), ..Default::default() });
    }
    let mut seen = w.owner.subscribe();
    assert!(!w.owner.delete_server(&w.sid).await.unwrap(), "not finished");
    assert_eq!(
        notices(&mut seen),
        vec!["Couldn't take everyone out of the Signal groups of Night Owls: it was being changed from somewhere else at the same moment. sigcord will try again."]
    );
    assert!(w.owner.manifest(&w.sid).is_none(), "deleted all the same");
    until("Ada was told", || w.ada.manifest(&w.sid).is_none()).await;
    // Asked again (or by itself, when the group next changes), it finishes.
    let _ = w.owner.delete_server(&w.sid).await.unwrap();
    until("finished", || emptied(&w.net, &groups) && w.owner.deleted_server(&w.sid).is_some_and(|d| d.finishing.is_none())).await;
}

/// The app dies after the deletion went out, before anyone was taken
/// out: the next start carries on and finishes.
#[tokio::test]
async fn deleting_a_server_finishes_after_a_crash() {
    let dir = std::env::temp_dir().join(format!("sg-test-{}", uuid_like()));
    let net = MockNetwork::new();
    let owner_b = net.account("Owner");
    let with_dir = || ClientOptions { data_dir: Some(dir.clone()), ..opts() };
    let owner = Client::start(Arc::new(owner_b.clone()), with_dir()).await;
    let ada = client(&net.account("Ada")).await;
    let linus = net.account("Linus");
    let sid = owner.create_server("Night Owls", None).await.unwrap();
    owner.invite(&sid, &ada.me(), true).await.unwrap();
    owner.invite(&sid, &linus.me(), false).await.unwrap();
    until("Ada has the server", || ada.manifest(&sid).is_some_and(|m| m.channels.len() == 1)).await;
    let groups = server_groups(&owner, &sid);

    // Its first group change is held (it waits for a second that never
    // comes) while it dies.
    net.race_group_changes(2);
    let deleting = {
        let (owner, sid) = (owner.clone(), sid.clone());
        tokio::spawn(async move { owner.delete_server(&sid).await })
    };
    until("Ada has the deletion", || ada.manifest(&sid).is_none()).await;
    deleting.abort();
    let _ = deleting.await;
    net.race_group_changes(0);
    assert!(groups.iter().all(|g| members_of(&net, g).contains(&linus.me()) || members_of(&net, g).contains(&ada.me())), "nobody taken out yet");
    owner.shutdown();

    let again = Client::start(Arc::new(net.link_device(&owner_b)), with_dir()).await;
    assert!(again.manifest(&sid).is_none(), "still deleted after the restart");
    until("finished", || emptied(&net, &groups) && again.deleted_server(&sid).is_some_and(|d| d.finishing.is_none())).await;
    let _ = std::fs::remove_dir_all(dir);
}

/// Only the owner deletes a server. A member's client refuses, and a
/// deletion a member sends anyway is turned down by everyone; an owner
/// who handed the server over can't either, and the new owner can.
#[tokio::test]
async fn only_the_owner_deletes_a_server() {
    let w = world().await;
    let err = w.ada.delete_server(&w.sid).await.unwrap_err();
    assert_eq!(err.user_text(0), "Only the server's owner can do that.");
    assert!(w.mobile.delete_server(&w.sid).await.is_err(), "nor a member without admin powers");
    // Sent anyway, straight into the control group.
    let m = w.ada.manifest(&w.sid).unwrap();
    let mut forged = m.next_version(&w.ada.me());
    forged.deleted = true;
    let delta = guild_core::delta::diff(&m, &forged);
    for body in control::encode(&ControlEvent::Delta { delta }) {
        w.ada.backend().send(&m.control_group.id, OutgoingMessage { body, ..Default::default() }).await.unwrap();
    }
    until("the owner and Mo turned it down", || !w.owner.rejected(&w.sid).is_empty() && !w.mobile.rejected(&w.sid).is_empty()).await;
    assert!([&w.owner, &w.ada, &w.mobile].iter().all(|c| c.manifest(&w.sid).is_some()));

    w.owner.transfer_ownership(&w.sid, &w.ada.me()).await.unwrap();
    until("Ada owns it", || w.ada.manifest(&w.sid).is_some_and(|m| m.owner == w.ada.me())).await;
    assert!(w.owner.delete_server(&w.sid).await.is_err(), "not the owner any more");
    let mut seen = w.owner.subscribe();
    let groups = server_groups(&w.ada, &w.sid);
    until("Ada is a Signal admin of every group", || groups.iter().all(|g| w.net.group(g).is_some_and(|i| i.admins.contains(&w.ada.me())))).await;
    assert!(w.ada.delete_server(&w.sid).await.unwrap());
    until("the old owner's is gone", || w.owner.manifest(&w.sid).is_none()).await;
    assert_eq!(notices(&mut seen), vec!["Ada deleted Night Owls."]);
    assert!(emptied(&w.net, &groups));
}

// --------------------------------------------- sends core refuses up front

/// A picture to send, in a folder of its own: (folder, path).
fn send_refusal_png() -> (std::path::PathBuf, String) {
    let dir = std::env::temp_dir().join(format!("sg-refuse-{}", uuid_like()));
    std::fs::create_dir_all(&dir).unwrap();
    let png = dir.join("owl.png");
    std::fs::write(&png, draw_emoji(32, 0x3D5AFE, Face::Star)).unwrap();
    (dir, png.to_string_lossy().into_owned())
}

/// Every way the apps put a message in a chat (the composer's text,
/// files, voice notes, view-once media, GIFs, stickers, polls, slash
/// commands, a notification's Reply), and the waiting forms bots and the
/// phone's older calls use: (which, what core said).
async fn every_post(c: &Client, g: &GroupId, file: &str) -> Vec<(&'static str, Result<(), guild_core::client::ClientError>)> {
    let sticker = || Sticker { pack: PackRef { pack_id: "00".repeat(16), pack_key: "00".repeat(32) }, sticker_id: 0, emoji: "🦉".into() };
    let gif = guild_core::gifsearch::FoundGif { id: "owl".into(), url: "https://media.giphy.com/media/owl/200w.gif".into(), ..Default::default() };
    let options = vec!["yes".to_string(), "no".to_string()];
    vec![
        ("start_text", c.start_text(g, "hi", None).await.map(drop)),
        ("send_text", c.send_text(g, "hi", None).await.map(drop)),
        ("start_attachment", c.start_attachment(g, file, "look").await.map(drop)),
        ("send_attachment", c.send_attachment(g, file, "look").await.map(drop)),
        ("start_recorded_voice", c.start_recorded_voice(g, file, None).await.map(drop)),
        ("send_voice", c.send_voice(g, file).await.map(drop)),
        ("start_view_once", c.start_view_once(g, file).await.map(drop)),
        ("send_view_once", c.send_view_once(g, file).await.map(drop)),
        ("start_gif", c.start_gif(g, "owl").await.map(drop)),
        ("send_gif", c.send_gif(g, "owl").await.map(drop)),
        ("start_found_gif", c.start_found_gif(g, &gif).await.map(drop)),
        ("send_found_gif", c.send_found_gif(g, &gif).await.map(drop)),
        ("start_sticker", c.start_sticker(g, sticker()).await.map(drop)),
        ("send_sticker", c.send_sticker(g, sticker()).await.map(drop)),
        ("send_poll", c.send_poll(g, "pizza?", &options, false).await.map(drop)),
        ("/shrug", c.run_command(g, "/shrug", None, false).await.map(drop)),
        ("/me", c.run_command(g, "/me waves", None, false).await.map(drop)),
        ("typed text", c.run_command(g, "plain words", None, false).await.map(drop)),
    ]
}

/// Each refused with `want`'s words, and nothing queued or sent.
fn all_refused(said: Vec<(&'static str, Result<(), guild_core::client::ClientError>)>, want: fn(&guild_core::client::ClientError) -> bool, words: &str) {
    for (what, r) in said {
        let e = r.err().unwrap_or_else(|| panic!("{what} went"));
        assert!(want(&e), "{what}: {e:?}");
        assert_eq!(e.user_text(0), words, "{what}");
        assert!(e.code().is_some(), "{what}: the phone gets the words too");
    }
}

/// An announcement channel we don't run: every way of posting is refused
/// up front, in core's words, with nothing sent (it used to reach the
/// backend, whose "not allowed: only admins can send to this group" a
/// notification's Reply showed). Reactions stay, as on Signal.
#[tokio::test]
async fn an_announcement_channel_refuses_every_post_up_front() {
    use guild_core::client::ClientError;
    let w = world().await;
    let ch = w.owner.create_channel(&w.sid, "news", None, ChannelKind::Announcement, Visibility::Everyone).await.unwrap();
    let g = w.owner.manifest(&w.sid).unwrap().channel(&ch).unwrap().group.id;
    let view = |c: &Client| c.channels(w.sid.as_str()).categories.iter().flat_map(|k| k.channels.clone()).find(|v| v.id == ch.0);
    until("Mo is in it and can't post", || view(&w.mobile).is_some_and(|v| v.joined && !v.can_send && v.can_react)).await;
    until("announcement-only on Signal", || w.net.group(&g).is_some_and(|i| i.announcement_only)).await;
    let news = w.owner.send_text(&g, "news!", None).await.unwrap();
    let root = MessageRef { group: g, author: w.owner.me(), sent_at: news };
    let thread = w.owner.create_thread(&root, "About the news").await.unwrap();
    until("Mo has it and its thread", || w.mobile.messages(&g, 10, None).iter().any(|m| m.sent_at == news && m.thread.is_some())).await;
    let row = w.mobile.messages(&g, 10, None).into_iter().find(|m| m.sent_at == news).unwrap();
    assert!(!row.actions.can_reply && !row.actions.can_thread && row.actions.can_react, "{:?}", row.actions);

    let (dir, png) = send_refusal_png();
    let words = "Only admins can post in this announcement channel.";
    let admins_only = |e: &ClientError| matches!(e, ClientError::AdminsOnly { server: true });
    all_refused(every_post(&w.mobile, &g, &png).await, admins_only, words);
    let mut more = vec![
        ("reply", w.mobile.start_text(&g, "me too", Some(&root)).await.map(drop)),
        ("file reply", w.mobile.start_attachment_reply(&g, &png, "", Some(&root)).await.map(drop)),
        ("/shrug reply", w.mobile.run_command(&g, "/shrug", Some(&root), false).await.map(drop)),
        ("start_in_thread", w.mobile.start_in_thread(&w.sid, &thread, "me too", None).await.map(drop)),
        ("send_in_thread", w.mobile.send_in_thread(&w.sid, &thread, "me too", None).await.map(drop)),
        ("start_attachment_in_thread", w.mobile.start_attachment_in_thread(&w.sid, &thread, &png, "", None).await.map(drop)),
        ("create_thread", w.mobile.create_thread(&root, "Mine").await.map(drop)),
    ];
    // A notification's Reply, as the desktop's sends it: refused outright.
    more.push(("notification reply", w.mobile.start_text(&g, "on my way", None).await.map(drop)));
    all_refused(more, admins_only, words);
    assert!(w.net.chat_attempts(&w.mobile.me(), &g).is_empty(), "nothing reached Signal: {:?}", w.net.chat_attempts(&w.mobile.me(), &g));
    assert!(w.mobile.sending(&g).is_empty(), "nothing queued");
    // The share picker doesn't offer it either.
    assert!(!w.mobile.share_targets().iter().any(|t| t.group == g.to_base64()));
    assert!(w.mobile.share_targets().iter().any(|t| t.group == general(&w).to_base64()));

    // Reacting is everyone's, as in Signal's announcement-only groups.
    w.mobile.react(&root, ReactionEmoji::Unicode("👍".into()), true).await.unwrap();
    assert_eq!(w.net.chat_attempts(&w.mobile.me(), &g), ["reaction"]);
    let _ = std::fs::remove_dir_all(dir);
}

/// A plain Signal group set to "Only admins" may send: the same, in the
/// group's words; and one we're no longer in refuses every post, pin,
/// vote, reaction and delete.
#[tokio::test]
async fn announcement_only_and_left_plain_groups_refuse_up_front() {
    use guild_core::client::ClientError;
    let net = MockNetwork::new();
    let (a_b, b_b) = (net.account("A"), net.account("B"));
    let (a, b) = (client(&a_b).await, client(&b_b).await);
    let g = a_b.create_group("Notices", "", &[b.me()]).await.unwrap().id;
    let chat = |c: &Client| c.channels(guild_core::HOME).categories.iter().flat_map(|k| k.channels.clone()).find(|v| v.group == g.to_base64());
    until("B sees it", || chat(&b).is_some_and(|v| v.can_send)).await;
    let hi = b.send_text(&g, "hi", None).await.unwrap();
    let mine = MessageRef { group: g, author: b.me(), sent_at: hi };
    let poll = a.send_poll(&g, "pizza?", &["yes".into(), "no".into()], false).await.unwrap();
    let poll = MessageRef { group: g, author: a.me(), sent_at: poll };
    until("B has the poll", || b.messages(&g, 10, None).iter().any(|m| m.sent_at == poll.sent_at)).await;

    a_b.update_group(&g, GroupChange { announcement_only: Some(true), ..Default::default() }).await.unwrap();
    until("B sees it's admins only", || chat(&b).is_some_and(|v| !v.can_send && v.can_react)).await;
    let before = net.chat_attempts(&b.me(), &g).len();
    let (dir, png) = send_refusal_png();
    all_refused(every_post(&b, &g, &png).await, |e| matches!(e, ClientError::AdminsOnly { server: false }), "Only admins can send messages in this group.");
    assert_eq!(net.chat_attempts(&b.me(), &g).len(), before, "nothing reached Signal");
    // Votes, reactions, pins and taking our own back aren't posts.
    b.vote(&poll, &[0], ).await.unwrap();
    b.react(&poll, ReactionEmoji::Unicode("👍".into()), true).await.unwrap();

    a.remove_from_group(&g, &b.me()).await.unwrap();
    until("B knows it's out", || b.group_info(&g).is_some_and(|i| !i.members.contains(&b.me()))).await;
    let before = net.chat_attempts(&b.me(), &g).len();
    all_refused(every_post(&b, &g, &png).await, |e| matches!(e, ClientError::NotJoined { server: false }), "You're not a member of this group.");
    let out = |e: &ClientError| matches!(e, ClientError::NotJoined { server: false });
    for (what, r) in [
        ("vote", b.vote(&poll, &[1]).await),
        ("react", b.react(&poll, ReactionEmoji::Unicode("❤️".into()), true).await),
        ("pin", b.pin(&poll, true).await),
        ("delete", b.delete_message(&g, hi).await),
        ("edit", b.edit_message(&g, hi, "edited").await),
        ("delete for everyone", b.delete_for_everyone(&mine).await),
    ] {
        assert!(r.as_ref().is_err_and(out), "{what}: {r:?}");
    }
    assert_eq!(net.chat_attempts(&b.me(), &g).len(), before, "nothing reached Signal");
    let _ = std::fs::remove_dir_all(dir);
}

/// A group its admin ended (docs/design/ended-groups.md): every post, pin,
/// vote, reaction, edit and delete is refused, by its admin too.
#[tokio::test]
async fn an_ended_group_takes_nothing() {
    use guild_core::client::ClientError;
    let net = MockNetwork::new();
    let (a_b, b_b) = (net.account("A"), net.account("B"));
    let (a, b) = (client(&a_b).await, client(&b_b).await);
    let g = a_b.create_group("Book club", "", &[b.me()]).await.unwrap().id;
    until("B sees it", || b.group_info(&g).is_some()).await;
    let hi = a.send_text(&g, "hi", None).await.unwrap();
    let hi = MessageRef { group: g, author: a.me(), sent_at: hi };
    let poll = a.send_poll(&g, "pizza?", &["yes".into(), "no".into()], false).await.unwrap();
    let poll = MessageRef { group: g, author: a.me(), sent_at: poll };
    until("B has the poll", || b.messages(&g, 10, None).iter().any(|m| m.sent_at == poll.sent_at)).await;
    net.end_group(&g);
    until("both know", || [&a, &b].iter().all(|c| c.group_info(&g).is_some_and(|i| i.ended))).await;
    let (dir, png) = send_refusal_png();
    let ended = |e: &ClientError| matches!(e, ClientError::GroupEnded { server: false });
    for c in [&a, &b] {
        let before = net.chat_attempts(&c.me(), &g).len();
        all_refused(every_post(c, &g, &png).await, |e| matches!(e, ClientError::GroupEnded { server: false }), "You can't send messages because the group has ended.");
        for (what, r) in [
            ("vote", c.vote(&poll, &[1]).await),
            ("react", c.react(&poll, ReactionEmoji::Unicode("❤️".into()), true).await),
            ("pin", c.pin(&poll, true).await),
        ] {
            assert!(r.as_ref().is_err_and(ended), "{what}: {r:?}");
        }
        assert_eq!(net.chat_attempts(&c.me(), &g).len(), before, "nothing reached Signal");
    }
    for (what, r) in [
        ("delete", a.delete_message(&g, hi.sent_at).await),
        ("edit", a.edit_message(&g, hi.sent_at, "edited").await),
        ("delete for everyone", a.delete_for_everyone(&hi).await),
    ] {
        assert!(r.as_ref().is_err_and(ended), "{what}: {r:?}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Signal refuses a send core didn't see coming (our copy of the group
/// lacked "Only admins"): the failed row, Retry and a notification's
/// Reply say so in core's words, never the backend's. Once we hear,
/// Retry is refused up front.
#[tokio::test]
async fn a_send_signal_refuses_says_so_in_cores_words() {
    use guild_core::client::ClientError;
    let net = MockNetwork::new();
    let (a_b, b_b) = (net.account("A"), net.account("B"));
    let b = client(&b_b).await;
    let g = a_b.create_group("Notices", "", &[b.me()]).await.unwrap().id;
    until("B can post", || b.group_info(&g).is_some_and(|i| i.members.contains(&b.me()))).await;
    net.set_announcement_only_unheard(&g, true);
    let at = b.start_text(&g, "on my way", None).await.unwrap();
    let e = within("the outcome", b.send_outcome(&g, at)).await.unwrap_err();
    assert_eq!(e.to_string(), "Couldn't send: Signal didn't allow it.");
    let row = b.sending(&g);
    assert_eq!(row.len(), 1);
    assert!(row[0].1.failed() && row[0].1.error.as_deref() == Some("Couldn't send: Signal didn't allow it."), "{row:?}");
    assert!(!row[0].1.error.as_deref().unwrap().contains("not allowed"), "not the backend's words");
    // The waiting form, as bots use it.
    let e = b.send_text(&g, "again", None).await.unwrap_err();
    assert!(matches!(e, ClientError::SendRefused { .. }) && e.code() == Some("send_refused"), "{e:?}");
    assert_eq!(e.user_text(0), "Couldn't send: Signal didn't allow it.");

    // Signal tells us (any change sends the group again): Retry is
    // refused before anything goes, and the row stays to delete.
    net.set_disappearing_timer(&g, Some(3600));
    until("B hears it's admins only", || b.group_info(&g).is_some_and(|i| i.announcement_only)).await;
    let tries = net.chat_attempts(&b.me(), &g).len();
    assert!(matches!(b.retry_send(&g, at), Err(ClientError::AdminsOnly { server: false })));
    assert_eq!(net.chat_attempts(&b.me(), &g).len(), tries);
    b.discard_send(&g, at).unwrap();
}

/// Signal refuses a delete for everyone core thought it could make (it
/// hadn't heard its admin was taken away): the refusal names the delete,
/// not a send, in core's words on both apps (it said "Couldn't send").
#[tokio::test]
async fn a_refused_delete_says_delete_not_send() {
    use guild_core::client::ClientError;
    let net = MockNetwork::new();
    let (a_b, b_b) = (net.account("A"), net.account("B"));
    let (a, b) = (client(&a_b).await, client(&b_b).await);
    let g = a_b.create_group("Notices", "", &[b.me()]).await.unwrap().id;
    a_b.update_group(&g, GroupChange { make_admin: vec![b.me()], ..Default::default() }).await.unwrap();
    until("B hears it's an admin", || b.group_info(&g).is_some_and(|i| i.admins.contains(&b.me()))).await;
    let hi = a.send_text(&g, "hello", None).await.unwrap();
    until("B has it", || b.messages(&g, 10, None).iter().any(|m| m.sent_at == hi)).await;
    net.revoke_admin_unheard(&g, &b.me());
    let e = b.delete_for_everyone(&MessageRef { group: g, author: a.me(), sent_at: hi }).await.unwrap_err();
    assert!(matches!(e, ClientError::SendRefused { .. }) && e.code() == Some("send_refused"), "{e:?}");
    assert_eq!(e.user_text(0), "Couldn't delete it: Signal didn't allow it.");
}

/// Signal's servers can't refuse a non-admin's post in an "Only admins"
/// group (sealed sender), so a client that doesn't hold to the rule gets it
/// through. Signal's apps drop it on arrival, and so does core, so sigcord
/// shows what official Signal shows: nothing of the post or their typing,
/// for the admin and the other members alike. Their reaction still comes,
/// and once the group is open again, their posts do.
#[tokio::test]
async fn a_non_admins_post_in_an_announcement_only_group_is_dropped() {
    let net = MockNetwork::new();
    let (a_b, b_b, c_b) = (net.account("A"), net.account("B"), net.account("C"));
    let (a, b, c) = (client(&a_b).await, client(&b_b).await, client(&c_b).await);
    let g = a_b.create_group("Notices", "", &[b.me(), c.me()]).await.unwrap().id;
    a_b.update_group(&g, GroupChange { announcement_only: Some(true), ..Default::default() }).await.unwrap();
    for (who, x) in [("A", &a), ("C", &c)] {
        until(&format!("{who} hears it's admins only"), || x.group_info(&g).is_some_and(|i| i.announcement_only)).await;
    }
    let hi = a.send_text(&g, "Welcome", None).await.unwrap();
    until("C has A's post", || c.messages(&g, 10, None).iter().any(|m| m.sent_at == hi)).await;

    let post = |sent_at: u64, body: &str| BackendEvent::Message {
        group: g,
        author: b.me(),
        sent_at,
        body: body.into(),
        quote: None,
        sticker: None,
        attachments: vec![],
        edit_of: None,
        meta: Default::default(),
    };
    let at = now_ms();
    net.unchecked(&b_b, &g, post(at, "me too"));
    net.unchecked(&b_b, &g, BackendEvent::Typing { group: g, author: b.me(), started: true });
    let target = MessageRef { group: g, author: a.me(), sent_at: hi };
    net.unchecked(&b_b, &g, BackendEvent::Reaction { group: g, author: b.me(), target, emoji: "👍".into(), remove: false, at: at + 1 });
    for (who, x) in [("A", &a), ("C", &c)] {
        let reacted = || x.messages(&g, 10, None).iter().any(|m| m.sent_at == hi && !m.reactions.is_empty());
        until(&format!("{who} has B's reaction, which came last"), reacted).await;
        let msgs = x.messages(&g, 10, None);
        assert!(msgs.iter().all(|m| m.author != b.me().0), "{who} dropped B's post: {msgs:?}");
        assert!(x.typing(&g).is_empty(), "{who} dropped B's typing");
    }

    a_b.update_group(&g, GroupChange { announcement_only: Some(false), ..Default::default() }).await.unwrap();
    until("C hears it's open", || c.group_info(&g).is_some_and(|i| !i.announcement_only)).await;
    net.unchecked(&b_b, &g, post(at + 2, "now?"));
    until("C has B's post", || c.messages(&g, 10, None).iter().any(|m| m.author == b.me().0 && m.sent_at == at + 2)).await;
}

/// Timed out: every way of posting, threads, reactions and pins are
/// refused alike (slowmode and the rest were before; files, voice notes,
/// GIFs, polls and slash commands now say the same).
#[tokio::test]
async fn a_timeout_refuses_every_path_alike() {
    use guild_core::client::ClientError;
    let w = world().await;
    let g = general(&w);
    let view = |c: &Client| c.channels(w.sid.as_str()).categories.iter().flat_map(|k| k.channels.clone()).find(|v| v.group == g.to_base64()).unwrap();
    until("Ada can post", || view(&w.ada).can_send).await;
    let hi = w.owner.send_text(&g, "hi", None).await.unwrap();
    let hi = MessageRef { group: g, author: w.owner.me(), sent_at: hi };
    let thread = w.owner.create_thread(&hi, "Chat").await.unwrap();
    until("Ada has it", || w.ada.messages(&g, 10, None).iter().any(|m| m.sent_at == hi.sent_at && m.thread.is_some())).await;
    let until_t = guild_core::ids::now_ms() + 3_600_000;
    w.owner.timeout_member(&w.sid, &w.ada.me(), Some(until_t)).await.unwrap();
    until("Ada sees it", || !view(&w.ada).can_send && !view(&w.ada).can_react).await;
    let before = w.net.chat_attempts(&w.ada.me(), &g).len();
    let (dir, png) = send_refusal_png();
    let timed_out = |e: &ClientError| matches!(e, ClientError::TimedOut { until } if *until == until_t);
    let mut said = every_post(&w.ada, &g, &png).await;
    said.extend([
        ("start_in_thread", w.ada.start_in_thread(&w.sid, &thread, "hm", None).await.map(drop)),
        ("start_attachment_in_thread", w.ada.start_attachment_in_thread(&w.sid, &thread, &png, "", None).await.map(drop)),
        ("create_thread", w.ada.create_thread(&hi, "Mine").await.map(drop)),
        ("react", w.ada.react(&hi, ReactionEmoji::Unicode("👍".into()), true).await),
        ("super_react", w.ada.super_react(&hi, ReactionEmoji::Unicode("👍".into()), true).await),
        ("pin", w.ada.pin(&hi, true).await),
    ]);
    for (what, r) in said {
        let e = r.err().unwrap_or_else(|| panic!("{what} went"));
        assert!(timed_out(&e), "{what}: {e:?}");
        assert!(e.user_text(until_t - 3_600_000).starts_with("You're timed out for another"), "{what}");
    }
    assert_eq!(w.net.chat_attempts(&w.ada.me(), &g).len(), before, "nothing reached Signal");
    let _ = std::fs::remove_dir_all(dir);
}

/// Behind an age gate, a forum's chat, an archived thread, a channel we
/// haven't joined: refused up front in the words the composer uses for a
/// file (`upload_refusal`), with nothing sent.
#[tokio::test]
async fn age_gates_forums_archived_threads_and_unjoined_channels_refuse_up_front() {
    use guild_core::client::ClientError;
    let w = world().await;
    let view = |c: &Client, id: &ChannelId| c.channels(w.sid.as_str()).categories.iter().flat_map(|k| k.channels.clone()).find(|v| v.id == id.0);
    let (dir, png) = send_refusal_png();

    // Age-restricted: the gate shows instead of the composer.
    let late = w.owner.create_channel(&w.sid, "late-night", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    w.owner.edit_channel(&w.sid, &late, ChannelEdit { age_restricted: Some(true), ..Default::default() }).await.unwrap();
    let lg = w.owner.manifest(&w.sid).unwrap().channel(&late).unwrap().group.id;
    until("Ada is in it, behind the gate", || view(&w.ada, &late).is_some_and(|v| v.joined && v.can_send && v.age_gate)).await;
    w.owner.confirm_age();
    let grown = w.owner.send_text(&lg, "grown-up talk", None).await.unwrap();
    let grown = MessageRef { group: lg, author: w.owner.me(), sent_at: grown };
    let gated = guild_core::paste::upload_refusal(view(&w.ada, &late).as_ref().map(guild_core::paste::Chat::from).as_ref(), guild_core::paste::Composer::Chat).unwrap();
    all_refused(every_post(&w.ada, &lg, &png).await, |e| matches!(e, ClientError::AgeGate), gated);
    let r = w.ada.react(&grown, ReactionEmoji::Unicode("👍".into()), true).await;
    assert!(matches!(r, Err(ClientError::AgeGate)), "{r:?}");
    assert!(w.net.chat_attempts(&w.ada.me(), &lg).is_empty());
    w.ada.confirm_age();
    w.ada.start_text(&lg, "old enough", None).await.unwrap();

    // A forum's chat takes posts, not loose messages or files.
    let ideas = w.owner.create_channel(&w.sid, "ideas", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    w.owner.edit_channel(&w.sid, &ideas, ChannelEdit { forum: Some(true), ..Default::default() }).await.unwrap();
    let fg = w.owner.manifest(&w.sid).unwrap().channel(&ideas).unwrap().group.id;
    until("Ada sees the forum", || view(&w.ada, &ideas).is_some_and(|v| v.kind == "forum" && v.can_send)).await;
    let files_in_posts = guild_core::paste::upload_refusal(view(&w.ada, &ideas).as_ref().map(guild_core::paste::Chat::from).as_ref(), guild_core::paste::Composer::Chat).unwrap();
    for (what, r) in every_post(&w.ada, &fg, &png).await {
        let e = r.err().unwrap_or_else(|| panic!("{what} went"));
        let ClientError::PostsOnly { files } = e else { panic!("{what}: {e:?}") };
        let words = if files { files_in_posts } else { "Messages go in a post here: start one with New Post." };
        assert_eq!(e.user_text(0), words, "{what}");
        assert_eq!(files, what.contains("attachment") || what.contains("voice") || what.contains("view_once") || what.contains("gif"), "{what}");
    }
    assert!(w.net.chat_attempts(&w.ada.me(), &fg).is_empty());
    w.ada.start_post(&fg, "An idea", "owls at noon", &[]).await.unwrap();

    // An archived thread is read-only: no reply in it (from its composer
    // or the channel's, to its root too), reaction or edit there.
    let g = general(&w);
    let root = w.owner.send_text(&g, "thread here", None).await.unwrap();
    let root = MessageRef { group: g, author: w.owner.me(), sent_at: root };
    let id = w.owner.create_thread(&root, "Owls").await.unwrap();
    until("Ada sees the thread", || w.ada.threads(&g).iter().any(|t| t.id == id)).await;
    let inside = w.ada.send_in_thread(&w.sid, &id, "in here", None).await.unwrap();
    let inside = MessageRef { group: g, author: w.ada.me(), sent_at: inside };
    w.owner.edit_thread(&w.sid, &id, None, Some(true)).await.unwrap();
    until("Ada sees it archived", || w.ada.threads(&g).iter().any(|t| t.id == id && t.archived)).await;
    let before = w.net.chat_attempts(&w.ada.me(), &g).len();
    all_refused(
        vec![
            ("start_in_thread", w.ada.start_in_thread(&w.sid, &id, "more", None).await.map(drop)),
            ("send_in_thread", w.ada.send_in_thread(&w.sid, &id, "more", None).await.map(drop)),
            ("start_attachment_in_thread", w.ada.start_attachment_in_thread(&w.sid, &id, &png, "", None).await.map(drop)),
            ("reply to the root", w.ada.start_text(&g, "more", Some(&root)).await.map(drop)),
            ("reply in it", w.ada.start_text(&g, "more", Some(&inside)).await.map(drop)),
            ("file reply to the root", w.ada.start_attachment_reply(&g, &png, "", Some(&root)).await.map(drop)),
            ("/shrug reply", w.ada.run_command(&g, "/shrug", Some(&inside), false).await.map(drop)),
            ("react in it", w.ada.react(&inside, ReactionEmoji::Unicode("👍".into()), true).await),
            ("edit in it", w.ada.edit_message(&g, inside.sent_at, "edited").await),
        ],
        |e| matches!(e, ClientError::ThreadArchived),
        "This thread is archived.",
    );
    assert_eq!(w.net.chat_attempts(&w.ada.me(), &g).len(), before, "nothing reached Signal");
    // Its root is the channel's: reacting to it, and posting beside it.
    w.ada.react(&root, ReactionEmoji::Unicode("👍".into()), true).await.unwrap();
    w.ada.start_text(&g, "beside it", None).await.unwrap();

    // An opt-in channel we don't follow: not in its Signal group.
    let quiet = w.owner.create_channel_opt_in(&w.sid, "quiet", None, ChannelKind::Text, Visibility::Everyone, true).await.unwrap();
    let qg = w.owner.manifest(&w.sid).unwrap().channel(&quiet).unwrap().group.id;
    until("Ada sees it, unjoined", || view(&w.ada, &quiet).is_some_and(|v| !v.joined && !v.can_send)).await;
    all_refused(every_post(&w.ada, &qg, &png).await, |e| matches!(e, ClientError::NotJoined { server: true }), "You're not in this channel yet.");
    assert!(w.net.chat_attempts(&w.ada.me(), &qg).is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

/// Slowmode counts a text still on its way for a poll and a sticker too,
/// as the channel list's countdown does.
#[tokio::test]
async fn slowmode_holds_polls_and_stickers_behind_a_queued_text() {
    use guild_core::client::ClientError;
    let w = world().await;
    let ch = w.owner.manifest(&w.sid).unwrap().channels[0].clone();
    let g = ch.group.id;
    let view = |c: &Client| c.channels(w.sid.as_str()).categories.iter().flat_map(|k| k.channels.clone()).find(|v| v.id == ch.id.0).unwrap();
    until("Ada can post", || view(&w.ada).can_send).await;
    w.owner.edit_channel(&w.sid, &ch.id, ChannelEdit { slowmode: Some(30), ..Default::default() }).await.unwrap();
    until("Ada sees slowmode", || view(&w.ada).slowmode == 30).await;
    w.net.trouble_sends(&w.ada.me(), &[(Duration::from_millis(500), false)]);
    let first = w.ada.start_text(&g, "first", None).await.unwrap();
    assert!(view(&w.ada).slowmode_wait > 0, "the countdown starts at send");
    let sticker = Sticker { pack: PackRef { pack_id: "00".repeat(16), pack_key: "00".repeat(32) }, sticker_id: 0, emoji: "🦉".into() };
    for (what, r) in [
        ("send_poll", w.ada.send_poll(&g, "pizza?", &["yes".into(), "no".into()], false).await.map(drop)),
        ("start_sticker", w.ada.start_sticker(&g, sticker.clone()).await.map(drop)),
        ("send_sticker", w.ada.send_sticker(&g, sticker).await.map(drop)),
        ("/shrug", w.ada.run_command(&g, "/shrug", None, false).await.map(drop)),
    ] {
        assert!(matches!(r, Err(ClientError::Slowmode { wait }) if wait > 0 && wait <= 30), "{what}: {r:?}");
    }
    assert_eq!(w.ada.sending(&g).len(), 1, "only the first");
    within("the first goes", w.ada.send_outcome(&g, first)).await.unwrap();
}

/// A server's rules, a nickname and a custom status keep core's limits on
/// every app: the phone's boxes had them and the computer's didn't, so
/// core refuses past them (limits.rs) and a status is cut.
#[tokio::test]
async fn rules_nicknames_and_statuses_keep_cores_limits() {
    use guild_core::client::ClientError;
    use guild_core::limits::{MAX_CUSTOM_STATUS, MAX_NICKNAME, MAX_RULES, MAX_RULE_CHARS};
    let w = world().await;
    let many: Vec<String> = (0..=MAX_RULES).map(|i| format!("Rule {i}")).collect();
    let r = w.owner.set_rules(&w.sid, many.clone()).await;
    assert!(matches!(r, Err(ClientError::Invalid(_))), "{r:?}");
    assert!(w.owner.manifest(&w.sid).unwrap().rules.is_empty(), "nothing saved");
    w.owner.set_rules(&w.sid, many[..MAX_RULES].to_vec()).await.unwrap();
    assert_eq!(w.owner.manifest(&w.sid).unwrap().rules.len(), MAX_RULES);

    // Each rule at most Discord's 300 characters (not bytes), as we set them.
    let r = w.owner.set_rules(&w.sid, vec!["Be kind.".into(), "r".repeat(MAX_RULE_CHARS + 1)]).await;
    assert!(matches!(&r, Err(ClientError::Invalid(why)) if why.contains("300")), "{r:?}");
    assert_eq!(w.owner.manifest(&w.sid).unwrap().rules.len(), MAX_RULES, "nothing saved");
    let full = "é".repeat(MAX_RULE_CHARS);
    w.owner.set_rules(&w.sid, vec![format!("  {full}  ")]).await.unwrap();
    assert_eq!(w.owner.manifest(&w.sid).unwrap().rules, [full.clone()], "trimmed, then counted");
    // A longer rule that comes to us (an older app's, a bot's) still shows:
    // only our own sending is refused.
    let long = "x".repeat(MAX_RULE_CHARS * 2);
    w.owner
        .edit(&w.sid, |m| {
            m.rules = vec![long.clone()];
            m.rules_rev += 1;
            Ok(())
        })
        .await
        .unwrap();
    until("Ada sees the long rule", || w.ada.manifest(&w.sid).is_some_and(|m| m.rules == [long.clone()])).await;

    let long = "n".repeat(MAX_NICKNAME + 1);
    let r = w.owner.set_nickname(&w.sid, Some(long)).await;
    assert!(matches!(r, Err(ClientError::Invalid(_))), "{r:?}");
    let just = "é".repeat(MAX_NICKNAME);
    w.owner.set_nickname(&w.sid, Some(just.clone())).await.unwrap();
    let me = w.owner.me();
    assert_eq!(w.owner.manifest(&w.sid).unwrap().members[&me].nickname.as_deref(), Some(just.as_str()), "characters, not bytes");

    w.owner.set_custom_status(Some("s".repeat(MAX_CUSTOM_STATUS + 40)), None, None).await;
    let mine = w.owner.my_presence();
    assert_eq!(mine.text.map(|t| t.chars().count()), Some(MAX_CUSTOM_STATUS));
}

/// An event is saved only as its form allows (guild_core::event_rules),
/// whichever app asks: a name, an end after its start, a channel or a
/// place, Discord's caps. The phone let one end at its start.
#[tokio::test]
async fn events_are_saved_only_as_their_form_allows() {
    use guild_core::client::EventSpec;
    let w = world().await;
    let gen_ch = w.owner.manifest(&w.sid).unwrap().channels[0].id.clone();
    let spec = |name: &str, end: Option<u64>, channel: Option<ChannelId>, location: Option<&str>| EventSpec {
        name: name.into(),
        start: 4_000_000_000_000,
        end,
        channel,
        location: location.map(Into::into),
        ..Default::default()
    };
    for (s, why) in [
        (spec("Quiz", Some(4_000_000_000_000), Some(gen_ch.clone()), None), "end after it starts"),
        (spec(" ", None, Some(gen_ch.clone()), None), "Give the event a name"),
        (spec("Quiz", None, None, None), "Say where it is"),
        (spec(&"q".repeat(101), None, Some(gen_ch.clone()), None), "100 characters"),
    ] {
        let e = w.owner.create_event(&w.sid, s).await.unwrap_err().to_string();
        assert!(e.contains(why), "{e}");
    }
    w.owner.create_event(&w.sid, spec("Quiz", None, None, Some("The pub"))).await.unwrap();
}

/// A directory only in a text or announcement chat, and a webhook only
/// into a channel with a chat (guild_core::channel_editor), whichever app
/// asks. The phone offered both on forums, and Directory on voice channels.
#[tokio::test]
async fn directories_and_webhooks_go_by_the_channels_kind() {
    let w = world().await;
    let lounge = w.owner.create_channel(&w.sid, "Lounge", None, ChannelKind::Voice, Visibility::Everyone).await.unwrap();
    let ideas = w.owner.create_channel(&w.sid, "ideas", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    w.owner.edit_channel(&w.sid, &ideas, ChannelEdit { forum: Some(true), ..Default::default() }).await.unwrap();
    for ch in [&lounge, &ideas] {
        let e = w.owner.set_directory(&w.sid, ch, true).await.unwrap_err().to_string();
        assert!(e.contains("text or announcement"), "{e}");
    }
    let gen_ch = w.owner.manifest(&w.sid).unwrap().channels[0].id.clone();
    w.owner.set_directory(&w.sid, &gen_ch, true).await.unwrap();

    // A directory whose kind changes to one that can't be one stops being
    // one in core, whichever app (or bot) saves the kind: an announcement
    // channel stays one, a forum or a voice channel doesn't.
    let dirs = |w: &World| w.owner.manifest(&w.sid).unwrap().directories;
    let news = w.owner.create_channel(&w.sid, "news", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    w.owner.set_directory(&w.sid, &news, true).await.unwrap();
    w.owner.edit_channel(&w.sid, &news, ChannelEdit { kind: Some(ChannelKind::Announcement), ..Default::default() }).await.unwrap();
    assert!(dirs(&w).contains(&news), "an announcement channel may be one");
    w.owner.edit_channel(&w.sid, &news, ChannelEdit { forum: Some(true), ..Default::default() }).await.unwrap();
    assert!(!dirs(&w).contains(&news), "a forum may not");
    w.owner.edit_channel(&w.sid, &news, ChannelEdit { forum: Some(false), ..Default::default() }).await.unwrap();
    assert!(!dirs(&w).contains(&news), "and it doesn't come back by itself");
    w.owner.edit_channel(&w.sid, &gen_ch, ChannelEdit { kind: Some(ChannelKind::Voice), ..Default::default() }).await.unwrap();
    assert!(!dirs(&w).contains(&gen_ch), "nor a voice channel");
    until("Ada's copy agrees", || w.ada.manifest(&w.sid).is_some_and(|m| m.directories.is_empty())).await;

    w.ada.host_webhooks("https://hooks.example.org/").await.unwrap();
    until("the owner knows Ada hosts webhooks", || w.owner.webhook_hosts(&w.sid).iter().any(|h| h.aci == w.ada.me().0)).await;
    let e = w.owner.create_webhook(&w.sid, &ideas, "CI", &w.ada.me()).await.unwrap_err().to_string();
    assert!(e.contains("not a forum"), "{e}");
    w.owner.create_webhook(&w.sid, &lounge, "CI", &w.ada.me()).await.unwrap();
    // No "#" before a voice channel in its line.
    assert!(w.owner.webhooks(&w.sid).iter().any(|x| x.line.starts_with("Posts in Lounge · Hosted by Ada")), "{:?}", w.owner.webhooks(&w.sid));
}

/// Leave is offered for a server we don't own: the tree's can_leave, both
/// apps' (they each worked it out from is_owner).
#[tokio::test]
async fn leave_is_for_a_server_we_dont_own() {
    let w = world().await;
    assert!(!w.owner.channels(w.sid.as_str()).can_leave, "the owner hands it on first");
    until("Ada may leave", || w.ada.channels(w.sid.as_str()).can_leave).await;
    assert!(!w.ada.channels("").can_leave, "not Home");
}
