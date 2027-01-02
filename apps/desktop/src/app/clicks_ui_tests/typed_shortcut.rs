//! `+:emoji:` and `s/old/new` typed in the composer, and the emoji
//! suggestions `:` opens there (app/emoji_suggest.rs), by the keyboard and
//! the mouse. The rules are core's (guild-core's tests/it/typed_shortcut.rs).

use super::*;

impl Sweep {
    /// Type into the composer as a keyboard does.
    fn type_keys(&self, text: &str) {
        self.update(|a, w, cx| a.composer.update(cx, |s, cx| s.focus(w, cx)));
        self.vcx().simulate_input(text);
        self.draw();
    }

    pub(super) fn key(&self, key: &str) {
        self.vcx().simulate_keystrokes(key);
        self.draw();
    }

    pub(super) fn box_text(&self) -> String {
        let app = self.app();
        self.cx.read(|cx| app.read(cx).composer.read(cx).value().to_string())
    }

    /// Type into the open thread's composer as a keyboard does.
    pub(super) fn type_in_thread(&self, text: &str) {
        self.update(|a, w, cx| a.thread.as_ref().expect("a thread").composer.clone().update(cx, |s, cx| s.focus(w, cx)));
        self.vcx().simulate_input(text);
        self.draw();
    }

    pub(super) fn thread_text(&self) -> String {
        let app = self.app();
        self.cx.read(|cx| app.read(cx).thread.as_ref().map(|t| t.composer.read(cx).value().to_string())).unwrap_or_default()
    }

    /// Ada says `says`, with a thread on it, opened.
    pub(super) fn open_thread_on(&self, says: &str) {
        self.ada_says(says);
        let app = self.app();
        let root = self.cx.read(|cx| app.read(cx).debug_ref_containing(says)).unwrap();
        let id = self.runtime.block_on(self.demo.you.create_thread(&root, "Picnic")).unwrap();
        self.update(|a, w, cx| a.debug_open_thread(&id, w, cx));
        self.until("the thread", |a| a.thread.as_ref().is_some_and(|t| t.messages.len() == 1));
    }

    fn suggested(&self) -> Vec<String> {
        let app = self.app();
        self.cx.read(|cx| app.read(cx).emoji_popup.iter().flat_map(|p| p.list.iter().map(|s| s.label.clone())).collect())
    }

    fn ada_says(&self, text: &str) {
        let app = self.app();
        let g = self.cx.read(|cx| app.read(cx).selected_gid()).expect("a chat");
        self.runtime.block_on(self.demo.bots[0].send_text(&g, text, None)).unwrap();
        self.until("Ada's message", |a| a.messages.last().is_some_and(|m| m.body == text));
    }
}

fn ours(m: &MessageView) -> Vec<String> {
    m.reactions.iter().filter(|r| r.me).map(|r| r.label.clone()).collect()
}

#[gpui_kit::test]
fn a_typed_reaction_is_suggested_picked_and_sent(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.ada_says("the roof is open");
    let posted = s.cx.read(|cx| s.app().read(cx).messages.len());

    s.type_keys("+:t");
    assert!(s.suggested().is_empty(), "two letters first");
    s.type_keys("ada");
    assert_eq!(s.suggested()[0], ":tada:");
    s.key("enter");
    assert_eq!(s.box_text(), "+🎉 ", "Enter picks it, and sends nothing yet");
    assert!(s.suggested().is_empty());
    s.key("enter");
    s.until("the reaction", |a| a.messages.last().is_some_and(|m| ours(m) == ["🎉"]));
    assert_eq!(s.box_text(), "");

    // The server's own, clicked in the list a plain colon opens too.
    s.type_keys("+:owl_ey");
    assert_eq!(s.suggested()[0], ":owl_eyes:");
    let at = s.vcx().debug_bounds("emoji-suggestion-0").expect("the first row").center();
    let mut v = s.vcx();
    v.simulate_event(hover(at));
    v.simulate_event(press(at));
    v.simulate_event(release(at));
    s.draw();
    assert_eq!(s.box_text(), "+:owl_eyes: ");
    s.key("enter");
    s.until("both", |a| a.messages.last().is_some_and(|m| ours(m).len() == 2));
    assert_eq!(s.cx.read(|cx| s.app().read(cx).messages.len()), posted, "nothing was posted");

    // In the middle of a message: arrows move, Esc closes and keeps the text.
    s.type_keys("nice :fire");
    let first = s.suggested();
    s.key("down");
    s.key("tab");
    assert!(s.box_text().starts_with("nice ") && !s.box_text().contains(":fire "), "the second of {first:?}: {}", s.box_text());
    s.update(|a, w, cx| a.composer_clear(w, cx));
    s.type_keys(":fire");
    s.key("escape");
    assert_eq!((s.suggested().len(), s.box_text().as_str()), (0, ":fire"));
}

#[gpui_kit::test]
fn a_typed_replacement_edits_and_a_refusal_keeps_the_text(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.type_keys("teh roof");
    s.key("enter");
    s.until("sent", |a| a.messages.last().is_some_and(|m| m.body == "teh roof" && m.sending.is_none()));
    s.type_keys("s/teh/the");
    s.key("enter");
    s.until("edited", |a| a.messages.last().is_some_and(|m| m.body == "the roof" && m.edited));
    assert_eq!(s.box_text(), "");

    s.type_keys("s/teh/the");
    s.key("enter");
    s.until("core's words", |a| a.notice.as_ref().is_some_and(|n| n.0 == guild_core::typed_shortcut::not_in_it("teh")));
    assert_eq!(s.box_text(), "s/teh/the", "back to fix");
    s.update(|a, w, cx| a.composer_clear(w, cx));
    s.type_keys("s/foo");
    s.key("enter");
    s.until("a path goes as typed", |a| a.messages.last().is_some_and(|m| m.body == "s/foo"));
}

#[gpui_kit::test]
fn a_threads_composer_acts_in_the_thread(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.open_thread_on("picnic?");
    s.ada_says("in the channel, later");
    s.type_in_thread("+:tada");
    assert_eq!(s.suggested()[0], ":tada:");
    s.key("enter");
    assert_eq!(s.thread_text(), "+🎉 ");
    s.key("enter");
    s.until("on its first message", |a| a.thread.as_ref().is_some_and(|t| t.messages.len() == 1 && ours(&t.messages[0]) == ["🎉"]));
    assert!(s.cx.read(|cx| ours(s.app().read(cx).messages.last().unwrap()).is_empty()));
}

/// Ordinary words that happen to have the shape: refused, nothing is lost.
#[gpui_kit::test]
fn he_slash_they_refused_keeps_what_was_typed(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.type_keys("a message of mine");
    s.key("enter");
    s.until("sent", |a| a.messages.last().is_some_and(|m| m.body == "a message of mine" && m.sending.is_none()));
    let refusal = guild_core::typed_shortcut::not_in_it("he");
    s.type_keys("s/he/they, whichever");
    s.key("enter");
    s.until("core's words", |a| a.notice.as_ref().is_some_and(|n| n.0 == refusal));
    assert_eq!(s.box_text(), "s/he/they, whichever");
    assert_eq!(s.cx.read(|cx| s.app().read(cx).messages.last().unwrap().body.clone()), "a message of mine");
    s.update(|a, w, cx| a.composer_clear(w, cx));

    s.open_thread_on("picnic?");
    s.type_in_thread("s/he/they, whichever");
    s.key("enter");
    s.until("core's words again", |a| a.notice.as_ref().is_some_and(|n| n.0 == guild_core::typed_shortcut::NOTHING_TO_EDIT.text()));
    assert_eq!(s.thread_text(), "s/he/they, whichever");
    assert_eq!(s.cx.read(|cx| s.app().read(cx).thread.as_ref().unwrap().messages.len()), 1);
}

#[gpui_kit::test]
fn a_threads_composer_has_the_channels_lists(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.open_thread_on("picnic?");
    s.type_in_thread("/shr");
    assert!(s.cx.read(|cx| s.app().read(cx).slash.is_some()));
    s.key("enter");
    assert_eq!(s.thread_text(), "/shrug ");
    s.type_in_thread("ok");
    s.key("enter");
    s.until("in the thread", |a| a.thread.as_ref().is_some_and(|t| t.messages.last().is_some_and(|m| m.body.starts_with("ok ¯"))));

    s.type_in_thread("hi @Ad");
    assert!(s.cx.read(|cx| s.app().read(cx).mention.is_some()));
    s.key("tab");
    assert_eq!(s.thread_text(), "hi @Ada ");
    s.key("enter");
    s.until("a mention", |a| a.thread.as_ref().is_some_and(|t| t.messages.last().is_some_and(|m| m.body == "hi @Ada" && m.spans.iter().any(|x| x.mention.is_some()))));

    // Its list is its own: Esc closes it, and the channel's Enter sends.
    s.type_in_thread(":fire");
    assert!(!s.suggested().is_empty());
    s.type_keys("in the channel");
    s.key("enter");
    s.until("sent in the channel", |a| a.messages.last().is_some_and(|m| m.body == "in the channel"));
    assert_eq!(s.thread_text(), ":fire");
}

/// New Post's message has the composer's "@" and ":" lists, and not "/".
#[gpui_kit::test]
fn a_new_posts_message_has_the_lists(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let app = s.app();
    let (sid, cid, g) = s.cx.read(|cx| {
        let a = app.read(cx);
        let ch = a.current_channel().unwrap();
        (guild_core::ServerId(a.selected_server.clone()), guild_core::ChannelId(ch.id.clone()), a.selected_gid().unwrap())
    });
    s.runtime.block_on(s.demo.you.edit_channel(&sid, &cid, guild_core::client::ChannelEdit { forum: Some(true), ..Default::default() })).unwrap();
    s.until("the forum", |a| a.current_channel().is_some_and(|c| c.kind == "forum"));
    s.update(|a, w, cx| a.debug_new_post(w, cx));
    s.draw();
    s.vcx().simulate_input("Eggs");
    let b = s.vcx().debug_bounds("post-body").expect("the message's box");
    s.vcx().simulate_click(b.center(), Modifiers::default());
    s.draw();
    s.vcx().simulate_input("/");
    s.draw();
    assert!(!s.cx.read(|cx| app.read(cx).slash.is_some()), "a post starts with a message");
    s.key("backspace");
    s.vcx().simulate_input(":tada");
    s.draw();
    assert_eq!(s.suggested()[0], ":tada:");
    s.key("enter");
    s.vcx().simulate_input("@ada");
    s.draw();
    assert!(s.cx.read(|cx| app.read(cx).mention.is_some()));
    s.key("escape");
    assert!(s.vcx().debug_bounds("post-body").is_some(), "Escape closed the list alone");
    s.vcx().simulate_input(" @ada");
    s.draw();
    s.key("enter");
    let ok = s.vcx().debug_bounds("post-ok").expect("Post");
    s.vcx().simulate_click(ok.center(), Modifiers::default());
    s.draw();
    let you = s.demo.you.clone();
    s.until("the post", |_| !you.threads(&g).is_empty());
    let post = &you.threads(&g)[0];
    assert_eq!(post.name, "Eggs");
    let first = &you.thread_messages(&sid, &post.id)[0];
    assert!(first.body.contains("🎉 @ada @Ada"), "{}", first.body);
    assert!(first.spans.iter().any(|x| x.mention.is_some()), "Ada is mentioned");
}
