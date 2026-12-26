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

/// A channel deleted while its Signal group can't be changed: Home says
/// what's left (guild_core::unfinished), and Try Again there does it.
#[gpui_kit::test]
fn home_finishes_a_deleted_channel(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let you = s.demo.you.clone();
    let sid = s.cx.read(|cx| s.app().read(cx).server_id().unwrap());
    let memes = you.manifest(&sid).unwrap().channels.iter().find(|c| c.name == "memes").expect("#memes").clone();
    s.demo.network.trouble_groups(&you.me(), Some(GroupTrouble::Down));
    s.runtime.block_on(you.delete_channel(&sid, &memes.id)).unwrap();
    s.update(|a, _, cx| a.select_server(HOME.into(), cx));
    s.until("the card, with its button", |a| a.home.view.unfinished.as_ref().is_some_and(|v| v.retry.is_some()));
    s.draw();
    assert!(s.vcx().debug_bounds("still-being-removed").is_some());
    let button = s.vcx().debug_bounds("retry-removals").expect("Try Again");
    s.demo.network.trouble_groups(&you.me(), None);
    s.click(Scene::General, point(button.origin.x + px(20.), button.center().y));
    s.until("no card once it's done", |a| a.home.view.unfinished.is_none());
    assert!(s.demo.network.group(&memes.group.id).unwrap().members.is_empty());
}
