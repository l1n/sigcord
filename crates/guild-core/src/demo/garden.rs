//! Plot Twist, a made-up neighbourhood garden: the world in the stores'
//! pictures (`./dev listing`, docs/release/play-listing/README.md). Apart
//! from the demo people try, which the tests lean on. Only in builds that
//! make the pictures (the `pictures` feature): nobody's app carries it.
//!
//! The faces and photos are files the script draws (scripts/listing/), in
//! the folder [`start`] is given: `faces/<name>.png`, `photos/<name>.png`.

use super::{wait_until, Demo};
use crate::backend::*;
use crate::client::{ChannelEdit, Client, ClientOptions, EventSpec, RoleEdit};
use crate::friend_map::{Fix, Share, ShareMode, Timings};
use crate::ids::*;
use crate::manifest::*;
use crate::mock::{MockBackend, MockNetwork};
use crate::presence::PresenceState;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

const MIN: u64 = 60_000;

/// Who gardens here, and what they have on their minds.
const CAST: [(&str, &str, &str, PresenceState); 7] = [
    ("Marge", "👒", "talking to the beans", PresenceState::Online),
    ("Teo", "🌶️", "chili season", PresenceState::Online),
    ("Priya", "🌻", "tallest sunflower, 3 years running", PresenceState::Online),
    ("Oskar", "🪱", "do not disturb the compost", PresenceState::Dnd),
    ("Juno", "🎧", "weeding to a playlist", PresenceState::Online),
    ("Femi", "🍅", "has too many tomatoes", PresenceState::Online),
    ("Wen", "☕", "back after coffee", PresenceState::Idle),
];

/// One of them: their app, and their account to send from at a time we pick.
struct Friend {
    app: Client,
    acc: MockBackend,
}

struct World {
    net: MockNetwork,
    you: Client,
    you_acc: MockBackend,
    cast: Vec<(&'static str, Friend)>,
    /// On the Signal app, without sigcord.
    gus: MockBackend,
    amina: MockBackend,
    dir: std::path::PathBuf,
    now: u64,
}

impl World {
    fn who(&self, name: &str) -> &MockBackend {
        match name {
            "Robin" => &self.you_acc,
            "Gus" => &self.gus,
            "Amina" => &self.amina,
            _ => &self.friend(name).acc,
        }
    }

    fn friend(&self, name: &str) -> &Friend {
        &self.cast.iter().find(|(n, _)| *n == name).expect("one of the cast").1
    }

    /// `name` says `text` in `group`, `ago` minutes ago, with a drawn photo
    /// if there's one, and gets these reactions from the others in turn: one
    /// each, as Signal allows, so nine at most.
    async fn say(&self, group: &GroupId, name: &str, ago: u64, text: &str, photo: Option<&str>, to: Option<&(MessageRef, String)>, reactions: &[(&str, usize)]) -> anyhow::Result<(MessageRef, String)> {
        let quote = to.map(|(m, text)| Quote { author: m.author.clone(), sent_at: m.sent_at, text: text.clone(), ranges: vec![], group: None });
        let attachments = photo.map(|p| self.dir.join("photos").join(format!("{p}.png")).to_string_lossy().into_owned()).into_iter().collect();
        let sent_at = self.now - ago * MIN;
        let who = self.who(name);
        who.send(group, OutgoingMessage { body: text.into(), attachments, quote, sent_at: Some(sent_at), ..Default::default() }).await?;
        let said = MessageRef { group: *group, author: who.me(), sent_at };
        let others = ["Priya", "Teo", "Juno", "Marge", "Femi", "Gus", "Oskar", "Amina", "Wen", "Robin"].into_iter().filter(|n| *n != name);
        let mut left = others;
        for (emoji, count) in reactions {
            for name in left.by_ref().take(*count) {
                self.who(name).react(group, &said, emoji, false).await?;
            }
        }
        Ok((said, text.to_string()))
    }
}

/// The world, with the pictures of `art`.
pub async fn start(data_dir: Option<std::path::PathBuf>, art: &Path) -> anyhow::Result<Demo> {
    let net = MockNetwork::new();
    let face = |who: &MockBackend, name: &str| -> anyhow::Result<()> {
        net.set_profile(who, None, None, Some(std::fs::read(art.join("faces").join(format!("{name}.png")))?));
        Ok(())
    };
    let you_acc = net.account("Robin");
    face(&you_acc, "Robin")?;
    let quick = ClientOptions { admin_reconcile_delay: Duration::from_millis(300), ..Default::default() };
    let you = Client::start(Arc::new(you_acc.clone()), ClientOptions { data_dir, admin_reconcile_delay: Duration::ZERO, ..Default::default() }).await;
    let mut cast = vec![];
    for (name, ..) in CAST {
        let acc = net.account(name);
        face(&acc, name)?;
        cast.push((name, Friend { app: Client::start(Arc::new(acc.clone()), quick.clone()).await, acc }));
    }
    let (gus, amina) = (net.account("Gus"), net.account("Amina"));
    face(&gus, "Gus")?;
    face(&amina, "Amina")?;
    // Our phone, whose messages reach the app as ours do.
    let phone = net.link_device(&you_acc);
    let w = World { you_acc: phone, you: you.clone(), cast, gus, amina, dir: art.into(), now: now_ms(), net };

    let sid = you.create_server("Plot Twist", Some("🌱")).await?;
    let m = you.manifest(&sid).expect("the server just made");
    let garden = m.categories[0].id.clone();
    let general = m.channels[0].clone();
    you.rename_category(&sid, &garden, "The garden").await?;
    let role = |name: &'static str, color: u32, emoji: &'static str, can: Permissions| {
        let (you, sid) = (you.clone(), sid.clone());
        async move {
            let r = you.create_role(&sid, name, color, can, true).await?;
            you.edit_role(&sid, &r, RoleEdit { emoji: Some(Some(emoji.into())), ..Default::default() }).await?;
            anyhow::Ok(r)
        }
    };
    let seedling = role("Seedling", 0x9BC53D, "🌱", Permissions::NONE).await?;
    let compost = role("Compost Club", 0xC98A5E, "🪱", Permissions::NONE).await?;
    let water = role("Water Crew", 0x4FA3E0, "💧", Permissions::NONE).await?;
    let keys = Permissions(Permissions::MANAGE_CHANNELS.0 | Permissions::MANAGE_ROLES.0 | Permissions::KICK_MEMBERS.0 | Permissions::BAN_MEMBERS.0 | Permissions::MODERATE_MEMBERS.0 | Permissions::MANAGE_EVENTS.0);
    let head = role("Head Gardener", 0xFF7A5C, "🧑‍🌾", keys).await?;
    for (i, r) in [&seedling, &compost, &water, &head].into_iter().enumerate() {
        you.edit_role(&sid, r, RoleEdit { position: Some(i as i32 + 1), ..Default::default() }).await?;
    }

    let channel = |name: &'static str, cat: CategoryId, kind: ChannelKind, sees: Visibility| {
        let (you, sid) = (you.clone(), sid.clone());
        async move { you.create_channel(&sid, name, Some(cat), kind, sees).await }
    };
    let photos = channel("harvest-photos", garden.clone(), ChannelKind::Text, Visibility::Everyone).await?;
    let beans = channel("whats-eating-my-beans", garden.clone(), ChannelKind::Text, Visibility::Everyone).await?;
    let shed = you.create_category(&sid, "The shed").await?;
    let tea = channel("Tea Break", shed, ChannelKind::Voice, Visibility::Everyone).await?;
    let gate = you.create_category(&sid, "By the gate").await?;
    let news = channel("announcements", gate.clone(), ChannelKind::Announcement, Visibility::Everyone).await?;
    let swap = channel("seed-swap", gate.clone(), ChannelKind::Text, Visibility::Everyone).await?;
    let rota = channel("watering-rota", gate.clone(), ChannelKind::Text, Visibility::Roles([water.clone(), head.clone()].into())).await?;
    let committee = channel("key-holders", gate, ChannelKind::Text, Visibility::Roles([head.clone()].into())).await?;
    you.edit_channel(&sid, &general.id, ChannelEdit { topic: Some("Boots off at the door.".into()), ..Default::default() }).await?;

    for (_, f) in &w.cast {
        you.invite(&sid, &f.app.me(), true).await?;
    }
    for b in [&w.gus, &w.amina] {
        you.invite(&sid, &b.me(), false).await?;
    }
    for (name, r) in [("Marge", &head), ("Priya", &head), ("Teo", &water), ("Femi", &water), ("Juno", &water), ("Oskar", &compost), ("Wen", &compost)] {
        you.set_role(&sid, &w.friend(name).app.me(), r, true).await?;
    }
    for b in [&w.gus, &w.amina] {
        you.set_role(&sid, &b.me(), &seedling, true).await?;
    }
    let m = you.manifest(&sid).expect("the server");
    let gid = |id: &ChannelId| m.channel(id).expect("a channel just made").group.id;
    let everyone: Vec<Aci> = w.cast.iter().map(|(_, f)| f.app.me()).chain([w.gus.me(), w.amina.me()]).collect();
    let settled = wait_until(
        || {
            let there = |g: &GroupId, who: &[Aci]| w.net.group(g).is_some_and(|i| who.iter().all(|a| i.members.contains(a)));
            [general.group.id, gid(&photos), gid(&beans), gid(&swap), gid(&tea), gid(&news)].iter().all(|g| there(g, &everyone))
                && there(&gid(&rota), &["Marge", "Teo", "Femi"].map(|n| w.who(n).me()))
                && there(&gid(&committee), &["Marge", "Priya"].map(|n| w.who(n).me()))
                && w.cast.iter().all(|(_, f)| f.app.manifest(&sid).is_some_and(|theirs| theirs.version >= m.version))
        },
        Duration::from_secs(20),
    )
    .await;
    anyhow::ensure!(settled, "the garden did not settle");

    say_hello(&w, &general.group.id, &gid(&photos), &gid(&beans), &gid(&swap), &gid(&rota), &gid(&news), &gid(&committee)).await?;
    neighbours(&w).await?;
    letters(&w).await?;
    diary(&w, &sid, &tea).await?;
    for (name, emoji, on_their_mind, state) in CAST {
        let app = &w.friend(name).app;
        app.set_share_presence(true).await;
        app.set_presence(state).await;
        app.set_custom_status(Some(on_their_mind.into()), Some(emoji.into()), None).await;
    }
    map(&w).await;
    let g = general.group.id;
    wait_until(|| you.messages(&g, 50, None).iter().filter(|m| !m.reactions.is_empty()).count() >= 3, Duration::from_secs(5)).await;

    let bots = w.cast.iter().map(|(_, f)| f.app.clone()).collect();
    Ok(Demo { network: w.net, you, server: sid, bots, vanilla: w.gus, last_places: Default::default() })
}

#[allow(clippy::too_many_arguments)]
async fn say_hello(w: &World, general: &GroupId, photos: &GroupId, beans: &GroupId, swap: &GroupId, rota: &GroupId, news: &GroupId, committee: &GroupId) -> anyhow::Result<()> {
    let say = |g, who, ago, text, photo, to, r| w.say(g, who, ago, text, photo, to, r);
    // Ours first: an announcement channel takes only its admins' posts.
    say(news, "Robin", 190, "The gate code changes on Sunday. Ask a Head Gardener, not the scarecrow.", None, None, &[("👍", 6)]).await?;
    say(general, "Teo", 96, "the scarecrow is making friends", Some("scarecrow"), None, &[("😂", 6), ("🐦", 3)]).await?;
    say(general, "Priya", 71, "gate's open, kettle's on", None, None, &[("☕", 4)]).await?;
    say(general, "Femi", 52, "free tomatoes. please. I beg you.", None, None, &[("🍅", 5), ("🙏", 2)]).await?;
    let kevin = say(general, "Marge", 14, "This is Kevin. I was away for four days.", Some("kevin"), None, &[("😂", 4), ("🥒", 3), ("❤️", 2)]).await?;
    say(general, "Teo", 11, "Kevin is bigger than my dog", None, Some(&kevin), &[("💀", 3)]).await?;
    say(general, "Juno", 8, "zucchini bread for the whole street", None, None, &[]).await?;

    say(photos, "Femi", 44, "this morning's crate", Some("harvest"), None, &[("🥕", 4), ("😍", 3)]).await?;
    for (ago, text) in [(39, "look at those carrots"), (31, "two legs, one of them. he's a runner")] {
        say(photos, "Oskar", ago, text, None, None, &[]).await?;
    }
    // The chat in "Make it yours": short lines, so its wallpaper shows.
    say(beans, "Wen", 74, "something is eating my beans", None, None, &[]).await?;
    say(beans, "Priya", 72, "have you asked them to stop", None, None, &[("😂", 3)]).await?;
    say(beans, "Wen", 70, "twice", None, None, &[]).await?;
    say(beans, "Teo", 66, "what does it look like", None, None, &[]).await?;
    say(beans, "Wen", 63, "tiny holes in every leaf", None, None, &[]).await?;
    say(beans, "Oskar", 58, "slugs. bring a torch and a bucket", None, None, &[("🐌", 3)]).await?;
    say(beans, "Wen", 55, "a bucket for what", None, None, &[]).await?;
    say(beans, "Oskar", 54, "you'll know", None, None, &[]).await?;
    say(beans, "Femi", 49, "he gives them names", None, None, &[("😂", 4), ("💀", 2)]).await?;
    say(swap, "Priya", 80, "sunflower seeds, take a handful", None, None, &[("🌻", 5)]).await?;
    say(rota, "Teo", 36, "I've got Tuesday and Thursday", None, None, &[("💧", 2)]).await?;
    say(committee, "Marge", 120, "Who has the spare shed key? (It's me. Never mind.)", None, None, &[]).await?;
    Ok(())
}

/// The other places Robin belongs to, down the side.
async fn neighbours(w: &World) -> anyhow::Result<()> {
    for (who, name, icon, text) in [
        ("Teo", "Slow Climbers", "🧗", "Thursday wall, 7 o'clock? snacks are part of the sport"),
        ("Wen", "Board Game Night", "🎲", "we are never playing that one again"),
    ] {
        let f = w.friend(who);
        let sid = f.app.create_server(name, Some(icon)).await?;
        f.app.invite(&sid, &w.you.me(), true).await?;
        let first = f.app.manifest(&sid).expect("the server just made").channels[0].group.id;
        let me = w.you.me();
        wait_until(|| w.net.group(&first).is_some_and(|g| g.members.contains(&me)) && w.you.servers().iter().any(|s| s.id == sid.0), Duration::from_secs(5)).await;
        w.say(&first, who, 25, text, None, None, &[]).await?;
    }
    Ok(())
}

/// Direct messages, and a plain group.
async fn letters(w: &World) -> anyhow::Result<()> {
    let me = w.you.me();
    let (Some(ours), sister) = (dm_group(&me), w.who("Amina")) else { return Ok(()) };
    for (who, ago, text) in [
        ("Wen", 210, "did you take my gloves or did the fox"),
        ("Priya", 95, "happy birthday for tomorrow!! 🎂"),
        ("Gus", 33, "the cat has eaten your seedlings. he says sorry"),
    ] {
        let theirs = dm_group(&w.who(who).me()).expect("an account has a chat");
        w.you.answer_request(&theirs, RequestAnswer::Accept).await?;
        w.who(who).send(&ours, OutgoingMessage { body: text.into(), sent_at: Some(w.now - ago * MIN), ..Default::default() }).await?;
    }
    // With Marge, both ways.
    let theirs = dm_group(&w.who("Marge").me()).expect("an account has a chat");
    w.you.answer_request(&theirs, RequestAnswer::Accept).await?;
    for (mine, ago, text) in [
        (false, 29, "Can you keep a secret?"),
        (true, 28, "always"),
        (false, 27, "It's Femi's birthday on Friday. I'm knitting him a tomato."),
        (true, 26, "a tomato 😭"),
        (false, 25, "Life size. Not a word to anyone."),
        (true, 24, "my lips are sealed 🤐"),
    ] {
        let (from, to) = if mine { (&w.you_acc, &theirs) } else { (w.who("Marge"), &ours) };
        from.send(to, OutgoingMessage { body: text.into(), sent_at: Some(w.now - ago * MIN), ..Default::default() }).await?;
    }
    let family = sister.create_group("Sunday Lunch", "", &[me]).await?;
    sister.send(&family.id, OutgoingMessage { body: "who's bringing pudding".into(), sent_at: Some(w.now - 48 * MIN), ..Default::default() }).await?;
    Ok(())
}

/// What's on, from tomorrow.
async fn diary(w: &World, sid: &ServerId, tea: &ChannelId) -> anyhow::Result<()> {
    let hour = 60 * MIN;
    let zone = crate::local_clock::Zone::default();
    let day = |days: i64, h: u32| crate::local_clock::moment(&zone, zone.at(w.now).day() + days, h * 60);
    // Today and tomorrow, so that no date in a picture grows old.
    let tonight = if day(0, 21) > w.now { day(0, 21) } else { day(1, 21) };
    let spec = |name: &str, description: &str, start, hours, channel: Option<&ChannelId>, place: Option<&str>| EventSpec {
        name: name.into(),
        description: description.into(),
        start,
        end: Some(start + hours * hour),
        channel: channel.cloned(),
        location: place.map(Into::into),
    };
    let on = [
        (spec("Slug Patrol", "Torches, buckets, no mercy. Tea after.", tonight, 1, Some(tea), None), &["Oskar", "Teo", "Femi"][..]),
        (spec("Kevin's Farewell Bake", "Zucchini bread, zucchini soup, zucchini cake. Bring a fork.", day(1, 11), 3, None, Some("By the long table")), &["Marge", "Teo", "Priya", "Juno", "Femi", "Oskar", "Wen"][..]),
        (spec("Seed Swap", "Take a packet, leave a packet. Beginners very welcome.", day(1, 15), 2, None, Some("The greenhouse")), &["Priya", "Wen", "Marge", "Juno"][..]),
    ];
    for (event, going) in on {
        let id = w.you.create_event(sid, event).await?;
        for name in going {
            let app = &w.friend(name).app;
            wait_until(|| app.events(&sid.0).iter().any(|e| e.id == id), Duration::from_secs(5)).await;
            app.set_interested(sid, &id, true).await?;
        }
        let you = &w.you;
        wait_until(|| you.events(&sid.0).iter().any(|e| e.id == id && e.interested as usize >= going.len()), Duration::from_secs(5)).await;
    }
    Ok(())
}

/// Where everybody is, in the town scripts/listing/town.py lays there (no
/// such place exists).
async fn map(w: &World) {
    let fix = |at: (f64, f64), speed: Option<f32>, battery: u8| Fix { lat: at.0, lon: at.1, acc: 6.0, at: w.now, speed, heading: None, battery: Some(battery), charging: false };
    w.you.map_set_timings(Timings { bump_ms: 2_000, ..Timings::default() });
    for c in w.cast.iter().map(|(_, f)| &f.app).chain([&w.you]) {
        c.map_enable(true).await;
    }
    w.you.map_fix(fix((37.80195, -122.44770), None, 76)).await;
    for (name, at, speed, battery) in [
        ("Marge", (37.80420, -122.44900), None, 88),
        ("Teo", (37.80060, -122.44420), Some(4.2), 41),
        ("Priya", (37.80330, -122.44420), None, 67),
        ("Juno", (37.80035, -122.45060), Some(1.3), 23),
        ("Femi", (37.80480, -122.44560), None, 92),
    ] {
        let f = w.friend(name);
        let share = Share { mode: Some(ShareMode::Precise), ..Default::default() };
        let _ = w.you.map_share(&f.app.me(), share.clone()).await;
        f.app.map_fix(fix(at, speed, battery)).await;
        let _ = f.app.map_share(&w.you.me(), share).await;
    }
    // Sent isn't there yet.
    let you = &w.you;
    wait_until(|| you.map_view().friends.iter().filter(|f| f.lat.is_some()).count() == 5, Duration::from_secs(5)).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_garden_has_what_the_pictures_show() {
        let art = std::env::temp_dir().join(format!("signal-guilds-garden-{}", uuid::Uuid::new_v4().simple()));
        for (dir, names) in [("faces", &["Robin", "Marge", "Teo", "Priya", "Oskar", "Juno", "Femi", "Wen", "Gus", "Amina"][..]), ("photos", &["kevin", "scarecrow", "harvest"][..])] {
            std::fs::create_dir_all(art.join(dir)).unwrap();
            for n in names {
                std::fs::write(art.join(dir).join(format!("{n}.png")), crate::demo::faces::portrait(n)).unwrap();
            }
        }
        let demo = start(None, &art).await.unwrap();
        let _ = std::fs::remove_dir_all(&art);
        let you = &demo.you;
        let beside: Vec<_> = you.servers().into_iter().filter(|s| s.id != "home").map(|s| s.name).collect();
        assert_eq!(beside.len(), 3, "down the side: {beside:?}");
        let m = you.manifest(&demo.server).unwrap();
        let general = m.channels.iter().find(|c| c.name == "general").unwrap().group.id;
        let said = you.messages(&general, 50, None);
        let kevin = said.iter().find(|m| m.body.starts_with("This is Kevin")).expect("Kevin");
        assert_eq!(kevin.attachments.len(), 1);
        assert_eq!(kevin.reactions.iter().map(|r| r.count as usize).sum::<usize>(), 9);
        assert!(said.iter().any(|m| m.quote.is_some()), "somebody answers");
        assert!(said.windows(2).all(|w| w[0].sent_at < w[1].sent_at), "in the order they were said");
        let events = you.events(&demo.server.0);
        assert_eq!(events.len(), 3);
        assert!(events.iter().all(|e| e.interested >= 2));
        assert_eq!(you.map_view().friends.iter().filter(|f| f.lat.is_some()).count(), 5);
    }
}
