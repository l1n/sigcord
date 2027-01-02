use super::*;

const G: GroupId = GroupId([3; 32]);

fn aci(n: u8) -> Aci {
    Aci(format!("00000000-0000-4000-8000-0000000000{n:02x}"))
}

fn info(ended: bool) -> GroupInfo {
    GroupInfo {
        group: GroupRef { id: G, master_key: None },
        title: "Book club".into(),
        description: String::new(),
        members: [aci(1), aci(2)].into(),
        admins: [aci(1)].into(),
        announcement_only: false,
        pending: Default::default(),
        requesting: Default::default(),
        invite_link: None,
        disappearing_timer: None,
        access: Default::default(),
        avatar: String::new(),
        ended,
    }
}

fn msg(author: u8, sent_at: u64, body: &str) -> BackendEvent {
    BackendEvent::Message { group: G, author: aci(author), sent_at, body: body.into(), quote: None, sticker: None, attachments: vec![], edit_of: None, meta: Default::default() }
}

/// We're 2, a member; 1 is the admin.
fn member() -> Engine {
    let mut e = Engine::new(aci(2));
    e.handle(BackendEvent::GroupUpdated { info: info(false) });
    e
}

fn ends(e: &mut Engine, at: u64) {
    e.handle(BackendEvent::GroupUpdated { info: info(true) });
    e.handle(BackendEvent::GroupEnded { group: G, at });
}

/// (time, why it wasn't sent).
fn shown(e: &Engine) -> Vec<(u64, Option<String>)> {
    e.messages_view(&G, 50, None).iter().map(|m| (m.sent_at, m.sending.as_ref().and_then(|s| s.error.clone()))).collect()
}

const WHY: &str = "You can't send messages because the group has ended.";

#[test]
fn what_we_wrote_after_the_end_wasnt_sent() {
    let mut e = member();
    e.handle(msg(1, 10, "hi"));
    e.handle(msg(2, 20, "hello"));
    e.handle(msg(2, 40, "anyone there?"));
    assert!(shown(&e).iter().all(|(_, why)| why.is_none()));
    ends(&mut e, 30);
    assert_eq!(shown(&e), [(10, None), (20, None), (40, Some(WHY.into()))]);
    let s = e.messages_view(&G, 50, None).pop().unwrap().sending.unwrap();
    assert_eq!(crate::send_offers::offers(&s).iter().map(|o| o.does).collect::<Vec<_>>(), [crate::send_offers::SendAct::Delete], "sending it again helps nobody");

    // The same after a restart.
    let mut again = Engine::new(aci(2));
    again.restore(serde_json::from_str(&serde_json::to_string(&e.snapshot()).unwrap()).unwrap());
    assert_eq!(shown(&again), shown(&e));

    // Deleting it is ours alone; the others stay.
    assert!(e.drop_unheard(&G, 20).is_none() && e.drop_unheard(&G, 10).is_none(), "everyone has those");
    assert!(e.drop_unheard(&G, 40).is_some());
    assert!(e.drop_unheard(&G, 40).is_none(), "gone");
    assert_eq!(shown(&e), [(10, None), (20, None)]);
}

/// Written before the end (offline, say), and only gone after it: its own
/// time doesn't say so.
#[test]
fn one_that_only_went_after_the_end_wasnt_sent() {
    let mut e = member();
    let now = crate::now_ms();
    let (old, quick, going) = (now - 60_000, now - 500, now - 200);
    for (at, body) in [(old, "written offline"), (quick, "gone at once")] {
        e.handle(msg(2, at, body));
        e.went(G, at);
    }
    ends(&mut e, now - 100);
    assert_eq!(shown(&e), [(old, Some(WHY.into())), (quick, None)]);
    // One that was on its way as the end came.
    e.handle(msg(2, going, "on its way"));
    e.went(G, going);
    assert_eq!(shown(&e), [(old, Some(WHY.into())), (quick, None), (going, Some(WHY.into()))]);
}

/// Signal's apps drop what others send into it; what came late but was
/// sent before is kept.
#[test]
fn what_others_send_after_the_end_is_dropped() {
    let mut e = member();
    e.handle(msg(1, 10, "hi"));
    ends(&mut e, 30);
    e.handle(msg(1, 40, "hm?"));
    e.handle(msg(1, 29, "a last word"));
    let target = MessageRef { group: G, author: aci(1), sent_at: 10 };
    let react = |at| BackendEvent::Reaction { group: G, author: aci(1), target: target.clone(), emoji: "👍".into(), remove: false, at };
    e.handle(react(41));
    assert_eq!(shown(&e), [(10, None), (29, None)]);
    assert!(e.messages_view(&G, 50, None)[0].reactions.is_empty());
    e.handle(react(28));
    assert_eq!(e.messages_view(&G, 50, None)[0].reactions.len(), 1);
    e.handle(BackendEvent::Typing { group: G, author: aci(1), started: true });
    assert!(e.typing_view(&G).is_empty());
}

/// Found ended when we looked, not told: nobody knows since when, so no
/// message is called unsent or dropped. Nothing more goes in.
#[test]
fn an_end_without_a_time_only_closes_the_group() {
    let mut e = member();
    e.handle(msg(2, 20, "hello"));
    e.handle(BackendEvent::GroupUpdated { info: info(true) });
    e.handle(msg(1, 40, "hm?"));
    assert_eq!(shown(&e), [(20, None), (40, None)]);
    assert_eq!((e.send_hold(&G), e.react_hold(&G)), (Some(Hold::Ended { server: false }), Some(Hold::Ended { server: false })));
    let c = e.channels_view(crate::HOME).categories.into_iter().flat_map(|k| k.channels).find(|c| c.group == G.to_base64()).unwrap();
    assert!(c.ended && !c.can_send);
    let p = e.chat_powers(&G);
    assert!(p.left && !p.send && !p.react, "no edit, delete or pin either");
    // Those "End group and delete messages" took out of it, too.
    let mut out = info(true);
    out.members.clear();
    e.handle(BackendEvent::GroupUpdated { info: out });
    assert_eq!(e.send_hold(&G), Some(Hold::Ended { server: false }));
}
