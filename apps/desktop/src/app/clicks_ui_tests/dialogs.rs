//! Dialogs and the menus that open them: the focus goes back where it was,
//! Enter never throws a form away, a click on a menu stays on the menu, and
//! a menu isn't under what follows it.

use super::*;
use gpui_kit::component::WindowExt as _;

impl Sweep {
    /// Let a dialog finish coming in, or going.
    pub(super) fn settle(&self) {
        for _ in 0..6 {
            self.cx.executor().advance_clock(Duration::from_millis(150));
            self.draw();
        }
    }
}

/// Closed, a dialog gives the focus back to the composer it was opened
/// from. A form that took the focus before its dialog opened was itself
/// what the dialog remembered: the focus went on to the next stop, the
/// search box, whose options then covered the chat.
#[gpui_kit::test]
fn closing_a_dialog_gives_the_focus_back(cx: &mut TestAppContext) {
    type Open = fn(&mut GuildApp, &mut Window, &mut Context<GuildApp>);
    let dialogs: [(&str, Open); 5] = [
        ("Create Poll", |a, w, cx| a.open_create_poll(w, cx)),
        ("New Post", |a, w, cx| {
            let g = a.current_channel().expect("a chat").group.clone();
            a.open_new_post(g, vec![], false, w, cx)
        }),
        ("Create Thread", |a, w, cx| {
            let root = a.debug_ref_containing("").expect("a message");
            a.prompt_create_thread(root, "picnic", w, cx)
        }),
        ("Join a Server", |_, w, cx| {
            crate::invites::open_join(cx.entity(), None, w, cx);
        }),
        ("Discover", |_, w, cx| {
            crate::discovery::open_discover(cx.entity(), w, cx);
        }),
    ];
    let mut s = Sweep::new(cx);
    for (name, open) in dialogs {
        s.open(Scene::General);
        s.update(|a, w, cx| a.composer.update(cx, |c, cx| c.focus(w, cx)));
        s.draw();
        s.update(open);
        s.settle();
        assert!(s.asking(), "{name} opened");
        s.vcx().simulate_input("typed");
        s.draw();
        assert_eq!(s.box_text(), "", "{name}: its own box has the focus");
        s.vcx().update(|w, cx| w.close_dialog(cx));
        s.settle();
        assert!(!s.asking(), "{name} closed");
        s.vcx().simulate_input("back");
        s.draw();
        assert_eq!(s.box_text(), "back", "{name}: the composer has the focus again");
    }
}

/// Enter in a form's box used to close the dialog as its Cancel does,
/// losing what was typed (a poll, a thread's name).
#[gpui_kit::test]
fn enter_never_throws_a_form_away(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.update(|a, w, cx| a.open_create_poll(w, cx));
    s.settle();
    s.vcx().simulate_input("Dinner tonight?");
    s.key("enter");
    s.settle();
    assert!(s.asking(), "still open");
    s.key("escape");
    s.settle();
    assert!(!s.asking(), "Esc still closes it");

    // A box that wants Enter hears it, and a button with the focus is
    // pressed by it: Tab from the box comes to one that closes.
    let form = s.vcx().update(|w, cx| crate::invites::open_join(s.app(), None, w, cx));
    s.settle();
    s.vcx().simulate_input("nobody.01");
    s.key("enter");
    s.settle();
    assert!(!s.cx.read(|cx| form.read(cx).idle()), "Enter looked it up");
    assert!(s.asking(), "and the dialog stays for the answer");
    for _ in 0..6 {
        if s.asking() {
            s.key("tab");
            s.key("enter");
            // A button acts as the key comes up.
            s.vcx().simulate_event(KeyUpEvent { keystroke: Keystroke::parse("enter").unwrap() });
            s.settle();
        }
    }
    assert!(!s.asking(), "Close, pressed by Enter");
}

/// The composer's ⊕ menu lies over the last messages: a click on Create
/// Poll also opened the card of whoever's name was under it.
#[gpui_kit::test]
fn a_click_on_the_plus_menu_stays_on_it(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    // Names all the way down, whichever row the menu covers.
    for n in 0..4 {
        for who in [0, 1] {
            let g = s.cx.read(|cx| s.app().read(cx).selected_gid()).expect("a chat");
            let text = format!("{who} says {n}");
            s.runtime.block_on(s.demo.bots[who].send_text(&g, &text, None)).unwrap();
            s.until("the message", |a| a.messages.last().is_some_and(|m| m.body == text));
        }
    }
    let menu = |s: &Sweep, open: bool| {
        s.update(|a, _, cx| {
            a.user_card = None;
            a.composer_picker = open.then_some(ComposerPicker::Plus(paste::Stage::Channel));
            cx.notify()
        });
        s.draw();
    };
    menu(&s, true);
    let row = s.vcx().debug_bounds("plus-poll").expect("Create Poll");
    let opened = |s: &Sweep| s.cx.read(|cx| s.app().read(cx).user_card.is_some());
    let mut names = 0;
    let mut y = row.top() + px(2.);
    while y < row.bottom() {
        let mut x = row.left() + px(2.);
        while x < row.right() {
            let at = point(x, y);
            menu(&s, false);
            s.click(Scene::General, at);
            if opened(&s) {
                names += 1;
                menu(&s, true);
                s.click(Scene::General, at);
                s.settle();
                assert!(s.asking(), "Create Poll opened");
                assert!(!opened(&s), "and nobody's card, clicking at {at:?}");
                s.vcx().update(|w, cx| w.close_dialog(cx));
                s.settle();
            }
            x += px(12.);
        }
        y += px(6.);
    }
    assert!(names > 0, "no name lies under the row: the test shows nothing");
}

/// Channel settings, Permissions: who can be added is listed above the
/// cards, not under the first of them.
#[gpui_kit::test]
fn the_add_role_or_member_list_is_not_under_the_cards(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.update(|a, w, cx| {
        let id = a.current_channel().map(|c| c.id.clone()).unwrap();
        crate::forms::open_channel_settings_page(cx.entity(), a, id, true, w, cx);
    });
    s.settle();
    let add = s.vcx().debug_bounds("ovr-add").expect("Add role or member").center();
    s.click(Scene::ChannelSettings, add);
    s.settle();
    let (menu, cards) = (s.vcx().debug_bounds("ovr-menu").expect("the list"), s.vcx().debug_bounds("ovr-cards").expect("the cards"));
    assert!(menu.bottom() <= cards.top(), "the list {menu:?} runs under the cards {cards:?}");
}

/// Pressed while its list is open, "Add role or member" closes it: the
/// press outside the list closed it, and the click then opened it again.
/// A press anywhere else still closes it, and one in it picks.
#[gpui_kit::test]
fn add_role_or_member_closes_its_open_list(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.update(|a, w, cx| {
        let id = a.current_channel().map(|c| c.id.clone()).unwrap();
        crate::forms::open_channel_settings_page(cx.entity(), a, id, true, w, cx);
    });
    s.settle();
    let add = s.vcx().debug_bounds("ovr-add").expect("Add role or member");
    let press_at = |s: &mut Sweep, at: Point<Pixels>| {
        s.click(Scene::ChannelSettings, at);
        s.settle();
        s.vcx().debug_bounds("ovr-menu")
    };
    assert!(press_at(&mut s, add.center()).is_some(), "open");
    assert!(press_at(&mut s, add.center()).is_none(), "its button closes it");
    let menu = press_at(&mut s, add.center()).expect("open again");
    let cards = s.vcx().debug_bounds("ovr-cards").expect("the cards");
    // Beside the list, over nothing.
    assert!(press_at(&mut s, point(menu.right() + px(40.), menu.center().y)).is_none(), "a press outside closes it");
    let menu = press_at(&mut s, add.center()).expect("and it opens again");
    // The first role: under the ROLES heading.
    assert!(press_at(&mut s, point(menu.center().x, menu.top() + px(42.))).is_none(), "a pick closes it");
    let now = s.vcx().debug_bounds("ovr-cards").expect("the cards");
    assert!(now.size.height > cards.size.height, "and adds its card");
}
