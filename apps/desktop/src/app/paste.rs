//! Pasting into a composer (⌘V, Ctrl+V), the channel's or a thread's:
//! copied files (Finder's Copy) and pictures (a screenshot to the
//! clipboard, Copy Image) wait above it like picked files, and go out the
//! same way, with the same progress (see DESIGN.md, Sending files). Text
//! pastes as text.
//!
//! The composer's input took only `clipboard.text()` before, so a picture,
//! which has none, pasted nothing.
//!
//! A browser's Copy Image puts the picture and its address as text (Safari,
//! Firefox), and GPUI's macOS reader returns the text alone whenever there
//! is any, so that pasted the address. When the text only stands for a
//! picture, we look for the picture beside it ourselves (`mac.rs`).
//!
//! The inline edit box takes them too: an edit carries text only, so they
//! wait in the composer under it to go as a new message, and core says so
//! (`guild_core::paste`, the phone's words too). Its ⌘V did nothing before.

use super::*;
use guild_core::paste as core_paste;
use std::path::Path;
use guild_core::chat_pages::composer;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(test)]
mod ui_tests;

/// Which composer files wait above.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    Channel,
    /// The open thread's, in the panel on the right.
    Thread,
}

impl GuildApp {
    /// A composer's ⌘V: true when it took files or a picture (or said why
    /// it couldn't); false lets the input paste the text.
    pub(super) fn paste_from_clipboard(&mut self, at: Stage, item: &ClipboardItem, cx: &mut Context<Self>) -> bool {
        self.paste_read(at, item, false, cx)
    }

    /// The inline edit box's ⌘V, the edit's composer being `at`'s (the
    /// channel's, or the thread's in its panel): true when it took files or
    /// a picture, false lets the edit paste the text.
    pub(super) fn paste_from_clipboard_into_edit(&mut self, at: Stage, item: &ClipboardItem, cx: &mut Context<Self>) -> bool {
        self.paste_read(at, item, true, cx)
    }

    /// GPUI has read the clipboard; the picture its macOS reader hides
    /// behind text that stands for one is ours to read. Core's refusal
    /// doesn't depend on the picture, so it's asked first: a paste that
    /// can't go here only asks whether one is there, to say why, and never
    /// reads it (the phone asks before it reads Android's clipboard too).
    fn paste_read(&mut self, at: Stage, item: &ClipboardItem, editing: bool, cx: &mut Context<Self>) -> bool {
        if may_hide_picture(item) {
            if let Some(why) = self.paste_refusal(at, editing) {
                if !pasteboard_has_picture() {
                    return false;
                }
                self.notify_error(why, cx);
                return true;
            }
        }
        let filled = with_hidden_picture(item, pasteboard_picture);
        self.paste(at, filled.as_ref().unwrap_or(item), editing, cx)
    }

    /// [`Self::paste_from_clipboard`] for what's already been read.
    pub(super) fn paste_into(&mut self, at: Stage, item: &ClipboardItem, cx: &mut Context<Self>) -> bool {
        self.paste(at, item, false, cx)
    }

    /// [`Self::paste_from_clipboard_into_edit`] for what's already been
    /// read. The edit is left open as it was, its text unchanged.
    pub(super) fn paste_into_edit(&mut self, at: Stage, item: &ClipboardItem, cx: &mut Context<Self>) -> bool {
        self.paste(at, item, true, cx)
    }

    fn paste(&mut self, at: Stage, item: &ClipboardItem, editing: bool, cx: &mut Context<Self>) -> bool {
        let pasted = what_pasted(item);
        let what = match &pasted {
            Pasted::Text => return false,
            Pasted::Files(files) => core_paste::Pasted::Files(files.len()),
            Pasted::Picture(_) => core_paste::Pasted::Picture,
        };
        // Discord's way: a picture that can't go here says why, rather than
        // pasting nothing.
        if let Some(why) = self.paste_refusal(at, editing) {
            self.notify_error(why, cx);
            return true;
        }
        // An edit carries text only: core says where the rest went.
        let edit = editing.then(|| {
            let (chat, composer) = self.files_place(at);
            core_paste::edit_paste(what, chat.as_ref(), composer)
        });
        let files = match pasted {
            Pasted::Text => return false,
            Pasted::Files(files) => files,
            Pasted::Picture(picture) => {
                let dir = self.client.picked_dir().unwrap_or_else(crate::places::pasted_dir);
                match save_picture(picture, &dir, &pasted_stamp()) {
                    Ok(path) => vec![path],
                    Err(e) => {
                        self.notify_error(composer::not_pasted(Some(&e)), cx);
                        return true;
                    }
                }
            }
        };
        let paths = files.clone();
        self.stage_files(at, files, cx);
        if let Some(e) = edit {
            // The composer grew under the edit: the list would leave the
            // edit behind what now waits.
            self.keep_edit_in_view(at);
            // Once they all wait: one over Signal's limit says so instead.
            if paths.iter().all(|p| self.staged(at).iter().any(|f| f.path == *p)) {
                self.notify_error(e.notice, cx);
            }
        }
        true
    }

    /// Scroll the open edit into view, in the channel's list or the
    /// thread's (as far as it must, when it's next drawn).
    fn keep_edit_in_view(&self, at: Stage) {
        let Some(target) = self.editing.as_ref().map(|e| &e.target) else { return };
        let is_it = |m: &MessageView| self.message_ref(m).as_ref() == Some(target);
        match at {
            Stage::Channel => {
                if let Some(ix) = self.messages.iter().position(is_it) {
                    self.jumps.hold.release();
                    self.scroll.scroll_to_item(self.item_of(ix));
                }
            }
            // The root, the line counting the replies, then the replies.
            Stage::Thread => {
                if let Some(t) = self.thread.as_ref() {
                    if let Some(i) = t.messages.iter().position(is_it) {
                        t.hold.release();
                        t.scroll.scroll_to_item(if i == 0 { 0 } else { i + 1 });
                    }
                }
            }
        }
    }

    /// Why files can't wait above that composer now, in a few words (core's,
    /// the phone's too); None if they can.
    pub(super) fn upload_refusal(&self, at: Stage) -> Option<&'static str> {
        let (chat, composer) = self.files_place(at);
        core_paste::upload_refusal(chat.as_ref(), composer)
    }

    /// Why a paste into that composer (into an edit over it, with
    /// `editing`) can't wait there, in core's words; None if it can.
    fn paste_refusal(&self, at: Stage, editing: bool) -> Option<String> {
        let (chat, composer) = self.files_place(at);
        core_paste::refusal(chat.as_ref(), composer, editing)
    }

    /// The open chat and that composer, as core decides on files there.
    pub(super) fn files_place(&self, at: Stage) -> (Option<core_paste::Chat>, core_paste::Composer) {
        let composer = match at {
            Stage::Channel => core_paste::Composer::Chat,
            Stage::Thread => core_paste::Composer::Thread(self.thread.as_ref().and_then(|t| t.view.as_ref()).map(core_paste::Thread::from)),
        };
        (self.current_channel().map(core_paste::Chat::from), composer)
    }

    /// The files waiting above that composer.
    pub(super) fn staged(&self, at: Stage) -> &[PendingFile] {
        match at {
            Stage::Channel => &self.pending_files,
            Stage::Thread => self.thread.as_ref().map_or(&[], |t| &t.files),
        }
    }

    pub(super) fn staged_mut(&mut self, at: Stage) -> Option<&mut Vec<PendingFile>> {
        match at {
            Stage::Channel => Some(&mut self.pending_files),
            Stage::Thread => self.thread.as_mut().map(|t| &mut t.files),
        }
    }

    /// The screenshots' paste, into the channel's composer or the open
    /// thread's: what's given, never the real clipboard.
    #[allow(dead_code)]
    pub fn debug_paste(&mut self, item: &ClipboardItem, thread: bool, cx: &mut Context<Self>) -> bool {
        self.paste_into(if thread { Stage::Thread } else { Stage::Channel }, item, cx)
    }

    /// The same, into the open edit of a message in the channel.
    #[allow(dead_code)]
    pub fn debug_paste_into_edit(&mut self, item: &ClipboardItem, cx: &mut Context<Self>) -> bool {
        self.paste_into_edit(Stage::Channel, item, cx)
    }

    /// Its notice gone, so the screenshots after don't show it.
    #[allow(dead_code)]
    pub fn debug_clear_notice(&mut self, cx: &mut Context<Self>) {
        self.notice = None;
        cx.notify();
    }

    #[allow(dead_code)]
    pub fn debug_unstage(&mut self, thread: bool, cx: &mut Context<Self>) {
        if let Some(staged) = self.staged_mut(if thread { Stage::Thread } else { Stage::Channel }) {
            staged.clear();
        }
        cx.notify();
    }
}

/// What a paste brings.
#[derive(Debug, PartialEq)]
pub(crate) enum Pasted<'a> {
    /// Text, which the input pastes itself.
    Text,
    /// Copied files, sent as they are.
    Files(Vec<PathBuf>),
    /// A picture, saved to a file to send.
    Picture(&'a Image),
}

/// Copied files win (Finder's Copy also brings their names as text and an
/// icon as a picture); then a picture, unless real text came with it (cells
/// from a spreadsheet bring a picture of themselves); else text.
pub(crate) fn what_pasted(item: &ClipboardItem) -> Pasted<'_> {
    let mut copied = false;
    let mut files = vec![];
    for e in &item.entries {
        if let ClipboardEntry::ExternalPaths(p) = e {
            copied = true;
            files.extend(p.paths().iter().filter(|p| guild_core::files::is_file(p)).cloned());
        }
    }
    if !files.is_empty() {
        return Pasted::Files(files);
    }
    // A copied folder: its name, as text, never its icon.
    if copied {
        return Pasted::Text;
    }
    let picture = item.entries.iter().find_map(|e| match e {
        ClipboardEntry::Image(i) if !i.bytes.is_empty() => Some(i),
        _ => None,
    });
    match picture {
        Some(p) if texts(item).all(names_the_picture) => Pasted::Picture(p),
        _ => Pasted::Text,
    }
}

fn texts(item: &ClipboardItem) -> impl Iterator<Item = &str> {
    item.entries.iter().filter_map(|e| match e {
        ClipboardEntry::String(s) => Some(s.text().as_str()),
        _ => None,
    })
}

/// Text that only stands for the picture copied with it: its address (a
/// browser's Copy Image), its file's name, or nothing (a selection's
/// U+FFFC placeholder for it).
pub(crate) fn names_the_picture(text: &str) -> bool {
    let t = text.trim().trim_matches('\u{fffc}').trim();
    if t.is_empty() {
        return true;
    }
    if t.contains('\n') || t.chars().count() > 2048 {
        return false;
    }
    let lower = t.to_lowercase();
    let address = !t.contains(char::is_whitespace) && ["http://", "https://", "file://", "data:image/", "blob:"].iter().any(|s| lower.starts_with(s));
    let file_name = !t.contains('/') && [".png", ".jpg", ".jpeg", ".gif", ".webp", ".heic", ".heif", ".tif", ".tiff", ".bmp"].iter().any(|e| lower.ends_with(e));
    address || file_name
}

/// Whether GPUI's item could have a picture its macOS reader left out:
/// only text, and all of it could stand for a picture.
pub(crate) fn may_hide_picture(item: &ClipboardItem) -> bool {
    if item.entries.iter().any(|e| matches!(e, ClipboardEntry::Image(_) | ClipboardEntry::ExternalPaths(_))) {
        return false;
    }
    let mut texts = texts(item).peekable();
    texts.peek().is_some() && texts.all(names_the_picture)
}

/// GPUI's item with the picture its macOS reader left out beside text
/// that stands for one, if `read` finds one; None to use the item as it is.
pub(crate) fn with_hidden_picture(item: &ClipboardItem, read: impl FnOnce() -> Option<Image>) -> Option<ClipboardItem> {
    if !may_hide_picture(item) {
        return None;
    }
    let picture = read().filter(|p| !p.bytes.is_empty())?;
    let mut entries = item.entries.clone();
    entries.push(ClipboardEntry::Image(picture));
    Some(ClipboardItem { entries })
}

/// The picture on the pasteboard, for the person's own ⌘V only. The tests
/// never read the real one: they put theirs in [`TEST_PASTEBOARD`].
fn pasteboard_picture() -> Option<Image> {
    #[cfg(test)]
    {
        TEST_PASTEBOARD_READS.with(|n| n.set(n.get() + 1));
        TEST_PASTEBOARD.with(|p| p.borrow().clone())
    }
    #[cfg(all(not(test), target_os = "macos"))]
    {
        mac::general_picture()
    }
    // GPUI's other readers give a picture beside the text themselves.
    #[cfg(all(not(test), not(target_os = "macos")))]
    {
        None
    }
}

/// Whether the pasteboard has a picture, asked without reading it (its
/// types only), for a paste core refuses whatever it holds.
fn pasteboard_has_picture() -> bool {
    #[cfg(test)]
    {
        TEST_PASTEBOARD.with(|p| p.borrow().is_some())
    }
    #[cfg(all(not(test), target_os = "macos"))]
    {
        mac::general_has_picture()
    }
    #[cfg(all(not(test), not(target_os = "macos")))]
    {
        false
    }
}

#[cfg(test)]
thread_local! {
    /// The tests' stand-in for the picture beside the text on the Mac's
    /// pasteboard.
    pub(crate) static TEST_PASTEBOARD: std::cell::RefCell<Option<Image>> = const { std::cell::RefCell::new(None) };
    /// How often that picture was read.
    pub(crate) static TEST_PASTEBOARD_READS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Save a pasted picture into `dir` as `pasted-<stamp>.<ext>` in its own
/// type (TIFF, as macOS copies many pictures, becomes PNG: Signal's apps
/// don't show TIFF).
pub(crate) fn save_picture(picture: &Image, dir: &Path, stamp: &str) -> Result<PathBuf, String> {
    let (bytes, ext) = match picture.format {
        ImageFormat::Png => (picture.bytes.clone(), "png"),
        ImageFormat::Jpeg => (picture.bytes.clone(), "jpg"),
        ImageFormat::Gif => (picture.bytes.clone(), "gif"),
        ImageFormat::Webp => (picture.bytes.clone(), "webp"),
        // TIFF, BMP and the rest: as PNG.
        _ => {
            let img = image::load_from_memory(&picture.bytes).map_err(|e| e.to_string())?;
            let mut out = std::io::Cursor::new(Vec::new());
            img.write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
            (out.into_inner(), "png")
        }
    };
    // On Linux it's in a folder that everyone on the computer can read and
    // write in: this one is ours alone, and no link that someone put there.
    if dir.is_symlink() {
        return Err(composer::folder_is_a_link().into());
    }
    crate::places::own_folder(dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("pasted-{stamp}.{ext}"));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

/// "20261215-191402-123" on the local clock (core's, as the phone's):
/// sorts, and two pastes never share a name.
fn pasted_stamp() -> String {
    guild_core::when::file_stamp(crate::local_time::local(crate::local_time::now_ms()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn dir() -> PathBuf {
        // One each: tests run at once, and the same millisecond's would share
        // (and one's clean-up delete the other's file).
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let d = std::env::temp_dir().join(format!("sg-paste-test-{}-{}-{n}", std::process::id(), notify::now_ms()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    pub(super) fn tiff(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([200, 80, 58, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img).write_to(&mut out, image::ImageFormat::Tiff).unwrap();
        out.into_inner()
    }

    fn text(s: &str) -> ClipboardEntry {
        ClipboardEntry::String(ClipboardString::new(s.into()))
    }

    fn picture() -> Image {
        Image::from_bytes(ImageFormat::Tiff, tiff(3, 2))
    }

    #[test]
    fn a_copied_picture_is_saved_as_a_file_and_tiff_becomes_png() {
        let d = dir();
        let item = ClipboardItem::from(picture());
        let Pasted::Picture(p) = what_pasted(&item) else { panic!("a picture") };
        let file = save_picture(p, &d, "20261215-191402-123").unwrap();
        assert_eq!(file, d.join("pasted-20261215-191402-123.png"));
        let back = image::open(&file).unwrap();
        assert_eq!((back.width(), back.height()), (3, 2));

        // A PNG keeps its bytes and its type.
        let png = std::fs::read(&file).unwrap();
        let again = save_picture(&Image::from_bytes(ImageFormat::Png, png.clone()), &d, "x").unwrap();
        assert_eq!(std::fs::read(&again).unwrap(), png);
        assert!(save_picture(&Image::from_bytes(ImageFormat::Tiff, b"not a tiff".to_vec()), &d, "y").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The computer's other people can't read what waits there, nor have it
    /// put in a folder of their choosing.
    #[cfg(unix)]
    #[test]
    fn a_pasted_picture_waits_in_a_folder_of_ours() {
        use std::os::unix::fs::PermissionsExt;
        let d = dir();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        // One from an earlier version, open to all, and a new one.
        let (old, new) = (d.join("old"), d.join("new"));
        std::fs::create_dir(&old).unwrap();
        std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o755)).unwrap();
        for f in [&old, &new] {
            assert!(save_picture(&picture(), f, "x").unwrap().starts_with(f));
            assert_eq!(mode(f), 0o700);
        }
        let (theirs, link) = (d.join("theirs"), d.join("link"));
        std::fs::create_dir(&theirs).unwrap();
        std::os::unix::fs::symlink(&theirs, &link).unwrap();
        assert!(save_picture(&picture(), &link, "x").is_err());
        assert_eq!(std::fs::read_dir(&theirs).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn copied_files_go_as_they_are_not_their_names_or_icons() {
        let d = dir();
        let notes = d.join("notes.txt");
        std::fs::write(&notes, "hi").unwrap();
        // Finder's Copy: the file, its name as text, and its icon.
        let item = ClipboardItem {
            entries: vec![ClipboardEntry::ExternalPaths(ExternalPaths(vec![notes.clone(), d.clone()].into())), text("notes.txt"), ClipboardEntry::Image(picture())],
        };
        assert_eq!(what_pasted(&item), Pasted::Files(vec![notes]), "folders are left out");
        // A folder alone: its name, as text, and not its icon.
        let folder = ClipboardItem { entries: vec![ClipboardEntry::ExternalPaths(ExternalPaths(vec![d.clone()].into())), text("sg-paste-test"), ClipboardEntry::Image(picture())] };
        assert_eq!(what_pasted(&folder), Pasted::Text);
        assert_eq!(what_pasted(&ClipboardItem::new_string("hello".into())), Pasted::Text);
        assert_eq!(what_pasted(&ClipboardItem::from(Image::from_bytes(ImageFormat::Png, vec![]))), Pasted::Text, "an empty picture is nothing");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A picture with text: the picture when the text only stands for it
    /// (a browser's Copy Image), the text when it's real text.
    #[test]
    fn a_picture_with_text_is_the_picture_when_the_text_is_its_address() {
        let pic = picture();
        let with = |t: &str| ClipboardItem { entries: vec![ClipboardEntry::Image(pic.clone()), text(t)] };
        // Safari and Firefox: the image's address.
        for t in ["https://upload.example.org/owl.jpg", "  https://cdn.example.com/media/Fx9?format=jpg&name=small\n", "data:image/png;base64,iVBORw0", "file:///Users/me/Pictures/owl.png", "blob:https://example.org/1f2e"] {
            assert_eq!(what_pasted(&with(t)), Pasted::Picture(&pic), "{t:?}");
        }
        // Its file's name, or nothing (a selection's placeholder for it).
        for t in ["Screenshot 2026-12-15 at 19.14.02.png", "IMG_0042.HEIC", "", "\u{fffc}", " \u{fffc} "] {
            assert_eq!(what_pasted(&with(t)), Pasted::Picture(&pic), "{t:?}");
        }
        // Real text wins: cells from a spreadsheet bring a picture of
        // themselves, and a sentence with a link is still a sentence.
        for t in ["Name\tScore\nAda\t3", "see https://example.org/owl.jpg", "owl", "notes about owl.png\nand more", "~/Pictures/owl.png"] {
            assert_eq!(what_pasted(&with(t)), Pasted::Text, "{t:?}");
        }
        // Order doesn't matter, nor several texts if each stands for it.
        let item = ClipboardItem { entries: vec![text("https://a.example/owl.png"), ClipboardEntry::Image(pic.clone()), text("owl.png")] };
        assert_eq!(what_pasted(&item), Pasted::Picture(&pic));
    }

    /// GPUI's macOS reader gives only the text when there is any: then the
    /// picture beside it is looked for, but only for text that could stand
    /// for one.
    #[test]
    fn the_picture_hidden_behind_text_is_looked_for_only_when_it_could_be_there() {
        let pic = picture();
        let url = ClipboardItem::new_string("https://upload.example.org/owl.jpg".into());
        let filled = with_hidden_picture(&url, || Some(pic.clone())).expect("filled in");
        assert_eq!(what_pasted(&filled), Pasted::Picture(&pic));
        assert_eq!(filled.text().as_deref(), Some("https://upload.example.org/owl.jpg"), "the text is still there");
        // An address with no picture beside it (copied from the address
        // bar) stays text.
        assert!(with_hidden_picture(&url, || None).is_none());
        assert!(with_hidden_picture(&url, || Some(Image::from_bytes(ImageFormat::Png, vec![]))).is_none());
        // Real text: the pasteboard isn't even asked.
        let asked = std::cell::Cell::new(false);
        let words = ClipboardItem::new_string("meet at the owl statue".into());
        assert!(with_hidden_picture(&words, || {
            asked.set(true);
            Some(pic.clone())
        })
        .is_none());
        assert!(!asked.get());
        // GPUI already gave a picture or files: nothing to add.
        assert!(with_hidden_picture(&ClipboardItem::from(pic.clone()), || panic!("not asked")).is_none());
        let files = ClipboardItem { entries: vec![ClipboardEntry::ExternalPaths(ExternalPaths(vec![PathBuf::from("/tmp/x.png")].into())), text("x.png")] };
        assert!(with_hidden_picture(&files, || panic!("not asked")).is_none());
    }

    #[test]
    fn names_that_stand_for_a_picture() {
        assert!(names_the_picture("HTTPS://EXAMPLE.ORG/A"));
        assert!(names_the_picture("cat.GIF"));
        assert!(!names_the_picture("https://example.org/a b"));
        assert!(!names_the_picture(&format!("https://example.org/{}", "a".repeat(3000))));
        assert!(!names_the_picture("cat.pdf"));
        assert!(!names_the_picture("mailto:someone@example.org"));
    }

    #[test]
    fn stamps_read_as_dates() {
        let s = pasted_stamp();
        assert_eq!(s.len(), "20261215-191402-123".len(), "{s}");
        assert!(s.starts_with("20"), "{s}");
    }
}
