//! New Group and Introduce on the mock network (see DESIGN.md, Plain
//! Signal groups, Starting one): one confirm makes one group and posts
//! one message, whatever goes wrong on the way, and no one asked for goes
//! missing without a word.

use guild_core::backend::*;
use guild_core::chats::ChatOrganisation;
use guild_core::client::{group_id, Client, ClientOptions};
use guild_core::ids::*;
use guild_core::mock::{GroupTrouble, MockBackend, MockNetwork};
use guild_core::new_group::{new_key, NewGroupAsk};
use std::sync::Arc;

mod support;
use support::*;

struct World {
    net: MockNetwork,
    you_b: MockBackend,
    you: Client,
    ada_b: MockBackend,
    ada: Client,
    linus_b: MockBackend,
    linus: Client,
}

async fn world() -> World {
    let net = MockNetwork::new();
    let (you_b, ada_b, linus_b) = (net.account("You"), net.account("Ada Lovelace"), net.account("Linus"));
    let start = |b: &MockBackend| Client::start(Arc::new(b.clone()), ClientOptions::default());
    let (you, ada, linus) = (start(&you_b).await, start(&ada_b).await, start(&linus_b).await);
    World { net, you_b, you, ada_b, ada, linus_b, linus }
}

impl World {
    fn ask(&self, message: Option<&str>) -> NewGroupAsk {
        NewGroupAsk {
            key: new_key(),
            title: " Trio ".into(),
            members: vec![self.ada.me().0, self.linus.me().0],
            message: message.map(String::from),
            ..Default::default()
        }
    }

    /// Every message in `g` that reached the network.
    fn said(&self, g: &str) -> Vec<String> {
        let g = group_id(g).unwrap();
        self.net.log().into_iter().filter(|(x, _, _)| *x == g).map(|(_, _, b)| b).collect()
    }
}

/// Signal's defaults for a new group, not a server's (admins only), and
/// it's an ordinary one: everybody has it under Signal, and any member may
/// add people and edit it.
#[tokio::test]
async fn a_new_group_is_an_ordinary_signal_group() {
    let w = world().await;
    let made = w.you.create_plain_group(&w.ask(None)).await.unwrap();
    assert_eq!(made.notice, None);
    let g = group_id(&made.group).unwrap();
    let info = w.net.group(&g).unwrap();
    assert_eq!((info.title.as_str(), info.description.as_str(), info.members.len()), ("Trio", "", 3));
    assert_eq!(info.admins, [w.you.me()].into());
    assert_eq!(info.access, GroupAccess { details: WhoMay::Members, members: WhoMay::Members });
    assert!(info.invite_link.is_none() && !info.announcement_only);
    // At once for us, soon for them.
    assert!(w.you.is_plain_group(&g) && w.you.channels(guild_core::HOME).categories.iter().any(|c| c.channels.iter().any(|c| c.name == "Trio" && c.can_send)));
    until("Linus has the group", || w.linus.is_plain_group(&g)).await;
    assert!(w.linus.plain_group(&g).unwrap().powers.add);
    assert!(w.said(&made.group).is_empty(), "New Group says nothing in it");
    // Next time, it's pointed out.
    let e = w.you.existing_group(&[w.linus.me(), w.ada.me()]).unwrap();
    assert_eq!((e.group, e.title.as_str()), (made.group, "Trio"));
    assert!(w.you.existing_group(&[w.ada.me()]).is_none() && w.you.existing_group(&[]).is_none());
}

/// The account's default timer, as Signal's apps give a new group, and on
/// the introduction posted in it.
#[tokio::test]
async fn a_new_group_starts_with_the_default_timer() {
    let w = world().await;
    let org = |default_timer| ChatOrganisation { default_timer, ..Default::default() };
    w.net.set_chat_organisation(&w.you_b, org(Some(604_800)));
    until("the setting", || w.you.chat_organisation().default_timer.is_some()).await;
    let made = w.you.create_plain_group(&w.ask(Some("Meet!"))).await.unwrap();
    let g = group_id(&made.group).unwrap();
    assert_eq!(w.net.group(&g).unwrap().disappearing_timer, Some(604_800));
    until("Linus has it", || w.linus.messages(&g, 10, None).iter().any(|m| m.body == "Meet!" && m.expires_in == Some(604_800))).await;
    // Off, as the record says it (0) or before it's read.
    for off in [Some(0), None] {
        w.net.set_chat_organisation(&w.you_b, org(off));
        until("the setting", || w.you.chat_organisation().default_timer == off).await;
        let made = w.you.create_plain_group(&w.ask(None)).await.unwrap();
        assert_eq!(w.net.group(&group_id(&made.group).unwrap()).unwrap().disappearing_timer, None);
    }
}

#[tokio::test]
async fn an_introduction_is_the_same_group_with_a_message() {
    let w = world().await;
    let f = w.you.introduce_form(&w.ada.me(), &w.linus.me()).await.unwrap();
    assert_eq!((f.title.as_str(), f.name.as_str(), f.message.as_str()), ("Introduce Ada Lovelace to Linus", "Ada & Linus", "Ada, meet Linus! Linus, meet Ada!"));
    assert!(f.existing.is_none() && w.net.all_groups().is_empty(), "nothing until it's confirmed");
    let ask = NewGroupAsk { key: f.key, title: f.name, message: Some("You both like moths.".into()), ..w.ask(None) };
    let made = w.you.create_plain_group(&ask).await.unwrap();
    until("the message", || w.said(&made.group) == ["You both like moths."]).await;
    let g = group_id(&made.group).unwrap();
    until("Linus has the group", || w.linus.is_plain_group(&g)).await;
    // From there either writes to the other alone.
    w.linus.send_text(&w.linus.open_dm(&w.ada.me()).unwrap(), "hi Ada", None).await.unwrap();

    // Again: into the group we three have, with no new one.
    let f = w.you.introduce_form(&w.linus.me(), &w.ada.me()).await.unwrap();
    let there = f.existing.unwrap();
    assert_eq!((there.group.as_str(), there.label.as_str()), (made.group.as_str(), "Post it in “Ada & Linus”, the group you three already have"));
    let again = w.you.create_plain_group(&NewGroupAsk { key: f.key, existing: Some(there.group), message: Some("Remember?".into()), ..w.ask(None) }).await.unwrap();
    assert_eq!(again.group, made.group);
    until("the second message", || w.said(&made.group).len() == 2).await;
    assert_eq!(w.net.all_groups().len(), 1);
    // Someone joined it since the form opened: not theirs to read.
    let bo = w.net.account("Bo");
    let f = w.you.introduce_form(&w.linus.me(), &w.ada.me()).await.unwrap();
    w.net.change_group_as(&g, &w.you.me(), GroupChange { add_members: vec![bo.me()], ..Default::default() });
    until("Bo in", || w.you.plain_group(&g).unwrap().members.len() == 4).await;
    let e = w.you.create_plain_group(&NewGroupAsk { key: f.key, existing: Some(made.group.clone()), ..w.ask(Some("Hi")) }).await.unwrap_err();
    assert!(e.to_string().contains("has changed"), "{e}");
    assert_eq!(w.said(&made.group).len(), 2);
}

/// A double click, and a retry of one that went through: one group, one
/// message, the same answer.
#[tokio::test]
async fn confirmed_twice_makes_one() {
    let w = world().await;
    let ask = w.ask(Some("Meet!"));
    let (a, b) = tokio::join!(w.you.create_plain_group(&ask), w.you.create_plain_group(&ask));
    let c = w.you.create_plain_group(&ask).await.unwrap();
    assert_eq!((a.unwrap(), b.unwrap()), (c.clone(), c.clone()));
    assert_eq!(w.net.all_groups().len(), 1);
    until("the message", || !w.said(&c.group).is_empty()).await;
    until("all sent", || w.you.sends_going() == 0).await;
    assert_eq!(w.said(&c.group), ["Meet!"]);
    // Another form is another group: it was asked for.
    w.you.create_plain_group(&w.ask(None)).await.unwrap();
    assert_eq!(w.net.all_groups().len(), 2);
}

/// The group was made but we never heard: trying again finds it.
#[tokio::test]
async fn a_lost_answer_doesnt_make_a_second_group() {
    let w = world().await;
    let ask = w.ask(Some("Meet!"));
    w.net.lose_new_groups(1);
    let e = w.you.create_plain_group(&ask).await.unwrap_err();
    assert!(e.to_string().starts_with("Couldn't make the group:"), "{e}");
    assert_eq!(w.net.all_groups().len(), 1);
    let made = w.you.create_plain_group(&ask).await.unwrap();
    assert_eq!(w.net.all_groups().len(), 1);
    until("the message, once", || w.said(&made.group) == ["Meet!"]).await;
}

/// Signal down: nothing made, and the same form works once it's back.
#[tokio::test]
async fn nothing_made_while_signal_is_down() {
    let w = world().await;
    let ask = w.ask(Some("Meet!"));
    w.net.trouble_groups(&w.you.me(), Some(GroupTrouble::Down));
    w.you.create_plain_group(&ask).await.unwrap_err();
    assert!(w.net.all_groups().is_empty());
    w.net.trouble_groups(&w.you.me(), None);
    w.you.create_plain_group(&ask).await.unwrap();
    assert_eq!(w.net.all_groups().len(), 1);
}

/// The group's made and the message fails: it stays in the group, marked,
/// with Retry, as any message does.
#[tokio::test]
async fn a_message_that_fails_is_kept_in_the_group() {
    let w = world().await;
    w.net.fail_sends(&w.you.me(), 1);
    let made = w.you.create_plain_group(&w.ask(Some("Meet!"))).await.unwrap();
    let g = group_id(&made.group).unwrap();
    until("marked as failed", || w.you.sending(&g).iter().any(|(_, s)| s.error.is_some())).await;
    assert!(w.said(&made.group).is_empty());
    let at = w.you.sending(&g)[0].0;
    w.you.retry_send(&g, at).unwrap();
    until("sent on Retry", || w.said(&made.group) == ["Meet!"]).await;
    assert_eq!(w.net.all_groups().len(), 1);
}

/// Of two groups of the same people, the one last used is offered, and
/// posting there counts before the message has gone: a group made a moment
/// ago lost to an older one while its first message was on its way.
#[tokio::test]
async fn the_group_last_posted_in_is_the_one_offered() {
    let w = world().await;
    let mut made = vec![];
    // Both ways around: which id is greater doesn't settle it.
    for _ in 0..8 {
        let old = w.you.create_plain_group(&w.ask(Some("Hello"))).await.unwrap().group;
        until("it's gone", || w.said(&old).len() == 1).await;
        w.net.fail_sends(&w.you.me(), 1);
        let new = w.you.create_plain_group(&w.ask(Some("Hello again"))).await.unwrap().group;
        assert_eq!(w.you.existing_group(&[w.ada.me(), w.linus.me()]).unwrap().group, new, "at once");
        let g = group_id(&new).unwrap();
        until("it failed", || w.you.sending(&g).iter().any(|(_, v)| v.error.is_some())).await;
        assert_eq!(w.you.existing_group(&[w.ada.me(), w.linus.me()]).unwrap().group, new, "not sent");
        made.extend([old, new]);
    }
    assert_eq!(made.iter().collect::<std::collections::HashSet<_>>().len(), 16);
}

#[tokio::test]
async fn someone_only_invited_is_said() {
    let w = world().await;
    w.net.invite_only(&w.linus.me());
    let made = w.you.create_plain_group(&w.ask(Some("Meet!"))).await.unwrap();
    let n = made.notice.unwrap();
    assert!(n.starts_with("Linus couldn't be added directly, so Signal invited them") && n.contains("say hello again"), "{n}");
    let v = w.you.plain_group(&group_id(&made.group).unwrap()).unwrap();
    assert_eq!(v.invited.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Linus"]);
    // Linus wouldn't see an introduction there, so it isn't offered.
    assert!(w.you.introduce_form(&w.ada.me(), &w.linus.me()).await.unwrap().existing.is_none());
}

#[tokio::test]
async fn whom_it_takes() {
    let w = world().await;
    let bo_b = w.net.account("Bo");
    w.net.set_number(&w.ada_b, "+15550100");
    w.net.set_username(&bo_b, "bobo.42");
    w.net.set_username(&w.linus_b, "linus.42");
    w.you.set_blocked(&w.linus.me(), true).await.unwrap();
    let names = |v: Vec<guild_core::new_message::NewMessagePerson>| v.into_iter().map(|p| (p.name, p.number)).collect::<Vec<_>>();
    assert_eq!(names(w.you.group_people("", &[bo_b.me()]).await), [("Ada Lovelace".to_string(), None)], "not us, Linus (blocked) or Bo (left out), and no numbers");
    assert_eq!(names(w.you.group_people("0100", &[]).await), [("Ada Lovelace".to_string(), None)], "found by number");

    let find = |q: &'static str| {
        let (you, ada) = (w.you.clone(), w.ada.me());
        async move { you.find_group_person(q, &[ada]).await }
    };
    assert_eq!(find("bobo.42").await.person.unwrap().name, "Bo");
    assert!(find("linus.42").await.notice.unwrap().contains("blocked"));
    assert!(find("nobody.42").await.notice.unwrap().contains("No one on Signal"));

    // The menu rows: not ourselves, nor anyone blocked.
    assert!(w.you.can_introduce(&w.ada.me()) && !w.you.can_introduce(&w.linus.me()) && !w.you.can_introduce(&w.you.me()));
    let row = |a: &Aci| w.you.member_actions(&ServerId("home".into()), a).rows.iter().any(|r| r.key == "introduce");
    assert!(row(&w.ada.me()) && !row(&w.linus.me()));

    // Refused before anything is made.
    let refused = |ask: NewGroupAsk| {
        let you = w.you.clone();
        async move { you.create_plain_group(&ask).await.unwrap_err().to_string() }
    };
    assert_eq!(refused(w.ask(None)).await, "You've blocked Linus. Unblock them first.");
    w.you.set_blocked(&w.linus.me(), false).await.unwrap();
    assert_eq!(refused(NewGroupAsk { title: "  ".into(), ..w.ask(None) }).await, "A group needs a name.");
    assert!(refused(NewGroupAsk { title: "x".repeat(33), ..w.ask(None) }).await.contains("at most 32"));
    assert_eq!(refused(NewGroupAsk { members: vec![w.you.me().0], ..w.ask(None) }).await, "Pick someone for the group.");
    assert_eq!(refused(w.ask(Some("  "))).await, "Write a message to introduce them.");
    for (a, b) in [(w.ada.me(), w.ada.me()), (w.you.me(), w.ada.me())] {
        assert!(w.you.introduce_form(&a, &b).await.is_err());
        assert!(refused(NewGroupAsk { members: vec![a.0, b.0], ..w.ask(Some("Hi")) }).await.contains("two different people"));
    }
    assert!(w.net.all_groups().is_empty());
    assert!(w.you_b.groups().await.unwrap().iter().all(|g| dm_peer(&g.group.id).is_some()));
}

/// A photo is in it from the start.
#[tokio::test]
async fn a_photo_from_the_start() {
    let w = world().await;
    let path = std::env::temp_dir().join(format!("sg-new-group-{}.png", new_key()));
    let mut png = std::io::Cursor::new(vec![]);
    image::DynamicImage::new_rgb8(40, 30).write_to(&mut png, image::ImageFormat::Png).unwrap();
    std::fs::write(&path, png.into_inner()).unwrap();
    let made = w.you.create_plain_group(&NewGroupAsk { photo: Some(path.to_string_lossy().into()), ..w.ask(None) }).await.unwrap();
    assert!(w.you.group_photo(&group_id(&made.group).unwrap()).await.is_some());
    std::fs::remove_file(&path).unwrap();
    let e = w.you.create_plain_group(&NewGroupAsk { photo: Some(path.to_string_lossy().into()), ..w.ask(None) }).await.unwrap_err();
    assert!(e.to_string().starts_with("Couldn't read that picture"), "{e}");
}

/// Someone whose name hasn't come yet is "User ab12cd" to us only: never
/// in the message suggested for others, nor in the group's name.
#[tokio::test]
async fn an_introduction_never_says_our_stand_in_for_a_name() {
    let w = world().await;
    let zoe = w.net.stranger("Zoe");
    let _zoe = Client::start(Arc::new(zoe.clone()), ClientOptions::default()).await;
    let stand_in = w.you.display_name(&zoe.me());
    assert!(stand_in.starts_with("User "), "{stand_in}");
    for (a, b) in [(zoe.me(), w.ada.me()), (w.ada.me(), zoe.me())] {
        let f = w.you.introduce_form(&a, &b).await.unwrap();
        assert_eq!((f.name.as_str(), f.message.as_str()), ("Introduction", "You two should meet!"));
        assert!(f.title.contains(&stand_in), "ours alone to see: {}", f.title);
    }
    // Confirmed as suggested: nothing that went out has it.
    let f = w.you.introduce_form(&zoe.me(), &w.ada.me()).await.unwrap();
    let ask = NewGroupAsk { key: f.key, title: f.name, members: vec![zoe.me().0, w.ada.me().0], message: Some(f.message), ..Default::default() };
    let made = w.you.create_plain_group(&ask).await.unwrap();
    until("it's posted", || w.said(&made.group) == ["You two should meet!"]).await;
    assert_eq!(w.net.group(&group_id(&made.group).unwrap()).unwrap().title, "Introduction");
    // Once their name is here, it's used.
    w.net.introduce(&zoe);
    until("her name", || w.you.display_name(&zoe.me()) == "Zoe").await;
    assert_eq!(w.you.introduce_form(&zoe.me(), &w.ada.me()).await.unwrap().message, "Zoe, meet Ada! Ada, meet Zoe!");
}
