//! Chat colours and wallpapers on the computer (docs/design/chat-colours.md):
//! the ways to the page, what a click on it chooses, and what the open
//! chat is drawn with.

use super::data_storage::{click, until_drawn, wait};
use super::*;
use guild_core::chat_style::page::Page;
use guild_core::chat_style::{Color, Place};

const NONE: usize = 0;

/// Clicked where it is once `body` is scrolled to it.
fn click_in(s: &Sweep, body: &'static str, selector: &'static str) {
    until_drawn(s, selector, true);
    for _ in 0..60 {
        let (all, it) = (s.vcx().debug_bounds(body).unwrap(), s.vcx().debug_bounds(selector).unwrap());
        let by = if it.bottom() > all.bottom() {
            -40.
        } else if it.top() < all.top() {
            40.
        } else {
            break;
        };
        s.vcx().simulate_event(ScrollEvent { position: all.center(), delta: ScrollDelta::Pixels(point(px(0.), px(by))), ..Default::default() });
        s.draw();
    }
    click(s, selector);
}

fn page(s: &Sweep, place: &Place) -> Page {
    s.demo.you.chat_style_page(place, &t::for_looks(false))
}

fn open(s: &Sweep) -> (Place, Entity<crate::app::chat_style::page::ChatStylePage>) {
    let app = s.app();
    let chat = Place::Chat(s.cx.read(|cx| app.read(cx).selected_gid()).unwrap());
    let place = chat.clone();
    let form = s.update(|a, w, cx| crate::app::chat_style::page::open(cx.entity(), a, place, w, cx));
    until_drawn(s, "chat-style-body", true);
    (chat, form)
}

#[gpui_kit::test]
fn settings_and_the_menus_lead_to_it(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::UserSettings);
    click_in(&s, "user-settings-body", "chat-style-open");
    until_drawn(&s, "chat-style-body", true);
    for scene in [Scene::ServerMenu, Scene::General] {
        s.open(scene);
        if scene == Scene::General {
            s.update(|a, _, cx| a.debug_chan_menu("general", point(px(200.), px(120.)), cx));
            click(&s, "menu-item-Chat Color & Wallpaper");
        } else {
            click(&s, "server-menu-menu-style");
        }
        until_drawn(&s, "chat-style-body", true);
    }
}

#[gpui_kit::test]
fn a_color_and_a_wallpaper_are_chosen_and_reset(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let s = &s;
    until_drawn(s, "wallpaper", false);
    let (chat, _form) = open(s);
    // Once the dialog has come in.
    for _ in 0..4 {
        s.cx.executor().advance_clock(Duration::from_millis(150));
        s.draw();
    }
    let preview = s.vcx().debug_bounds("chat-style-preview").unwrap();
    click_in(s, "chat-style-body", "chat-color-3");
    assert_eq!(s.vcx().debug_bounds("chat-style-preview").unwrap(), preview, "it stays in view");
    let now = page(s, &chat);
    assert!(now.colors[3].on, "{:?}", now.color);
    click_in(s, "chat-style-body", "wallpaper-5");
    assert!(page(s, &chat).papers[5].on);
    until_drawn(s, "wallpaper", true);
    let look = s.demo.you.chat_look(&s.update(|a, _, _| a.selected_gid()).unwrap(), &t::for_looks(false));
    let mine = look.mine.expect("a colour");

    // The name over our own messages, with no role to colour it; what a
    // friend's is stays the theme's.
    let (ours, theirs) = s.update(|a, _, _| {
        let m = MessageView { is_me: true, author_color: None, ..a.messages[0].clone() };
        (a.name_color(&m), a.name_color(&MessageView { is_me: false, ..m.clone() }))
    });
    assert_eq!(ours, Hsla::from(rgb(mine.name)));
    assert_eq!(theirs, Hsla::from(t::text_strong()));

    // As it is, with the messages on cards; and back.
    until_drawn(s, "message-card", false);
    click_in(s, "chat-style-body", "wallpaper-Dim");
    wait(s, "cards", || page(s, &chat).look.skin.unwrap().card.is_some());
    until_drawn(s, "message-card", true);
    click_in(s, "chat-style-body", "wallpaper-Dim");
    until_drawn(s, "message-card", false);

    // Reset, once it's asked.
    click_in(s, "chat-style-body", "chat-style-reset-Wallpaper");
    until_drawn(s, "ask-ok", true);
    click(s, "ask-ok");
    wait(s, "no wallpaper", || page(s, &chat).papers[NONE].on);
    until_drawn(s, "wallpaper", false);
}

#[gpui_kit::test]
fn a_photo_is_read_once_and_let_go(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let s = &s;
    let chat = Place::Chat(s.update(|a, _, _| a.selected_gid()).unwrap());
    let photo = guild_core::png::draw_emoji(256, 0x8E6E53, guild_core::png::Face::Eyes);
    s.runtime.block_on(s.demo.you.set_wallpaper_photo(&chat, photo, (640, 480))).unwrap();
    s.until("the photo's read", |a| a.debug_wallpaper().is_some());
    let first = s.update(|a, _, _| a.debug_wallpaper()).unwrap();
    s.draw();
    assert!(Arc::ptr_eq(&first, &s.update(|a, _, _| a.debug_wallpaper()).unwrap()), "not read again for each draw");
    s.demo.you.set_wallpaper(&chat, guild_core::chat_style::Paper::None);
    s.until("let go", |a| a.debug_wallpaper().is_none());
}

/// To another chat and back: no moment without the picture, nor of one
/// chat's colours in the other.
#[gpui_kit::test]
fn a_photo_is_there_as_soon_as_its_chat_is(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let s = &s;
    let group = s.update(|a, _, _| a.selected_group.clone()).unwrap();
    let photo = guild_core::png::draw_emoji(256, 0x8E6E53, guild_core::png::Face::Eyes);
    s.runtime.block_on(s.demo.you.set_wallpaper_photo(&Place::Chat(guild_core::client::group_id(&group).unwrap()), photo, (640, 480))).unwrap();
    s.until("the photo's read", |a| a.debug_wallpaper().is_some());
    s.update(|a, _, cx| {
        a.selected_group = None;
        cx.notify();
    });
    s.draw();
    assert!(s.update(|a, _, _| a.debug_wallpaper().is_none()));
    s.update(|a, _, cx| {
        a.selected_group = Some(group);
        cx.notify();
    });
    s.vcx().run_until_parked();
    s.draw();
    assert!(s.update(|a, _, _| a.debug_wallpaper().is_some()), "in the first draw");
}

#[gpui_kit::test]
fn a_color_of_ones_own_is_made_changed_and_deleted(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let s = &s;
    let (chat, form) = open(s);
    let customs = || page(s, &chat).colors.into_iter().filter(|c| matches!(c.pick, Color::Custom { .. })).collect::<Vec<_>>();
    assert!(customs().is_empty());
    click_in(s, "chat-style-body", "chat-color-new");
    click(s, "color-gradient");
    click(s, "color-save");
    wait(s, "it's made", || !customs().is_empty());
    let made = customs().remove(0);
    assert!(made.on && !made.ramp.unwrap().is_solid());

    click_in(s, "chat-style-body", "color-edit");
    s.vcx().update(|_, cx| form.update(cx, |f, cx| f.debug_draft(|d| d.gradient = false, cx)));
    click(s, "color-save");
    wait(s, "it's changed", || customs()[0].ramp.unwrap().is_solid());

    click_in(s, "chat-style-body", "color-delete");
    until_drawn(s, "ask-ok", true);
    click(s, "ask-ok");
    wait(s, "it's gone", || customs().is_empty());
    assert!(page(s, &chat).colors.iter().all(|c| !matches!(c.pick, Color::Custom { .. })));
}
