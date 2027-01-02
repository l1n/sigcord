//! What has a width of its own in a message (pictures, players, cards), in
//! a chat and a thread as narrow as they're made, and in the smallest window
//! (docs/design/zoom.md, A narrow window): it's whole there, a picture keeps its shape, and its box
//! is the same size before it's here.

use super::data_storage::{until_drawn, wait, Kept};
use super::*;
use guild_core::activity::start_text;
use guild_core::auto_download::{Connection, Kind as Media};
use guild_core::backend::{Backend as _, BackendEvent, MessageMeta, PollSpec};
use guild_core::chat_style::{page::SwitchId, Place};
use guild_core::demo::{clips, photos};
use guild_core::pane_width::Pane;
use guild_core::special::{ContactCard, ContactField, PaymentKind, Special};
use guild_core::LinkPreview;

/// The chat at its least, beside the rail and the channels at theirs.
const WIDE: f32 = RAIL + 200. + 440.;
const THREAD: f32 = 360.;
/// The rail, which is all that's left of the chat in the smallest window.
const RAIL: f32 = 72.;
/// What a message keeps free at its right.
const EDGE: f32 = 16.;

const PHOTO: (u32, u32) = (1600, 1200);

/// Posts it, in the chat.
type Post = fn(&Kept, &GroupId) -> MessageRef;

/// Each kind, the parts of it that have to be whole, and its picture's
/// shape: the part it's the shape of, and its width and height.
const KINDS: [(&str, &[&str], Option<(&str, (u32, u32))>, Post); 17] = [
    ("a photo", &["box-picture"], Some(("box-picture", PHOTO)), |k, g| linus(k, g, "", vec![photo(k)])),
    ("a file", &["box-file"], None, |k, g| linus(k, g, "", vec![Attachment { file_name: Some("notes.pdf".into()), ..put(k, vec![7; 4_000], "application/pdf") }])),
    ("a video", &["box-video"], Some(("box-video", clips::FLIGHT_SIZE)), |k, g| linus(k, g, "", vec![clip(k)])),
    ("a GIF, and its star", &["box-gif", "gif-star"], Some(("box-gif", clips::FLIGHT_SIZE)), |k, g| linus(k, g, "", vec![Attachment { gif: true, ..clip(k) }])),
    ("a voice message", &["box-voice"], None, |k, g| linus(k, g, "", vec![Attachment { voice: true, ..put(k, vec![7; 4_000], "audio/mp4") }])),
    ("a link's card", &["box-link", "box-link-picture"], Some(("box-link-picture", (1200, 630))), |k, g| {
        let still = Attachment { width: 1200, height: 630, ..put(k, photos::jpegs_of(1, (1200, 630)).remove(0), "image/jpeg") };
        let card = LinkPreview { url: "https://example.org/owls".into(), title: "Night Owls".into(), description: "Who's up, and what they saw from the old tower on the hill.".into(), image: Some(still) };
        linus_says(k, g, "https://example.org/owls", vec![], MessageMeta { previews: vec![card], ..Default::default() })
    }),
    ("a card's video", &["box-link", "box-video"], Some(("box-video", clips::FLIGHT_SIZE)), |k, g| {
        let sent_at = k.s.runtime.block_on(clips::share_post(&k.s.demo.vanilla, g, false, &k.dir)).unwrap();
        MessageRef { group: *g, author: k.s.demo.vanilla.me(), sent_at }
    }),
    ("a poll", &["box-poll"], None, |k, g| {
        let options = vec!["The old tower on the hill".into(), "The quiet end of the harbour".into()];
        linus_says(k, g, "", vec![], MessageMeta { poll: Some(PollSpec { question: "Where do we meet?".into(), options, allow_multiple: false }), ..Default::default() })
    }),
    ("a contact", &["box-contact", "contact-mail"], None, |k, g| {
        let field = |value: &str, label: &str| vec![ContactField { value: value.into(), label: label.into() }];
        let card = ContactCard { name: "Ada Lovelace".into(), numbers: field("(555) 010-0101", "Mobile"), emails: field("the.night.owls.of.the.old.tower@example.org", "Work"), ..Default::default() };
        linus_says(k, g, "", vec![], MessageMeta { special: Some(Special::Contact { cards: vec![card] }), ..Default::default() })
    }),
    ("a payment", &["box-notice"], None, |k, g| {
        let paid = Special::Payment { what: PaymentKind::Payment, amount: String::new(), note: "for the pizza".into() };
        linus_says(k, g, "", vec![], MessageMeta { special: Some(paid), ..Default::default() })
    }),
    ("an activity", &["box-activity"], None, |k, g| linus(k, g, &start_text("Ada", "Sketch Together", "https://example.org/sketch?instance=1"), vec![])),
    ("a view-once photo", &["box-once"], None, |k, g| linus_says(k, g, "", vec![photo(k)], MessageMeta { view_once: true, ..Default::default() })),
    ("a photo Signal has deleted", &["att-gone", "att-ask"], Some(("att-gone", PHOTO)), |k, g| gone(k, g, photo(k))),
    ("a voice message Signal has deleted", &["att-gone", "att-ask"], None, |k, g| gone(k, g, Attachment { voice: true, ..put(k, vec![7; 64], "audio/mp4") })),
    // The last: from here on these wait.
    ("a card's video that waits", &["box-link", "box-still", "att-download"], Some(("box-still", clips::FLIGHT_SIZE)), |k, g| {
        k.s.demo.you.set_auto_download(Connection::Wifi, Media::Videos, false);
        let sent_at = k.s.runtime.block_on(clips::share_post(&k.s.demo.vanilla, g, false, &k.dir)).unwrap();
        MessageRef { group: *g, author: k.s.demo.vanilla.me(), sent_at }
    }),
    ("a voice message that waits", &["box-waits", "att-download"], None, |k, g| {
        k.s.demo.you.set_auto_download(Connection::Wifi, Media::Audio, false);
        // (A short one always comes by itself.)
        linus(k, g, "", vec![Attachment { voice: true, ..put(k, vec![7; 200_000], "audio/mp4") }])
    }),
    ("a photo that waits", &["box-waits", "att-download"], Some(("box-waits", PHOTO)), |k, g| {
        k.s.demo.you.set_auto_download(Connection::Wifi, Media::Photos, false);
        linus(k, g, "", vec![photo(k)])
    }),
];

fn put(k: &Kept, bytes: Vec<u8>, kind: &str) -> Attachment {
    k.s.demo.network.put_attachment(bytes, kind)
}

fn photo(k: &Kept) -> Attachment {
    Attachment { width: PHOTO.0, height: PHOTO.1, ..put(k, photos::jpegs_of(1, PHOTO).remove(0), "image/jpeg") }
}

fn clip(k: &Kept) -> Attachment {
    let (width, height) = clips::FLIGHT_SIZE;
    Attachment { width, height, ..put(k, clips::FLIGHT.to_vec(), "video/mp4") }
}

fn gone(k: &Kept, g: &GroupId, a: Attachment) -> MessageRef {
    let r = MessageRef { group: *g, author: k.s.demo.vanilla.me(), sent_at: guild_core::ids::now_ms() };
    k.s.demo.network.post_deleted(&r.author, g, r.sent_at, "", a);
    r
}

fn linus(k: &Kept, g: &GroupId, body: &str, files: Vec<Attachment>) -> MessageRef {
    linus_says(k, g, body, files, Default::default())
}

/// As it comes from official Signal.
fn linus_says(k: &Kept, g: &GroupId, body: &str, attachments: Vec<Attachment>, meta: MessageMeta) -> MessageRef {
    let (from, sent_at) = (&k.s.demo.vanilla, guild_core::ids::now_ms());
    let ev = BackendEvent::Message { group: *g, author: from.me(), sent_at, body: body.into(), quote: None, sticker: None, attachments, edit_of: None, meta };
    k.s.demo.network.unchecked(from, g, ev);
    MessageRef { group: *g, author: from.me(), sent_at }
}

fn kept(cx: &mut TestAppContext, name: &str) -> (Kept, GroupId) {
    let mut k = Kept::new(cx, name);
    k.s.open(Scene::General);
    k.s.demo.you.set_file_limits(guild_core::files_again::Limits { gather: 1, between: 1, nobody: 1, ..Default::default() });
    let g = k.s.see(|a| a.selected_gid()).unwrap();
    (k, g)
}

/// Come, and brought into the chat's sight: it's the newest, so the last
/// that's drawn of its kind.
fn show(s: &Sweep, r: &MessageRef) {
    s.until("it comes", |a| a.messages.iter().any(|m| m.sent_at == r.sent_at));
    s.update(|a, _, cx| {
        assert!(a.reveal(r));
        cx.notify();
    });
    s.draw();
}

fn narrow(s: &Sweep) {
    resized(s, size(px(WIDE), px(840.)));
}

fn resized(s: &Sweep, to: Size<Pixels>) {
    s.vcx().simulate_resize(to);
    s.draw();
}

/// What's wrong with `part` of the message sent `at`, in a pane from `left`
/// to `right`.
fn amiss(s: &Sweep, what: &str, at: u64, part: &'static str, shape: Option<(u32, u32)>, left: f32, right: f32) -> Option<String> {
    // (Not another message's, or the same one's in the chat beside.)
    let its = || s.message_drawn(at).zip(s.vcx().debug_bounds(part)).filter(|(row, b)| f32::from(b.left()) >= left && row.top() <= b.top() && b.bottom() <= row.bottom()).map(|x| x.1);
    wait(s, &format!("{what}: {part}"), || its().is_some());
    let b = its().unwrap();
    let (to, w, h) = (f32::from(b.right()), f32::from(b.size.width), f32::from(b.size.height));
    if to > right - EDGE + 0.5 {
        return Some(format!("{what}: {part} ends at {to}, {} past the chat's words", to - right + EDGE));
    }
    let (sw, sh) = shape?;
    let kept = w * sh as f32 / sw as f32;
    ((h - kept).abs() > 1.).then(|| format!("{what}: {part} is {w} by {h}, and not {kept} high"))
}

fn all_amiss(s: &Sweep, at: u64, kind: usize, left: f32, right: f32) -> Vec<String> {
    let (what, parts, shape, _) = KINDS[kind];
    parts.iter().filter_map(|part| amiss(s, what, at, part, shape.filter(|(of, _)| of == part).map(|(_, size)| size), left, right)).collect()
}

/// The same in the smallest window, where the chat or the thread is all
/// there is beside the rail; then the window is `back`.
fn amiss_in_least(s: &Sweep, at: u64, kind: usize, back: (f32, f32)) -> Vec<String> {
    resized(s, crate::zoom::LEAST);
    let bad = all_amiss(s, at, kind, RAIL, crate::zoom::LEAST.width.into());
    resized(s, size(px(back.0), px(back.1)));
    bad.into_iter().map(|b| format!("in the smallest window, {b}")).collect()
}

#[gpui_kit::test]
fn every_box_is_whole_in_a_narrow_chat(cx: &mut TestAppContext) {
    let (k, g) = kept(cx, "narrow-chat");
    let s = &k.s;
    narrow(s);
    let mut bad = vec![];
    for (i, (.., post)) in KINDS.iter().enumerate() {
        let r = post(&k, &g);
        show(s, &r);
        bad.extend(all_amiss(s, r.sent_at, i, WIDE - 440., WIDE));
        bad.extend(amiss_in_least(s, r.sent_at, i, (WIDE, 840.)));
    }

    // A thread's chip, under what it's about.
    let root = linus(&k, &g, "who's up?", vec![]);
    show(s, &root);
    s.runtime.block_on(s.demo.you.create_thread(&root, "Everyone who was up at the old tower that night, and what they saw")).unwrap();
    bad.extend(amiss(s, "a thread", root.sent_at, "thread-chip", None, WIDE - 440., WIDE));

    // Ours, on its way.
    s.demo.network.set_upload_delay(Duration::from_secs(600));
    let (file, pic) = (k.dir.join("plans.pdf"), k.dir.join("view.jpg"));
    std::fs::write(&file, vec![7; 4_000]).unwrap();
    std::fs::write(&pic, photos::jpegs_of(1, PHOTO).remove(0)).unwrap();
    for (path, part, shape) in [(file, "box-file", None), (pic, "box-picture", Some(PHOTO))] {
        let sent_at = s.runtime.block_on(s.demo.you.start_attachment(&g, path.to_str().unwrap(), "")).unwrap();
        show(s, &MessageRef { group: g, author: s.demo.you.me(), sent_at });
        bad.extend(amiss(s, "ours, on its way", sent_at, part, shape, WIDE - 440., WIDE));
    }

    // A link code is drawn only in Note to Self.
    let me = s.demo.you.me();
    s.update(|a, _, cx| a.open_dm_with(me, cx));
    let dm = s.demo.you.open_dm(&s.demo.you.me()).unwrap();
    let at = s.runtime.block_on(s.demo.you.send_text(&dm, "sgnl://linkdevice?uuid=a-test-only&pub_key=BnotARealKey&capabilities=backup5", None)).unwrap();
    bad.extend(amiss(s, "a link code", at, "box-link-code", None, WIDE - 440., WIDE));
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[gpui_kit::test]
fn every_box_is_whole_in_a_narrow_thread(cx: &mut TestAppContext) {
    let (k, g) = kept(cx, "narrow-thread");
    let s = &k.s;
    let mut bad = vec![];
    for (i, (what, .., post)) in KINDS.iter().enumerate() {
        let root = post(&k, &g);
        show(s, &root);
        let id = s.runtime.block_on(s.demo.you.create_thread(&root, what)).unwrap();
        s.update(|a, w, cx| a.open_thread(id, w, cx));
        s.until("the thread", |a| a.thread.as_ref().is_some_and(|t| t.messages.iter().any(|m| m.sent_at == root.sent_at)));
        s.draw();
        if i == 0 {
            s.pull(Pane::Thread, 900.);
        }
        assert_eq!(s.see(|a| a.pane_width(Pane::Thread)), THREAD);
        bad.extend(all_amiss(s, root.sent_at, i, WINDOW.0 - THREAD, WINDOW.0));
        bad.extend(amiss_in_least(s, root.sent_at, i, WINDOW));
        s.update(|a, _, cx| a.close_thread(cx));
        s.draw();
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Messages on cards (docs/design/chat-colours.md) have less room.
#[gpui_kit::test]
fn a_photo_is_whole_on_a_card_in_a_narrow_chat(cx: &mut TestAppContext) {
    let (k, g) = kept(cx, "narrow-card");
    let s = &k.s;
    let place = Place::Chat(g);
    let paper = s.demo.you.chat_style_page(&place, &t::for_looks(false)).papers[5].pick.clone();
    s.demo.you.set_wallpaper(&place, paper);
    s.demo.you.set_wallpaper_switch(&place, SwitchId::Dim, false);
    narrow(s);
    until_drawn(s, "message-card", true);
    let r = linus(&k, &g, "", vec![photo(&k)]);
    show(s, &r);
    // A card keeps 12 free beside what's on it.
    assert_eq!(amiss(s, "on a card", r.sent_at, "box-picture", Some(PHOTO), WIDE - 440., WIDE - 12.), None);
}

/// The box that holds a picture's place is the picture's, so the chat
/// doesn't jump as it comes, however narrow.
#[gpui_kit::test]
fn a_pictures_place_is_its_size_in_a_narrow_chat(cx: &mut TestAppContext) {
    let (k, g) = kept(cx, "narrow-place");
    let s = &k.s;
    narrow(s);
    for (kind, part) in [(0, "box-picture"), (5, "box-link-picture")] {
        let r = KINDS[kind].3(&k, &g);
        show(s, &r);
        let file = s.see(|a| {
            let m = a.messages.iter().find(|m| m.sent_at == r.sent_at)?;
            m.attachments.first().or_else(|| m.previews.first()?.image.as_ref()).cloned()
        });
        let file = file.expect("its picture");
        let here = |a: &GuildApp| matches!(a.attachments.get(&file.id), Some(Loaded::Image(..)));
        s.until("it's drawn", here);
        s.draw();
        let size = || s.vcx().debug_bounds(part).unwrap().size;
        let drawn = size();
        // As before it came. (Asked for again, it could be back in one draw.)
        s.update(|a, _, _| {
            a.attachments.remove(&file.id);
            a.pending_attachments.insert(file.id.clone());
        });
        s.draw();
        assert!(!s.see(here), "{part} is on its way");
        assert_eq!(size(), drawn, "{part}");
    }
}

/// A GIF in a narrow chat is drawn bigger at each step of an edge being
/// dragged: it starts again at its new size once the edge is let go.
#[gpui_kit::test]
fn a_gif_isnt_started_again_at_each_step_of_a_drag(cx: &mut TestAppContext) {
    let (k, g) = kept(cx, "narrow-gif");
    let s = &k.s;
    s.update(|a, _, cx| a.debug_reduce_motion(Some(false), cx));
    let gif = put(&k, guild_core::demo::blinking_owl_gif(), "image/gif");
    let id = gif.id.clone();
    show(s, &linus(&k, &g, "", vec![gif]));
    let made = || s.update(|a, _, _| a.gif_made_at(&id).copied());
    wait(s, "it plays", || made().is_some());
    let from = s.handle_at(Pane::Channels).center();
    s.mouse_to(from, None);
    s.mouse_down(from, 1);
    s.mouse_to(from + point(px(-20.), px(0.)), Some(MouseButton::Left));
    // As one made for a smaller box than it has now.
    let small = Some((16, 16));
    s.update(|a, _, _| *a.gif_made_at(&id).unwrap() = small);
    for _ in 0..10 {
        s.cx.executor().advance_clock(Duration::from_millis(50));
        s.draw();
        assert_eq!(made(), Some(small), "while the edge is held");
    }
    s.mouse_up(from + point(px(-20.), px(0.)), 1);
    wait(s, "it starts again", || made().is_some_and(|m| m != small));
}
