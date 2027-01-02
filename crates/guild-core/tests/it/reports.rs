//! Reporting on the mock network (see DESIGN.md, Reporting): reports to a
//! server's moderators reach them alone and can be acted on; Signal's
//! "Report spam" names what Signal's apps name, and can block.

use guild_core::backend::*;
use guild_core::client::{Client, ClientOptions};
use guild_core::ids::*;
use guild_core::manifest::*;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::report::{self, Action, Reason};
use std::sync::Arc;
use std::time::Duration;

use crate::support::*;

fn opts() -> ClientOptions {
    ClientOptions { data_dir: None, admin_reconcile_delay: Duration::from_millis(50), ..Default::default() }
}

async fn client(b: &MockBackend) -> Client {
    Client::start(Arc::new(b.clone()), opts()).await
}

/// You own Night Owls. Ada is a Moderator (kick, ban, time out); Bo and Cy
/// are members; Of is a Moderator on Signal's own app. #night-shift is
/// for the Night Shift role (Cy, Bo), so Ada can't read it.
struct World {
    net: MockNetwork,
    you: Client,
    ada: Client,
    bo: Client,
    cy_b: MockBackend,
    cy: Client,
    of: Aci,
    sid: ServerId,
    general: GroupId,
    night: GroupId,
    moderator: RoleId,
}

async fn world() -> World {
    let net = MockNetwork::new();
    let (you_b, ada_b, bo_b, cy_b, of_b) = (net.account("You"), net.account("Ada"), net.account("Bo"), net.account("Cy"), net.account("Of"));
    let (you, ada, bo, cy) = (client(&you_b).await, client(&ada_b).await, client(&bo_b).await, client(&cy_b).await);
    let sid = you.create_server("Night Owls", Some("🦉")).await.unwrap();
    let cat = you.manifest(&sid).unwrap().categories[0].id.clone();
    let perms = Permissions(Permissions::KICK_MEMBERS.0 | Permissions::BAN_MEMBERS.0 | Permissions::MODERATE_MEMBERS.0);
    // Moderator ranks above Night Shift, so Ada may act on Bo.
    let night_role = you.create_role(&sid, "Night Shift", 0x9B59B6, Permissions::NONE, true).await.unwrap();
    let moderator = you.create_role(&sid, "Moderator", 0x2ECC71, perms, true).await.unwrap();
    let night_id = you.create_channel(&sid, "night-shift", Some(cat), ChannelKind::Text, Visibility::Roles([night_role.clone()].into())).await.unwrap();
    you.invite(&sid, &ada.me(), true).await.unwrap();
    you.invite(&sid, &bo.me(), true).await.unwrap();
    you.invite(&sid, &cy.me(), true).await.unwrap();
    you.invite(&sid, &of_b.me(), false).await.unwrap();
    you.set_role(&sid, &ada.me(), &moderator, true).await.unwrap();
    you.set_role(&sid, &of_b.me(), &moderator, true).await.unwrap();
    you.set_role(&sid, &cy.me(), &night_role, true).await.unwrap();
    you.set_role(&sid, &bo.me(), &night_role, true).await.unwrap();
    let m = you.manifest(&sid).unwrap();
    let general = m.channels[0].group.id;
    let night = m.channel(&night_id).unwrap().group.id;
    let v = m.version;
    until("everyone has the server and its groups", || {
        let has = |c: &Client| c.manifest(&sid).is_some_and(|m| m.version >= v);
        let members = |g: &GroupId| net.group(g).map(|i| i.members).unwrap_or_default();
        has(&ada) && has(&bo) && has(&cy) && members(&general).contains(&bo.me()) && members(&night).contains(&cy.me()) && members(&night).contains(&bo.me())
    })
    .await;
    World { net, you, ada, bo, cy_b, cy, of: of_b.me(), sid, general, night, moderator }
}

/// Bo posts in a channel; the post as everyone in it holds it.
async fn post(w: &World, group: &GroupId, text: &str) -> MessageRef {
    let at = w.bo.send_text(group, text, None).await.unwrap();
    let r = MessageRef { group: *group, author: w.bo.me(), sent_at: at };
    let readers: Vec<&Client> = if *group == w.night { vec![&w.you, &w.cy] } else { vec![&w.you, &w.ada, &w.cy] };
    until("everyone has Bo's post", || readers.iter().all(|c| c.messages(group, 50, None).iter().any(|m| m.sent_at == at))).await;
    r
}

#[tokio::test]
async fn a_report_reaches_the_moderators_alone() {
    let w = world().await;
    let r = post(&w, &w.general, "you're all idiots").await;

    // Who will see it, said before it goes.
    let aud = w.cy.report_message_audience(&r).unwrap();
    assert!(aud.can_send);
    assert_eq!(aud.moderators.len(), 2, "{aud:?}");
    assert_eq!(aud.official_only, 1, "Of uses Signal's app");
    assert!(aud.text.contains("that you sent it") && aud.text.contains("not Signal"), "{}", aud.text);
    assert_eq!(aud.quote, "you're all idiots");
    assert_eq!(aud.reasons.len(), 7);

    let before = w.net.log().len();
    let sent = w.cy.report_message(&r, Reason::Harassment, "third time today").await.unwrap();
    assert_eq!(sent.moderators, 2);
    until("both moderators have it", || w.you.open_reports(&w.sid) == 1 && w.ada.open_reports(&w.sid) == 1).await;

    // It went as two payloads from Cy, to You and Ada, and nowhere else:
    // nothing in any chat, nothing to Bo or to Of.
    let from_cy: Vec<Aci> = w.net.app_log().into_iter().filter(|(f, _, _)| f == &w.cy.me()).map(|(_, t, _)| t).collect();
    assert_eq!(from_cy.len(), 2);
    assert!(from_cy.contains(&w.you.me()) && from_cy.contains(&w.ada.me()));
    assert!(w.net.log()[before..].iter().all(|(_, _, body)| !body.contains("third time") && !body.contains("idiots")));
    assert!(!from_cy.contains(&w.of) && !from_cy.contains(&w.bo.me()));

    let v = &w.ada.reports(&w.sid)[0];
    assert_eq!((v.reason.as_str(), v.note.as_str(), v.quote.as_str()), ("harassment", "third time today", "you're all idiots"));
    assert_eq!((v.reporter.clone(), v.member.clone()), (w.cy.me().0, w.bo.me().0));
    assert_eq!(v.channel.as_deref(), Some("#general"));
    assert_eq!((v.group.as_deref(), v.sent_at), (Some(w.general.to_base64().as_str()), Some(r.sent_at)));
    assert!(v.message_here && v.status.is_none());
    let ids: Vec<&str> = v.actions.iter().map(|a| a.id.as_str()).collect();
    assert!(ids.contains(&"banned") && ids.ends_with(&["dismissed"]), "{ids:?}");
    // Each button with core's words, and the question before it: Kick's
    // and Ban's as the member menu asks them, with Time Out's carrying
    // the Reason field; deleting and dismissing take none.
    let act = |id: &str| v.actions.iter().find(|a| a.id == id).unwrap().clone();
    assert_eq!((act("timed_out").label.as_str(), act("deleted").label.as_str(), act("dismissed").label.as_str()), ("Time out 1 hour", "Delete message", "Dismiss"));
    let ban = act("banned").confirm.unwrap();
    assert_eq!(ban, guild_core::admin_view::ban_confirm("Bo", &w.ada.manifest(&w.sid).unwrap().name));
    assert!(ban.reason.is_some() && act("kicked").confirm.unwrap().reason.is_some() && act("timed_out").confirm.unwrap().reason.is_some());
    let del = act("deleted").confirm.unwrap();
    assert!(del.reason.is_none() && del.body.contains("#general"), "{del:?}");
    // Delete, Kick and Ban's buttons are red; Time Out's, which ends by
    // itself, isn't (as Discord's).
    let red = |id: &str| act(id).confirm.unwrap().danger;
    assert_eq!((red("deleted"), red("kicked"), red("banned"), red("timed_out")), (true, true, true, false));
    assert!(act("dismissed").confirm.is_none());

    // Non-moderators see nothing, the reporter included.
    assert!(w.cy.reports(&w.sid).is_empty() && w.bo.reports(&w.sid).is_empty());
    assert_eq!(w.cy.open_reports(&w.sid), 0);
}

#[tokio::test]
async fn a_non_moderator_never_keeps_one() {
    let w = world().await;
    let r = post(&w, &w.general, "hello").await;
    // A modified app sends a report straight to Bo, who isn't a moderator.
    let forged = report::Report {
        id: report::new_id(),
        server: w.sid.clone(),
        reason: Reason::Spam,
        note: "psst".into(),
        member: w.you.me(),
        message: Some(report::ReportedMessage { group: r.group, sent_at: r.sent_at, channel: w.you.manifest(&w.sid).unwrap().channels[0].id.clone(), quote: "x".into(), files: 0 }),
        at: 1,
        to: vec![w.bo.me()],
    };
    w.cy_b.send_app_payload(&w.bo.me(), report::encode(&report::Payload::Report(forged.clone()))).await.unwrap();
    // And one to Ada that doesn't name her, and one about a channel she
    // can't read.
    w.cy_b.send_app_payload(&w.ada.me(), report::encode(&report::Payload::Report(report::Report { id: report::new_id(), ..forged.clone() }))).await.unwrap();
    let hidden = post(&w, &w.night, "night stuff").await;
    let night_ch = w.you.manifest(&w.sid).unwrap().channel_by_group(&w.night).unwrap().id.clone();
    let about_night = report::Report {
        id: report::new_id(),
        member: w.bo.me(),
        message: Some(report::ReportedMessage { group: w.night, sent_at: hidden.sent_at, channel: night_ch, quote: "night stuff".into(), files: 0 }),
        to: vec![w.ada.me(), w.you.me()],
        ..forged.clone()
    };
    w.cy_b.send_app_payload(&w.ada.me(), report::encode(&report::Payload::Report(about_night.clone()))).await.unwrap();
    w.cy_b.send_app_payload(&w.you.me(), report::encode(&report::Payload::Report(about_night))).await.unwrap();
    // The owner may read #night-shift: only theirs is kept.
    until("the owner keeps the one about #night-shift", || w.you.open_reports(&w.sid) == 1).await;
    assert!(w.bo.reports(&w.sid).is_empty());
    assert_eq!(w.ada.open_reports(&w.sid), 0);

    // Reporting it the proper way goes to the owner alone too.
    let aud = w.cy.report_message_audience(&hidden).unwrap();
    assert_eq!(aud.moderators.len(), 1, "{aud:?}");
    w.cy.report_message(&hidden, Reason::Other, "").await.unwrap();
    until("the owner has two", || w.you.open_reports(&w.sid) == 2).await;
    assert_eq!(w.ada.open_reports(&w.sid), 0);

    // A moderator who loses the role stops seeing reports.
    w.cy.report_member(&w.sid, &w.bo.me(), Reason::Spam, "").await.unwrap();
    until("Ada has Cy's report", || w.ada.open_reports(&w.sid) == 1).await;
    w.you.set_role(&w.sid, &w.ada.me(), &w.moderator, false).await.unwrap();
    until("Ada isn't a moderator", || !w.ada.is_moderator(&w.sid)).await;
    assert!(w.ada.reports(&w.sid).is_empty());
    assert_eq!(w.ada.open_reports(&w.sid), 0);
}

#[tokio::test]
async fn moderators_act_and_the_others_hear() {
    let w = world().await;
    // Delete.
    let r = post(&w, &w.general, "buy cheap pills").await;
    w.cy.report_message(&r, Reason::Spam, "").await.unwrap();
    until("both have it", || w.you.open_reports(&w.sid) == 1 && w.ada.open_reports(&w.sid) == 1).await;
    let id = w.ada.reports(&w.sid)[0].id.clone();
    w.you.act_on_report(&w.sid, &id, Action::Deleted, None).await.unwrap();
    until("the message is gone for Cy", || w.cy.messages(&w.general, 50, None).iter().find(|m| m.sent_at == r.sent_at).is_none_or(|m| m.deleted)).await;
    until("Ada hears it was dealt with", || w.ada.open_reports(&w.sid) == 0).await;
    let v = &w.ada.reports(&w.sid)[0];
    assert!(v.status.as_deref().is_some_and(|s| s.starts_with("Message deleted by ")), "{v:?}");
    assert!(v.actions.is_empty());
    assert!(w.ada.act_on_report(&w.sid, &id, Action::Dismissed, None).await.is_err(), "already dealt with");

    // Time out, from a member report.
    w.cy.report_member(&w.sid, &w.bo.me(), Reason::Harassment, "keeps DMing me").await.unwrap();
    until("Ada has it", || w.ada.open_reports(&w.sid) == 1).await;
    let v = w.ada.reports(&w.sid)[0].clone();
    assert_eq!((v.channel, v.group, v.quote.as_str()), (None, None, ""));
    assert!(!v.actions.iter().any(|a| a.id == "deleted"));
    w.ada.act_on_report_with_reason(&w.sid, &v.id, Action::TimedOut, Some(600), " keeps\nDMing ").await.unwrap();
    until("Bo is timed out", || w.you.manifest(&w.sid).unwrap().members.get(&w.bo.me()).and_then(|m| m.timeout_until).is_some()).await;
    // The reason went with it, as the member menu's does.
    until("the reason in You's audit log", || w.you.audit_log(w.sid.as_str()).iter().any(|r| r.kind == "member_timeout" && r.line.plain().ends_with(": keeps DMing"))).await;
    until("You hear it", || w.you.open_reports(&w.sid) == 0).await;

    // Dismiss.
    w.cy.report_member(&w.sid, &w.bo.me(), Reason::Other, "").await.unwrap();
    until("You have it", || w.you.open_reports(&w.sid) == 1).await;
    let id = w.you.reports(&w.sid)[0].id.clone();
    w.you.act_on_report(&w.sid, &id, Action::Dismissed, None).await.unwrap();
    until("Ada hears", || w.ada.open_reports(&w.sid) == 0 && w.ada.reports(&w.sid).iter().any(|v| v.status.as_deref().is_some_and(|s| s.starts_with("Dismissed by")))).await;

    // Kick, then (another report) ban.
    w.cy.report_member(&w.sid, &w.bo.me(), Reason::Violence, "").await.unwrap();
    until("Ada has it", || w.ada.open_reports(&w.sid) == 1).await;
    let id = w.ada.reports(&w.sid).into_iter().find(|v| v.status.is_none()).unwrap().id;
    w.ada.act_on_report(&w.sid, &id, Action::Kicked, None).await.unwrap();
    until("Bo is out", || !w.you.manifest(&w.sid).unwrap().is_member(&w.bo.me())).await;
    until("You hear it", || w.you.reports(&w.sid).iter().any(|v| v.status.as_deref().is_some_and(|s| s.starts_with("Kicked by")))).await;
    assert!(w.ada.reports(&w.sid).iter().all(|v| v.status.is_some()));
}

#[tokio::test]
async fn a_ban_from_a_report() {
    let w = world().await;
    let r = post(&w, &w.general, "threat").await;
    w.cy.report_message(&r, Reason::Violence, "").await.unwrap();
    until("Ada has it", || w.ada.open_reports(&w.sid) == 1).await;
    let id = w.ada.reports(&w.sid)[0].id.clone();
    w.ada.act_on_report_with_reason(&w.sid, &id, Action::Banned, None, "threats").await.unwrap();
    until("Bo is banned", || w.you.manifest(&w.sid).unwrap().bans.contains(&w.bo.me())).await;
    until("the reason in You's audit log", || w.you.audit_log(w.sid.as_str()).iter().any(|r| r.kind == "member_ban" && r.line.plain().ends_with(": threats"))).await;
    until("You hear it", || w.you.reports(&w.sid).first().is_some_and(|v| v.status.as_deref().is_some_and(|s| s.starts_with("Banned by")))).await;
    // Only moderators act.
    assert!(w.cy.act_on_report(&w.sid, &id, Action::Dismissed, None).await.is_err());
}

#[tokio::test]
async fn reports_need_a_moderator_who_can_get_them() {
    let net = MockNetwork::new();
    let (you_b, bo_b, cy_b) = (net.account("You"), net.account("Bo"), net.account("Cy"));
    let (you, bo, cy) = (client(&you_b).await, client(&bo_b).await, client(&cy_b).await);
    let sid = you.create_server("Quiet", None).await.unwrap();
    you.invite(&sid, &bo.me(), true).await.unwrap();
    you.invite(&sid, &cy.me(), true).await.unwrap();
    until("both have it", || bo.manifest(&sid).is_some() && cy.manifest(&sid).is_some_and(|m| m.is_member(&bo.me()))).await;
    // The owner is the only moderator; reporting the owner reaches no one.
    let aud = cy.report_member_audience(&sid, &you.me()).unwrap();
    assert!(!aud.can_send && aud.text.contains("reach no one"), "{aud:?}");
    assert!(cy.report_member(&sid, &you.me(), Reason::Hate, "").await.is_err());
    // Not yourself, not someone outside the server.
    assert!(cy.report_member_audience(&sid, &cy.me()).is_err());
    assert!(cy.report_member_audience(&sid, &Aci::new("nobody")).is_err());
    // Five a minute.
    for _ in 0..report::MAX_PER_MINUTE {
        cy.report_member(&sid, &bo.me(), Reason::Spam, "").await.unwrap();
    }
    let err = cy.report_member(&sid, &bo.me(), Reason::Spam, "").await.unwrap_err().to_string();
    assert!(err.contains("wait a moment"), "{err}");
}

#[tokio::test]
async fn report_spam_names_their_last_three_messages_and_can_block() {
    let net = MockNetwork::new();
    let (you_b, spam_b, ada_b) = (net.account("You"), net.account("Prize Desk"), net.account("Ada"));
    let you = client(&you_b).await;
    let ada = client(&ada_b).await;
    let mine = dm_group(&you.me()).unwrap();
    let theirs = dm_group(&spam_b.me()).unwrap();
    for i in 0..4 {
        spam_b.send(&mine, OutgoingMessage { body: format!("You won! claim #{i}"), ..Default::default() }).await.unwrap();
    }
    until("four messages", || you.messages(&theirs, 10, None).len() == 4).await;

    let t = you.spam_target(&theirs).await.unwrap().unwrap();
    assert_eq!((t.who.as_str(), t.messages, t.group), (spam_b.me().0.as_str(), 3, false));
    assert!(t.text.contains("last 3 messages") && t.text.contains("never what was said"), "{}", t.text);
    let done = you.report_spam(&theirs, false).await.unwrap();
    assert_eq!((done.reported, done.blocked, done.text.as_str()), (3, false, "Reported as spam"));
    // Signal got their account and the GUIDs of their newest three
    // messages to us: nothing else.
    let mut newest: Vec<(u64, String)> = net.guids(&you.me(), &spam_b.me());
    newest.sort();
    let want: Vec<String> = newest.iter().rev().take(3).map(|(_, g)| g.clone()).collect();
    assert_eq!(net.spam_reports(), vec![(you.me(), spam_b.me(), want)]);
    assert!(!you.blocked().contains(&spam_b.me()));

    // "Report spam and block": the block we already have.
    let done = you.report_spam(&theirs, true).await.unwrap();
    assert_eq!(done.text, "Reported as spam and blocked");
    until("blocked", || you.blocked().contains(&spam_b.me())).await;
    assert_eq!(net.spam_reports().len(), 2);

    // A group reports whoever added us, with their messages only.
    let crypto_b = net.account("Crypto Club");
    let fam = crypto_b.create_group("Free crypto", "", &[you.me(), ada.me()]).await.unwrap().id;
    crypto_b.send(&fam, OutgoingMessage { body: "join now".into(), ..Default::default() }).await.unwrap();
    ada_b.send(&fam, OutgoingMessage { body: "what is this".into(), ..Default::default() }).await.unwrap();
    until("both posts", || you.messages(&fam, 10, None).len() >= 2).await;
    let t = you.spam_target(&fam).await.unwrap().unwrap();
    assert_eq!((t.who.as_str(), t.messages, t.group), (crypto_b.me().0.as_str(), 1, true));
    assert!(t.text.contains("who added you to this group"));
    you.report_spam(&fam, false).await.unwrap();
    let last = net.spam_reports().pop().unwrap();
    assert_eq!((last.1, last.2.len()), (crypto_b.me(), 1));
    assert!(net.guids(&you.me(), &crypto_b.me()).iter().any(|(_, g)| g == &last.2[0]));

    // A group we made, and Note to Self: no one to report.
    let ours = you_b.create_group("Ours", "", &[ada.me()]).await.unwrap().id;
    until("our group", || you.group_info(&ours).is_some()).await;
    assert!(you.spam_target(&ours).await.unwrap().is_none());
    assert!(you.spam_target(&dm_group(&you.me()).unwrap()).await.unwrap().is_none());

    // Someone we've no message ids from: nothing goes to Signal; the block
    // still does.
    let quiet = net.account("Quiet");
    let q = dm_group(&quiet.me()).unwrap();
    you.open_dm(&quiet.me()).unwrap();
    let done = you.report_spam(&q, true).await.unwrap();
    assert_eq!((done.reported, done.blocked), (0, true));
    assert!(done.text.contains("Nothing went to Signal"));
    assert_eq!(net.spam_reports().len(), 3);
    let _ = (&ada, &ada_b);
}

/// Our other devices hear a report as Signal's apps tell them: one SPAM or
/// BLOCK_AND_SPAM sync naming the chat. In a 1:1 chat BLOCK_AND_SPAM is
/// the block too (no Block beside it); in a group the sync names the group
/// and the block of whoever added us goes on its own.
#[tokio::test]
async fn report_spam_tells_our_other_devices() {
    let net = MockNetwork::new();
    let (you_b, spam_b) = (net.account("You"), net.account("Prize Desk"));
    let you = client(&you_b).await;
    let phone = client(&net.link_device(&you_b)).await;
    let mine = dm_group(&you.me()).unwrap();
    let theirs = dm_group(&spam_b.me()).unwrap();
    spam_b.send(&mine, OutgoingMessage { body: "You won!".into(), ..Default::default() }).await.unwrap();
    until("their message", || you.messages(&theirs, 10, None).len() == 1).await;

    you.report_spam(&theirs, false).await.unwrap();
    assert_eq!(net.spam_syncs(), vec![(you.me(), theirs, false)]);
    assert!(net.answers().is_empty());
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!phone.blocked().contains(&spam_b.me()), "SPAM alone blocks no one");

    let done = you.report_spam(&theirs, true).await.unwrap();
    assert_eq!(done.text, "Reported as spam and blocked");
    assert_eq!(net.spam_syncs().last(), Some(&(you.me(), theirs, true)));
    assert!(net.answers().is_empty(), "one sync, not a Block as well: {:?}", net.answers());
    assert!(you.blocked().contains(&spam_b.me()));
    until("the phone blocks them too", || phone.blocked().contains(&spam_b.me())).await;
    assert_eq!(net.spam_reports().len(), 2);

    // A group: SPAM names the group; the block is whoever added us.
    let crypto_b = net.account("Crypto Club");
    let fam = crypto_b.create_group("Free crypto", "", &[you.me()]).await.unwrap().id;
    crypto_b.send(&fam, OutgoingMessage { body: "join now".into(), ..Default::default() }).await.unwrap();
    until("their post", || !you.messages(&fam, 10, None).is_empty()).await;
    you.report_spam(&fam, true).await.unwrap();
    assert_eq!(net.spam_syncs().last(), Some(&(you.me(), fam, false)));
    assert_eq!(net.answers(), vec![(you.me(), crypto_b.me(), RequestAnswer::Block)]);
    until("the phone blocks the inviter", || phone.blocked().contains(&crypto_b.me())).await;
}

/// The demo has two reports waiting for Night Owls' moderators (the
/// screenshots show them), and Linus's Family group to report as spam.
#[tokio::test]
async fn the_demo_has_reports_and_spam_to_report() {
    let demo = guild_core::demo::start(None, false).await.unwrap();
    let you = &demo.you;
    until("two reports", || you.open_reports(&demo.server) == 2).await;
    let reasons: Vec<String> = you.reports(&demo.server).into_iter().map(|v| v.reason).collect();
    assert!(reasons.contains(&"spam".to_string()) && reasons.contains(&"harassment".to_string()), "{reasons:?}");
    let ada = &demo.bots[0];
    until("Ada has them too", || ada.open_reports(&demo.server) == 2).await;
    assert_eq!(demo.bots[1].open_reports(&demo.server), 0, "Grace isn't a moderator");
    // Family, Linus's group: Report spam reports him, who added us.
    let home = you.channels(guild_core::HOME);
    let family = home.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.name == "Family").expect("Family");
    let g = guild_core::client::group_id(&family.group).unwrap();
    let t = you.spam_target(&g).await.unwrap().unwrap();
    assert_eq!((t.name.as_str(), t.group), ("Linus", true));
    assert!((1..=3).contains(&t.messages), "{t:?}");
}
