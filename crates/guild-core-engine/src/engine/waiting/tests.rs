//! Each of the faces' rules, then all at once against random chats.

use super::*;
use crate::store::Store;
use proptest::prelude::*;

/// People as Signal has them (a 1:1 chat's id is made of the ACI).
fn who(n: u8) -> Aci {
    Aci(format!("00000000-0000-4000-8000-0000000000{n:02}"))
}
const ADA: u8 = 1;
const LINUS: u8 = 2;
const GRACE: u8 = 3;
const NAMES: [&str; 7] = ["me", "Ada", "Linus", "Grace", "Bo", "Cy", "Dee"];

fn dm(n: u8) -> GroupId {
    dm_group(&who(n)).unwrap()
}

fn group(n: u8) -> GroupId {
    GroupId([n; 32])
}

fn say_in(e: &mut Engine, g: GroupId, by: u8, sent_at: u64, at_me: bool) {
    let ranges = if at_me { vec![rich::BodyRange { start: 0, length: 1, kind: rich::RangeKind::Mention { aci: who(0) } }] } else { vec![] };
    let body = if at_me { "\u{fffc} hi".into() } else { "hi".into() };
    e.handle(BackendEvent::Message { group: g, author: who(by), sent_at, body, quote: None, sticker: None, attachments: vec![], edit_of: None, meta: MessageMeta { ranges, ..Default::default() } });
}

/// Knows Ada to Dee and has accepted them; in two groups with all of them.
fn engine() -> Engine {
    let mut e = Engine::new(who(0));
    for n in 1..7 {
        e.contacts.insert(who(n), Contact { aci: who(n), name: NAMES[n as usize].into(), number: None });
        e.accepted.insert(who(n));
    }
    for g in [group(1), group(2)] {
        e.handle(BackendEvent::GroupUpdated {
            info: GroupInfo {
                group: GroupRef { id: g, master_key: None },
                title: "g".into(),
                description: String::new(),
                members: (0..7).map(who).collect(),
                admins: Default::default(),
                announcement_only: false,
                pending: Default::default(),
                requesting: Default::default(),
                invite_link: None,
                disappearing_timer: None,
                access: Default::default(),
                avatar: String::new(),
                ended: false,
            },
        });
    }
    e
}

fn home(e: &Engine) -> ServerView {
    e.servers_view().remove(0)
}

fn names(e: &Engine) -> Vec<String> {
    home(e).waiting.faces.into_iter().map(|f| f.person.name).collect()
}

fn count(e: &Engine) -> String {
    home(e).badge.map(|b| b.text).unwrap_or_default()
}

fn mute(e: &mut Engine, g: &GroupId) {
    e.set_notify(&g.to_base64(), NotifySetting { muted_until: Some(u64::MAX), ..Default::default() });
}

#[test]
fn a_chat_gives_its_person_and_a_group_whoever_wrote_last() {
    let mut e = engine();
    assert_eq!((home(&e).waiting, count(&e).as_str()), (Waiting::default(), ""));
    say_in(&mut e, dm(ADA), ADA, 10, false);
    assert_eq!(names(&e), ["Ada"]);
    say_in(&mut e, group(1), LINUS, 20, false);
    say_in(&mut e, group(1), GRACE, 30, false);
    assert_eq!(names(&e), ["Grace", "Ada"], "newest first, and not Linus, who wrote before her");
    assert_eq!(home(&e).spoken, "Home, 3 unread messages, from Grace and Ada");
    // One that comes late, from before: the group is still Grace's.
    say_in(&mut e, group(1), LINUS, 25, false);
    assert_eq!(names(&e), ["Grace", "Ada"]);
    // Asked again with nothing new, the same.
    assert_eq!(home(&e), home(&e));
    e.mark_read(&group(1));
    assert_eq!(names(&e), ["Ada"]);
    e.mark_read(&dm(ADA));
    assert_eq!((home(&e).waiting, count(&e).as_str()), (Waiting::default(), ""));
}

#[test]
fn one_face_for_each_person_and_five_at_most() {
    let mut e = engine();
    say_in(&mut e, dm(ADA), ADA, 10, false);
    say_in(&mut e, dm(LINUS), LINUS, 20, false);
    say_in(&mut e, group(1), ADA, 30, false);
    assert_eq!(names(&e), ["Ada", "Linus"], "Ada at her newest");
    say_in(&mut e, group(2), GRACE, 40, false);
    say_in(&mut e, dm(4), 4, 6, false);
    say_in(&mut e, dm(5), 5, 7, false);
    assert_eq!(names(&e), ["Grace", "Ada", "Linus", "Cy", "Bo"]);
    assert!(!home(&e).waiting.more, "five, and no one else");
    assert_eq!(home(&e).waiting.faces.iter().map(|f| f.spot.is_some()).collect::<Vec<_>>(), [true, true, true, false, false], "the round button has three");
    say_in(&mut e, dm(6), 6, 5, false);
    assert_eq!(names(&e), ["Grace", "Ada", "Linus", "Cy", "Bo"]);
    assert!(home(&e).waiting.more, "Dee waits too");
    assert_eq!(home(&e).spoken, "Home, 7 unread messages, from Grace, Ada, Linus, Cy, Bo and others");
}

#[test]
fn chats_the_count_leaves_out_have_no_face() {
    let mut e = engine();
    say_in(&mut e, dm(ADA), ADA, 10, false);
    say_in(&mut e, group(1), LINUS, 20, false);
    mute(&mut e, &group(1));
    assert_eq!((names(&e), count(&e)), (vec!["Ada".to_string()], "1".into()), "a muted chat");
    e.set_app_groups(&[group(2)]);
    say_in(&mut e, group(2), GRACE, 30, false);
    assert_eq!((names(&e), count(&e)), (vec!["Ada".to_string()], "1".into()), "the app's own group");
    e.set_hide_plain(true);
    assert_eq!((names(&e), count(&e)), (vec![], String::new()), "plain chats hidden");
}

/// Muted chats' mentions are on the count when they're all there is.
#[test]
fn a_mention_in_a_muted_chat_is_from_who_mentioned_us() {
    let mut e = engine();
    mute(&mut e, &group(1));
    say_in(&mut e, group(1), LINUS, 10, true);
    say_in(&mut e, group(1), GRACE, 20, false);
    assert_eq!((names(&e), count(&e)), (vec!["Linus".to_string()], "1".into()), "not Grace, who only wrote after");
    // With as much unread elsewhere, the count is that, and so are they.
    say_in(&mut e, dm(ADA), ADA, 5, false);
    assert_eq!((names(&e), count(&e)), (vec!["Ada".to_string()], "1".into()));
}

#[test]
fn a_strangers_photo_waits_for_our_answer() {
    let mut e = engine();
    e.accepted.remove(&who(ADA));
    say_in(&mut e, dm(ADA), ADA, 10, false);
    say_in(&mut e, dm(LINUS), LINUS, 5, false);
    let photos = |e: &Engine| home(e).waiting.faces.iter().map(|f| (f.person.name.clone(), f.photo)).collect::<Vec<_>>();
    assert_eq!(photos(&e), [("Ada".into(), false), ("Linus".into(), true)]);
    // Nor for what she writes where we're both members.
    say_in(&mut e, group(1), ADA, 20, false);
    assert_eq!(photos(&e), [("Ada".into(), false), ("Linus".into(), true)]);
    e.answer_request(&who(ADA), RequestAnswer::Accept);
    assert_eq!(photos(&e), [("Ada".into(), true), ("Linus".into(), true)]);
}

#[test]
fn nobody_blocked() {
    let mut e = engine();
    say_in(&mut e, dm(ADA), ADA, 10, false);
    say_in(&mut e, group(1), LINUS, 20, false);
    say_in(&mut e, group(1), ADA, 30, false);
    e.set_blocked(&who(ADA), true);
    assert_eq!(names(&e), ["Linus"], "the group's newest from someone else");
    // Read up to Linus's: only hers is left, and nobody's face stands for it.
    e.handle(BackendEvent::ReadSync { reads: vec![(who(LINUS), 20)] });
    assert_eq!(names(&e), [""; 0]);
}

/// The chats of a big account aren't in memory: before and after they're
/// written, and in the next run, the faces are the same.
#[test]
fn from_disk_as_from_memory() {
    let dir = std::env::temp_dir().join(format!("sg-waiting-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Arc::new(Store::open(&dir.join("m.redb")).unwrap());
    let mut e = engine();
    e.attach_store(store.clone(), Limits { window: 3, budget: 5 });
    say_in(&mut e, group(1), LINUS, 10, false);
    say_in(&mut e, group(1), GRACE, 20, false);
    say_in(&mut e, dm(ADA), ADA, 15, false);
    assert_eq!(names(&e), ["Grace", "Ada"], "not written yet");
    store.write(&e.take_outbox(), true).unwrap();
    e.trim();
    assert_eq!(names(&e), ["Grace", "Ada"], "written");
    // Newer than what's on disk, and older.
    say_in(&mut e, dm(ADA), ADA, 30, false);
    say_in(&mut e, group(1), LINUS, 12, false);
    assert_eq!(names(&e), ["Ada", "Grace"]);
    store.write(&e.take_outbox(), true).unwrap();
    let mut next = Engine::new(who(0));
    next.restore(e.snapshot());
    next.attach_store(store.clone(), Limits { window: 3, budget: 5 });
    assert_eq!(names(&next), ["Ada", "Grace"], "the next run");
    next.prepare_view(&group(1), 50, None);
    assert_eq!(names(&next), ["Ada", "Grace"], "a chat looked at");
    let _ = std::fs::remove_dir_all(&dir);
}

#[derive(Clone, Debug)]
enum Op {
    Say { chat: u8, by: u8, at: u64, at_me: bool },
    Read(u8),
    ReadElsewhere { by: u8, at: u64 },
    Mute(u8),
    Block(u8),
    Write,
}

/// 1 to 6 are 1:1 chats, 7 and 8 the groups.
fn chat(n: u8) -> GroupId {
    if n < 7 { dm(n) } else { group(n - 6) }
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        8 => (1..9u8, 0..7u8, 1..60u64, any::<bool>()).prop_map(|(chat, by, at, at_me)| Op::Say { chat, by: if chat < 7 && by > 0 { chat } else { by }, at, at_me }),
        2 => (1..9u8).prop_map(Op::Read),
        1 => (1..7u8, 1..60u64).prop_map(|(by, at)| Op::ReadElsewhere { by, at }),
        1 => (1..9u8).prop_map(Op::Mute),
        1 => (1..7u8).prop_map(Op::Block),
        2 => Just(Op::Write),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..Default::default() })]

    /// Whatever happens: faces exactly when there's a count (unless all of
    /// it is from people we've blocked since), no more than it says, and
    /// those a look through every chat finds.
    #[test]
    fn faces_and_count_agree(ops in proptest::collection::vec(op(), 1..60)) {
        let dir = std::env::temp_dir().join(format!("sg-waiting-any-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = Arc::new(Store::open(&dir.join("m.redb")).unwrap());
        let mut e = engine();
        e.attach_store(store.clone(), Limits { window: 3, budget: 5 });
        for op in ops {
            match op {
                Op::Say { chat: c, by, at, at_me } => say_in(&mut e, chat(c), by, at, at_me && by > 0),
                Op::Read(c) => drop(e.mark_read(&chat(c))),
                Op::ReadElsewhere { by, at } => drop(e.handle(BackendEvent::ReadSync { reads: vec![(who(by), at)] })),
                Op::Mute(c) => mute(&mut e, &chat(c)),
                Op::Block(n) => drop(e.set_blocked(&who(n), true)),
                Op::Write => {
                    store.write(&e.take_outbox(), true).unwrap();
                    e.trim();
                }
            }
            let v = home(&e);
            let count = v.unread.max(v.mentions) as usize;
            prop_assert!(v.waiting.faces.len() <= count);
            // Every unread message of the chats the count is of.
            let of: Vec<GroupId> = (1..9).map(chat).filter(|g| if v.mentions > v.unread { e.mentions(g) > 0 } else { !e.is_muted(g) && e.unread(g) > 0 }).collect();
            let theirs = |g: &GroupId| -> Vec<MessageRef> { e.others_after(g, e.activity[g].read_up_to).into_iter().filter(|r| !e.is_blocked(&r.author)).collect() };
            let heard: usize = of.iter().map(|g| theirs(g).len()).sum();
            prop_assert_eq!(v.waiting.faces.is_empty(), heard == 0);
            if v.mentions > v.unread {
                continue; // whose is a_mention_in_a_muted_chat's
            }
            let mut want: Vec<(u64, Aci)> = of.iter().filter_map(|g| theirs(g).into_iter().map(|r| (r.sent_at, r.author)).max()).collect();
            want.sort();
            want.reverse();
            let mut people: Vec<Aci> = vec![];
            for (_, a) in want {
                if !people.contains(&a) {
                    people.push(a);
                }
            }
            prop_assert_eq!(v.waiting.more, people.len() > FACES);
            people.truncate(FACES);
            prop_assert_eq!(v.waiting.faces.into_iter().map(|f| f.person.aci).collect::<Vec<_>>(), people);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
