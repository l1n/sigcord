//! The ⊕ menu's Contact (docs/design/contact-cards.md): someone from the
//! list, or typed in; what's ticked is what the preview shows and what goes.

use super::data_storage::{click, until_drawn, wait};
use super::*;
use guild_core::share_contact::Kind;

#[gpui_kit::test]
fn only_whats_ticked_goes(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.update(|a, _, cx| a.debug_plus_menu(cx));
    s.draw();
    until_drawn(&s, "plus-contact", true);
    let ada = s.demo.bots[0].me();
    // As the menu's row, for its handle.
    let form = s.vcx().update(|w, cx| s.app().update(cx, |a, cx| a.open_share_contact(paste::Stage::Channel, w, cx))).expect("a chat");
    wait(&s, "the people", || s.cx.read(|cx| form.read(cx).debug_people().iter().any(|p| p.aci == ada.0)));
    s.vcx().update(|w, cx| form.update(cx, |f, cx| f.pick(ada.clone(), w, cx)));
    wait(&s, "her card", || s.cx.read(|cx| form.read(cx).debug_view(cx).is_some()));
    let view = || s.cx.read(|cx| form.read(cx).debug_view(cx)).unwrap();
    let v = view();
    assert!(v.rows.iter().all(|r| !r.on) && v.refused.is_some(), "{v:?}");
    until_drawn(&s, "sc-tick-Number", true);

    // Nothing ticked: the button does nothing.
    let sent = |s: &Sweep| s.cx.read(|cx| s.app().read(cx).messages.iter().filter(|m| m.is_me && m.special.is_some()).count());
    let had = sent(&s);
    click(&s, "sc-send");
    assert!(view().refused.is_some() && s.asking());

    let at = s.vcx().debug_bounds("sc-tick-Number").unwrap();
    s.vcx().simulate_click(at.origin + point(px(8.), px(8.)), Modifiers::default());
    s.draw();
    let v = view();
    assert_eq!((v.preview.numbers.len(), v.preview.aci, v.photo, v.refused), (1, None, None, None));
    click(&s, "sc-send");
    s.until("it's sent", |a| a.messages.iter().any(|m| m.is_me && m.sending.is_none() && m.special.is_some()));
    assert_eq!(sent(&s), had + 1);
    s.settle();
    assert!(!s.asking(), "the dialog's gone");
    let card = s.cx.read(|cx| s.app().read(cx).messages.last().unwrap().special.as_ref().unwrap().contacts[0].clone());
    assert_eq!((card.numbers.len(), card.avatar), (1, None));
    assert!(v.rows.iter().any(|r| r.kind == Kind::Photo && !r.on), "she has a photo, and it stayed here");
}

/// Typed in, and Enter sends it.
#[gpui_kit::test]
fn someone_typed_in(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.update(|a, _, cx| a.debug_plus_menu(cx));
    s.draw();
    click(&s, "plus-contact");
    s.settle();
    assert!(s.asking(), "Contact opened");
    until_drawn(&s, "sc-type", true);
    click(&s, "sc-type");
    s.settle();
    s.vcx().simulate_input("Night Owls desk");
    s.vcx().simulate_keystrokes("enter");
    s.draw();
    assert!(s.asking(), "a name alone doesn't go");
    s.vcx().simulate_keystrokes("tab");
    s.vcx().simulate_input("555-0199");
    s.vcx().simulate_keystrokes("enter");
    s.until("it's there", |a| a.messages.last().and_then(|m| m.special.as_ref()).is_some_and(|x| x.contacts.iter().any(|c| c.name == "Night Owls desk" && c.numbers[0].value == "555-0199")));
}
