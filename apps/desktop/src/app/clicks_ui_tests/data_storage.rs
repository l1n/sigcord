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
struct Kept {
    s: Sweep,
    dir: PathBuf,
}

impl Kept {
    fn new(cx: &mut TestAppContext, name: &str) -> Kept {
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
