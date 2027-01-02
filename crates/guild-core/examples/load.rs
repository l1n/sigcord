//! Load benchmark: a server with many channels and a high message rate.
//!   cargo run --release -p guild-core --example load -- [channels] [members] [messages]
//! `-- threads`: only a page of messages that started threads.
use guild_core::backend::{BackendEvent, GroupInfo};
use guild_core::control::{self, ControlEvent};
use guild_core::engine::Engine;
use guild_core::ids::*;
use guild_core::manifest::*;
use guild_core::planner;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Instant;

fn gid(i: usize) -> GroupId {
    let mut g = [0u8; 32];
    g[..8].copy_from_slice(&(i as u64).to_le_bytes());
    g[31] = 1;
    GroupId(g)
}

macro_rules! time {
    ($label:expr, $e:expr) => {{
        let t = Instant::now();
        let r = $e;
        println!("{:<44} {:>10.2} ms", $label, t.elapsed().as_secs_f64() * 1000.0);
        r
    }};
}

/// Home with 500 chats, half of them 1:1, `messages` in each and all on
/// disk: the servers list, which is made with every message, with nothing
/// unread and then with everything (the faces on Home's button,
/// engine/waiting.rs, need whose each newest one is).
fn home(messages: usize) {
    let dir = std::env::temp_dir().join(format!("sg-load-home-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let store = Arc::new(guild_core::store::Store::open(&dir.join("messages.redb")).unwrap());
    let mut e = Engine::new(Aci::new("00000001-0000-4000-8000-000000000000"));
    e.attach_store(store.clone(), guild_core::engine::Limits::default());
    let person = |i: usize| Aci::new(format!("{i:08x}-0000-4000-8000-00000000000a"));
    let chats: Vec<GroupId> = (0..500).map(|i| if i % 2 == 0 { dm_group(&person(i)).unwrap() } else { gid(i) }).collect();
    for (i, g) in chats.iter().enumerate() {
        let members = [Aci::new("00000001-0000-4000-8000-000000000000"), person(i)].into();
        let _ = e.handle(BackendEvent::GroupUpdated { info: GroupInfo { group: GroupRef { id: *g, master_key: None }, title: format!("Group {i}"), description: String::new(), members, admins: BTreeSet::new(), announcement_only: false, pending: BTreeSet::new(), requesting: BTreeSet::new(), invite_link: None, disappearing_timer: None, access: Default::default(), avatar: String::new(), ended: false } });
        for m in 0..messages {
            let _ = e.handle(BackendEvent::Message { group: *g, author: person(i), sent_at: 1_000_000 + (m * chats.len() + i) as u64, body: format!("message {m} with some text :) 👍"), quote: None, sticker: None, attachments: vec![], edit_of: None, meta: Default::default() });
        }
    }
    store.write(&e.take_outbox(), true).unwrap();
    e.trim();
    let took = |e: &Engine| {
        let t = Instant::now();
        (0..200).for_each(|_| drop(std::hint::black_box(e.servers_view())));
        t.elapsed().as_secs_f64() * 1000.0 / 200.0
    };
    let unread = took(&e);
    assert_eq!(e.servers_view()[0].waiting.faces.len(), guild_core::views::waiting::FACES);
    // One person in every group: no five others end the search early.
    for g in chats.iter().filter(|g| dm_peer(g).is_none()) {
        let _ = e.handle(BackendEvent::Message { group: *g, author: person(0), sent_at: 9_000_000, body: "hi all".into(), quote: None, sticker: None, attachments: vec![], edit_of: None, meta: Default::default() });
    }
    store.write(&e.take_outbox(), true).unwrap();
    e.trim();
    let same = took(&e);
    for g in &chats {
        e.mark_read(g);
    }
    println!("servers_view, 500 chats under Signal: {:.3} ms read, {unread:.3} ms unread, {same:.3} ms with one person newest in 250 of them\n", took(&e));
    drop((e, store));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A page of 50 in a channel of `messages`, half of them in threads, with
/// `started` of the 50 each the root of one (engine/thread_counts.rs). Core
/// holds no more than 5,000 of a chat.
fn page_of_threads(messages: usize, started: usize) {
    let (me, ada, g) = (Aci::new("00000001-0000-4000-8000-000000000000"), Aci::new("00000002-0000-4000-8000-000000000000"), gid(7));
    let mut e = Engine::new(me.clone());
    let mut m = Manifest::new("Threads", me, GroupRef { id: gid(8), master_key: None });
    let mut general: Channel = serde_json::from_value(serde_json::json!({ "id": "general", "group": { "id": g, "master_key": null }, "name": "general", "position": 0 })).unwrap();
    general.opt_in = false;
    m.channels.push_back(general);
    // The newest 50 of those outside threads are the page.
    let plain = messages / 2;
    let at = |i: usize| 1_000_000 + i as u64;
    for i in plain - started..plain {
        let id = format!("t{i}");
        m.threads.insert(id.clone(), serde_json::from_value(serde_json::json!({ "id": id, "channel": "general", "root_author": ada, "root_sent_at": at(i), "name": id, "created_by": ada, "created_at": at(i) })).unwrap());
    }
    let control = control::encode(&ControlEvent::Manifest { manifest: m.clone() });
    let me = m.owner.clone();
    for (id, description) in [(gid(8), "[signal-guilds control]"), (g, "")] {
        let _ = e.handle(BackendEvent::GroupUpdated { info: GroupInfo { group: GroupRef { id, master_key: None }, title: "general".into(), description: description.into(), members: [me.clone(), ada.clone()].into(), admins: [me.clone()].into(), announcement_only: false, pending: BTreeSet::new(), requesting: BTreeSet::new(), invite_link: None, disappearing_timer: None, access: Default::default(), avatar: String::new(), ended: false } });
    }
    for body in control {
        let _ = e.handle(BackendEvent::Message { group: gid(8), author: me.clone(), sent_at: 1, body, quote: None, sticker: None, attachments: vec![], edit_of: None, meta: Default::default() });
    }
    for i in 0..messages {
        let quote = (i >= plain).then(|| guild_core::backend::Quote { author: ada.clone(), sent_at: at(plain - started + i % started.max(1)), ..Default::default() });
        let _ = e.handle(BackendEvent::Message { group: g, author: ada.clone(), sent_at: at(i), body: format!("message {i}"), quote, sticker: None, attachments: vec![], edit_of: None, meta: Default::default() });
    }
    let n = 20;
    let t = Instant::now();
    let mut page = vec![];
    (0..n).for_each(|_| page = e.messages_view(&g, 50, None));
    let roots = page.iter().filter(|v| v.thread.is_some()).count();
    println!("messages_view (50, {roots} with a thread, {messages} in the channel) {:>10.2} ms", t.elapsed().as_secs_f64() * 1000.0 / f64::from(n));
}

fn main() {
    for (messages, started) in [(1_000, 40), (5_000, 1), (5_000, 10), (5_000, 40)] {
        page_of_threads(messages, started);
    }
    if std::env::args().any(|a| a == "threads") {
        return;
    }
    home(40);
    let args: Vec<usize> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    let channels = *args.first().unwrap_or(&100_000);
    let members = *args.get(1).unwrap_or(&1_000);
    let messages = *args.get(2).unwrap_or(&200_000);
    println!("{channels} channels, {members} members, {messages} messages\n");

    let owner = Aci::new("owner");
    let mut m = Manifest::new("Big", owner.clone(), GroupRef { id: gid(usize::MAX >> 8), master_key: Some(MasterKey([1; 32])) });
    for r in 0..20 {
        m.roles.push(Role { id: RoleId(format!("r{r}")), name: format!("Role {r}"), color: 0, emoji: None, position: r, permissions: Permissions::NONE, hoist: r % 2 == 0, mentionable: false });
    }
    for i in 0..members {
        let a = Aci::new(format!("{i:08x}-0000-4000-8000-000000000000"));
        // Like a real big server: each member follows a handful of the
        // opt-in channels.
        let follows = (0..20).map(|k| ChannelId(format!("c{:06}", 100 + (i * 37 + k * 997) % channels.saturating_sub(100).max(1)))).collect();
        m.members.insert(a, Member { roles: [RoleId(format!("r{}", i % 20))].into(), follows, ..Default::default() });
    }
    for i in 0..channels {
        let vis = if i % 10 == 0 { Visibility::Roles([RoleId(format!("r{}", i % 20))].into()) } else { Visibility::Everyone };
        m.channels.push_back(Channel { id: ChannelId(format!("c{i:06}")), group: GroupRef { id: gid(i), master_key: Some(MasterKey([2; 32])) }, name: format!("channel-{i}"), topic: String::new(), category: None, position: i as i32, kind: ChannelKind::Text, visibility: vis, opt_in: i >= 100, slowmode: 0, forum: false, media: false, age_restricted: false, tags: vec![], overrides: vec![] });
    }

    let json = time!("serialize manifest (json)", serde_json::to_vec(&m).unwrap());
    let bodies = time!("encode control snapshot", control::encode(&ControlEvent::Manifest { manifest: m.clone() }));
    println!("  json {:.1} MB, {} Signal messages of ≤1500 chars", json.len() as f64 / 1e6, bodies.len());
    let _ = time!("genesis id (full hash, once per server)", guild_core::delta::genesis_id(&m));
    let _ = time!("check_well_formed", m.check_well_formed());
    let mut next = time!("next_version (clone)", m.next_version(&owner));
    let first = next.members.keys().next().unwrap().clone();
    next.members.get_mut(&first).unwrap().roles.insert(RoleId("r19".into()));
    let _ = time!("validate_update (one role grant)", m.validate_update(&next, &owner));

    // Planner: stream every group (as a reconcile does: one group's state at
    // a time), with each group already matching the manifest.
    let everyone: BTreeSet<Aci> = m.members.keys().cloned().chain([owner.clone()]).collect();
    let t = Instant::now();
    let ix = planner::Index::new(&m);
    let mut ops = 0;
    let mut strangers = vec![];
    for target in ix.targets() {
        let info = GroupInfo { group: GroupRef { id: target.group, master_key: None }, title: target.title.clone(), description: target.description.clone(), members: (*target.want).clone(), admins: [owner.clone()].into(), announcement_only: target.announce, pending: BTreeSet::new(), requesting: BTreeSet::new(), invite_link: None, disappearing_timer: None, access: Default::default(), avatar: String::new(), ended: false };
        if let planner::Outcome::Change(_) = planner::plan_group(&ix, &target, Some(&info), &owner, &mut strangers) {
            ops += 1;
        }
    }
    println!("{:<44} {:>10.2} ms  ({ops} ops; includes building each group's state)", "planner: full pass, streamed", t.elapsed().as_secs_f64() * 1000.0);
    let affected = time!("planner: affected_groups (one role grant)", planner::affected_groups(&m, &next));
    println!("  {} of {} groups need a look", affected.map(|a| a.len()).unwrap_or(channels + 1), channels + 1);
    let delta = time!("delta: diff (one role grant)", guild_core::delta::diff(&m, &next));
    let bytes = control::encode(&ControlEvent::Delta { delta: delta.clone() });
    println!("  {} Signal message(s), {} chars", bytes.len(), bytes.iter().map(|b| b.len()).sum::<usize>());
    let _ = time!("delta: apply", guild_core::delta::apply(&m, &delta));
    let _ = everyone;

    // Engine: accept the server, then a delta.
    let mut e = Engine::new(Aci::new("00000001-0000-4000-8000-000000000000"));
    let control = m.control_group.id;
    let _ = e.handle(BackendEvent::GroupUpdated { info: GroupInfo { group: m.control_group.clone(), title: String::new(), description: "[signal-guilds control]".into(), members: everyone.clone(), admins: [owner.clone()].into(), announcement_only: false, pending: BTreeSet::new(), requesting: BTreeSet::new(), invite_link: None, disappearing_timer: None, access: Default::default(), avatar: String::new(), ended: false } });
    let feed = |e: &mut Engine, mf: &Manifest| {
        for body in control::encode(&ControlEvent::Manifest { manifest: mf.clone() }) {
            let _ = e.handle(BackendEvent::Message { group: control, author: owner.clone(), sent_at: 1, body, quote: None, sticker: None, attachments: vec![], edit_of: None, meta: Default::default() });
        }
    };
    // The first snapshot is too big for text, so it arrives as an attachment.
    let packed = control::deflate_event(&ControlEvent::Manifest { manifest: m.clone() });
    println!("  snapshot attachment {:.1} MB deflated", packed.len() as f64 / 1e6);
    time!("engine: first snapshot (inflate + accept)", {
        let ControlEvent::Manifest { manifest } = control::inflate_event(&packed, control::SNAPSHOT_MAX_JSON).unwrap() else { panic!() };
        let _ = e.snapshot_arrived(control, &owner, manifest);
    });
    let _ = feed;
    time!("engine: accept a delta (one role grant)", {
        for body in control::encode(&ControlEvent::Delta { delta: delta.clone() }) {
            let _ = e.handle(BackendEvent::Message { group: control, author: owner.clone(), sent_at: 2, body, quote: None, sticker: None, attachments: vec![], edit_of: None, meta: Default::default() });
        }
    });
    println!("  engine now at version {}", e.manifest(&m.server_id).map(|x| x.version).unwrap_or(0));
    let sid = m.server_id.0.clone();
    let tree = time!("channels_view", e.channels_view(&sid));
    println!("  {} categories", tree.categories.len());
    let _ = time!("servers_view", e.servers_view());
    let _ = time!("members_view", e.members_view(&sid));

    // Message ingest across 1000 busy channels.
    let busy = channels.min(1000);
    let t = Instant::now();
    for i in 0..messages {
        let _ = e.handle(BackendEvent::Message { group: gid(i % busy), author: Aci::new(format!("{:08x}-0000-4000-8000-000000000000", i % members)), sent_at: 1_000_000 + i as u64, body: format!("message {i} with some text :) 👍"), quote: None, sticker: None, attachments: vec![], edit_of: None, meta: Default::default() });
    }
    let dt = t.elapsed().as_secs_f64();
    println!("{:<44} {:>10.0} msg/s ({messages} in {:.2}s)", "engine: message ingest", messages as f64 / dt, dt);
    let t = Instant::now();
    let n_react = 100_000;
    for i in 0..n_react {
        let target = MessageRef { group: gid(0), author: Aci::new(format!("{:08x}-0000-4000-8000-000000000000", 0)), sent_at: 1_000_000 };
        let _ = e.handle(BackendEvent::Reaction { group: gid(0), author: Aci::new(format!("{:08x}-0000-4000-8000-000000000000", i % members)), target, emoji: ["👍", "🔥", "😂"][i % 3].into(), remove: false, at: 2_000_000 + i as u64 });
    }
    let dt = t.elapsed().as_secs_f64();
    println!("{:<44} {:>10.0} reactions/s", "engine: reaction ingest (one message)", n_react as f64 / dt);
    let _ = time!("messages_view (50, busiest channel)", e.messages_view(&gid(0), 50, None));
    let snap = time!("snapshot (for save, all in memory)", e.snapshot());
    let bytes = time!("serialize snapshot", serde_json::to_vec(&snap).unwrap());
    println!("  state file {:.1} MB, rewritten whenever anything changes", bytes.len() as f64 / 1e6);

    // The same traffic with the on-disk store: a window in memory, batched
    // writes (one transaction and fsync per save tick).
    println!();
    let dir = std::env::temp_dir().join(format!("sg-load-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Arc::new(guild_core::store::Store::open(&dir.join("messages.redb")).unwrap());
    let mut d = Engine::new(Aci::new("00000001-0000-4000-8000-000000000000"));
    d.restore(guild_core::engine::EngineSnapshot { servers: snap.servers, groups: snap.groups, contacts: snap.contacts, ..Default::default() });
    let limits = guild_core::engine::Limits::default();
    d.attach_store(store.clone(), limits);
    let stats = std::cell::Cell::new((0usize, 0usize, 0.0f64)); // flushes, rows, seconds
    let flush = |d: &mut Engine| {
        let t = Instant::now();
        let ops = d.take_outbox();
        let n = ops.len();
        store.write(&ops, true).unwrap();
        d.trim();
        let (f, r, s) = stats.get();
        stats.set((f + 1, r + n, s + t.elapsed().as_secs_f64()));
    };
    // Five channels open on screen; traffic everywhere.
    for g in 0..5 {
        d.prepare_view(&gid(g), 50, None);
    }
    let tick = 15_000; // 1.5 s of 10k msg/s
    let t = Instant::now();
    for i in 0..messages {
        let _ = d.handle(BackendEvent::Message { group: gid(i % busy), author: Aci::new(format!("{:08x}-0000-4000-8000-000000000000", i % members)), sent_at: 1_000_000 + i as u64, body: format!("message {i} with some text :) 👍"), quote: None, sticker: None, attachments: vec![], edit_of: None, meta: Default::default() });
        if (i + 1) % tick == 0 {
            flush(&mut d);
        }
    }
    flush(&mut d);
    let dt = t.elapsed().as_secs_f64();
    println!("{:<44} {:>10.0} msg/s ({messages} in {:.2}s, incl. writes)", "store: message ingest", messages as f64 / dt, dt);
    let (flushes, rows, flush_time) = stats.get();
    println!("  {flushes} transactions (fsyncs), {rows} rows, {:.0} ms writing", flush_time * 1000.0);
    let (f0, r0) = (flushes, rows);
    let t = Instant::now();
    for i in 0..n_react {
        let target = MessageRef { group: gid(0), author: Aci::new(format!("{:08x}-0000-4000-8000-000000000000", (messages - busy) % members)), sent_at: 1_000_000 + (messages - busy) as u64 };
        let _ = d.handle(BackendEvent::Reaction { group: gid(0), author: Aci::new(format!("{:08x}-0000-4000-8000-000000000000", i % members)), target, emoji: ["👍", "🔥", "😂"][i % 3].into(), remove: false, at: 2_000_000 + i as u64 });
        if (i + 1) % 1500 == 0 {
            flush(&mut d); // 1.5 s at 1000/s
        }
    }
    flush(&mut d);
    let dt = t.elapsed().as_secs_f64();
    println!("{:<44} {:>10.0} reactions/s", "store: reaction ingest (one message)", n_react as f64 / dt);
    let (flushes, rows, _) = stats.get();
    println!("  {} transactions, {} rows for {n_react} reactions", flushes - f0, rows - r0);
    let v = time!("store: open a cold channel (50)", { d.prepare_view(&gid(busy - 1), 50, None); d.messages_view(&gid(busy - 1), 50, None) });
    println!("  {} messages", v.len());
    let v = time!("store: scroll back 50", { let b = v.first().map(|m| m.sent_at); d.prepare_view(&gid(busy - 1), 50, b); d.messages_view(&gid(busy - 1), 50, b) });
    println!("  {} messages", v.len());
    let held: usize = (0..busy).filter_map(|g| Some(d.messages_view(&gid(g), usize::MAX, None).len())).sum();
    println!("  {held} messages held in memory (budget {})", limits.budget);
    let snap = time!("snapshot (for save, with store)", d.snapshot());
    let json = serde_json::to_vec(&snap).unwrap();
    let packed = time!("deflate state file", {
        use std::io::Write;
        let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(&json).unwrap();
        enc.finish().unwrap()
    });
    println!("  state file {:.1} MB ({:.1} MB JSON), rewritten only when servers/groups change", packed.len() as f64 / 1e6, json.len() as f64 / 1e6);
    let db = std::fs::metadata(dir.join("messages.redb")).map(|m| m.len()).unwrap_or(0);
    println!("  message store {:.1} MB on disk", db as f64 / 1e6);
    drop(d);
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}
