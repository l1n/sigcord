//! What leaves the device is the same whatever language the app is in
//! (docs/design/languages-lists.md, Words that leave the device): an older
//! app, another device or a server goes by those words. So: both apps in the
//! made-up language, one of each kind of thing sent, and not one made-up
//! letter in what the network carried, in the groups, or in what's kept to
//! compare by. One that is there is a `tr!` in the wrong place, or a text
//! that should be made in `lang::english`.
//!
//! The language is this thread's, and the runtime has only this thread, so
//! no other test hears of it.

use guild_core::activity::ActivityDef;
use guild_core::backend::{Backend, BackendEvent, OutgoingMessage, StickerUpload};
use guild_core::client::{ChannelEdit, Client, ClientOptions, EventSpec, NewEmoji};
use guild_core::control::{self, ReactionEmoji, Reassembler};
use guild_core::friend_map::gates::{Instead, Spot};
use guild_core::friend_map::places::{PlaceKind, PICKED};
use guild_core::friend_map::trip::TripDest;
use guild_core::friend_map::{Fix, Share, ShareMode};
use guild_core::ids::*;
use guild_core::manifest::*;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::my_profile::ProfileEdit;
use guild_core::new_group::{new_key, NewGroupAsk};
use guild_core::options::{CommandOption, OptionKind};
use guild_core::presence::PresenceState;
use guild_core::report::{Action, Reason};
use guild_core::stories::{StoryRef, TextStory, MY_STORY};
use guild_core::views::sticker_pack::PackAction;
use guild_core::{lang, scheduled, share_contact, stories};
use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::support::*;

const HOUR: u64 = 3_600_000;

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64
}

/// The made-up language's letters: every phrase of ours with a letter in it
/// has some, and nothing this test types does.
fn letters() -> Vec<char> {
    let made = lang::with(lang::MADE_UP, || guild_core::tr!("THE QUICK BROWN FOX JUMPS OVER THE LAZY DOG: the quick brown fox jumps over the lazy dog"));
    let all: Vec<char> = made.chars().filter(|c| c.is_alphabetic()).collect();
    assert!(all.len() > 50 && all.iter().all(|c| !c.is_ascii()), "{made}");
    all
}

/// The pieces of `bytes` with made-up words in them, as text: three of its
/// letters in a row, or two inside its brackets ("[ĶƁ~]"). Fewer aren't
/// words: a letter is two bytes, and keys and packed pictures have some by
/// chance, two together about once in a thousand runs.
fn made_up(bytes: &[u8], letters: &[char]) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    let mut out = vec![];
    for part in text.split(|c: char| c == '"' || c.is_control() || c == char::REPLACEMENT_CHARACTER) {
        let has = |s: &str| s.chars().filter(|c| letters.contains(c)).count();
        let word = part.split(|c| !letters.contains(&c)).any(|run| run.chars().count() > 2);
        let whole = part.split_once('[').and_then(|(_, s)| s.rsplit_once(']')).is_some_and(|(s, _)| has(s) > 1);
        if word || whole {
            out.push(part.chars().take(200).collect());
        }
    }
    out
}

/// A device of somebody's with no app on it, that keeps what it's sent.
struct Ear {
    whose: &'static str,
    at: MockBackend,
    heard: Vec<BackendEvent>,
}

impl Ear {
    fn listen(&mut self) {
        self.heard.extend(self.at.drain());
    }

    /// Everything it heard, opened as far as it goes: JSON, with what our
    /// own messages and payloads carry beside it.
    async fn all(&mut self) -> Vec<(String, Vec<u8>)> {
        self.listen();
        let (mut out, mut parts) = (vec![], Reassembler::default());
        for e in &self.heard {
            let json = serde_json::to_vec(e).unwrap();
            let kind = serde_json::from_slice::<serde_json::Value>(&json).unwrap()["type"].as_str().unwrap().to_string();
            match e {
                BackendEvent::Message { author, body, attachments, .. } => {
                    if control::is_control_body(body) {
                        if let Ok(Some(ev)) = parts.push(author, body, 0) {
                            let ev = serde_json::to_vec(&ev).unwrap();
                            let what = serde_json::from_slice::<serde_json::Value>(&ev).unwrap()["type"].as_str().unwrap().to_string();
                            out.push((format!("control/{what}"), ev));
                        }
                    }
                    for a in attachments {
                        let Ok(bytes) = self.at.attachment(&a.id).await else { continue };
                        let bytes = match control::inflate_event(&bytes, control::SNAPSHOT_MAX_JSON) {
                            Ok(ev) => serde_json::to_vec(&ev).unwrap(),
                            Err(_) => bytes,
                        };
                        out.push(("attachment".into(), bytes));
                    }
                    let meta = serde_json::from_slice::<serde_json::Value>(&json).unwrap()["meta"].clone();
                    for (k, _) in meta.as_object().into_iter().flatten().filter(|(_, v)| !v.is_null()) {
                        out.push((format!("message/{k}"), vec![]));
                    }
                }
                BackendEvent::AppPayload { bytes, .. } => out.push((format!("payload/{}", String::from_utf8_lossy(&bytes[..6])), bytes.clone())),
                _ => {}
            }
            out.push((kind, json));
        }
        out
    }
}

/// A folder of its own, gone after the test.
struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        let d = std::env::temp_dir().join(format!("sg-words-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> String {
        let p = self.0.join(name);
        std::fs::write(&p, bytes).unwrap();
        p.to_string_lossy().into_owned()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        match e.file_type().unwrap().is_dir() {
            true => files(&e.path(), out),
            false => out.push(e.path()),
        }
    }
}

fn png() -> Vec<u8> {
    guild_core::png::encode_rgba(8, 8, &[200; 8 * 8 * 4])
}

fn emoji(v: &str) -> ReactionEmoji {
    ReactionEmoji::Unicode(v.into())
}

fn typed(body: &str) -> OutgoingMessage {
    OutgoingMessage { body: body.into(), ..Default::default() }
}

#[test]
fn what_leaves_is_in_english_whatever_the_language() {
    let letters = letters();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    lang::with(lang::MADE_UP, || {
        assert!(!made_up(guild_core::app_words::MARK_READ.text().as_bytes(), &letters).is_empty(), "the apps are in it");
        for short in [guild_core::tr!("No"), guild_core::tr!("KB")] {
            assert!(!made_up(format!("a {short} b").as_bytes(), &letters).is_empty(), "{short}");
        }
        rt.block_on(one_of_each(&letters));
    });
}

async fn one_of_each(letters: &[char]) {
    let (net, dir) = (MockNetwork::new(), Dir::new());
    let (you_b, ada_b, bo_b) = (net.account("You"), net.account("Ada"), net.account("Bo"));
    for (b, n) in [(&you_b, "+15550100100"), (&ada_b, "+15550100101"), (&bo_b, "+15550100102")] {
        net.set_number(b, n);
    }
    let data = |who: &str| {
        let d = dir.0.join(who);
        ClientOptions { data_dir: Some(d), admin_reconcile_delay: Duration::from_millis(30), save_interval: Duration::from_millis(30), ..Default::default() }
    };
    let friends = you_b.create_group("Friends", "", &[ada_b.me(), bo_b.me()]).await.unwrap().id;
    let mut ears = [("your other device", &you_b), ("Ada's other device", &ada_b)].map(|(whose, of)| Ear { whose, at: net.link_device(of), heard: vec![] });
    // On official Signal: everything Bo sees is what anybody there does.
    let mut bo = Ear { whose: "Bo", at: bo_b.clone(), heard: vec![] };
    let you = Client::start(Arc::new(you_b.clone()), data("you")).await;
    let ada = Client::start(Arc::new(ada_b.clone()), data("ada")).await;
    let (us, her, bob) = (you.me(), ada.me(), bo_b.me());
    until("Friends", || you.group_info(&friends).is_some() && ada.group_info(&friends).is_some()).await;

    // ------------------------------------------------------- a server
    let sid = you.create_server("Night Owls", Some("🦉")).await.unwrap();
    you.edit_server(&sid, None, Some("For those awake".into()), None).await.unwrap();
    you.invite(&sid, &her, true).await.unwrap();
    you.invite_told(&sid, &bob, false).await.unwrap();
    until("Ada has it", || ada.manifest(&sid).is_some()).await;
    let m = you.manifest(&sid).unwrap();
    let (general, gen_ch) = (m.channels[0].group.id, m.channels[0].id.clone());
    until("both are in #general", || net.group(&general).is_some_and(|g| g.members.contains(&her) && g.members.contains(&bob))).await;
    until("Ada is, by her own app", || ada.group_info(&general).is_some()).await;

    // What's in it, and its settings, one after another.
    let extra = you.create_category(&sid, "Side rooms").await.unwrap();
    you.rename_category(&sid, &extra, "Back rooms").await.unwrap();
    let log = you.create_channel(&sid, "log", Some(extra.clone()), ChannelKind::Text, Visibility::Everyone).await.unwrap();
    let forum = you.create_channel(&sid, "sightings", Some(extra.clone()), ChannelKind::Text, Visibility::Everyone).await.unwrap();
    you.edit_channel(&sid, &forum, ChannelEdit { forum: Some(true), tags: Some(vec!["barn".into()]), topic: Some("Where, and when".into()), slowmode: Some(5), ..Default::default() }).await.unwrap();
    let news = you.create_channel(&sid, "news", None, ChannelKind::Announcement, Visibility::Everyone).await.unwrap();
    you.create_channel(&sid, "stage", None, ChannelKind::Stage, Visibility::Everyone).await.unwrap();
    let warden = you.create_role(&sid, "Warden", 0x2ECC71, Permissions(Permissions::KICK_MEMBERS.0 | Permissions::MODERATE_MEMBERS.0 | Permissions::MANAGE_WEBHOOKS.0), true).await.unwrap();
    you.set_role(&sid, &her, &warden, true).await.unwrap();
    you.set_channel_override(&sid, &news, OverrideTarget::Role(warden.clone()), Permissions::SEND_MESSAGES, Permissions::NONE).await.unwrap();
    you.set_rules(&sid, vec!["Be kind".into()]).await.unwrap();
    you.set_nickname(&sid, Some("Night watch".into())).await.unwrap();
    you.set_member_nickname(&sid, &her, Some("Countess".into())).await.unwrap();
    you.set_invites(&sid, InviteMode::Approval).await.unwrap();
    until("there's a link", || you.channels(sid.as_str()).invite_link.is_some()).await;
    you.create_invite_code(&sid, Some(now_ms() + HOUR), Some(3)).await.unwrap();
    you.set_listing(&sid, Some(("Up all night", &["owls".into()]))).await.unwrap();
    you.set_directory(&sid, &gen_ch, true).await.unwrap();
    you.post_listing(&sid, &general).await.unwrap();
    let at = now_ms();
    let event = you
        .create_event(&sid, EventSpec { name: "Owl walk".into(), description: "Bring a torch".into(), start: at + HOUR, end: Some(at + 2 * HOUR), location: Some("The park".into()), ..Default::default() })
        .await
        .unwrap();
    until("Ada sees the event", || !ada.events(sid.as_str()).is_empty()).await;
    ada.set_interested(&sid, &event, true).await.unwrap();
    you.cancel_event(&sid, &event, false).await.unwrap();
    let pack = you.upload_emoji(&sid, vec![NewEmoji { name: "owl".into(), image: png(), fallback: "🦉".into() }]).await.unwrap();
    // A sticker pack nobody gave a name, for everyone here: it gets ours.
    let nameless = ada_b.upload_sticker_pack(StickerUpload { title: String::new(), author: String::new(), stickers: vec![(png(), "🌙".into())], cover: None }).await.unwrap();
    you.act_on_sticker_pack(&nameless, PackAction::AddToServer, Some(&sid)).await.unwrap();
    assert!(you.manifest(&sid).unwrap().sticker_packs.iter().any(|p| p.pack == nameless && p.title == "Sticker pack"));
    you.timeout_member(&sid, &bob, Some(now_ms() + HOUR)).await.unwrap();
    you.timeout_member(&sid, &bob, None).await.unwrap();

    // AutoMod's notice, in the channel for them.
    you.set_automod(&sid, vec!["pigeon".into()], Default::default()).await.unwrap();
    you.set_automod_actions(&sid, Some(1), Some(log.clone()), Some(600), Some(us.clone())).await.unwrap();
    until("Ada has the rules, the emoji and #log", || {
        ada.manifest(&sid).is_some_and(|m| m.automod.alert_channel.as_ref() == Some(&log) && !m.emoji.is_empty() && m.channel(&log).is_some_and(|c| ada.group_info(&c.group.id).is_some()))
    })
    .await;
    ada.agree_to_rules(&sid).await.unwrap();
    assert!(ada.send_text(&general, "a pigeon!", None).await.is_err(), "caught before it's sent");
    // Bo's app knows no such rules: this one is flagged once it's there, for
    // a reason in our words.
    let (body, ranges) = guild_core::rich::compose(&format!("<@{}> <@{}> over here", us.0, her.0));
    bo_b.send(&general, OutgoingMessage { body, ranges, ..Default::default() }).await.unwrap();
    let log_g = you.manifest(&sid).unwrap().channel(&log).unwrap().group.id;
    until("the moderators are told", || you.messages(&log_g, 10, None).iter().any(|m| m.body.contains("AutoMod"))).await;

    // ------------------------------------------------------- in a chat
    let said = |author: &Aci, sent_at: u64| MessageRef { group: general, author: author.clone(), sent_at };
    let first = you.send_text(&general, "is anyone **up**?", None).await.unwrap();
    let first = said(&us, first);
    until("Ada has it", || ada.messages(&general, 50, None).iter().any(|m| m.sent_at == first.sent_at)).await;
    let reply = ada.send_text(&general, &format!("me <@{}> :owl:", us.0), Some(&first)).await.unwrap();
    ada.edit_message(&general, reply, "me, and the owls").await.unwrap();
    let reply = said(&her, reply);
    until("the reply", || you.messages(&general, 50, None).iter().any(|m| m.sent_at == reply.sent_at)).await;
    you.react(&reply, emoji("🦉"), true).await.unwrap();
    you.react(&reply, ReactionEmoji::Custom("owl".into()), true).await.unwrap();
    you.super_react(&reply, emoji("🌙"), true).await.unwrap();
    you.pin(&reply, true).await.unwrap();
    let poll = you.send_poll(&general, "Tea?", &["Yes".into(), "No".into()], false).await.unwrap();
    until("Ada has the poll", || ada.messages(&general, 50, None).iter().any(|m| m.sent_at == poll)).await;
    ada.vote(&said(&us, poll), &[0]).await.unwrap();
    you.end_poll(&general, poll).await.unwrap();
    let photo = dir.file("roof.png", &png());
    you.send_attachment(&general, &photo, "from the roof").await.unwrap();
    you.send_attachment(&general, &dir.file("notes.txt", b"two barn owls"), "").await.unwrap();
    you.send_view_once(&friends, &photo).await.unwrap();
    you.send_gif_file(&friends, &photo).await.unwrap();
    you.run_command(&general, "/shrug so it goes", None, false).await.unwrap();
    you.forward(&reply, &[friends], "see this", "").await.unwrap();
    let gone = you.send_text(&general, "never mind", None).await.unwrap();
    you.delete_message(&general, gone).await.unwrap();
    until("Ada has that too, or its place", || ada.messages(&general, 50, None).iter().any(|m| m.sent_at == gone && m.deleted)).await;
    let bos = you.messages(&general, 50, None).iter().find(|m| m.author == bob.0).unwrap().sent_at;
    you.delete_for_everyone(&said(&bob, bos)).await.unwrap();
    let thread = you.create_thread(&first, "Who's up").await.unwrap();
    you.send_in_thread(&sid, &thread, "still me", None).await.unwrap();
    let forum_g = you.manifest(&sid).unwrap().channel(&forum).unwrap().group.id;
    you.create_post(&forum_g, "Barn owl", "over the mill", &["barn".into()]).await.unwrap();
    you.edit_thread(&sid, &thread, Some("Who is up".into()), Some(true)).await.unwrap();

    // To go later: at its time, and now.
    let later = scheduled::Draft { text: "good morning".into(), ..Default::default() };
    let (a, b) = (you.schedule(&general, later.clone(), now_ms() + HOUR).await.unwrap(), you.schedule(&friends, later.clone(), now_ms() + HOUR).await.unwrap());
    you.debug_scheduled_due(a, now_ms()).unwrap();
    you.send_scheduled_now(b).unwrap();
    until("both went", || [general, friends].iter().all(|g| ada.messages(g, 50, None).iter().any(|m| m.body == "good morning"))).await;
    // One that waits on, for what's kept of it.
    you.schedule(&general, later, now_ms() + HOUR).await.unwrap();

    // ------------------------------------------------- bots and the web
    let moon = SlashCommand { name: "moon".into(), description: "Tonight's moon".into(), usage: "<city>".into(), bot: her.clone(), ..Default::default() };
    let days = CommandOption { name: "days".into(), kind: OptionKind::Integer, required: true, ..Default::default() };
    let tide = SlashCommand { name: "tide".into(), description: "The next tides".into(), options: vec![days], bot: her.clone(), ..Default::default() };
    ada.register_command_list(&sid, &her, vec![moon, tide]).await.unwrap();
    until("the command is there", || !you.commands(&sid, "moon").is_empty()).await;
    you.run_command(&general, "/moon Oslo", None, false).await.unwrap();
    // Used wrongly, and a bot says so: in its answer, whoever reads it.
    let mut used = ada.interactions();
    bo_b.send(&general, typed("/tide many")).await.unwrap();
    let wrong_use = loop {
        let i = tokio::time::timeout(Duration::from_secs(20), used.recv()).await.unwrap().unwrap();
        if i.command == "tide" {
            break i;
        }
    };
    assert!(!wrong_use.invalid.is_empty(), "{wrong_use:?}");
    ada.reply_privately(&wrong_use, &format!("⚠️ {}", wrong_use.invalid)).await.unwrap();
    ada.post_app_listing(&general, "Tonight's sky", &["moon".into()]).await.unwrap();
    ada.set_activities(vec![ActivityDef { name: "Chess".into(), url: "https://chess.example.org/".into() }]).unwrap();
    ada.host_webhooks("https://hooks.example.org/").await.unwrap();
    until("Ada hosts webhooks", || !you.webhook_hosts(&sid).is_empty()).await;
    let (id, token) = you.create_webhook(&sid, &gen_ch, "Builds", &her).await.unwrap();
    until("Ada has it", || ada.webhooks(&sid).iter().any(|x| x.id == id)).await;
    for name in [None, Some("CI")] {
        let post = serde_json::json!({ "content": "Build passed", "username": name });
        ada.webhook_post(&id, &token, &guild_core::webhook::WebhookPayload::parse(post.to_string().as_bytes()).unwrap()).await.unwrap();
    }

    // ------------------------------------------------- outside a server
    let group = you.create_plain_group(&NewGroupAsk { key: new_key(), title: "Owl walk".into(), photo: None, members: vec![her.0.clone(), bob.0.clone()], message: None, existing: None }).await.unwrap();
    let walk = GroupId::from_base64(&group.group).unwrap();
    you.edit_group_details(&walk, None, Some("Bring a torch")).await.unwrap();
    you.set_dm_timer(&dm_group(&her).unwrap(), Some(3600)).await.unwrap();
    let card = share_contact::Draft { name: "Bo".into(), number: "+15550100102".into(), email: "bo@example.org".into(), ..you.contact_draft(&bob).await };
    you.share_contact(&friends, &card, None).await.unwrap();
    let story = you.post_story(stories::Draft::Text(TextStory { text: "stars tonight".into(), ..Default::default() }), &[MY_STORY.into(), friends.to_base64()]).await.unwrap();
    let mine = StoryRef { author: us.clone(), sent_at: story[0] };
    until("Ada has the story", || ada.stories().rows.iter().flat_map(|r| &r.stories).any(|s| s.sent_at == mine.sent_at)).await;
    ada.view_story(&mine);
    ada.react_to_story(&mine, "🌙").await.unwrap();
    ada.reply_to_story(&mine, "so many").await.unwrap();
    you.set_presence(PresenceState::Idle).await;
    you.set_custom_status(Some("on owl watch".into()), Some("🦉".into()), None).await;
    you.set_my_profile(ProfileEdit { given_name: "You".into(), about: "up late".into(), ..Default::default() }).await.unwrap();

    // Where we are, who's on the way, a buzz; and places, by the words both
    // apps send for home and work.
    you.map_enable(true).await;
    ada.map_enable(true).await;
    let share = Share { mode: Some(ShareMode::Precise), place_names: true, ..Default::default() };
    for (n, kind) in [("Home", PlaceKind::Home), ("Work", PlaceKind::Work)] {
        you.map_add_place(n, kind, if n == "Home" { 37.8020 } else { 37.7000 }, -122.4477).unwrap();
    }
    you.map_share(&her, share.clone()).await.unwrap();
    ada.map_share(&us, share).await.unwrap();
    let fix = |lat| Fix { lat, lon: -122.4477, acc: 8., at: now_ms(), battery: Some(80), ..Default::default() };
    you.map_fix(fix(37.8020)).await;
    ada.map_fix(fix(37.8100)).await;
    until("each sees the other", || ada.map_view().friends.iter().any(|f| f.aci == us && f.lat.is_some()) && you.map_view().friends.iter().any(|f| f.aci == her && f.lat.is_some())).await;
    // To a spot picked on the map, then to one kept from her ("somewhere"),
    // protected without a name ("A spot").
    let to = |lat| TripDest::Place { name: PICKED.into(), lat, lon: -122.45 };
    you.map_start_trip(to(37.75), [her.clone()].into()).await.unwrap();
    until("Ada hears of the spot", || ada.map_view().friends.iter().any(|f| f.trip.as_ref().is_some_and(|t| t.n == PICKED))).await;
    you.map_area(&Spot::New { name: String::new(), lat: 37.6, lon: -122.45 }, None, Some(Instead::Approximate)).await.unwrap();
    you.map_start_trip(to(37.6), [her.clone()].into()).await.unwrap();
    until("Ada hears of somewhere", || ada.map_view().friends.iter().any(|f| f.trip.as_ref().is_some_and(|t| t.n == "somewhere"))).await;
    you.map_start_trip(TripDest::Friend { aci: her.clone(), name: "Ada".into() }, [her.clone()].into()).await.unwrap();
    you.map_buzz(&her).await.unwrap();

    // -------------------------------------------------- what's wrong
    let bad = said(&bob, bo_b.send(&general, typed("boo")).await.unwrap());
    until("Ada has Bo's", || ada.messages(&general, 80, None).iter().any(|m| m.sent_at == bad.sent_at)).await;
    ada.report_message(&bad, Reason::Harassment, "again").await.unwrap();
    until("we have the report", || you.open_reports(&sid) == 1).await;
    let report = you.reports(&sid)[0].id.clone();
    you.act_on_report(&sid, &report, Action::Deleted, None).await.unwrap();
    until("dealt with", || ada.open_reports(&sid) == 0).await;
    you.kick_with_reason(&sid, &bob, "scared the owls").await.unwrap();

    // -------------------------------------------------- what was carried
    // (Everything asked for above has been waited for, or came back sent;
    // what follows from it, a moment later.)
    until("Bo is out", || net.group(&general).is_some_and(|g| !g.members.contains(&bob))).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let mut wrong = vec![];
    for ear in ears.iter_mut().chain([&mut bo]) {
        for (kind, bytes) in ear.all().await {
            wrong.extend(made_up(&bytes, letters).into_iter().map(|w| format!("{} heard, in {kind}: {w}", ear.whose)));
            *kinds.entry(kind).or_default() += 1;
        }
    }
    // Groups as Signal has them: our control group's name and marker, each
    // channel's description, the labels beside names.
    for g in net.all_groups() {
        wrong.extend(made_up(format!("{g:?}").as_bytes(), letters).into_iter().map(|w| format!("the group {:?}: {w}", g.title)));
    }
    let info = ada_b.sticker_pack(&pack).await.unwrap();
    wrong.extend(made_up(format!("{info:?}").as_bytes(), letters).into_iter().map(|w| format!("the emoji's pack: {w}")));
    // And each kind of thing was there to look at.
    for want in [
        "message", "message/poll", "message/special", "control/manifest", "control/delta", "control/reaction", "control/super_reaction", "control/presence", "control/hello", "control/webhook_host",
        "payload/sgloc1", "attachment", "delete", "reaction", "poll_vote", "poll_end", "pin", "story", "group_updated", "dm_timer",
    ] {
        assert!(kinds.contains_key(want), "nothing went as {want}: {kinds:?}");
    }

    // ------------------------------------------------------ what's kept
    you.shutdown();
    ada.shutdown();
    let mut kept = vec![];
    files(&dir.0, &mut kept);
    for name in ["messages.redb", "guild-state.json.z", "friend-map.json.z", "reports.json"] {
        assert!(kept.iter().any(|f| f.ends_with(name)), "no {name}: {kept:?}");
    }
    for f in kept {
        let mut bytes = std::fs::read(&f).unwrap();
        if f.extension().is_some_and(|e| e == "z") {
            let packed = std::mem::take(&mut bytes);
            flate2::read::DeflateDecoder::new(&packed[..]).read_to_end(&mut bytes).unwrap();
        }
        wrong.extend(made_up(&bytes, letters).into_iter().map(|w| format!("kept in {}: {w}", f.strip_prefix(&dir.0).unwrap().display())));
    }
    wrong.sort();
    wrong.dedup();
    assert!(wrong.is_empty(), "made-up words where an app, a device or a server goes by them:\n{}", wrong.join("\n"));
}
