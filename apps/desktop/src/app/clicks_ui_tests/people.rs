//! Who reacted (app/people.rs): a right-click on a reaction opens the
//! list on it, each row a person whose card a click opens; the message's
//! menu has View Reactions.

use super::*;

#[gpui_kit::test]
fn a_reactions_right_click_lists_who_and_a_row_opens_their_card(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let g = s.cx.read(|cx| s.app().read(cx).selected_gid()).expect("a chat");
    let (ada, grace) = (&s.demo.bots[0], &s.demo.bots[1]);
    let at = s.runtime.block_on(ada.send_text(&g, "who is up", None)).unwrap();
    let r = MessageRef { group: g, author: ada.me(), sent_at: at };
    let unicode = |e: &str| guild_core::ReactionEmoji::Unicode(e.into());
    s.runtime.block_on(async {
        until_has(grace, &r).await;
        ada.react(&r, unicode("🔥"), true).await.unwrap();
        grace.react(&r, unicode("👀"), true).await.unwrap();
    });
    s.until("both reactions", |a| a.messages.last().is_some_and(|m| m.sent_at == at && m.reactions.len() == 2));
    s.settle();
    let ada_id = ada.me().0;
    let grace_id = grace.me().0;
    s.update(|a, w, cx| a.debug_open_reactors(w, cx));
    s.settle();
    let row = |s: &Sweep, id: &str| s.vcx().debug_bounds(Box::leak(format!("person-row-{id}").into_boxed_str()));
    // All: both, by id.
    assert!(row(&s, &format!("{ada_id}-0")).is_some() && row(&s, &format!("{grace_id}-1")).is_some());
    // No taller than its two rows, and the same on every tab.
    let tall = |s: &Sweep| s.vcx().debug_bounds("people-rows").unwrap().size.height;
    let rows = tall(&s);
    assert!(rows < px(100.), "{rows:?}");
    // One emoji's tab: only hers.
    let tab = s.vcx().debug_bounds("people-tab-2").expect("the second emoji's tab");
    s.click(Scene::General, tab.center());
    s.settle();
    assert!(row(&s, &format!("{ada_id}-0")).is_none());
    assert_eq!(tall(&s), rows);
    let hers = row(&s, &format!("{grace_id}-0")).expect("Grace's row");
    s.click(Scene::General, hers.center());
    s.settle();
    assert_eq!(s.cx.read(|cx| s.app().read(cx).user_card.as_ref().map(|c| c.0.clone())), Some(grace_id), "her card");
    assert!(!s.asking(), "the list made way");
}

async fn until_has(c: &guild_core::Client, r: &MessageRef) {
    let start = Instant::now();
    while !c.messages(&r.group, 20, None).iter().any(|m| m.sent_at == r.sent_at) {
        assert!(start.elapsed() < Duration::from_secs(20), "the message arrives");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
