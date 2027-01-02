//! What had too little room, or the wrong place, in a window that's small
//! or shared with a thread: found by looking at the demo's pictures in the
//! made-up longer words.

use super::zoom::sweep;
use super::*;
use guild_core::lang;
use guild_core::pane_width::Pane;

impl Sweep {
    fn resize(&self, w: f32, h: f32) {
        self.vcx().simulate_resize(size(px(w), px(h)));
        self.draw();
    }

    fn drawn_at(&self, selector: &str) -> Bounds<Pixels> {
        self.shown_at(selector).unwrap_or_else(|| panic!("no {selector}"))
    }
}

/// The card of a thread under its message took the room its words wanted,
/// and went on under the thread's own panel, its arrow with it.
#[gpui_kit::test]
fn a_threads_card_ends_where_the_chat_does(cx: &mut TestAppContext) {
    let s = sweep(cx);
    s.ada_posts("general", "the observatory", 1);
    s.until("it", |a| a.messages.last().is_some_and(|m| m.body == "the observatory 1"));
    let root = s.see(|a| a.debug_ref_containing("the observatory 1")).unwrap();
    let id = s.runtime.block_on(s.demo.you.create_thread(&root, "The long way up to the old observatory and back")).unwrap();
    s.update(|a, w, cx| a.debug_open_thread(&id, w, cx));
    s.until("the thread and its card", |a| a.thread.as_ref().is_some_and(|t| t.view.is_some()) && a.messages.last().is_some_and(|m| m.thread.is_some()));
    let mut held = 0;
    for w in [1320., 1200., 1100., 1000.] {
        s.resize(w, WINDOW.1);
        if s.shown_at("pane-handle-thread").is_none() {
            continue; // in the chat's place there
        }
        s.pull(Pane::Thread, -400.);
        s.to_newest();
        let (chat, card) = (s.see(|a| a.scroll.bounds()), s.drawn_at("thread-chip"));
        assert!(card.right() <= chat.right() - px(8.) && card.left() > chat.left(), "{w}: {card:?} in {chat:?}");
        held += usize::from(card.size.width < px(420.));
    }
    assert!(held > 0, "no chat that had less room than the card wants");
    // And no wider than it was where there's room.
    s.update(|a, _, cx| a.close_thread(cx));
    s.resize(WINDOW.0, WINDOW.1);
    assert!(s.drawn_at("thread-chip").size.width <= px(432.));
}

/// The channels' rows gave up their height in a low window before the list
/// scrolled, and the marks of what's unread, placed by it, were off.
#[gpui_kit::test]
fn rows_keep_their_height_and_the_list_scrolls(cx: &mut TestAppContext) {
    let mut s = sweep(cx);
    let (rows, high) = (["general", "memes", "announcements", "mod-chat", "Lounge"], |s: &Sweep, name: &str| s.drawn_at(&format!("chan-row-{name}")));
    let tall = rows.map(|r| high(&s, r).size.height);
    s.resize(960., 420.);
    assert_eq!(rows.map(|r| high(&s, r).size.height), tall);
    let foot = s.drawn_at("user-panel").top();
    assert!(high(&s, "Lounge").top() > foot, "there's no room for it");
    let position = high(&s, "general").center();
    for _ in 0..20 {
        s.vcx().simulate_event(ScrollEvent { position, delta: ScrollDelta::Pixels(point(px(0.), px(-60.))), ..Default::default() });
        s.draw();
    }
    assert!(high(&s, "Lounge").bottom() <= foot, "and it's scrolled to");

    // A mark is at its row's middle, in a server and in the chats, whose
    // rows are higher.
    let marked = |s: &Sweep, rows: &[&str]| {
        let mark = s.drawn_at("chan-unread");
        rows.iter().any(|r| (high(s, r).center().y - mark.center().y).abs() < px(0.6))
    };
    assert!(marked(&s, &rows) || marked(&s, &["night-shift"]));
    s.open(Scene::PlainGroup);
    let names = s.see(|a| a.home.listed().iter().flat_map(|c| &c.channels).map(|c| c.name.clone()).collect::<Vec<_>>());
    assert!(marked(&s, &names.iter().map(String::as_str).collect::<Vec<_>>()), "{names:?}");
}

/// A call's time is last in its line, so a cut took it.
#[gpui_kit::test]
fn a_calls_time_is_in_the_narrowest_sidebar(cx: &mut TestAppContext) {
    let mut s = sweep(cx);
    lang::with(lang::MADE_UP, || {
        s.open(Scene::DmCall);
        s.until("Ada answers", |a| a.debug_call_phase().as_deref() == Some("Connected"));
        s.pull(Pane::Channels, -300.);
        let edge = s.drawn_at("user-panel").left() - px(8.) + px(200.);
        let status = s.drawn_at("call-status");
        assert!(status.right() <= edge - px(8.), "{status:?}, and the sidebar ends at {edge:?}");
    });
}

/// The boxes of a chat and of the thread beside it are at one height.
#[gpui_kit::test]
fn a_threads_box_is_level_with_the_chats(cx: &mut TestAppContext) {
    let s = sweep(cx);
    s.open_thread_on("owls?");
    s.draw();
    assert_eq!(s.drawn_at("thread-composer").bottom(), s.drawn_at("channel-composer").bottom());
}

/// The buttons of a message whose top is out of sight were there too, under
/// the bar of what's new.
#[gpui_kit::test]
fn a_messages_buttons_stay_in_the_chat(cx: &mut TestAppContext) {
    let s = sweep(cx);
    let long = (0..60).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
    s.runtime.block_on(s.demo.bots[0].send_text(&s.gid("general"), &long, None)).unwrap();
    s.ada_posts("general", "after it", 3);
    s.until("them", |a| a.messages.last().is_some_and(|m| m.body == "after it 3"));
    s.to_newest();
    let (ix, at) = s.see(|a| a.messages.iter().enumerate().find(|(_, m)| m.body == long).map(|(i, m)| (i, m.sent_at))).unwrap();
    let top = |s: &Sweep| s.see(|a| a.scroll.bounds_for_item(a.item_of(ix)).unwrap().top() + a.scroll.offset().y - a.scroll.bounds().top());
    let chat = s.see(|a| a.scroll.bounds());
    assert!(top(&s) < px(-100.), "its top is out of sight");
    s.mouse_to(point(chat.center().x, chat.top() + px(60.)), None);
    let name = format!("message-buttons-{at}");
    let buttons = s.drawn_at(&name);
    assert!(buttons.top() >= chat.top() && buttons.top() < chat.top() + px(10.), "{buttons:?} in {chat:?}");
    // And where they always were once its top is in the chat.
    while top(&s) < px(40.) {
        s.vcx().simulate_event(ScrollEvent { position: chat.center(), delta: ScrollDelta::Pixels(point(px(0.), px(50.))), ..Default::default() });
        s.draw();
    }
    assert!((s.drawn_at(&name).top() - chat.top() - top(&s) + px(14.)).abs() < px(0.6));
}

/// What a field says while it's empty ends with "…" where it's too long:
/// it's drawn by the field, not by the text engine, which cut it in a
/// letter.
#[gpui_kit::test]
fn an_empty_fields_words_are_in_it(cx: &mut TestAppContext) {
    let s = sweep(cx);
    s.open_thread_on("owls?");
    s.pull(Pane::Thread, 300.);
    let last = s.drawn_at("input-hint");
    assert!(last.size.width > px(40.), "{last:?}");
    s.update(|a, w, cx| a.debug_focus_composer(w, cx));
    s.vcx().simulate_input("a");
    s.draw();
    assert_eq!(s.typed(), "a");
}

/// The text engine's own, under those, aren't seen. It fills in a colour
/// that isn't set, and takes a fully transparent one for that: it drew
/// "Message Owl watc" in grey under our "Message Owl…".
#[gpui_kit::test]
fn the_engines_own_words_stay_unseen(cx: &mut TestAppContext) {
    use gpui_kit::base::input::InputEditorStyle;
    use gpui_kit::component::input::UNSEEN;
    let s = sweep(cx);
    let drawn = s.vcx().update(|_, cx| {
        let style = InputEditorStyle { muted_foreground: UNSEEN, ..Default::default() };
        style.resolved(&gpui_kit::base::Theme::global(cx).tokens).muted_foreground
    });
    assert!(drawn.a < 0.001, "{drawn:?}");
}

/// A toast's coloured edge follows its round corners.
#[gpui_kit::test]
fn a_toasts_edge_is_round(cx: &mut TestAppContext) {
    let s = sweep(cx);
    s.update(|a, _, cx| {
        a.push_toast(notify::Toast::from(guild_core::notify_fold::reply_failed(&a.selected_group.clone().unwrap(), None, "no".into())));
        cx.notify();
    });
    s.draw();
    let (toast, (quads, scale)) = (s.drawn_at("toasts"), s.vcx().update(|w, _| (w.painted_quads(), w.scale_factor())));
    let toast = toast.scale(scale);
    let (one, four) = (px(1.).scale(scale), px(4.).scale(scale));
    let edge: Vec<_> = quads.iter().filter(|q| q.bounds.left() >= toast.left() && q.bounds.left() <= toast.left() + one && q.bounds.top() < toast.bottom() && q.bounds.bottom() > toast.top()).collect();
    assert!(edge.iter().any(|q| q.border_widths.left == four && q.corner_radii.top_left > one), "no round one: {edge:?}");
    assert!(edge.iter().all(|q| q.bounds.size.width > four), "a bar of its own: {edge:?}");
}
