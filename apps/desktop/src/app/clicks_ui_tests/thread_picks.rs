//! The open thread's GIF, sticker and emoji buttons (app/composer_tools.rs):
//! what's picked there goes in the thread, as its box says, and the chat's
//! box and reply stay as they were.

use super::data_storage::{click, until_drawn};
use super::*;
use guild_core::Sticker;

fn typed(s: &Sweep) -> (String, String) {
    let app = s.app();
    s.cx.read(|cx| {
        let a = app.read(cx);
        (a.thread.as_ref().unwrap().composer.read(cx).value().to_string(), a.composer.read(cx).value().to_string())
    })
}

/// (A press that closed one isn't what opens it again: some time later.)
fn press_tool(s: &Sweep, id: &'static str) {
    s.update(|a, _, _| a.composer_picker_closed = None);
    click(s, id);
    until_drawn(s, "thread-picker", true);
}

#[gpui_kit::test]
fn what_a_threads_buttons_pick_goes_in_the_thread(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.open_thread_on("owls?");
    let you = s.demo.you.clone();
    let (sticker, found, saved) = s.runtime.block_on(async {
        let stickers = vec![(guild_core::png::draw_emoji(64, 0x8E6E53, guild_core::png::Face::Eyes), "🦉".into())];
        let pack = you.backend().upload_sticker_pack(guild_core::StickerUpload { title: "Birds".into(), author: "You".into(), stickers, cover: None }).await.unwrap();
        let found = you.search_gifs("", 0).await.unwrap().remove(0);
        let saved = you.save_found_gif(&found).await.unwrap().id;
        (Sticker { pack, sticker_id: 0, emoji: "🦉".into() }, found, saved)
    });

    // An emoji: in the thread's box, which has the keyboard again.
    press_tool(&s, "thread-emoji");
    s.vcx().simulate_input("pizza");
    s.draw();
    s.vcx().simulate_keystrokes("enter");
    s.draw();
    assert_eq!(typed(&s), ("🍕".to_string(), String::new()));
    until_drawn(&s, "thread-picker", false);
    // Its key opens it from there too, and its Esc goes back.
    s.vcx().simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-e" } else { "ctrl-e" });
    s.draw();
    assert!(s.see(|a| a.composer_picker == Some(ComposerPicker::Emoji(paste::Stage::Thread))));
    s.vcx().simulate_keystrokes("escape");
    s.draw();
    s.vcx().simulate_input("!");
    assert_eq!(typed(&s), ("🍕!".to_string(), String::new()));

    // Then what goes at once, replying to Ada in the thread, and in the
    // chat to something else.
    let id = s.see(|a| a.thread.as_ref().unwrap().id.clone());
    let (ada, sid) = (s.demo.bots[0].clone(), s.demo.server.clone());
    s.runtime.block_on(ada.send_in_thread(&sid, &id, "a moth, surely", None)).unwrap();
    s.until("Ada's", |a| a.thread.as_ref().unwrap().messages.len() == 2);
    let chat = s.see(|a| a.debug_ref_containing("owls?")).unwrap();
    let theirs = s.see(|a| a.thread.as_ref().and_then(|t| a.message_ref(&t.messages[1]))).unwrap();
    let sends: [(&'static str, Box<dyn Fn(&mut GuildApp, &mut Context<GuildApp>)>); 3] = [
        ("thread-stickers", Box::new(move |a, cx| a.send_sticker(sticker.clone(), cx))),
        ("thread-gifs", Box::new(move |a, cx| a.send_gif(saved.clone(), cx))),
        ("thread-gifs", Box::new(move |a, cx| a.send_found_gif(found.clone(), cx))),
    ];
    for (i, (tool, send)) in sends.iter().enumerate() {
        s.update(|a, _, _| {
            a.reply = Some(Reply { target: chat.clone(), author_name: "Ada".into(), text: "owls?".into() });
            a.thread.as_mut().unwrap().reply = Some(Reply { target: theirs.clone(), author_name: "Ada".into(), text: "owls?".into() });
        });
        press_tool(&s, tool);
        s.update(|a, _, cx| send(a, cx));
        s.until("it's there", |a| a.thread.as_ref().is_some_and(|t| t.messages.len() == 3 + i));
        s.until("the thread's reply is done with", |a| a.thread.as_ref().is_some_and(|t| t.reply.is_none()));
        assert!(s.see(|a| {
            let m = a.thread.as_ref().unwrap().messages.last().unwrap();
            a.reply.is_some() && m.quote.as_ref().is_some_and(|q| q.sent_at == theirs.sent_at) && !a.messages.iter().any(|x| x.sent_at == m.sent_at)
        }));
        until_drawn(&s, "thread-picker", false);
    }

    // Closed with a panel open, it takes it along.
    press_tool(&s, "thread-stickers");
    s.update(|a, _, cx| a.close_thread(cx));
    assert!(s.see(|a| a.composer_picker.is_none()));
}

/// While slowmode counts down, what goes at once can't be opened, from
/// either box; an emoji goes in the words.
#[gpui_kit::test]
fn slowmode_leaves_the_emoji(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.open_thread_on("owls?");
    let (g, sid, you) = (s.see(|a| a.selected_gid()).unwrap(), s.demo.server.clone(), s.demo.you.clone());
    // Ours has no slowmode: we run the server. Counted here as a member's.
    let channel = you.manifest(&sid).unwrap().channels.iter().find(|c| c.group.id == g).unwrap().id.clone();
    s.runtime.block_on(you.edit_channel(&sid, &channel, guild_core::client::ChannelEdit { slowmode: Some(3600), ..Default::default() })).unwrap();
    s.until("slowmode", |a| a.current_channel().is_some_and(|c| c.slowmode == 3600));
    // Kept so each time the channels are read again, which any message does.
    let wait = Rc::new(Cell::new(0));
    let count = {
        let wait = wait.clone();
        move |a: &mut GuildApp| a.tree.categories.iter_mut().flat_map(|c| c.channels.iter_mut()).filter(|c| c.slowmode > 0).for_each(|c| c.slowmode_wait = wait.get())
    };
    let (app, again) = (s.app(), count.clone());
    let _kept = s.cx.update(|cx| cx.observe(&app, move |app, cx| app.update(cx, |a, _| again(a))));
    for (at, gifs, emoji) in [(paste::Stage::Channel, "gifs", "emoji"), (paste::Stage::Thread, "thread-gifs", "thread-emoji")] {
        let hold = |s: &Sweep, on: bool| {
            wait.set(if on { 3000 } else { 0 });
            s.update(|a, _, cx| {
                a.composer_picker_closed = None;
                count(a);
                cx.notify();
            })
        };
        hold(&s, true);
        // The channels are read again, as by any message elsewhere.
        let read = s.see(|a| a.tree_at);
        s.ada_posts("memes", "meanwhile", 1);
        s.until("read again", |a| a.tree_at != read);
        click(&s, gifs);
        assert!(s.see(|a| a.composer_picker.is_none()), "{gifs}");
        click(&s, emoji);
        assert!(s.see(|a| a.composer_picker == Some(ComposerPicker::Emoji(at))), "{emoji}");
        s.update(|a, _, _| a.composer_picker = None);
        hold(&s, false);
        click(&s, gifs);
        assert!(s.see(|a| a.composer_picker == Some(ComposerPicker::Gifs(at))), "{gifs}");
        // It began while it was open.
        hold(&s, true);
        s.draw();
        assert!(s.see(|a| a.composer_picker.is_none()));
        hold(&s, false);
    }
}
