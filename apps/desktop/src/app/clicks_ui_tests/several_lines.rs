//! The message boxes take several lines (app/message_box.rs), in a channel,
//! a thread and an edit: Shift+Enter and a paste add lines, Enter sends or
//! saves them all, the box shows them and the lists work on any of them.

use super::*;
use crate::app::message_box::MessageBox;

/// What an edit opens on: indentation, a blank line, a list, a code block,
/// formatting, a mention.
fn lines(aci: &str) -> String {
    format!("    Plan for <@{aci}>:\n\n- **eggs**\n    - milk\n```\nlet x;\nlet y;\n```\n\\*end\\*")
}

impl Sweep {
    fn text_of(&self, input: &Entity<MessageBox>) -> String {
        self.cx.read(|cx| input.read(cx).value().to_string())
    }

    fn height(&self, selector: &'static str) -> f32 {
        f32::from(self.vcx().debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is drawn")).size.height)
    }

    fn paste(&self, text: &str) {
        self.vcx().write_to_clipboard(ClipboardItem::new_string(text.into()));
        self.vcx().simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" });
        self.draw();
    }

    fn type_here(&self, text: &str) {
        self.vcx().simulate_input(text);
        self.draw();
    }

    /// Edit our newest message, as ↑ in the empty composer does.
    fn edit_last(&self) -> Entity<MessageBox> {
        self.update(|a, w, cx| a.debug_edit_last_own(w, cx));
        self.draw();
        let app = self.app();
        self.cx.read(|cx| app.read(cx).editing.as_ref().map(|e| e.input.clone())).expect("a message of ours")
    }
}

#[gpui_kit::test]
fn shift_enter_and_a_paste_add_lines_and_enter_sends_them(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.update(|a, w, cx| a.composer.update(cx, |c, cx| c.focus(w, cx)));
    let one = s.height("channel-composer");
    assert_eq!(one, 40., "a one-line box beside its buttons, no taller");
    s.type_here("  one");
    s.key("shift-enter");
    s.key("shift-enter");
    s.type_here("two");
    assert_eq!(s.box_text(), "  one\n\ntwo");
    assert!(s.height("channel-composer") > one + 30., "three lines are drawn");
    s.paste("\nthree\nfour");
    assert_eq!(s.box_text(), "  one\n\ntwo\nthree\nfour");
    s.key("enter");
    assert_eq!(s.box_text(), "");
    s.until("the message", |a| a.messages.last().is_some_and(|m| m.source == "  one\n\ntwo\nthree\nfour"));
    s.draw();
    assert_eq!(s.height("channel-composer"), one, "small again");

    // Many lines: it stops growing, and scrolls.
    s.paste(&"line\n".repeat(60));
    let tall = s.height("channel-composer");
    assert!(tall > one * 4. && tall < 400., "{tall}");
}

#[gpui_kit::test]
fn an_edit_shows_every_line_and_saves_them_as_they_were(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let app = s.app();
    let g = s.cx.read(|cx| app.read(cx).selected_gid()).unwrap();
    let ada = s.runtime.block_on(async { s.demo.bots[0].me() });
    let sent = lines(&ada.0);
    s.runtime.block_on(s.demo.you.send_text(&g, &sent, None)).unwrap();
    s.until("the message", |a| a.messages.last().is_some_and(|m| m.is_me && m.body.contains("eggs")));
    let was = s.cx.read(|cx| app.read(cx).messages.last().unwrap().clone());
    assert_eq!(was.source, sent);

    let input = s.edit_last();
    let text = s.text_of(&input);
    assert_eq!(text.lines().count(), sent.lines().count());
    assert!(text.starts_with("    Plan for @"), "{text}");
    let one = s.height("channel-composer");
    assert!(s.height("edit-box") > one * 3., "every line is drawn");
    // All of it over the composer, as it opens and as it grows.
    let clear = |s: &Sweep| {
        s.draw();
        let (edit, composer) = (s.vcx().debug_bounds("edit-box").unwrap(), s.vcx().debug_bounds("channel-composer").unwrap());
        assert!(edit.bottom() <= composer.top(), "{edit:?} is under {composer:?}");
    };
    clear(&s);
    // The caret's at the end: typed on from there.
    s.key("shift-enter");
    s.type_here("more");
    clear(&s);
    s.key("enter");
    let want = format!("{sent}\nmore");
    s.until("the edit", |a| a.messages.last().is_some_and(|m| m.source == want));
    let now = s.cx.read(|cx| app.read(cx).messages.last().unwrap().clone());
    assert_eq!(now.body, format!("{}\nmore", was.body));

    // The first line's indentation alone is a change, too.
    let input = s.edit_last();
    s.update(|_, w, cx| crate::app::message_box::put(&input, "indented", w, cx));
    s.key("enter");
    s.until("the edit", |a| a.messages.last().is_some_and(|m| m.source == "indented"));
    let input = s.edit_last();
    s.update(|_, w, cx| crate::app::message_box::put(&input, "  indented", w, cx));
    s.key("enter");
    s.until("the edit", |a| a.messages.last().is_some_and(|m| m.source == "  indented"));
}

#[gpui_kit::test]
fn the_lists_work_on_a_later_line(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let app = s.app();
    let emoji = |s: &Sweep| s.cx.read(|cx| app.read(cx).emoji_popup.is_some());
    let mention = |s: &Sweep| s.cx.read(|cx| app.read(cx).mention.is_some());
    s.update(|a, w, cx| a.composer.update(cx, |c, cx| c.focus(w, cx)));
    s.type_here("one");
    s.key("shift-enter");
    s.type_here(":tada");
    assert!(emoji(&s));
    // A new line isn't a pick.
    s.key("shift-enter");
    assert_eq!(s.box_text(), "one\n:tada\n");
    assert!(!emoji(&s));
    s.type_here(":tada");
    s.key("enter");
    assert_eq!(s.box_text(), "one\n:tada\n🎉 ");
    s.key("shift-enter");
    s.type_here("@ad");
    assert!(mention(&s));
    s.key("tab");
    let text = s.box_text();
    assert!(text.starts_with("one\n:tada\n🎉 \n@Ada"), "{text}");
    let pills = s.cx.read(|cx| app.read(cx).composer.read(cx).tokens().len());
    assert_eq!(pills, 1);
}

#[gpui_kit::test]
fn enter_that_ends_a_composition_sends_nothing(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let app = s.app();
    let input = s.cx.read(|cx| app.read(cx).composer.clone());
    s.vcx().update(|w, cx| {
        input.update(cx, |f, cx| {
            f.focus(w, cx);
            f.replace_and_mark_text_in_range(None, "ほし", None, w, cx)
        })
    });
    s.draw();
    s.vcx().simulate_event(KeyDownEvent { keystroke: Keystroke::parse("enter").unwrap(), is_held: false, prefer_character_input: false });
    s.draw();
    assert_eq!(s.box_text(), "ほし", "still composing");
    s.vcx().update(|w, cx| input.update(cx, |f, cx| f.replace_text_in_range(None, "星", w, cx)));
    s.key("enter");
    assert_eq!(s.box_text(), "");
    s.until("the message", |a| a.messages.last().is_some_and(|m| m.body == "星"));
}

#[gpui_kit::test]
fn a_thread_takes_several_lines(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let app = s.app();
    let g = s.cx.read(|cx| app.read(cx).selected_gid()).unwrap();
    s.runtime.block_on(s.demo.bots[0].send_text(&g, "a picnic?", None)).unwrap();
    s.until("the root", |a| a.messages.last().is_some_and(|m| m.body == "a picnic?"));
    let root = s.cx.read(|cx| app.read(cx).debug_ref_containing("a picnic?")).unwrap();
    let id = s.runtime.block_on(s.demo.you.create_thread(&root, "Picnic")).unwrap();
    s.update(|a, w, cx| a.debug_open_thread(&id, w, cx));
    s.until("the thread", |a| a.thread.as_ref().is_some_and(|t| t.messages.len() == 1));
    s.update(|a, w, cx| a.thread.as_ref().unwrap().composer.clone().update(cx, |c, cx| c.focus(w, cx)));
    s.type_here("  bring");
    s.key("shift-enter");
    s.type_here("- bread");
    s.key("enter");
    s.until("the reply", |a| a.thread.as_ref().is_some_and(|t| t.messages.last().is_some_and(|m| m.source == "  bring\n- bread")));
}
