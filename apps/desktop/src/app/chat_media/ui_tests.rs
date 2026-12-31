//! A chat's photos, files and links on the demo, in a headless window (see
//! docs/design/chat-media.md): the header's button, the squares, the viewer
//! going through the same list, Go to Message, and what's deleted leaving
//! while it's open. What's in the lists is core's, and tested there.

use super::super::forward::ui_tests::{bounds, click, draw, open, press, until, World};
use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;

/// #memes, where Ada has posted `n` pictures and a file. When each was sent,
/// newest first.
fn with_pictures(w: &World, cx: &mut VisualTestContext, n: u32) -> (GroupId, Vec<u64>) {
    let app = w.app.clone();
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_select_channel("memes", cx)));
    let g = cx.update(|_, cx| app.read(cx).selected_gid()).expect("#memes");
    let dir = std::env::temp_dir().join(format!("sg-media-ui-{}-{n}", guild_core::new_group::new_key()));
    std::fs::create_dir_all(&dir).unwrap();
    let ada = w.demo.bots[0].clone();
    let sent = w._runtime.block_on(async {
        let mut sent = vec![];
        for i in 0..n {
            let p = dir.join(format!("owl {i}.png"));
            image::RgbaImage::from_pixel(400, 300, image::Rgba([20 * i as u8, 90, 160, 255])).save(&p).unwrap();
            sent.push(ada.send_attachment(&g, p.to_str().unwrap(), "").await.unwrap());
        }
        let p = dir.join("notes.pdf");
        std::fs::write(&p, b"%PDF-1.4").unwrap();
        ada.send_attachment(&g, p.to_str().unwrap(), "").await.unwrap();
        ada.send_text(&g, "all of it: https://example.org/owls", None).await.unwrap();
        sent
    });
    let _ = std::fs::remove_dir_all(&dir);
    let you = w.demo.you.clone();
    until(cx, "they came", |_| you.messages(&g, 9, None).iter().any(|m| m.body.contains("example.org/owls")));
    (g, sent.into_iter().rev().collect())
}

fn listed(w: &World, cx: &mut VisualTestContext) -> Vec<u64> {
    cx.update(|_, cx| w.app.read(cx).chat_media.as_ref().map(|m| m.items.iter().map(|i| i.sent_at).collect()).unwrap_or_default())
}

#[gpui_kit::test]
fn the_header_opens_them_and_the_viewer_goes_through_them(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let (g, sent) = with_pictures(&w, cx, 6);
    assert!(bounds(cx, "chat-media-end").is_none());
    click(cx, "chat-media-btn");
    until(cx, "the list, to its end", |cx| bounds(cx, "chat-media-end").is_some());
    let all = listed(&w, cx);
    assert_eq!(all[..6], sent[..], "newest first");
    // The squares themselves, made small.
    until(cx, "the pictures", |cx| {
        cx.update(|_, cx| w.app.read(cx).attachments.values().filter(|l| matches!(l, Loaded::Image(..))).count()) >= 6
    });

    // The second: the viewer has them all, in the list's order.
    click(cx, &format!("media-{}-0", sent[1]));
    let shown = |cx: &mut VisualTestContext| cx.update(|_, cx| w.app.read(cx).viewing.open.as_ref().map(|v| v.at_and_of()));
    assert_eq!(shown(cx), Some((1, all.len(), Some(sent[1]))));
    cx.simulate_keystrokes("right");
    draw(cx);
    assert_eq!(shown(cx), Some((2, all.len(), Some(sent[2]))), "on to an older one");

    // Its writer deletes the one shown: the next shows, and it's gone here.
    let ada = w.demo.bots[0].clone();
    w._runtime.block_on(ada.delete_message(&g, sent[2])).unwrap();
    until(cx, "gone from both", |cx| shown(cx) == Some((2, all.len() - 1, Some(sent[3]))));
    assert!(!listed(&w, cx).contains(&sent[2]));
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(shown(cx).is_none() && !listed(&w, cx).is_empty(), "Esc closes the viewer, not the list");

    // Go to Message, from the square.
    let at = bounds(cx, &format!("media-{}-0", sent[0])).unwrap();
    cx.simulate_event(MouseMoveEvent { position: at.center(), modifiers: Default::default(), pressed_button: None });
    draw(cx);
    let ix = cx.update(|_, cx| w.app.read(cx).chat_media.as_ref().unwrap().rows.iter().position(|r| matches!(r, Row::Pictures(p) if p[0].sent_at == sent[0]))).unwrap() * COLUMNS;
    click(cx, &format!("media-goto-{ix}"));
    let app = w.app.clone();
    assert!(cx.update(|_, cx| app.read(cx).chat_media.is_none() && app.read(cx).flash.as_ref().is_some_and(|(r, _)| r.sent_at == sent[0])));
}

#[gpui_kit::test]
fn files_and_links_and_closing(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    with_pictures(&w, cx, 1);
    click(cx, "chat-media-btn");
    until(cx, "the list", |cx| bounds(cx, "chat-media-end").is_some());
    let app = w.app.clone();
    let first = |cx: &mut VisualTestContext| cx.update(|_, cx| app.read(cx).chat_media.as_ref().and_then(|m| m.items.first().cloned()));
    click(cx, "chat-media-Files");
    until(cx, "the file", |cx| first(cx).is_some_and(|i| i.attachment.as_ref().is_some_and(|a| a.file_name.as_deref() == Some("notes.pdf"))));
    click(cx, "chat-media-Links");
    until(cx, "the link", |cx| first(cx).is_some_and(|i| i.link.as_ref().is_some_and(|l| l.url == "https://example.org/owls")));
    // A new one while it's open.
    let g = cx.update(|_, cx| app.read(cx).selected_gid()).unwrap();
    w._runtime.block_on(w.demo.bots[0].send_text(&g, "and https://example.org/moths", None)).unwrap();
    until(cx, "the new link", |cx| first(cx).is_some_and(|i| i.link.as_ref().is_some_and(|l| l.url == "https://example.org/moths")));

    // Esc closes it, and nothing else; so does a press outside it, or on
    // its own button, which doesn't open it again.
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(first(cx).is_none());
    for outside in [true, false] {
        click(cx, "chat-media-btn");
        until(cx, "open again", |cx| bounds(cx, "chat-media-end").is_some());
        if outside {
            press(cx, point(px(400.), px(500.)), MouseButton::Left);
        } else {
            click(cx, "chat-media-btn");
        }
        assert!(cx.update(|_, cx| app.read(cx).chat_media.is_none()), "outside: {outside}");
    }
    // Another chat, another list: not this one's.
    click(cx, "chat-media-btn");
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_select_channel("general", cx)));
    draw(cx);
    assert!(cx.update(|_, cx| app.read(cx).chat_media.is_none()));
}

/// Page after page as it's scrolled.
#[gpui_kit::test]
fn it_reads_on_as_it_scrolls(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let app = w.app.clone();
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_select_channel("memes", cx)));
    let g = cx.update(|_, cx| app.read(cx).selected_gid()).unwrap();
    w._runtime.block_on(async {
        for i in 0..150 {
            w.demo.bots[0].send_text(&g, &format!("https://example.org/{i}"), None).await.unwrap();
        }
    });
    let you = w.demo.you.clone();
    until(cx, "they came", |_| you.messages(&g, 3, None).iter().any(|m| m.body.ends_with("/149")));
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_chat_media(Tab::Links, cx)));
    until(cx, "a page", |cx| !listed(&w, cx).is_empty());
    assert!(listed(&w, cx).len() < 150, "not all at once");
    until(cx, "the end", |cx| {
        cx.update(|_, cx| app.read(cx).chat_media.as_ref().unwrap().list.scroll_by(px(4000.)));
        bounds(cx, "chat-media-end").is_some()
    });
    let all = listed(&w, cx);
    assert!(all.len() >= 150 && all.windows(2).all(|p| p[0] >= p[1]));
}
