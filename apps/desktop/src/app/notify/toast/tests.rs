//! What a toast is and what becomes of its picture and presses, with a
//! stand-in for Windows; on every desktop, as none of it needs one.

use super::*;
use tokio::sync::mpsc::unbounded_channel;
// gpui's glob exports its own `test`; we want Rust's.
use core::prelude::v1::test;
use guild_core::notify_buttons::chat;

fn note(tag: &str, title: &str, body: &str) -> Note {
    Note { tag: tag.into(), title: title.into(), body: body.into(), buttons: chat(true), photo: None, kind: Kind::Chat, quiet: false, silent: false, toast: None }
}

fn face() -> image::RgbaImage {
    image::RgbaImage::from_pixel(4, 4, image::Rgba([1, 2, 3, 255]))
}

/// (Element, attributes, text), in order.
fn read(xml: &str) -> Vec<(String, Vec<(String, String)>, String)> {
    let doc = roxmltree::Document::parse(xml).unwrap_or_else(|e| panic!("{e}: {xml}"));
    doc.descendants()
        .filter(|n| n.is_element())
        .map(|n| (n.tag_name().name().to_string(), n.attributes().map(|a| (a.name().to_string(), a.value().to_string())).collect(), n.text().unwrap_or("").to_string()))
        .collect()
}

fn attr<'a>(e: &'a (String, Vec<(String, String)>, String), name: &str) -> Option<&'a str> {
    e.1.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
}

#[test]
fn a_chats_toast_has_the_picture_the_box_and_cores_buttons() {
    let photo = if cfg!(windows) { PathBuf::from(r"C:\Users\Zoë Q\cache\1-2.png") } else { PathBuf::from("/tmp/Zoë Q/1-2.png") };
    let x = read(&xml(&note("g1+/=", "#general", "Ada: hi"), 7, Some(&photo)));
    let names: Vec<_> = x.iter().map(|e| e.0.as_str()).collect();
    assert_eq!(names, ["toast", "visual", "binding", "text", "text", "image", "actions", "input", "action", "action", "audio"]);
    assert_eq!(attr(&x[0], "launch"), Some("open|7|g1+/="));
    assert_eq!(attr(&x[0], "duration"), None);
    assert_eq!((x[3].2.as_str(), x[4].2.as_str()), ("#general", "Ada: hi"));
    let src = attr(&x[5], "src").unwrap();
    assert!(src.starts_with("file:///") && src.ends_with("/Zo%C3%AB%20Q/cache/1-2.png") || src == "file:///tmp/Zo%C3%AB%20Q/1-2.png", "{src}");
    assert_eq!(attr(&x[5], "hint-crop"), Some("circle"));
    assert_eq!((attr(&x[7], "id"), attr(&x[7], "placeHolderContent")), (Some("reply"), Some("Message")));
    assert_eq!((attr(&x[8], "content"), attr(&x[8], "arguments")), (Some("Mark As Read"), Some("read|7|g1+/=")));
    assert_eq!((attr(&x[9], "content"), attr(&x[9], "arguments"), attr(&x[9], "hint-inputId")), (Some("Reply"), Some("reply|7|g1+/="), Some("reply")));
    assert_eq!(attr(&x[10], "silent"), Some("true"), "quiet, as the Mac's");
}

#[test]
fn where_we_cant_post_theres_no_box_and_a_ring_stays_longer() {
    let x = read(&xml(&Note { buttons: chat(false), ..note("g1", "#news", "hi") }, 1, None));
    assert!(!x.iter().any(|e| e.0 == "input" || e.0 == "image"));
    assert_eq!(x.iter().filter(|e| e.0 == "action").count(), 1);
    let ring = read(&xml(&Note { buttons: vec![], kind: Kind::Ring, ..note("call-1", "Ada", "Incoming voice call") }, 1, None));
    assert_eq!(attr(&ring[0], "duration"), Some("long"));
    assert!(!ring.iter().any(|e| e.0 == "actions"));
}

/// Other people write the names and messages: they stay text, whatever
/// they hold, and the toast stays under Windows' 5 KB.
#[test]
fn what_people_write_stays_text() {
    let nasty = "</text><image src=\"https://example.com/x.png\"/>&amp; <b>\"hi\"</b> 'x' \u{0}\u{1b}\u{FFFE}\nnext";
    let made = xml(&note("g1\"/><x a=\"", nasty, nasty), 1, None);
    let x = read(&made);
    assert!(!x.iter().any(|e| ["image", "b", "x"].contains(&e.0.as_str())), "{made}");
    let clean = "</text><image src=\"https://example.com/x.png\"/>&amp; <b>\"hi\"</b> 'x' \nnext";
    assert_eq!(x[4].2, clean);
    assert_eq!(read_args(attr(&x[0], "launch").unwrap()), Some((None, 1, "g1\"/><x a=\"".into())));
    let long = xml(&note("g1", &"\"".repeat(9_000), &"👋".repeat(9_000)), 1, None);
    assert!(long.len() < 5_000, "{}", long.len());
    assert!(read(&long)[4].2.ends_with('…'));
}

#[test]
fn arguments_come_back_as_they_went() {
    for (action, tag) in [("open", "g1"), ("read", "reply-failed:g1+/="), ("reply", "a|b|c"), ("open", "event:e1")] {
        let back = read_args(&press_args(action, 42, tag)).unwrap();
        assert_eq!(back, ((action != "open").then(|| action.to_string()), 42, tag.to_string()));
    }
    assert_eq!(read_args(""), None);
    assert_eq!(read_args("open|x|g1"), None);
    let long = key(&"g".repeat(200));
    assert!(long.len() <= 64 && long != key("g") && key("g") == key("g"));
    let (a, b) = (number(), number());
    assert!(b > a);
}

/// Windows, for the tests: what's up, and whether it takes any.
#[derive(Default)]
struct Fake {
    up: Vec<Made>,
    log: Vec<String>,
    refuses: bool,
}

impl Shelf for Fake {
    fn show(&mut self, t: &Made) -> Result<(), String> {
        if self.refuses {
            return Err("no such class".into());
        }
        self.up.retain(|u| u.key != t.key);
        self.up.push(t.clone());
        Ok(())
    }
    fn remove(&mut self, key: &str) {
        self.log.push(format!("remove {key}"));
        self.up.retain(|u| u.key != key);
    }
}

struct Dir(PathBuf);

impl Dir {
    fn new(what: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("sg-toasts-{what}-{}-{}", std::process::id(), number()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
    fn files(&self) -> usize {
        std::fs::read_dir(&self.0).unwrap().count()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn with_face(tag: &str) -> Box<Note> {
    Box::new(Note { photo: Some(face()), ..note(tag, "t", "b") })
}

/// Each picture is there exactly as long as its toast.
#[test]
fn a_picture_goes_with_its_toast() {
    let dir = Dir::new("files");
    let (events, mut heard) = unbounded_channel();
    let mut k = Keeper::new(Fake::default(), Some(dir.0.clone()), events);
    k.on(Command::Show(with_face("g1")));
    k.on(Command::Show(with_face("g2")));
    assert_eq!((k.shelf.up.len(), dir.files()), (2, 2));
    // The one Windows was told of is there to read.
    let x = read(&k.shelf.up[0].xml);
    let file = k.up[0].photo.clone().unwrap();
    assert_eq!(attr(x.iter().find(|e| e.0 == "image").unwrap(), "src"), Some(file_uri(&file).as_str()));
    assert_eq!(std::fs::read(&file).unwrap(), photo::png(&face()));

    // A newer one for the chat takes its place, and its picture's.
    k.on(Command::Show(with_face("g1")));
    assert_eq!((k.shelf.up.len(), dir.files()), (2, 2));
    assert!(!file.exists());
    // Read here: gone. Pressed, or swept away: gone.
    k.on(Command::Dismiss("g2".into()));
    assert_eq!((k.shelf.up.len(), dir.files()), (1, 1));
    let n = k.up[0].n;
    k.on(Command::Gone(n + 1000));
    assert_eq!(dir.files(), 1, "another's");
    k.on(Command::Gone(n));
    assert_eq!(dir.files(), 0);
    // One we never posted this run may still be in Windows' list.
    k.on(Command::Dismiss("from before".into()));
    assert_eq!(k.shelf.log.last().unwrap(), &format!("remove {}", key("from before")));

    // Never more than Windows shows, and none left behind at the end.
    for i in 0..PICTURES + 5 {
        k.on(Command::Show(with_face(&format!("many{i}"))));
    }
    assert_eq!(dir.files(), PICTURES);
    let (tx, mut done) = tokio::sync::oneshot::channel();
    k.on(Command::Quit(tx));
    assert_eq!(done.try_recv(), Ok(()));
    assert_eq!(dir.files(), 0);
    assert!(heard.try_recv().is_err());
}

/// Read in part: the toast that's up says what's left, without popping up,
/// and its picture with it. None up, or Windows refusing, changes nothing.
#[test]
fn one_that_says_less_goes_where_one_is_up() {
    let dir = Dir::new("less");
    let (events, mut heard) = unbounded_channel();
    let mut k = Keeper::new(Fake::default(), Some(dir.0.clone()), events);
    let less = || Box::new(Note { quiet: true, body: "less".into(), ..*with_face("g1") });
    k.on(Command::Show(less()));
    assert_eq!((k.shelf.up.len(), dir.files()), (0, 0));
    k.on(Command::Show(with_face("g1")));
    k.on(Command::Show(less()));
    assert_eq!((k.shelf.up.len(), dir.files(), k.up.len()), (1, 1, 1));
    assert!(k.shelf.up[0].quiet && k.shelf.up[0].xml.contains("less"));
    k.shelf.refuses = true;
    k.on(Command::Show(less()));
    assert_eq!((k.up.len(), dir.files()), (1, 1), "the last stays, picture and all");
    k.on(Command::Gone(k.up[0].n));
    k.shelf.refuses = false;
    k.on(Command::Show(less()));
    assert_eq!((k.up.len(), dir.files()), (0, 0), "swept away: not brought back");
    assert!(heard.try_recv().is_err(), "never in our own window");
}

/// Windows can't show it (Wine has no toasts): the app is told, and
/// nothing's left on disk.
#[test]
fn one_windows_refuses_comes_back() {
    let dir = Dir::new("refused");
    let (events, mut heard) = unbounded_channel();
    let mut k = Keeper::new(Fake { refuses: true, ..Default::default() }, Some(dir.0.clone()), events);
    k.on(Command::Show(with_face("g1")));
    assert!(matches!(heard.try_recv(), Ok(Event::NotShown(n)) if n.tag == "g1"));
    assert_eq!(dir.files(), 0);
    assert!(k.up.is_empty());
}

/// Windows tells us of one press twice (its event and our class): a typed
/// reply goes once. What's in the box counts only for Reply.
#[test]
fn a_press_counts_once() {
    let (events, mut heard) = unbounded_channel();
    let (commands, mut posts) = unbounded_channel();
    let p = Presses::new(events, commands);
    p.pressed(&press_args("reply", 5, "g1"), Some("on my way".into()));
    p.clone().pressed(&press_args("reply", 5, "g1"), Some("on my way".into()));
    p.pressed(&press_args("read", 6, "g2"), Some("half a thought".into()));
    p.pressed(&press_args("open", 7, "g3"), Some("".into()));
    p.pressed("something else", None);
    let mut all = vec![];
    while let Ok(Event::Pressed { tag, action, typed, .. }) = heard.try_recv() {
        all.push((tag, action, typed));
    }
    assert_eq!(all, [("g1".into(), Some("reply".into()), Some("on my way".into())), ("g2".into(), Some("read".into()), None), ("g3".into(), None, None)]);
    let gone: Vec<_> = std::iter::from_fn(|| posts.try_recv().ok()).map(|c| format!("{c:?}")).collect();
    assert_eq!(gone, ["Gone(5)", "Gone(6)", "Gone(7)"]);
}
