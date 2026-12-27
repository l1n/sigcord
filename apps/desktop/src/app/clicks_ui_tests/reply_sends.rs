//! A sticker or a GIF picked while the composer says "Replying to" goes in
//! reply, and that closes once core has it; refused, it stays
//! (app/reply_sends.rs).

use super::*;
use guild_core::Sticker;

fn replying(s: &Sweep) -> Option<MessageRef> {
    let app = s.app();
    s.cx.read(|cx| app.read(cx).reply.as_ref().map(|r| r.target.clone()))
}

fn reply_to(s: &Sweep, to: &MessageRef) {
    s.update(|a, _, cx| {
        a.reply = Some(Reply { target: to.clone(), author_name: "You".into(), text: "owl or moth?".into() });
        cx.notify();
    });
    s.draw();
}

#[gpui_kit::test]
fn a_sticker_or_a_gif_goes_in_reply(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let (you, ada, sid) = (s.demo.you.clone(), s.demo.bots[0].clone(), s.demo.server.clone());
    let g = you.manifest(&sid).unwrap().channels.iter().find(|c| c.name == "general").unwrap().group.id;
    let (to, sticker, found, saved) = s.runtime.block_on(async {
        let asked = you.send_text(&g, "owl or moth?", None).await.unwrap();
        let stickers = vec![(guild_core::png::draw_emoji(64, 0x8E6E53, guild_core::png::Face::Eyes), "🦉".into())];
        let pack = you.backend().upload_sticker_pack(guild_core::StickerUpload { title: "Birds".into(), author: "You".into(), stickers, cover: None }).await.unwrap();
        let found = you.search_gifs("", 0).await.unwrap().remove(0);
        let saved = you.save_found_gif(&found).await.unwrap().id;
        (MessageRef { group: g, author: you.me(), sent_at: asked }, Sticker { pack, sticker_id: 0, emoji: "🦉".into() }, found, saved)
    });
    let sends: [(&str, Box<dyn Fn(&mut GuildApp, &mut Context<GuildApp>)>); 3] = [
        ("the sticker", Box::new(move |a, cx| a.send_sticker(sticker.clone(), cx))),
        ("the saved GIF", Box::new(move |a, cx| a.send_gif(saved.clone(), cx))),
        ("the found GIF", Box::new(move |a, cx| a.send_found_gif(found.clone(), cx))),
    ];
    let replies = || you.messages(&g, 50, None).iter().filter(|m| m.is_me && m.quote.as_ref().is_some_and(|q| q.sent_at == to.sent_at)).count();
    for (i, (what, send)) in sends.iter().enumerate() {
        reply_to(&s, &to);
        s.update(|a, _, cx| send(a, cx));
        s.until(what, |a| a.reply.is_none());
        assert_eq!(replies(), i + 1, "{what} quotes it");
    }

    // /giphy opens the picker, and the one picked is the reply.
    reply_to(&s, &to);
    s.update(|a, window, cx| {
        a.composer.update(cx, |b, cx| b.set_value("/giphy owl", window, cx));
        a.send(window, cx);
    });
    s.until("the picker", |a| a.composer_picker.is_some());
    assert_eq!(replying(&s).as_ref(), Some(&to));

    // Timed out: each is refused, and the reply stays.
    s.runtime.block_on(you.transfer_ownership(&sid, &ada.me())).unwrap();
    s.until("Ada owns it", |_| ada.manifest(&sid).is_some_and(|m| m.owner == ada.me()));
    s.runtime.block_on(ada.timeout_member(&sid, &you.me(), Some(notify::now_ms() + 3_600_000))).unwrap();
    s.until("we're timed out", |a| a.my_timeout().is_some());
    reply_to(&s, &to);
    for (what, send) in &sends {
        s.update(|a, _, cx| {
            a.notice = None;
            send(a, cx);
        });
        s.until("core's refusal", |a| a.notice.as_ref().is_some_and(|n| n.0.contains("timed out")));
        assert_eq!(replying(&s).as_ref(), Some(&to), "{what}");
    }
    assert_eq!(replies(), sends.len(), "none of them went");
}

/// A reply that couldn't be sent: a click on the line of what it answers
/// goes there, not to the reply. (The phone's failed_reply_test.dart.)
#[gpui_kit::test]
fn a_failed_replys_line_goes_to_what_it_answers(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let you = s.demo.you.clone();
    let g = s.see(|a| a.selected_gid()).unwrap();
    for after in [2, 90] {
        let asked = s.runtime.block_on(async {
            let asked = you.send_text(&g, "owl or moth?", None).await.unwrap();
            for i in 0..after {
                you.send_text(&g, &format!("line {i}"), None).await.unwrap();
            }
            asked
        });
        let to = MessageRef { group: g, author: you.me(), sent_at: asked };
        reply_to(&s, &to);
        s.demo.network.fail_sends(&you.me(), 1);
        s.update(|a, w, cx| a.debug_send_text("moth", w, cx));
        s.until("it didn't go", |a| a.messages.last().is_some_and(|m| m.body == "moth" && m.sending.as_ref().is_some_and(|x| x.failed())));
        let reply = s.see(|a| a.messages.last().unwrap().sent_at);
        s.draw();
        s.draw();
        let line = s.vcx().debug_bounds(Box::leak(format!("quote-of-{reply}").into_boxed_str())).expect("its line");
        s.vcx().simulate_click(line.origin + point(px(70.), line.size.height / 2.), Modifiers::default());
        assert_eq!(s.see(|a| a.flash.as_ref().map(|f| f.0.clone())), Some(to));
        s.update(|a, _, cx| a.jumps.want = { cx.notify(); Some(unread::Want::Bottom) });
        s.runtime.block_on(async { you.discard_send(&g, reply) }).unwrap();
        s.until("it's gone", |a| a.messages.last().is_some_and(|m| m.sent_at != reply));
    }
}
