//! Data and storage on the computer (docs/design/storage-and-downloads.md):
//! a file that waits shows its size and a button, the settings, and Manage
//! storage's list, a file looked at in it and deleted.

use super::*;
use guild_core::auto_download::Kind as Media;
use guild_core::photo_quality::Quality;

/// Once a dialog that's coming in has stopped moving.
pub(super) fn click(s: &Sweep, selector: &'static str) {
    for _ in 0..4 {
        s.cx.executor().advance_clock(Duration::from_millis(150));
        s.draw();
    }
    let at = s.vcx().debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is drawn")).center();
    s.vcx().simulate_click(at, Modifiers::default());
    s.draw();
}

/// Until `f` holds. `Sweep::until` holds the app while it asks, and the
/// window's bounds and other entities can't be read then.
pub(super) fn wait(s: &Sweep, what: &str, f: impl Fn() -> bool) {
    let start = Instant::now();
    loop {
        s.cx.executor().advance_clock(Duration::from_millis(50));
        s.draw();
        if f() {
            return;
        }
        assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Until `selector` is drawn, or isn't.
pub(super) fn until_drawn(s: &Sweep, selector: &'static str, drawn: bool) {
    wait(s, &format!("{selector}, drawn: {drawn}"), || s.vcx().debug_bounds(selector).is_some() == drawn);
}

/// The demo with a data folder of its own, so files are kept.
pub(super) struct Kept {
    pub(super) s: Sweep,
    pub(super) dir: PathBuf,
}

impl Kept {
    pub(super) fn new(cx: &mut TestAppContext, name: &str) -> Kept {
        let dir = std::env::temp_dir().join(format!("sigcord-data-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Sweep::new(cx);
        s.demo = s.runtime.block_on(guild_core::demo::start(Some(dir.join("data")), false)).unwrap();
        Kept { s, dir }
    }

    /// A picture from one of the demo's bots, in the open chat.
    fn picture(&self) -> Attachment {
        let s = &self.s;
        let g = s.cx.read(|cx| s.app().read(cx).selected_gid()).unwrap();
        let file = self.dir.join("owl.png");
        std::fs::write(&file, guild_core::png::draw_emoji(64, 0x8E6E53, guild_core::png::Face::Eyes)).unwrap();
        let at = s.runtime.block_on(s.demo.bots[0].send_attachment(&g, file.to_str().unwrap(), "owl")).unwrap();
        let find = |a: &GuildApp| a.messages.iter().find(|m| m.sent_at == at).and_then(|m| m.attachments.first().cloned());
        s.until("it comes", |a| find(a).is_some());
        s.cx.read(|cx| find(s.app().read(cx))).unwrap()
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[gpui_kit::test]
fn a_file_that_waits_is_fetched_by_its_button(cx: &mut TestAppContext) {
    let mut k = Kept::new(cx, "waits");
    k.s.open(Scene::General);
    k.s.demo.you.set_auto_download(guild_core::auto_download::Connection::Wifi, Media::Photos, false);
    let a = k.picture();
    let s = &k.s;
    until_drawn(s, "att-download", true);
    assert!(s.demo.network.fetch_log().iter().all(|(_, id)| *id != a.id), "nothing was fetched");
    click(s, "att-download");
    s.until("it's drawn", |x| matches!(x.attachments.get(&a.id), Some(Loaded::Image(..))));
    until_drawn(s, "att-download", false);
}

/// A photo that Signal has deleted (docs/design/files-again.md): its box
/// has the photo's height from the start, says that members are asked and
/// then that nobody has it, and its button asks our phone, which sends it.
#[gpui_kit::test]
fn a_deleted_photo_is_asked_for_and_comes(cx: &mut TestAppContext) {
    use guild_core::backend::{PhoneAnswer, PhoneFile};
    let mut k = Kept::new(cx, "gone");
    k.s.open(Scene::General);
    let you = &k.s.demo.you;
    you.set_file_limits(guild_core::files_again::Limits { gather: 1, between: 1, nobody: 3_000, ..Default::default() });
    let (s, size, net) = (&k.s, (1600, 1200), &k.s.demo.network);
    let photo = guild_core::demo::photos::jpegs_of(1, size).remove(0);
    let g = s.cx.read(|cx| s.app().read(cx).selected_gid()).unwrap();
    let (ada, at) = (&s.demo.bots[0], guild_core::ids::now_ms());
    let a = Attachment { width: size.0, height: size.1, ..net.put_attachment(vec![0; 64], "image/jpeg") };
    net.post_deleted(&ada.me(), &g, at, "the view", a.clone());
    until_drawn(s, "att-gone", true);
    // The chat opens at its NEW line if the demo's messages came in time to
    // be unread, and the photo is below what's seen then.
    let target = MessageRef { group: g, author: ada.me(), sent_at: at };
    s.update(|a, _, cx| {
        assert!(a.reveal(&target));
        cx.notify();
    });
    s.draw();
    let tall = || f32::from(s.vcx().debug_bounds("att-gone").unwrap().size.height);
    let (_, h) = media::fit((a.width, a.height), THUMB_MAX);
    assert!((tall() - h).abs() < 1., "{} and not {h}: it would jump", tall());
    until_drawn(s, "att-ask", true);
    assert!((tall() - h).abs() < 1., "nor with its button: {} and not {h}", tall());
    click(s, "att-ask");
    // There's no more to press while it's being asked for.
    until_drawn(s, "att-ask", false);
    assert!((tall() - h).abs() < 1., "{} and not {h}", tall());
    wait(s, "our phone is asked", || net.phone_asked() == [(you.me(), target.clone())]);
    let up = net.put_attachment(photo, "image/jpeg");
    net.phone_says(&you.me(), &target, PhoneAnswer::Files(vec![PhoneFile::At(up.id)]));
    s.until("it's drawn", |x| matches!(x.attachments.get(&a.id), Some(Loaded::Image(..))));
    until_drawn(s, "att-gone", false);
}

/// A chat as narrow as it's made (app/narrow.rs): what a deleted file says
/// and its button stay whole in it.
#[gpui_kit::test]
fn a_deleted_files_button_is_whole_in_a_narrow_chat(cx: &mut TestAppContext) {
    let mut k = Kept::new(cx, "gone-narrow");
    k.s.open(Scene::General);
    let (s, net) = (&k.s, &k.s.demo.network);
    s.demo.you.set_file_limits(guild_core::files_again::Limits { gather: 1, between: 1, nobody: 1_000, ..Default::default() });
    let g = s.see(|a| a.selected_gid()).unwrap();
    let (ada, at) = (&s.demo.bots[0], guild_core::ids::now_ms());
    net.post_deleted(&ada.me(), &g, at, "the list", net.put_attachment(vec![0; 64], "application/pdf"));
    // The rail, the channels at their least, and the chat at its own.
    let wide = 72. + 200. + 440.;
    s.vcx().simulate_resize(size(px(wide), px(840.)));
    s.draw();
    until_drawn(s, "att-gone", true);
    s.update(|a, _, cx| {
        assert!(a.reveal(&MessageRef { group: g, author: ada.me(), sent_at: at }));
        cx.notify();
    });
    until_drawn(s, "att-ask", true);
    for part in ["att-gone", "att-ask"] {
        let right = f32::from(s.vcx().debug_bounds(part).unwrap().right());
        assert!(right <= wide, "{part} ends at {right}, in a window {wide} wide");
    }
}

/// The same of a file that's here, and of one in a thread made as narrow.
#[gpui_kit::test]
fn a_files_button_is_whole_in_a_narrow_chat_and_thread(cx: &mut TestAppContext) {
    use guild_core::pane_width::Pane;
    let mut k = Kept::new(cx, "narrow");
    k.s.open(Scene::General);
    let (s, ada) = (&k.s, &k.s.demo.bots[0]);
    let g = s.see(|a| a.selected_gid()).unwrap();
    let file = k.dir.join("notes.pdf");
    std::fs::write(&file, vec![7; 4_000]).unwrap();
    let at = s.runtime.block_on(ada.send_attachment(&g, file.to_str().unwrap(), "the notes")).unwrap();
    s.until("it comes", |a| a.messages.iter().any(|m| m.sent_at == at));
    let root = MessageRef { group: g, author: ada.me(), sent_at: at };
    let whole = |selector: &'static str, to: f32| {
        until_drawn(s, selector, true);
        let right = f32::from(s.vcx().debug_bounds(selector).unwrap().right());
        assert!(right <= to, "{selector} ends at {right}, in a window {to} wide");
    };
    let id = s.runtime.block_on(s.demo.you.create_thread(&root, "Notes")).unwrap();
    s.update(|a, w, cx| a.open_thread(id, w, cx));
    s.until("the thread", |a| a.thread.as_ref().is_some_and(|t| !t.messages.is_empty()));
    s.draw();
    s.pull(Pane::Thread, 900.);
    assert_eq!(s.see(|a| a.pane_width(Pane::Thread)), 360.);
    whole("att-save-thread-notes.pdf", WINDOW.0);
    s.update(|a, _, cx| a.close_thread(cx));

    let wide = 72. + 200. + 440.;
    s.vcx().simulate_resize(size(px(wide), px(840.)));
    s.draw();
    s.update(|a, _, cx| {
        assert!(a.reveal(&root));
        cx.notify();
    });
    whole("att-save-notes.pdf", wide);
}

#[gpui_kit::test]
fn a_file_is_looked_at_and_deleted_in_manage_storage(cx: &mut TestAppContext) {
    let mut k = Kept::new(cx, "manage");
    k.s.open(Scene::General);
    let a = k.picture();
    let s = &k.s;
    s.until("it's drawn", |x| matches!(x.attachments.get(&a.id), Some(Loaded::Image(..))));
    let app = s.app();
    let form = s.vcx().update(|w, cx| crate::app::data_storage::open_storage(app.clone(), w, cx));
    wait(s, "added up", || s.cx.read(|cx| form.read(cx).ready()));
    let sum = |f: &dyn Fn(&guild_core::storage_use::Use) -> u64| s.cx.read(|cx| f(form.read(cx).debug_use().expect("a total")));
    let photos = |u: &guild_core::storage_use::Use| u.kinds.iter().find(|k| k.label == "Photos").map_or(0, |k| k.bytes);
    let before = sum(&photos);
    assert!(before >= a.size, "{before}");

    // The photos, then the picture that was sent last, bigger.
    until_drawn(s, "storage-kind-0", true);
    click(s, "storage-kind-0");
    s.vcx().update(|_, cx| form.update(cx, |f, cx| f.debug_look_at(&a.id, cx)));
    until_drawn(s, "storage-delete-one", true);
    click(s, "storage-delete-one");
    until_drawn(s, "ask-ok", true);
    assert!(s.demo.you.is_here(&a.id), "asked first");
    click(s, "ask-ok");
    wait(s, "it's gone", || !s.demo.you.is_here(&a.id));
    wait(s, "and from the total", || sum(&photos) == before - a.size);
    s.until("the chat's picture waits to be asked for again", |x| !x.attachments.contains_key(&a.id));
}

#[gpui_kit::test]
fn the_settings_are_cores(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let app = s.app();
    let page = s.vcx().update(|w, cx| safety::open_user_settings(app.clone(), w, cx));
    s.draw();
    let down = |selector: &'static str| {
        until_drawn(&s, selector, true);
        let where_ = s.vcx().debug_bounds(selector).unwrap().center().y;
        s.vcx().update(|w, cx| {
            // Its middle to the page's.
            let at = page.read(cx).scroll.bounds().center().y;
            page.update(cx, |p, cx| {
                p.scroll.set_offset(point(px(0.), p.scroll.offset().y + at - where_));
                cx.notify();
            });
            w.refresh();
        });
        click(&s, selector);
    };
    down("auto-download-Videos");
    assert!(!s.demo.you.data_settings().auto_download.on(Default::default()).contains(&Media::Videos));
    for (selector, on) in [("data-FetchNew", (false, true)), ("data-ShareFiles", (false, false)), ("data-FetchNew", (true, false))] {
        down(selector);
        let d = s.demo.you.data_settings();
        assert_eq!((d.fetch_new, d.share_files), on, "{selector}");
    }
    down("photo-quality-1");
    assert_eq!(s.demo.you.photo_quality(), Quality::High);
    // A limit that deletes is asked about first.
    down("chat-length-4");
    assert_eq!(s.demo.you.data_settings().limits.length, None);
    until_drawn(&s, "ask-ok", true);
    click(&s, "ask-ok");
    assert_eq!(s.demo.you.data_settings().limits.length, Some(100));
}

/// The choice above the composer goes with its files, and comes back with
/// them.
#[gpui_kit::test]
fn the_quality_of_waiting_photos(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let wait = |s: &Sweep, name: &str| {
        s.update(|a, _, cx| {
            a.pending_files = vec![PendingFile { path: PathBuf::from("/nowhere").join(name), size: 9, photos: None }];
            cx.notify();
        });
        s.draw();
    };
    wait(&s, "notes.pdf");
    assert!(s.vcx().debug_bounds("quality-high").is_none(), "nothing it would change");
    wait(&s, "owl.jpg");
    click(&s, "quality-high");
    assert_eq!(s.cx.read(|cx| downloads::picked_quality(&s.app().read(cx).pending_files)), Some(Quality::High));
}
