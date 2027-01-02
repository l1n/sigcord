//! The channel editor's kinds are core's (guild_core::channel_editor, the
//! phone's too): Discord's six, one at a time, each drawn, each picked
//! back as what it is. The editor used to list its own, in its own order.

use super::*;
use guild_core::manifest::ChannelKind;

#[gpui_kit::test]
fn the_channel_editor_offers_cores_kinds(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let form = s.update(|a, w, cx| crate::forms::open_create_channel(cx.entity(), a, w, cx)).expect("a server is open");
    s.draw();
    let read = |s: &Sweep| s.vcx().update(|_, cx| form.read(cx).key());
    assert_eq!(read(&s), "text", "a new channel starts as Text");
    let keys: Vec<String> = guild_core::channel_editor::kind_choices("text").into_iter().map(|c| c.key).collect();
    assert_eq!(keys, ["text", "voice", "forum", "announcement", "stage", "media"]);
    for k in keys {
        doing(format!("picking {k}"));
        s.vcx().update(|_, cx| {
            form.update(cx, |f, cx| {
                f.set_key(&k);
                cx.notify()
            })
        });
        s.draw();
        assert_eq!(read(&s), k);
    }
}

/// A new channel's category is core's pick for its kind until one is picked;
/// then, or from a category's own "+", it stays, as Discord's does.
#[gpui_kit::test]
fn a_new_channels_category_goes_with_its_kind(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let form = s.update(|a, w, cx| crate::forms::open_create_channel(cx.entity(), a, w, cx)).expect("a server is open");
    let app = s.app();
    let shelves: Vec<_> = s.cx.read(|cx| app.read(cx).tree().categories.iter().filter_map(guild_core::admin_view::Shelf::of).collect());
    let pick = |kind: ChannelKind| guild_core::admin_view::default_category(&shelves, kind).map(String::from);
    let (chat, voice) = (pick(ChannelKind::Text), pick(ChannelKind::Voice));
    assert!(chat.is_some() && voice.is_some() && chat != voice, "the demo has a category for each");
    let set = |s: &Sweep, f: &dyn Fn(&mut crate::forms::ChannelForm)| {
        s.vcx().update(|_, cx| {
            form.update(cx, |form, _| {
                f(form);
                form.category.clone()
            })
        })
    };
    assert_eq!(set(&s, &|_| ()), chat);
    assert_eq!(set(&s, &|f| f.set_key("voice")), voice);
    assert_eq!(set(&s, &|f| f.set_key("forum")), chat);
    assert_eq!(set(&s, &|f| f.set_category(chat.clone())), chat);
    assert_eq!(set(&s, &|f| f.set_key("stage")), chat, "picked: it stays");
    assert_eq!(set(&s, &|f| f.set_category(None)), None);
    assert_eq!(set(&s, &|f| f.set_key("voice")), None, "so does none");
}

/// The composers' placeholders are core's (`app_words::placeholder`, the
/// phone's too): "Message #general", "Message @Ada" in a 1:1 chat, a plain
/// group's name, a thread's. The channel's box said only "Message", and a
/// thread's "Message the thread".
#[gpui_kit::test]
fn the_composers_say_cores_words(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let said = |s: &Sweep, input: Entity<message_box::MessageBox>| s.vcx().update(|_, cx| input.read(cx).presentation().placeholder().to_string());
    let read = |s: &Sweep| {
        let app = s.app();
        move |s: &Sweep| s.cx.read(|cx| app.read(cx).composer.clone())
    };
    s.draw();
    assert_eq!(said(&s, read(&s)(&s)), "Message #general");

    // A thread on a message of ours: its name, as the phone says it.
    let you = s.demo.you.clone();
    let app = s.app();
    let general = s.cx.read(|cx| app.read(cx).selected_gid()).expect("#general");
    s.runtime.block_on(you.send_text(&general, "who's up for a picnic?", None)).unwrap();
    s.until("our message", |a| a.debug_ref_containing("picnic").is_some());
    let root = s.cx.read(|cx| app.read(cx).debug_ref_containing("picnic")).unwrap();
    let id = s.runtime.block_on(you.create_thread(&root, "Saturday picnic")).unwrap();
    s.update(|a, w, cx| a.debug_open_thread(&id, w, cx));
    s.draw();
    let thread = s.cx.read(|cx| app.read(cx).thread.as_ref().map(|t| t.composer.clone())).expect("the thread is open");
    assert_eq!(said(&s, thread), "Message Saturday picnic");

    // Home: a 1:1 chat, then a plain group.
    let ada = s.demo.bots[0].me();
    s.update(|a, _, cx| a.open_dm_with(ada, cx));
    s.until("Ada's chat", |a| a.current_channel().is_some_and(|c| c.kind == "dm"));
    s.draw();
    assert_eq!(said(&s, read(&s)(&s)), "Message @Ada");
    s.update(|a, _, cx| {
        a.select_server(HOME.into(), cx);
        a.debug_select_channel("Family", cx);
    });
    s.until("Family", |a| a.current_channel().is_some_and(|c| c.name == "Family"));
    s.draw();
    assert_eq!(said(&s, read(&s)(&s)), "Message Family");
}
