//! The ⊕ menu, the chat's and the open thread's (app/attach_menu.rs): a
//! file or a contact picked in the thread goes there; a poll can't, and
//! says why; and what goes without the reply being written says so.

use super::data_storage::{click, until_drawn, wait};
use super::*;

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sigcord-attach-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn picture(dir: &std::path::Path) -> PathBuf {
    let file = dir.join("owl.png");
    std::fs::write(&file, guild_core::png::draw_emoji(64, 0x8E6E53, guild_core::png::Face::Eyes)).unwrap();
    file
}

#[gpui_kit::test]
fn a_thread_has_a_menu_of_its_own(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.open_thread_on("owls?");
    s.draw();
    click(&s, "thread-attach");
    until_drawn(&s, "plus-upload", true);
    until_drawn(&s, "plus-contact", true);
    // A poll's row is there, off, with why.
    let poll = s.vcx().debug_bounds("plus-poll").expect("Create Poll");
    s.vcx().simulate_click(poll.center(), Modifiers::default());
    s.draw();
    assert!(!s.asking() && s.see(|a| a.composer_picker == Some(ComposerPicker::Plus(paste::Stage::Thread))));

    // The button closes it, and so does a press elsewhere.
    click(&s, "thread-attach");
    until_drawn(&s, "plus-upload", false);
    click(&s, "thread-attach");
    until_drawn(&s, "plus-upload", true);
    click(&s, "channel-composer");
    until_drawn(&s, "plus-upload", false);

    // A file waits above the thread's box, not the channel's.
    let dir = dir("thread");
    let file = picture(&dir);
    // (A press that closed it isn't what opens it again: some time later.)
    s.update(|a, _, _| a.composer_picker_closed = None);
    click(&s, "thread-attach");
    click(&s, "plus-upload");
    let picked = file.clone();
    s.cx.simulate_path_prompt_response(move |_| Some(vec![picked]));
    s.until("it waits", |a| a.thread.as_ref().is_some_and(|t| t.files.iter().any(|f| f.path == file)));
    assert!(s.see(|a| a.pending_files.is_empty()));
    s.update(|a, _, _| a.thread.as_mut().unwrap().files.clear());

    // A contact goes in the thread.
    click(&s, "thread-attach");
    click(&s, "plus-contact");
    s.settle();
    until_drawn(&s, "sc-type", true);
    click(&s, "sc-type");
    s.settle();
    s.vcx().simulate_input("Night Owls desk");
    s.vcx().simulate_keystrokes("tab");
    s.vcx().simulate_input("555-0199");
    s.vcx().simulate_keystrokes("enter");
    let card = |m: &MessageView| m.special.as_ref().is_some_and(|x| x.contacts.iter().any(|c| c.name == "Night Owls desk"));
    s.until("it's in the thread", |a| a.thread.as_ref().is_some_and(|t| t.messages.iter().any(card)));
    assert!(s.see(|a| !a.messages.iter().any(card)), "never in the channel");
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui_kit::test]
fn what_goes_without_the_reply_says_so(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.open_thread_on("owls?");
    let to = s.see(|a| a.debug_ref_containing("owls?")).unwrap();
    s.update(|a, _, cx| {
        a.close_thread(cx);
        a.reply = Some(Reply { target: to.clone(), author_name: "Ada".into(), text: "owls?".into() });
    });
    let line = |s: &Sweep| s.see(|a| a.reply_line(a.reply.as_ref().unwrap()).plain());
    assert_eq!(line(&s), "Replying to Ada: owls?");

    // What stands for the message is core's, whatever it is.
    let of = |s: &Sweep, f: &dyn Fn(&MessageView) -> bool| s.see(|a| Reply::to(to.clone(), a.messages.iter().find(|m| f(m)).unwrap()).line().plain());
    assert_eq!(of(&s, &|m| m.tag.is_some() && m.body.contains("waving")), "Replying to Dee: waving from the Discord side 👋 the bridge carries #general both ways", "not her host");
    s.update(|a, _, _| {
        let m = a.messages.iter_mut().find(|m| m.body == "owls?").unwrap();
        m.line = Some("■■■■?".into());
    });
    assert_eq!(of(&s, &|m| m.body == "owls?"), "Replying to Ada: ■■■■?");

    // A poll's dialog.
    s.update(|a, _, cx| a.debug_plus_menu(cx));
    click(&s, "plus-poll");
    until_drawn(&s, "poll-alone", true);
    s.vcx().simulate_keystrokes("escape");
    wait(&s, "it closes", || !s.asking());

    // View-once: the bar over the box, and the reply is there after.
    let dir = dir("once");
    let file = picture(&dir);
    s.update(|a, _, cx| {
        a.debug_stage_file(file, cx);
        a.view_once = true;
    });
    assert_eq!(line(&s), "View-once media can't be a reply. Your reply to Ada waits for your next message.");
    s.update(|a, w, cx| a.send(w, cx));
    let last = || s.see(|a| a.messages.iter().rev().take(3).map(|m| format!("{:?} at {} mine {} quotes {} once {} sending {:?}", m.body, m.sent_at, m.is_me, m.quote.is_some(), m.once.is_some(), m.sending)).collect::<Vec<_>>().join("; "));
    s.until_or("it went", |a| a.messages.last().is_some_and(|m| m.is_me && m.quote.is_none() && m.once.is_some()), last);
    assert_eq!(line(&s), "Replying to Ada: owls?");
    assert!(s.see(|a| a.reply.is_some()));
    // With no reply there's nothing to say.
    s.update(|a, _, cx| {
        a.reply = None;
        a.debug_plus_menu(cx);
    });
    click(&s, "plus-poll");
    s.settle();
    assert!(s.asking());
    until_drawn(&s, "poll-alone", false);
    let _ = std::fs::remove_dir_all(&dir);
}
