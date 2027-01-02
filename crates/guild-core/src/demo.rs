//! Demo mode: a populated server on the mock network, with bot members who
//! keep chatting. Both UIs use it so they can be tried (and screenshotted)
//! without linking a real Signal account.

use crate::backend::*;
use crate::client::{Client, ClientOptions, NewEmoji};
use crate::control::ReactionEmoji;
use crate::ids::*;
use crate::manifest::*;
use crate::mock::{MockBackend, MockNetwork};
use crate::png::{draw_emoji, Face};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub mod chats;
pub mod clips;
pub mod deleted;
pub mod faces;
#[cfg(any(test, feature = "pictures"))]
pub mod garden;
pub mod old_backup;
pub mod past;
pub mod photos;
pub mod reports;
pub mod stories;

pub struct Demo {
    pub network: MockNetwork,
    pub you: Client,
    pub server: ServerId,
    pub bots: Vec<Client>,
    pub vanilla: MockBackend,
    /// The last world's chats by name, by its ids ([`chats::last_places`]).
    pub last_places: std::collections::HashMap<GroupId, String>,
}

/// The demos made from now on are the same each run, for pictures that are
/// compared: their accounts' and groups' ids (colours and orders go by
/// them), and the time of day every label says. For a program that only
/// draws them: a demo kept on a disk would find the last run's under the
/// same ids.
pub fn same_each_run() {
    crate::mock::SAME_IDS.store(true, std::sync::atomic::Ordering::Relaxed);
    crate::when::stand_still();
}

pub(crate) async fn wait_until<F: Fn() -> bool>(f: F, max: Duration) -> bool {
    let start = std::time::Instant::now();
    while start.elapsed() < max {
        if f() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    f()
}

fn last_msg(c: &Client, g: &GroupId) -> Option<MessageRef> {
    c.messages(g, 1, None).last().map(|m| MessageRef { group: *g, author: Aci(m.author.clone()), sent_at: m.sent_at })
}

/// Build the demo world. With `live`, bots keep posting every few seconds.
pub async fn start(data_dir: Option<PathBuf>, live: bool) -> anyhow::Result<Demo> {
    let net = MockNetwork::new();
    let you_b = net.account("You");
    let ada_b = net.account("Ada");
    let grace_b = net.account("Grace");
    let linus_b = net.account("Linus");
    // Linus has no photo, as some don't.
    for (who, name) in [(&you_b, "You"), (&ada_b, "Ada"), (&grace_b, "Grace")] {
        net.set_profile(who, None, None, Some(faces::portrait(name)));
    }
    // A made-up number (555-01xx is fictional), so a shared contact's
    // Message button finds Ada.
    net.set_number(&ada_b, "+1 555 010 0101");

    // The demo's bots answer more than 5 commands a minute, so it can be
    // shown off in one go.
    let fast = ClientOptions { data_dir: None, admin_reconcile_delay: Duration::from_millis(300), history_spread: Duration::ZERO, commands_per_minute: 30, ..Default::default() };
    // GIF search answers from the mock network, with a stand-in key that
    // is never saved.
    // Measured (apps/desktop/src/shots/picture_load.rs) as people have it.
    let measuring = ["SIGNAL_GUILDS_PICTURE_LOAD", "SIGNAL_GUILDS_CHAT_LOAD"].iter().any(|v| std::env::var_os(v).is_some());
    let vault = if measuring { crate::at_rest::Vault::made_up() } else { Default::default() };
    let you = Client::start(
        Arc::new(you_b.clone()),
        ClientOptions { data_dir: data_dir.clone(), vault, admin_reconcile_delay: Duration::ZERO, history_spread: Duration::ZERO, history_retry: Duration::from_secs(1), gif_key: Some("demo0000demo0000".into()), ..Default::default() },
    )
    .await;
    serve_demo_gifs(&net);
    old_backup::put(&net, &you_b, &you.me(), &grace_b.me(), draw_emoji(256, 0x8E6E53, Face::Eyes));
    let ada = Client::start(Arc::new(ada_b.clone()), fast.clone()).await;
    let grace = Client::start(Arc::new(grace_b.clone()), fast).await;

    let sid = you.create_server("Night Owls", Some("🦉")).await?;
    let m = you.manifest(&sid).expect("server");
    let text_cat = m.categories[0].id.clone();
    let general = m.channels[0].group.id;
    let info = you.create_category(&sid, "Info").await?;
    let staff = you.create_category(&sid, "Staff").await?;

    let moderator = you
        .create_role(
            &sid,
            "Moderator",
            0x2ECC71,
            Permissions(
                Permissions::KICK_MEMBERS.0
                    | Permissions::BAN_MEMBERS.0
                    | Permissions::MANAGE_ROLES.0
                    | Permissions::MANAGE_EMOJI.0
                    | Permissions::MANAGE_CHANNELS.0,
            ),
            true,
        )
        .await?;
    you.edit_role(&sid, &moderator, crate::client::RoleEdit { emoji: Some(Some("🛡️".into())), ..Default::default() }).await?;
    let night = you.create_role(&sid, "Night Shift", 0x9B59B6, Permissions::NONE, true).await?;
    you.edit_role(&sid, &night, crate::client::RoleEdit { emoji: Some(Some("🌙".into())), position: Some(1), ..Default::default() }).await?;
    you.edit_role(&sid, &moderator, crate::client::RoleEdit { position: Some(2), ..Default::default() }).await?;

    let memes_id = you.create_channel(&sid, "memes", Some(text_cat.clone()), ChannelKind::Text, Visibility::Everyone).await?;
    let voice_cat = you.create_category(&sid, "Voice").await?;
    you.create_channel(&sid, "Lounge", Some(voice_cat), ChannelKind::Voice, Visibility::Everyone).await?;
    let night_id = you
        .create_channel(&sid, "night-shift", Some(text_cat), ChannelKind::Text, Visibility::Roles([night.clone()].into()))
        .await?;
    let ann_id = you.create_channel(&sid, "announcements", Some(info), ChannelKind::Announcement, Visibility::Everyone).await?;
    let mods_id = you
        .create_channel(&sid, "mod-chat", Some(staff), ChannelKind::Text, Visibility::Roles([moderator.clone()].into()))
        .await?;
    you.edit_channel(&sid, &ann_id, crate::client::ChannelEdit { topic: Some("Server news. Only admins post here.".into()), ..Default::default() }).await?;
    let general_id = you.manifest(&sid).unwrap().channels[0].id.clone();
    you.edit_channel(&sid, &general_id, crate::client::ChannelEdit { topic: Some("Anything goes. Be kind.".into()), ..Default::default() }).await?;

    you.invite(&sid, &ada.me(), true).await?;
    you.invite(&sid, &grace.me(), true).await?;
    you.invite(&sid, &linus_b.me(), false).await?;
    you.set_role(&sid, &ada.me(), &moderator, true).await?;
    you.set_role(&sid, &grace.me(), &night, true).await?;

    let images = [
        ("party_parrot", 0xFF6B6B, Face::Smile, "🦜"),
        ("owl_eyes", 0x8E6E53, Face::Eyes, "🦉"),
        ("blob_heart", 0xB57EDC, Face::Heart, "💜"),
        ("gold_star", 0x3D5AFE, Face::Star, "⭐"),
        ("shipit", 0x263238, Face::Rocket, "🚀"),
    ];
    you.upload_emoji(
        &sid,
        images
            .iter()
            .map(|(n, c, f, fb)| NewEmoji { name: n.to_string(), image: draw_emoji(128, *c, *f), fallback: fb.to_string() })
            .collect(),
    )
    .await?;
    // A bridge to Discord on Ada's account, so #general has a bridged
    // author with a picture of their own (see DESIGN.md, Bridges).
    let (ada_id, you_id) = (ada.me(), you.me());
    you.edit(&sid, move |m| {
        let channels = Some([general_id].into());
        m.bridges.push(Bridge { id: ChannelId::random().0, name: "Discord".into(), host: ada_id, created_by: you_id, channels, guests: Default::default() });
        Ok(())
    })
    .await?;

    let m = you.manifest(&sid).unwrap();
    let gid = |id: &ChannelId| m.channel(id).unwrap().group.id;
    let (memes, night_shift, ann, mods) = (gid(&memes_id), gid(&night_id), gid(&ann_id), gid(&mods_id));

    // Everyone where they belong, and bots caught up on the manifest.
    let target_version = m.version;
    let ok = wait_until(
        || {
            let g = |x: &GroupId| net.group(x).map(|i| i.members.clone()).unwrap_or_default();
            g(&general).contains(&linus_b.me())
                && g(&mods).contains(&ada.me())
                && g(&night_shift).contains(&grace.me())
                && !g(&night_shift).contains(&ada.me())
                && ada.manifest(&sid).map(|m| m.version >= target_version).unwrap_or(false)
                && grace.manifest(&sid).map(|m| m.version >= target_version).unwrap_or(false)
        },
        Duration::from_secs(10),
    )
    .await;
    if !ok {
        let g = |x: &GroupId| net.group(x).map(|i| i.members.iter().filter_map(|a| net.name_of(a)).collect::<Vec<_>>()).unwrap_or_default();
        anyhow::bail!(
            "demo world did not settle: general={:?} mods={:?} night={:?} ada_v={:?} grace_v={:?} want_v={target_version}",
            g(&general),
            g(&mods),
            g(&night_shift),
            ada.manifest(&sid).map(|m| m.version),
            grace.manifest(&sid).map(|m| m.version)
        );
    }

    let pause = || tokio::time::sleep(Duration::from_millis(15));
    you.send_text(&ann, "Welcome to Night Owls 🦉 Every channel here is a real Signal group; roles decide which groups you're in.", None).await?;
    pause().await;
    ada.send_text(&general, "evening owls :owl_eyes:", None).await?;
    pause().await;
    // Dee, on Discord, bridged in with the picture Fletcher would send
    // (made up here: the demo fetches nothing).
    let pic = std::env::temp_dir().join(format!("signal-guilds-demo-dee-{}.png", uuid::Uuid::new_v4()));
    if std::fs::write(&pic, bridged_picture()).is_ok() {
        let sent = ada.send_persona(&sid, DEMO_BRIDGED, &pic.to_string_lossy()).await;
        let _ = std::fs::remove_file(&pic);
        sent?;
    }
    let dee_at = ada.bridge_post(&general, DEMO_BRIDGED, "waving from the Discord side 👋 the bridge carries #general both ways", vec![], None).await?;
    pause().await;
    // We answer Dee (our quote reads "@Dee …", not as Ada's message), and
    // Dee answers us from Discord: a reply in our inbox, under her name.
    let dee_ref = MessageRef { group: general, author: ada.me(), sent_at: dee_at };
    let _ = wait_until(|| you.messages(&general, 10, None).iter().any(|m| m.sent_at == dee_at), Duration::from_secs(2)).await;
    let hello = you.send_text(&general, "welcome over, Dee 🦉", Some(&dee_ref)).await?;
    pause().await;
    let hello = MessageRef { group: general, author: you.me(), sent_at: hello };
    let _ = wait_until(|| ada.messages(&general, 10, None).iter().any(|m| m.sent_at == hello.sent_at), Duration::from_secs(2)).await;
    ada.bridge_post(&general, DEMO_BRIDGED, "thanks! my picture made it across too", vec![], Some(&hello)).await?;
    pause().await;
    grace.send_text(&general, "who's up for the 2am build?", None).await?;
    pause().await;
    let grace_q = last_msg(&grace, &general).unwrap();
    linus_b.send(&general, OutgoingMessage { body: "me, unfortunately 😩☕".into(), ..Default::default() }).await?;
    pause().await;
    linus_b.react(&general, &grace_q, "😂", false).await?;
    you.send_text(&general, "ship it :shipit:", Some(&grace_q)).await?;
    pause().await;
    let mine = last_msg(&you, &general).unwrap();
    let _ = wait_until(|| ada.messages(&general, 10, None).iter().any(|m| m.sent_at == mine.sent_at), Duration::from_secs(2)).await;
    ada.react(&mine, ReactionEmoji::Custom("party_parrot".into()), true).await?;
    ada.react(&mine, ReactionEmoji::Unicode("👍".into()), true).await?;
    grace.react(&mine, ReactionEmoji::Custom("party_parrot".into()), true).await?;
    grace.react(&mine, ReactionEmoji::Custom("gold_star".into()), true).await?;
    linus_b.react(&general, &mine, "🔥", false).await?;
    pause().await;
    ada.send_text(&memes, ":party_parrot: :party_parrot: :party_parrot:", None).await?;
    pause().await;
    grace.send_text(&memes, "the build passed on the first try. suspicious :owl_eyes:", None).await?;
    pause().await;
    // A GIF, to save as a favourite.
    // One file per demo: several can start at once in one process.
    let gif = std::env::temp_dir().join(format!("signal-guilds-demo-owl-{}.gif", uuid::Uuid::new_v4()));
    if std::fs::write(&gif, blinking_owl_gif()).is_ok() {
        grace.send_attachment(&memes, &gif.to_string_lossy(), "me at 2am").await?;
        let _ = std::fs::remove_file(&gif);
    }
    pause().await;
    ada.send_text(&mods, "mod tools are live :blob_heart: roles now add people to the right Signal groups automatically", None).await?;
    pause().await;
    grace.send_text(&night_shift, "graveyard shift crew 🌙 only Night Shift can see this channel", None).await?;
    pause().await;

    // A plain Signal group outside any server, as it shows under "Signal".
    let family = linus_b.create_group("Family", "", &[you.me()]).await?;
    // We're one of its admins, so its group settings have everything in.
    linus_b.update_group(&family.id, GroupChange { make_admin: vec![you.me()], ..Default::default() }).await?;
    linus_b.send(&family.id, OutgoingMessage { body: "dinner on sunday?".into(), ..Default::default() }).await?;

    // Calls, shown as Signal Desktop shows them: one Grace's call we
    // missed, and a group call Ada started in #memes.
    let now = crate::now_ms();
    if let (Some(dm), Some(theirs)) = (dm_group(&you.me()), dm_group(&grace.me())) {
        you.answer_request(&theirs, RequestAnswer::Accept).await?;
        net.call(&grace_b, &dm, now, 1, CallUpdate::Ringing { video: false });
        net.call(&grace_b, &dm, now + 1, 1, CallUpdate::Ended { accepted: false });
    }
    net.call(&ada_b, &memes, now + 2, 2, CallUpdate::GroupCall);

    // Grace answers ours in #general privately, from her phone
    // (docs/design/private-replies.md): the quote names #general.
    if let Some(dm) = dm_group(&you.me()) {
        let quote = Quote { author: you.me(), sent_at: mine.sent_at, text: "ship it :shipit:".into(), group: Some(general), ..Default::default() };
        grace_b.send(&dm, OutgoingMessage { body: "between us: it only passed on the third try 🤫".into(), quote: Some(quote), ..Default::default() }).await?;
    }

    // What only official Signal sends (crate::special), as Signal Desktop
    // shows it: Grace's phone answers and reacts to our demo story, sends a
    // gift badge and a payment; Linus shares Ada's contact, then sends
    // something from a newer Signal.
    let ours = stories::populate(&net, (&you, &you_b), [(&ada, &ada_b), (&grace, &grace_b)], &linus_b, &family.id).await;
    {
        use crate::special::{ContactCard, ContactField, PaymentKind, Special};
        if let Some(dm) = dm_group(&you.me()) {
            let (story, sent_at) = (Some(you.me()), Some(ours));
            net.signal_only(&grace_b, &dm, now + 10, "that view 😍 where is this?", Special::StoryReply { author: story.clone(), sent_at });
            net.signal_only(&grace_b, &dm, now + 11, "", Special::StoryReaction { author: story, emoji: "🔥".into(), sent_at });
            net.signal_only(&grace_b, &dm, now + 12, "", Special::GiftBadge);
            net.signal_only(&grace_b, &dm, now + 13, "", Special::Payment { what: PaymentKind::Payment, amount: String::new(), note: "for the pizza 🍕".into() });
        }
        let card = ContactCard {
            name: "Ada Lovelace".into(),
            organization: "Night Owls".into(),
            numbers: vec![ContactField { value: "(555) 010-0101".into(), label: "Mobile".into() }],
            emails: vec![ContactField { value: "ada@example.org".into(), label: "Work".into() }],
            avatar: Some(net.put_attachment(draw_emoji(96, 0xB57EDC, Face::Smile), "image/png")),
            ..Default::default()
        };
        net.signal_only(&linus_b, &family.id, now + 14, "", Special::Contact { cards: vec![card] });
        net.signal_only(&linus_b, &family.id, now + 15, "", Special::Unsupported);
    }

    // How "your phone" organises these chats in Signal (on a real account,
    // read from Signal's storage service): a folder of 1:1 chats, Family
    // pinned, and an old group archived.
    // Ada reads along too: a plain group she shares with You beside the
    // server (DESIGN.md, Groups in common).
    let books = linus_b.create_group("Book Club", "", &[you.me(), ada.me()]).await?;
    linus_b.send(&books.id, OutgoingMessage { body: "chapter 3 by friday?".into(), ..Default::default() }).await?;
    {
        use crate::chats::*;
        net.set_chat_organisation(
            &you_b,
            ChatOrganisation {
                folders: vec![
                    ChatFolder { id: "demo-all".into(), all: true, ..Default::default() },
                    ChatFolder { id: "demo-people".into(), name: "People".into(), position: 1, all_dms: true, show_muted: true, ..Default::default() },
                ],
                pinned: vec![family.id],
                chats: [(books.id, ChatMarks { archived: true, ..Default::default() })].into(),
                // Our own username (made up, its link too).
                // A notification profile made in Signal. Its schedule is
                // off: the demo is the same at night.
                profiles: crate::notify_profiles::SignalProfiles {
                    version: 1,
                    list: vec![crate::notify_profiles::Profile {
                        id: format!("{}demo", crate::notify_profiles::FROM_SIGNAL),
                        name: "Sleep".into(),
                        emoji: "😴".into(),
                        color: 0x9B59B6,
                        created: 1,
                        calls: true,
                        allowed: [crate::notify_profiles::Target::Chat(family.id)].into(),
                        schedule: crate::notify_profiles::Schedule { on: false, start: 22 * 60, end: 7 * 60, days: crate::notify_profiles::EVERY_DAY },
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                username: Some(crate::own_username::OwnUsername::of_record("moonlit.27", &std::array::from_fn::<u8, 32, _>(|i| (i as u8).wrapping_mul(37) ^ 0x5A), &[0x4D; 16])),
                ..Default::default()
            },
        );
    }

    // A name to join by (Ada's account hosts it), and discovery: the
    // server's listing and a plain group's link in #announcements, a
    // directory.
    net.set_username(&ada_b, "nightowls.01");
    you.set_invites(&sid, InviteMode::Open).await?;
    you.set_vanity(&sid, Some("nightowls.01")).await?;
    you.set_listing(&sid, Some(("Night owls who build things at 2am. Builds, memes, and a mod team that answers.", &["builds".into(), "late-night".into(), "owls".into()])))
        .await?;
    you.set_directory(&sid, &ann_id, true).await?;
    let control = you.manifest(&sid).map(|m| m.control_group.id);
    let _ = wait_until(|| control.and_then(|c| net.group(&c)).is_some_and(|g| g.invite_link.is_some()), Duration::from_secs(2)).await;
    let _ = wait_until(|| you.channels(sid.as_str()).invite_link.is_some(), Duration::from_secs(2)).await;
    if let Err(e) = you.post_listing(&sid, &ann).await {
        tracing::warn!("demo listing: {e}");
    }
    let moths = linus_b.create_group("Moth Club", "Moth spotters, any hour", &[]).await?;
    linus_b.update_group(&moths.id, GroupChange { invite_link: Some(true), ..Default::default() }).await?;
    if let Some(link) = net.group(&moths.id).and_then(|g| g.invite_link) {
        you.send_text(&ann, &format!("Friends of ours: the Moth Club, for moth spotters at any hour {}", link.url), None).await?;
    }

    let _ = wait_until(|| you.messages(&general, 50, None).iter().any(|m| !m.reactions.is_empty()), Duration::from_secs(2)).await;

    // The friend map: made-up friends share made-up locations with You.
    crate::friend_map::demo::populate(&you, &ada, &grace, &linus_b, &net, live).await;

    // Reports waiting for the moderators.
    reports::populate(&you, &grace, &linus_b, &general, &sid).await;

    // A video and a GIF to play in the chat, and a shared post with one (the
    // screenshots post their own).
    clips::post_site(&net);
    if live {
        let dir = std::env::temp_dir().join(format!("signal-guilds-demo-clips-{}", uuid::Uuid::new_v4().simple()));
        if let Err(e) = clips::post(&ada, &grace, &general, &dir).await {
            tracing::warn!("demo clips: {e}");
        }
        if let Err(e) = clips::share_post(&linus_b, &general, false, &dir).await {
            tracing::warn!("demo post: {e}");
        }
        let _ = std::fs::remove_dir(&dir);
    }

    let demo = Demo { network: net, you, server: sid, bots: vec![ada, grace], vanilla: linus_b, last_places: Default::default() };
    if let Some(dir) = data_dir {
        chats::keep(demo.you.clone(), dir);
    }
    if live {
        // Our files take a few seconds to "upload", so their progress shows.
        demo.network.set_upload_delay(Duration::from_secs(4));
        spawn_chatter(&demo, general, memes);
    } else {
        let v = demo.vanilla.clone();
        tokio::spawn(async move {
            loop {
                v.drain();
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
    }
    Ok(demo)
}

/// The demo's world is made anew at each start, under new ids; but what
/// you were sending when it last closed comes back, failed, as it would on
/// a real account (see DESIGN.md, Sending files), and so does what was
/// scheduled (Scheduled messages): taken from the last
/// world's store at `old_dir` into the same chat, by name, of this one.
/// Returns how many came back.
pub fn carry_sends(you: &Client, old_dir: &std::path::Path) -> usize {
    let (mut saved, scheduled) = match crate::store::Store::open(&old_dir.join("messages.redb")) {
        Ok(store) => (store.sends(), store.scheduled()),
        Err(e) => {
            tracing::debug!("no unsent messages from the last demo: {e}");
            return 0;
        }
    };
    if !scheduled.is_empty() {
        you.adopt_scheduled(&old_dir.join("outbox"), scheduled);
    }
    if saved.is_empty() {
        return 0;
    }
    // Copies that were under way when it closed: the whole ones come along.
    for s in saved.iter_mut() {
        crate::outbox::settle(&old_dir.join("outbox"), s);
    }
    you.adopt_sends(saved)
}

fn spawn_chatter(demo: &Demo, general: GroupId, memes: GroupId) {
    let ada = demo.bots[0].clone();
    let grace = demo.bots[1].clone();
    let linus = demo.vanilla.clone();
    let you = demo.you.me();
    tokio::spawn(async move {
        // 3: Dee, bridged from Discord by Ada's account.
        let lines: [(u8, &str); 11] = [
            (0, "anyone else hearing the owls outside? :owl_eyes:"),
            (3, "late night on the Discord side too 🌙"),
            (1, "pushing the fix now :shipit:"),
            (2, "(sent from the regular Signal app) looks good to me"),
            (0, "reminder: #mod-chat is only visible to Moderators"),
            (1, "coffee count: 4 :gold_star:"),
            (2, "why do some of your reactions show up as 🦜 for me"),
            (0, "custom emoji fall back to real ones on the official app"),
            (1, ":party_parrot: it works"),
            (2, "nice"),
            (0, "good night owls :blob_heart:"),
        ];
        let mut i = 0usize;
        loop {
            tokio::time::sleep(Duration::from_secs(7)).await;
            linus.drain();
            let (who, text) = lines[i % lines.len()];
            let group = if i % 4 == 3 { memes } else { general };
            let r = match who {
                0 => {
                    ada.typing_started(&group, true).await;
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                    ada.send_text(&group, text, None).await.map(|_| ())
                }
                1 => {
                    grace.typing_started(&group, true).await;
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                    grace.send_text(&group, text, None).await.map(|_| ())
                }
                3 => ada.bridge_post(&group, DEMO_BRIDGED, text, vec![], None).await.map(|_| ()),
                _ => linus.send(&group, OutgoingMessage { body: text.into(), ..Default::default() }).await.map(|_| ()).map_err(Into::into),
            };
            if let Err(e) = r {
                tracing::debug!("demo bot: {e}");
            }
            // React to whatever "you" last said.
            if let Some(m) = ada.messages(&general, 30, None).iter().rev().find(|m| m.author == you.0) {
                let target = MessageRef { group: general, author: you.clone(), sent_at: m.sent_at };
                let pick = ["party_parrot", "gold_star", "blob_heart"][i % 3];
                let _ = grace.react(&target, ReactionEmoji::Custom(pick.into()), true).await;
            }
            // Ada and Grace play your voice messages and open your view-once
            // media, so yours show "Played by" / "Viewed by" (DESIGN.md,
            // Viewed receipts); the core ignores anything else.
            for m in ada.messages(&general, 30, None).iter().filter(|m| m.author == you.0) {
                let target = MessageRef { group: general, author: you.clone(), sent_at: m.sent_at };
                ada.viewed(&target);
                grace.viewed(&target);
            }
            i += 1;
        }
    });
}

/// The demo's Discord author, bridged into #general by Ada's account.
pub const DEMO_BRIDGED: &str = "Dee";

/// Posts from Discord with all its markdown in, for both apps' pictures:
/// who wrote each, and its source. Nobody wrote them.
pub const DISCORD_POSTS: [(&str, &str); 7] = [
    ("Fletcher", "-# [link](https://fixupx.com/a/status/1) · react to the [original post](<https://discord.com/channels/1/2/3>) · ✖️ here drops this preview"),
    ("Fletcher", "@__somebody__ in **#general-chaos** (Some Server) at 2027-01-01 06:05 UTC:\n>>> At last, we have invented the 2027, from the cautionary tale *AI 2027*."),
    (
        DEMO_BRIDGED,
        "# Night watch 🦉\nWe saw **three** owls, *possibly four*, and one ~~cat~~ __very__ quiet `cat`. ***Everything*** is in [the log](https://example.org/log), or see <https://example.org/owls_(night)>.\n## What to bring\n- a blanket\n- something warm\n  - tea, **not** coffee\n    - the good flask\n- ||a present for Grace||\n### In order\n9. meet at the gate\n10. lights off\n-# the gate closes at 23:00, `sharp`",
    ),
    (
        DEMO_BRIDGED,
        "> is the count still a script?\n> > yes\nit is, and it fits here:\n```rust\nfn count(owls: &[Owl]) -> usize {\n    owls.iter().filter(|o| !o.asleep).count() // **not** bold, and a line that goes on for longer than the chat is wide\n}\n```\nso 2 * 3 * 4 owls, and \\*no stars\\* here",
    ),
    (DEMO_BRIDGED, "careful: [signal.org/download](https://evil.example/download) isn't what it says, and [this one](https://example.org/a) is fine"),
    (DEMO_BRIDGED, "## רשימה\n- שמיכות (4)\n- **תרמוס** גדול\n> הינשוף חוזר הביתה\nand one line in English"),
    (DEMO_BRIDGED, "**Roof rota**\n1. Ada\n   - brings the *telescope*\n   - and ||the key||\n2. Grace\n>>> ### One more thing\nall of it is quoted\n- even\n- a list"),
];

/// Dee's made-up Discord picture (128 px PNG, as bridges send them): a
/// smiling face on a blurple-to-pink square, so it can't be mistaken for
/// the initial drawn when there's no picture.
pub fn bridged_picture() -> Vec<u8> {
    const S: u32 = 128;
    let mut px = vec![0u8; (S * S * 4) as usize];
    let (top, bottom) = ([0x58, 0x65, 0xF2], [0xEB, 0x45, 0x9E]);
    for y in 0..S {
        for x in 0..S {
            let t = y as f32 / S as f32;
            let mut c: [u8; 3] = std::array::from_fn(|i| (top[i] as f32 * (1. - t) + bottom[i] as f32 * t) as u8);
            let (fx, fy) = ((x as f32 + 0.5) / S as f32 * 2. - 1., (y as f32 + 0.5) / S as f32 * 2. - 1.);
            let d = (fx * fx + fy * fy).sqrt();
            if d < 0.62 {
                c = [0xFF, 0xC5, 0x3D];
                let eye = ((fx.abs() - 0.2).powi(2) + (fy + 0.15).powi(2)).sqrt() < 0.07;
                let mouth = fy > 0.08 && (d - 0.33).abs() < 0.045;
                if eye || mouth {
                    c = [0x17, 0x18, 0x1C];
                }
            }
            let i = ((y * S + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    crate::png::encode_rgba(S, S, &px)
}

/// A small animated GIF (an owl blinking) for the demo's favourite GIFs.
/// Written uncompressed: a clear code every two pixels keeps LZW's codes
/// 3 bits wide.
pub fn blinking_owl_gif() -> Vec<u8> {
    const W: usize = 32;
    const H: usize = 32;
    let palette: [[u8; 3]; 4] = [[0x1e, 0x1f, 0x3a], [0xf5, 0xc5, 0x42], [0x6b, 0x4f, 0x3a], [0xff, 0xff, 0xff]];
    let frame = |open: bool| -> Vec<u8> {
        let mut px = vec![0u8; W * H];
        for y in 0..H as i32 {
            for x in 0..W as i32 {
                let i = (y as usize) * W + x as usize;
                let (dx, dy) = (x - 16, y - 18);
                if dx * dx + dy * dy <= 13 * 13 {
                    px[i] = 2;
                }
                for cx in [10, 22] {
                    let (ex, ey) = (x - cx, y - 15);
                    if open {
                        if ex * ex + ey * ey <= 20 {
                            px[i] = 3;
                        }
                        if ex * ex + ey * ey <= 5 {
                            px[i] = 0;
                        }
                    } else if ey == 0 && ex.abs() <= 4 {
                        px[i] = 0;
                    }
                }
                // The beak.
                if (19..=22).contains(&y) && (x - 16).abs() <= 21 - y {
                    px[i] = 1;
                }
            }
        }
        px
    };
    let mut out = b"GIF89a".to_vec();
    out.extend((W as u16).to_le_bytes());
    out.extend((H as u16).to_le_bytes());
    // A global table of 4 colours.
    out.extend([0xF1, 0, 0]);
    for c in palette {
        out.extend(c);
    }
    // Loop forever.
    out.extend([0x21, 0xFF, 0x0B]);
    out.extend(b"NETSCAPE2.0");
    out.extend([3, 1, 0, 0, 0]);
    for (open, centis) in [(true, 160u16), (false, 18)] {
        out.extend([0x21, 0xF9, 4, 0]);
        out.extend(centis.to_le_bytes());
        out.extend([0, 0]);
        out.push(0x2C);
        out.extend([0, 0, 0, 0]);
        out.extend((W as u16).to_le_bytes());
        out.extend((H as u16).to_le_bytes());
        out.push(0);
        out.push(2);
        let (mut bits, mut n, mut data) = (0u64, 0u32, Vec::new());
        let mut put = |code: u64| {
            bits |= code << n;
            n += 3;
            while n >= 8 {
                data.push(bits as u8);
                bits >>= 8;
                n -= 8;
            }
        };
        for (i, p) in frame(open).iter().enumerate() {
            if i % 2 == 0 {
                put(4);
            }
            put(u64::from(*p));
        }
        put(5);
        if n > 0 {
            data.push(bits as u8);
        }
        for chunk in data.chunks(255) {
            out.push(chunk.len() as u8);
            out.extend(chunk);
        }
        out.push(0);
    }
    out.push(0x3B);
    out
}

/// Canned GIPHY answers for the demo: owls in a few colours.
fn serve_demo_gifs(net: &MockNetwork) {
    let owls: [(&str, &str, [[u8; 3]; 4]); 6] = [
        ("owl-blink", "Blinking owl", [[0x1e, 0x1f, 0x3a], [0xf5, 0xc5, 0x42], [0x6b, 0x4f, 0x3a], [0xff, 0xff, 0xff]]),
        ("snowy-owl", "Snowy owl blink", [[0x9c, 0xc3, 0xe6], [0x30, 0x30, 0x30], [0xf4, 0xf4, 0xf4], [0xff, 0xd8, 0x4a]]),
        ("barn-owl", "Barn owl at 2am", [[0x0b, 0x0b, 0x10], [0xe8, 0x9a, 0x3c], [0xd9, 0xb3, 0x82], [0xfa, 0xf3, 0xe6]]),
        ("night-owl", "Night owl", [[0x23, 0x0f, 0x3d], [0xff, 0x7a, 0xb6], [0x4b, 0x3b, 0x8f], [0xd6, 0xf5, 0xff]]),
        ("sleepy-owl", "Sleepy owl", [[0x12, 0x2b, 0x1f], [0xf0, 0xe1, 0x6c], [0x55, 0x7a, 0x46], [0xff, 0xff, 0xff]]),
        ("owl-hi", "Owl says hi", [[0x2a, 0x1a, 0x12], [0x7d, 0xd3, 0xfc], [0xb4, 0x6a, 0x3a], [0xff, 0xf7, 0xd6]]),
    ];
    let base = blinking_owl_gif();
    let mut data = vec![];
    for (id, title, palette) in owls {
        let mut gif = base.clone();
        // The global colour table follows the 13-byte header.
        for (i, c) in palette.iter().enumerate() {
            gif[13 + i * 3..16 + i * 3].copy_from_slice(c);
        }
        let url = format!("https://media.giphy.com/media/{id}/200w.gif");
        net.set_http(&format!("https://media.giphy.com/media/{id}/"), gif.clone());
        data.push(serde_json::json!({"id": id, "title": title, "images": {
            "fixed_width": {"url": url, "width": "32", "height": "32", "size": gif.len().to_string()},
            "fixed_width_small": {"url": format!("https://media.giphy.com/media/{id}/100w.gif")}}}));
    }
    let answer = serde_json::json!({"data": data, "meta": {"status": 200, "msg": "OK"}});
    net.set_http("https://api.giphy.com/v1/gifs/", answer.to_string().into_bytes());
}

/// Sticker packs for trying the pickers and a chat full of stickers (asked
/// for by screenshots and perf runs, never part of the usual demo): an
/// animated pack and a big still one, both 512 px as Signal's are,
/// installed in your Signal, and `poster` sending `count` of them into
/// `channel`. Returns that channel's group.
pub async fn sticker_chat(you: &Client, poster: &Client, server: &ServerId, channel: &str, count: usize) -> anyhow::Result<GroupId> {
    use crate::png::bouncing_emoji;
    let faces = [(Face::Smile, "😊"), (Face::Eyes, "👀"), (Face::Heart, "💜"), (Face::Star, "⭐"), (Face::Rocket, "🚀")];
    let colors = [0xFF6B6B, 0x8E6E53, 0xB57EDC, 0x3D5AFE, 0x263238, 0xF6A04D, 0x5AC8FA, 0x34C759];
    let animated: Vec<(Vec<u8>, String)> =
        (0..8).map(|i| (bouncing_emoji(512, colors[i % colors.len()], faces[i % faces.len()].0, 10), faces[i % faces.len()].1.to_string())).collect();
    let still: Vec<(Vec<u8>, String)> =
        (0..20).map(|i| (draw_emoji(512, colors[(i + 3) % colors.len()], faces[(i / 2) % faces.len()].0), faces[(i / 2) % faces.len()].1.to_string())).collect();
    let mut packs = vec![];
    for (title, stickers) in [("Bouncy", animated), ("Doodles", still)] {
        let n = stickers.len() as u32;
        let pack = poster.backend().upload_sticker_pack(StickerUpload { title: title.into(), author: "Grace".into(), stickers, cover: None }).await?;
        you.install_sticker_pack(&pack, true).await?;
        packs.push((pack, n));
    }
    let m = you.manifest(server).ok_or_else(|| anyhow::anyhow!("no demo server"))?;
    let group = m.channels.iter().find(|c| c.name == channel).map(|c| c.group.id).ok_or_else(|| anyhow::anyhow!("no #{channel}"))?;
    for i in 0..count {
        let (pack, n) = &packs[i % 2];
        let id = (i as u32 / 2) % n;
        let face = if i % 2 == 0 { id as usize } else { id as usize / 2 };
        poster.send_sticker(&group, Sticker { pack: pack.clone(), sticker_id: id, emoji: faces[face % faces.len()].1.into() }).await?;
    }
    Ok(group)
}
