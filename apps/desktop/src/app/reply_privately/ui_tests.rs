//! Replying privately on the demo, in a headless window: from a message's
//! right-click, and back to the original from the quote. Who can be
//! answered, and what's sent, are core's (tests/it/private_reply.rs).

use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use crate::app::forward::ui_tests::{bounds, click, open, press, until};
use core::prelude::v1::test;
use guild_core::backend::{Backend, OutgoingMessage, RequestAnswer};

#[gpui_kit::test]
fn the_menu_answers_the_author_alone_and_the_quote_leads_back(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let general = cx.update(|_, cx| w.app.read(cx).selected_gid()).unwrap();
    let ada = w.demo.bots[0].clone();
    let at = w._runtime.block_on(ada.send_text(&general, "who wants my ticket?", None)).unwrap();
    let row = format!("message-{at}");
    until(cx, "Ada's message", |cx| bounds(cx, &row).is_some());
    let b = bounds(cx, &row).unwrap();
    press(cx, point(b.left() + px(300.), b.bottom() - px(4.)), MouseButton::Right);
    click(cx, "message-reply-privately");
    let (chat, target, menu) = cx.update(|_, cx| {
        let a = w.app.read(cx);
        (a.selected_gid(), a.reply.as_ref().map(|r| (r.target.group, r.target.sent_at)), a.copy_menu.is_some())
    });
    assert_eq!((chat, target, menu), (guild_core::ids::dm_group(&ada.me()), Some((general, at)), false));

    // The composer has the keys.
    cx.simulate_input("me please");
    cx.simulate_keystrokes("enter");
    let app = w.app.clone();
    let sent = |cx: &mut VisualTestContext| cx.update(|_, cx| app.read(cx).messages.last().filter(|m| m.body == "me please").cloned());
    until(cx, "sent, and the reply closed", |cx| sent(cx).is_some_and(|m| m.sending.is_none()) && cx.update(|_, cx| app.read(cx).reply.is_none()));
    let m = sent(cx).unwrap();
    let from = m.quote.unwrap().from.expect("where it's from");
    assert!(from.name.contains("general"), "{}", from.name);

    let quote = format!("quote-of-{}", m.sent_at);
    until(cx, "its quote", |cx| bounds(cx, &quote).is_some());
    assert!(bounds(cx, "quote-from").is_some());
    click(cx, &quote);
    until(cx, "the original", |cx| cx.update(|_, cx| app.read(cx).selected_gid()) == Some(general) && bounds(cx, &row).is_some());
    assert!(cx.update(|_, cx| app.read(cx).flash.as_ref().is_some_and(|(r, _)| r.sent_at == at)), "and it's marked");
}

/// To somebody never written to there's a composer at once. Should they
/// write while we type, theirs is a request: it stands where the composer
/// was, and what we typed and the message it answers are there again once
/// it's accepted.
#[gpui_kit::test]
fn their_request_keeps_what_we_were_typing(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let general = cx.update(|_, cx| w.app.read(cx).selected_gid()).unwrap();
    // Linus: the demo has accepted the others.
    let (linus, me) = (w.demo.vanilla.clone(), w.demo.you.me());
    let says = |to: &GroupId, body: &str| w._runtime.block_on(linus.send(to, OutgoingMessage { body: body.into(), ..Default::default() })).unwrap();
    let at = says(&general, "who wants my ticket?");
    let (app, chat) = (w.app.clone(), guild_core::ids::dm_group(&linus.me()).unwrap());
    let row = format!("message-{at}");
    until(cx, "his message", |cx| bounds(cx, &row).is_some());
    cx.update(|window, cx| app.update(cx, |a, cx| a.debug_reply_privately("who wants my ticket?", window, cx)));
    let request = |cx: &mut VisualTestContext| cx.update(|_, cx| app.read(cx).current_channel().map(|c| c.request));
    let typed = |cx: &mut VisualTestContext| cx.update(|_, cx| app.read(cx).composer.read(cx).value().to_string());
    until(cx, "a composer, with the reply", |cx| request(cx) == Some(false) && bounds(cx, "reply-line").is_some());
    cx.simulate_input("me please");
    assert_eq!(typed(cx), "me please");

    says(&guild_core::ids::dm_group(&me).unwrap(), "psst");
    until(cx, "his request", |cx| request(cx) == Some(true) && bounds(cx, "reply-line").is_none());
    assert_eq!(typed(cx), "me please");
    w._runtime.block_on(w.demo.you.answer_request(&chat, RequestAnswer::Accept)).unwrap();
    until(cx, "the composer again, with the reply", |cx| request(cx) == Some(false) && bounds(cx, "reply-line").is_some());
    assert_eq!(typed(cx), "me please");
}
