//! Someone kicked while Signal can't be reached: the member list says
//! they're still being removed (app/removing.rs), and its Try Again takes
//! them out. The words are core's (guild_core::removals).

use super::*;
use guild_core::mock::GroupTrouble;

#[gpui_kit::test]
fn try_again_takes_them_out(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let you = s.demo.you.clone();
    let (sid, grace) = s.cx.read(|cx| {
        let a = s.app().read(cx);
        (a.server_id().unwrap(), a.debug_member_aci("Grace").expect("Grace"))
    });
    s.demo.network.trouble_groups(&you.me(), Some(GroupTrouble::Down));
    s.runtime.block_on(you.kick(&sid, &grace)).unwrap();
    s.until("the card, with its button", |a| a.members_list().removing.as_ref().is_some_and(|v| v.retry.is_some()));
    s.draw();
    assert!(s.vcx().debug_bounds("still-being-removed").is_some());
    let button = s.vcx().debug_bounds("retry-removals").expect("Try Again");
    s.demo.network.trouble_groups(&you.me(), None);
    s.click(Scene::General, point(button.origin.x + px(20.), button.center().y));
    s.until("no card once they're out", |a| a.members_list().removing.is_none());
    s.draw();
    assert!(s.vcx().debug_bounds("still-being-removed").is_none());
}
