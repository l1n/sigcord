//! Every picture the app draws (docs/design/picture-memory.md). GPUI's own
//! `img` decodes a picture whole and keeps it until the app quits. [`img`]
//! here, which the app's modules use in its place, decodes off the main
//! thread at the size it's drawn, keeps what's on the screen, and lets go
//! of the rest past a budget, its copy on the graphics card with it. Core
//! says how big, how much and what goes first (guild_core::pictures).

use gpui_kit::*;
use guild_core::pictures as rules;
use guild_core::pictures::{Fit, Shelf};
use guild_core::sticker_art::Frame;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Pictures decoded at once: each holds its whole self while it's made
/// small, 36 MB for a camera's photo.
const DECODING: usize = 2;
/// Files read at once. Most are on the disk; one that isn't mustn't hold
/// the others up.
const READING: usize = 6;
/// Files as read, for a picture wanted at another size soon after.
const READ: usize = 24 << 20;
/// The stand-ins ([`rules::tiny`]): some 600 pictures'.
const TINIES: usize = 2 << 20;
/// Longer than this isn't a face or an emoji.
const BIG: i32 = 256;
/// One that couldn't be read or drawn is tried again after this.
const AGAIN: Duration = Duration::from_secs(60);

// ------------------------------------------------------------ what to draw

/// Bytes on their way, on the main thread.
pub type Reading = Pin<Box<dyn Future<Output = Result<Vec<u8>, String>>>>;

/// Which picture: one name, one picture.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Id {
    Image(u64),
    File(Arc<Path>),
    Named(SharedString),
}

#[derive(Clone)]
enum File {
    Here(Arc<Vec<u8>>),
    Kit(Arc<Image>),
    Disk(Arc<Path>),
    Ask(Rc<dyn Fn() -> Reading>),
}

/// A picture's file: where to read it whenever it's to be decoded, or, a
/// small one, its bytes.
#[derive(Clone)]
pub struct Held {
    id: Id,
    file: File,
}

impl Held {
    /// One that `read` gives, under a name of its own.
    pub fn named(name: impl Into<SharedString>, read: impl Fn() -> Reading + 'static) -> Self {
        Held { id: Id::Named(name.into()), file: File::Ask(Rc::new(read)) }
    }

    /// A small one, held: a face, an emoji.
    pub fn of(bytes: Arc<Vec<u8>>) -> Self {
        use std::hash::{Hash as _, Hasher as _};
        let mut h = std::hash::DefaultHasher::new();
        bytes.hash(&mut h);
        Held { id: Id::Image(h.finish()), file: File::Here(bytes) }
    }

    /// The same picture, but read as `other` is from now on.
    pub fn read_from(self, other: &Held) -> Self {
        Held { id: self.id, file: other.file.clone() }
    }

    /// Its own size, where its bytes are here.
    pub fn dims(&self) -> Option<(u32, u32)> {
        match &self.file {
            File::Here(b) => crate::media::image_dims(b),
            File::Kit(i) => crate::media::image_dims(&i.bytes),
            File::Disk(_) | File::Ask(_) => None,
        }
    }

    /// Its file's bytes, to save, copy or open it elsewhere.
    pub fn bytes(&self, cx: &App) -> Reading {
        match &self.file {
            File::Here(b) => {
                let b = b.clone();
                Box::pin(async move { Ok(b.to_vec()) })
            }
            File::Kit(i) => {
                let i = i.clone();
                Box::pin(async move { Ok(i.bytes.clone()) })
            }
            File::Disk(p) => {
                let p = p.clone();
                Box::pin(cx.background_executor().spawn(async move { std::fs::read(p).map_err(|e| e.to_string()) }))
            }
            File::Ask(read) => read(),
        }
    }
}

impl From<Arc<Image>> for Held {
    fn from(i: Arc<Image>) -> Self {
        Held { id: Id::Image(i.id()), file: File::Kit(i) }
    }
}

impl From<PathBuf> for Held {
    fn from(p: PathBuf) -> Self {
        let p: Arc<Path> = p.into();
        Held { id: Id::File(p.clone()), file: File::Disk(p) }
    }
}

/// What [`img`] draws.
#[derive(Clone)]
pub enum Source {
    /// Pixels somebody else keeps: a video's frame, a sticker's.
    Ready(Arc<RenderImage>),
    Held(Held),
}

impl<T: Into<Held>> From<T> for Source {
    fn from(h: T) -> Self {
        Source::Held(h.into())
    }
}

impl From<Arc<RenderImage>> for Source {
    fn from(p: Arc<RenderImage>) -> Self {
        Source::Ready(p)
    }
}

impl From<ImageSource> for Source {
    fn from(s: ImageSource) -> Self {
        match s {
            ImageSource::Render(p) => Source::Ready(p),
            ImageSource::Image(i) => i.into(),
            // Nothing in the app makes one.
            ImageSource::Resource(_) | ImageSource::Custom(_) => Source::Ready(Arc::new(RenderImage::new(Vec::<image::Frame>::new()))),
        }
    }
}

// ------------------------------------------------------------ drawing it

/// A picture in a box: give it a size, and [`Drawn::object_fit`] if it
/// isn't to show whole.
pub fn img(source: impl Into<Source>) -> Drawn {
    Drawn { source: source.into(), style: StyleRefinement::default(), fit: ObjectFit::Contain, mark: None }
}

pub struct Drawn {
    source: Source,
    style: StyleRefinement,
    fit: ObjectFit,
    mark: Option<AnyElement>,
}

impl Drawn {
    pub fn object_fit(mut self, fit: ObjectFit) -> Self {
        self.fit = fit;
        self
    }

    /// For the tests to find it by, as GPUI's own.
    #[cfg_attr(not(any(test, feature = "screenshot")), allow(unused_mut, unused_variables))]
    pub fn debug_selector(mut self, name: impl FnOnce() -> String) -> Self {
        #[cfg(any(test, feature = "screenshot"))]
        {
            self.mark = Some(div().absolute().inset_0().debug_selector(name).into_any_element());
        }
        self
    }
}

impl Styled for Drawn {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl Element for Drawn {
    type RequestLayoutState = Style;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, Style) {
        let mut style = Style::default();
        style.refine(&self.style);
        let mark = self.mark.as_mut().map(|m| m.request_layout(window, cx));
        (window.request_layout(style.clone(), mark, cx), style)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut Style, window: &mut Window, cx: &mut App) {
        if let Some(m) = &mut self.mark {
            m.prepaint(window, cx);
        }
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, style: &mut Style, _: &mut (), window: &mut Window, cx: &mut App) {
        if let Some(m) = &mut self.mark {
            m.paint(window, cx);
        }
        let radii = style.corner_radii.to_pixels(window.rem_size());
        style.paint(bounds, window, cx, |window, cx| {
            // A chat draws a screenful more than shows, either way. One off
            // the screen would still take its room on the graphics card.
            let mask = window.content_mask().bounds;
            let on_screen = mask.intersects(&bounds);
            let (picture, frame, size) = match &self.source {
                Source::Ready(p) if on_screen && p.frame_count() > 0 => (p.clone(), 0, p.size(0)),
                Source::Ready(_) => return,
                Source::Held(h) => {
                    if !on_screen && !soon(&mask, &bounds) {
                        return;
                    }
                    let Some(got) = want(h, bounds.size, &self.fit, on_screen, window, cx) else { return };
                    got
                }
            };
            if on_screen {
                if let Err(e) = window.paint_image(bounds, self.fit.get_bounds(bounds, size), radii, picture, frame, false) {
                    tracing::warn!("a picture wasn't drawn: {e}");
                }
            }
        });
    }
}

/// Within a screenful above or below: decoded before it's scrolled to.
fn soon(mask: &Bounds<Pixels>, bounds: &Bounds<Pixels>) -> bool {
    let high = mask.size.height;
    mask.extend(Edges { top: high, right: px(0.), bottom: high, left: px(0.) }).intersects(bounds)
}

// ------------------------------------------------------------ keeping it

type Key = (Id, (u32, u32));

struct Pictures(Rc<RefCell<Store>>);
impl Global for Pictures {}

struct Store {
    /// Decoded, by the size they are.
    kept: Shelf<Key, Arc<RenderImage>>,
    tiny: Shelf<Id, Arc<RenderImage>>,
    read: Shelf<Id, Arc<Vec<u8>>>,
    known: HashMap<Id, Known>,
    asked: HashMap<Id, Asked>,
    /// Bigger animations on the screen, playing.
    playing: HashMap<Id, Playing>,
    windows: HashMap<WindowId, Shown>,
    reading: usize,
    decoding: usize,
    /// Counts the asking: the newest is wanted most.
    turn: u64,
    /// Every animation counts from here, so the same emoji twice is in step.
    epoch: Instant,
    wake: Option<Instant>,
    waiting: HashSet<EntityId>,
}

#[derive(Default)]
struct Known {
    natural: (u32, u32),
    /// The sizes of it that are kept.
    sizes: Vec<(u32, u32)>,
    /// It moves, and is too much to keep whole.
    plays_on: bool,
    failed: Option<Instant>,
}

struct Asked {
    held: Held,
    room: (f32, f32),
    fit: Fit,
    on_screen: bool,
    window: WindowId,
    views: HashSet<EntityId>,
    turn: u64,
    /// Asked for in the frame being drawn.
    now: bool,
    stage: Stage,
}

enum Stage {
    ToRead,
    Reading,
    ToDecode(Arc<Vec<u8>>),
    Decoding,
}

struct Playing {
    size: (u32, u32),
    /// None until its file has been read.
    frames: Option<Receiver<Frame>>,
    now: Option<Arc<RenderImage>>,
    until: Instant,
}

/// What a window shows.
#[derive(Default)]
struct Shown {
    drawing: bool,
    /// So far in the frame being drawn, and in the one before.
    next: HashSet<Key>,
    last: HashSet<Key>,
    plays: HashSet<Id>,
}

fn store(cx: &mut App) -> Rc<RefCell<Store>> {
    if !cx.has_global::<Pictures>() {
        let epoch = cx.background_executor().now();
        cx.set_global(Pictures(Rc::new(RefCell::new(Store {
            kept: Shelf::new(rules::KEPT),
            tiny: Shelf::new(TINIES),
            read: Shelf::new(READ),
            known: HashMap::new(),
            asked: HashMap::new(),
            playing: HashMap::new(),
            windows: HashMap::new(),
            reading: 0,
            decoding: 0,
            turn: 0,
            epoch,
            wake: None,
            waiting: HashSet::new(),
        }))));
    }
    cx.global::<Pictures>().0.clone()
}

/// A window starts drawing: called by the main window's view, so a frame
/// without a picture lets go of the last one's too. (Any other window's
/// begins with its first picture.)
pub fn drawing(window: &Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let store = store(cx);
    let mut s = store.borrow_mut();
    let w = s.windows.entry(id).or_default();
    if !std::mem::replace(&mut w.drawing, true) {
        // Once it's drawn.
        cx.defer(move |cx| drawn(id, cx));
    }
}

/// The picture for a box, at a size that does or, until that's decoded,
/// what there is of it; which frame; and its own size.
fn want(held: &Held, room: Size<Pixels>, fit: &ObjectFit, on_screen: bool, window: &mut Window, cx: &mut App) -> Option<(Arc<RenderImage>, usize, Size<DevicePixels>)> {
    drawing(window, cx);
    let store = store(cx);
    let mut s = store.borrow_mut();
    let s = &mut *s;
    let now = cx.background_executor().now();
    let scale = window.scale_factor();
    let room = (f32::from(room.width) * scale, f32::from(room.height) * scale);
    let fit = if matches!(fit, ObjectFit::Cover) { Fit::Cover } else { Fit::Contain };
    let (id, win) = (&held.id, window.window_handle().window_id());
    s.turn += 1;

    let known = s.known.get(id);
    let size = known.filter(|k| !k.sizes.is_empty()).map(|k| rules::decode_size(k.natural, room, fit, false));
    let best = known.zip(size).and_then(|(k, size)| k.sizes.iter().filter(|h| rules::does(**h, size)).min().or(k.sizes.iter().max()).copied());
    // One of twice the sides would do, and look worse: nothing smooths it.
    let does = best.zip(size).is_some_and(|(have, size)| rules::does(have, size) && have.0 <= size.0.saturating_mul(2).max(2));
    if !does && known.and_then(|k| k.failed).is_none_or(|at| now.saturating_duration_since(at) > AGAIN) {
        let (turn, view) = (s.turn, window.current_view());
        let read = s.read.get(id).cloned();
        let a = s.asked.entry(id.clone()).or_insert_with(|| Asked {
            held: held.clone(),
            room,
            fit,
            on_screen,
            window: win,
            views: HashSet::new(),
            turn,
            now: false,
            stage: read.map_or(Stage::ToRead, Stage::ToDecode),
        });
        // Drawn twice in a frame, at two sizes: the bigger.
        a.room = if a.now { (a.room.0.max(room.0), a.room.1.max(room.1)) } else { room };
        a.on_screen = on_screen || (a.now && a.on_screen);
        a.views.insert(view);
        (a.fit, a.window, a.turn, a.now) = (fit, win, turn, true);
    }

    let shown = s.windows.entry(win).or_default();
    let Some(best) = best else { return s.tiny.get(id).map(|t| (t.clone(), 0, t.size(0))) };
    let key = (id.clone(), best);
    let picture = s.kept.get(&key)?.clone();
    shown.next.insert(key);
    let known = s.known.get(id)?;
    let natural = Size { width: DevicePixels(known.natural.0 as i32), height: DevicePixels(known.natural.1 as i32) };
    let moves = known.plays_on || picture.frame_count() > 1;
    if !moves || !on_screen || crate::app::less_motion(cx) {
        return Some((picture, 0, natural));
    }
    let awake = crate::app::in_front(window) || crate::app::ANIMATE_UNFOCUSED.load(std::sync::atomic::Ordering::Relaxed);
    if known.plays_on {
        shown.plays.insert(id.clone());
        let (frame, next) = s.play(held, best, picture, now, awake, cx);
        if let Some(at) = next.filter(|_| awake) {
            wake_at(s, at, window.current_view(), cx);
        }
        return Some((frame, 0, natural));
    }
    let (frame, left) = frame_at(&picture, now.saturating_duration_since(s.epoch));
    if awake {
        wake_at(s, now + left, window.current_view(), cx);
    }
    Some((picture, frame, natural))
}

fn delay(p: &RenderImage, frame: usize) -> u64 {
    let (n, d) = p.delay(frame).numer_denom_ms();
    (n / d.max(1)).max(1) as u64
}

/// The frame `since` the start, and how long it has left.
fn frame_at(p: &RenderImage, since: Duration) -> (usize, Duration) {
    let total: u64 = (0..p.frame_count()).map(|i| delay(p, i)).sum();
    let mut t = since.as_millis() as u64 % total.max(1);
    for i in 0..p.frame_count() {
        let d = delay(p, i);
        if t < d {
            return (i, Duration::from_millis(d - t));
        }
        t -= d;
    }
    (0, Duration::from_millis(100))
}

/// Draw these views again at `at`, for an animation's next frame: one
/// timer, for the soonest.
fn wake_at(s: &mut Store, at: Instant, view: EntityId, cx: &mut App) {
    s.waiting.insert(view);
    if s.wake.is_some_and(|w| w <= at) {
        return;
    }
    s.wake = Some(at);
    let wait = at.saturating_duration_since(cx.background_executor().now());
    cx.spawn(async move |cx| {
        cx.background_executor().timer(wait).await;
        cx.update(|cx| {
            let views = {
                let store = store(cx);
                let mut s = store.borrow_mut();
                // An earlier one was asked for since, and has it.
                if s.wake != Some(at) {
                    return;
                }
                s.wake = None;
                std::mem::take(&mut s.waiting)
            };
            views.into_iter().for_each(|v| cx.notify(v));
        });
    })
    .detach();
}

impl Store {
    /// A big animation's frame now, and when the next is due.
    fn play(&mut self, held: &Held, size: (u32, u32), first: Arc<RenderImage>, now: Instant, awake: bool, cx: &mut App) -> (Arc<RenderImage>, Option<Instant>) {
        // Bigger than it plays: from the start, at that size.
        if self.playing.get(&held.id).is_some_and(|p| !rules::does(p.size, size)) {
            self.stop(&held.id).into_iter().for_each(|p| cx.drop_image(p, None));
        }
        let Some(p) = self.playing.get_mut(&held.id) else {
            self.playing.insert(held.id.clone(), Playing { size, frames: None, now: None, until: now });
            let (id, bytes) = (held.id.clone(), held.bytes(cx));
            cx.spawn(async move |cx| {
                let Ok(bytes) = bytes.await else { return };
                cx.update(|cx| {
                    let store = store(cx);
                    let mut s = store.borrow_mut();
                    // Gone from the screen meanwhile: not started.
                    if let Some(p) = s.playing.get_mut(&id).filter(|p| p.size == size && p.frames.is_none()) {
                        p.frames = play_apart(bytes, size);
                    }
                });
            })
            .detach();
            return (first, Some(now + Duration::from_millis(50)));
        };
        let mut next = p.until;
        if now >= p.until && awake {
            next = now + Duration::from_millis(15);
            match p.frames.as_ref().map(|f| f.try_recv()) {
                Some(Ok(f)) => {
                    // A late one doesn't make the rest hurry.
                    p.until = now + Duration::from_millis(f.delay_ms as u64);
                    next = p.until;
                    if let Some(old) = std::mem::replace(&mut p.now, ready(vec![f])) {
                        cx.drop_image(old, None);
                    }
                }
                // It stopped: its file goes no further.
                Some(Err(TryRecvError::Disconnected)) => return (p.now.clone().unwrap_or(first), None),
                Some(Err(TryRecvError::Empty)) | None => {}
            }
        }
        (p.now.clone().unwrap_or(first), Some(next))
    }

    fn stop(&mut self, id: &Id) -> Option<Arc<RenderImage>> {
        self.playing.remove(id).and_then(|p| p.now)
    }

    /// Whether a window shows it, now or in the frame before.
    fn in_use(windows: &HashMap<WindowId, Shown>, k: &Key) -> bool {
        windows.values().any(|w| w.last.contains(k) || w.next.contains(k))
    }

    /// A window's frame is drawn: what it no longer shows may go. What to
    /// take off the graphics card.
    fn drawn(&mut self, window: WindowId, open: &HashSet<WindowId>) -> Vec<Arc<RenderImage>> {
        let mut left = HashSet::new();
        self.windows.retain(|w, _| open.contains(w));
        if let Some(w) = self.windows.get_mut(&window) {
            w.drawing = false;
            left = std::mem::replace(&mut w.last, std::mem::take(&mut w.next));
        }
        // A photo off the screen is kept once, not on the graphics card
        // too: handing it over again takes a third of a millisecond.
        left.retain(|k| !Self::in_use(&self.windows, k));
        let mut gone: Vec<Arc<RenderImage>> = left.iter().filter_map(|k| self.kept.peek(k)).filter(|p| { let s = p.size(0); s.width.0.max(s.height.0) > BIG }).cloned().collect();
        // Scrolled past before its turn came.
        let read = &mut self.read;
        self.asked.retain(|id, a| {
            let mine = a.window == window || !open.contains(&a.window);
            if !mine || std::mem::take(&mut a.now) {
                return true;
            }
            match &a.stage {
                Stage::ToRead => false,
                Stage::ToDecode(b) => {
                    read.put(id.clone(), b.clone(), b.len());
                    false
                }
                Stage::Reading | Stage::Decoding => true,
            }
        });
        self.read.trim(|_| false);
        let plays: HashSet<Id> = self.windows.values_mut().flat_map(|w| if w.drawing { w.plays.clone() } else { std::mem::take(&mut w.plays) }).collect();
        // Another window's plays are known only while it draws: its own
        // frame ends them.
        let ended: Vec<Id> = self.playing.keys().filter(|id| !plays.contains(*id) && !self.windows.iter().any(|(w, s)| *w != window && s.last.iter().any(|k| k.0 == **id))).cloned().collect();
        gone.extend(ended.iter().filter_map(|id| self.stop(id)));
        gone.extend(self.trim(false));
        gone
    }

    fn trim(&mut self, everything: bool) -> Vec<Arc<RenderImage>> {
        let windows = &self.windows;
        let kept = if everything { self.kept.empty(|k| Self::in_use(windows, k)) } else { self.kept.trim(|k| Self::in_use(windows, k)) };
        let tiny = if everything { self.tiny.empty(|_| false) } else { self.tiny.trim(|_| false) };
        let mut gone = vec![];
        for ((id, size), p) in kept {
            if let Some(k) = self.known.get_mut(&id) {
                k.sizes.retain(|s| *s != size);
            }
            gone.push(p);
        }
        gone.extend(tiny.into_iter().map(|(_, p)| p));
        // What's left of a picture is a few numbers: thousands are nothing,
        // but there's no end to them.
        if self.known.len() > 8192 {
            self.known.retain(|_, k| !k.sizes.is_empty());
        }
        gone
    }

    /// The next file to read.
    fn to_read(&mut self) -> Option<Held> {
        if self.reading >= READING {
            return None;
        }
        let id = self.first(|s| matches!(s, Stage::ToRead))?;
        let a = self.asked.get_mut(&id)?;
        a.stage = Stage::Reading;
        self.reading += 1;
        Some(a.held.clone())
    }

    fn to_decode(&mut self) -> Option<(Id, Arc<Vec<u8>>, (f32, f32), Fit, bool)> {
        if self.decoding >= DECODING {
            return None;
        }
        let id = self.first(|s| matches!(s, Stage::ToDecode(_)))?;
        let a = self.asked.get_mut(&id)?;
        // Not one that's here bigger, and wanted small.
        let growing = self.known.get(&id).and_then(|k| k.sizes.iter().max().map(|have| !rules::does(*have, rules::decode_size(k.natural, a.room, a.fit, false)))).unwrap_or(false);
        let Stage::ToDecode(bytes) = std::mem::replace(&mut a.stage, Stage::Decoding) else { return None };
        self.decoding += 1;
        Some((id, bytes, a.room, a.fit, growing))
    }

    /// On the screen first, small ones (faces, emoji) before photos, then
    /// the last asked for.
    fn first(&self, stage: impl Fn(&Stage) -> bool) -> Option<Id> {
        let size = |a: &Asked| (a.room.0 * a.room.1 / 40_000.) as u64;
        self.asked.iter().filter(|(_, a)| stage(&a.stage)).min_by_key(|(_, a)| (!a.on_screen, size(a), u64::MAX - a.turn)).map(|(id, _)| id.clone())
    }

    fn failed(&mut self, id: &Id, now: Instant, why: &str) {
        tracing::warn!("a picture can't be drawn: {why}");
        self.asked.remove(id);
        self.known.entry(id.clone()).or_default().failed = Some(now);
    }
}

fn drawn(window: WindowId, cx: &mut App) {
    let open = cx.windows().iter().map(|w| w.window_id()).collect();
    let store = store(cx);
    let gone = store.borrow_mut().drawn(window, &open);
    gone.into_iter().for_each(|p| cx.drop_image(p, None));
    work(cx);
}

/// Start what there's room for.
fn work(cx: &mut App) {
    let store = store(cx);
    loop {
        let Some(held) = store.borrow_mut().to_read() else { break };
        let bytes = held.bytes(cx);
        cx.spawn(async move |cx| {
            let t = Instant::now();
            let got = bytes.await;
            tracing::debug!("read {} bytes in {:?}", got.as_ref().map_or(0, |b| b.len()), t.elapsed());
            cx.update(|cx| {
                {
                    let (store, now) = (self::store(cx), cx.background_executor().now());
                    let mut s = store.borrow_mut();
                    s.reading -= 1;
                    match got {
                        Ok(b) => read_in(&mut s, held.id, b),
                        Err(e) => s.failed(&held.id, now, &e),
                    }
                }
                work(cx);
            });
        })
        .detach();
    }
    loop {
        let Some((id, bytes, room, fit, growing)) = store.borrow_mut().to_decode() else { break };
        let made = cx.background_executor().spawn(async move {
            let t = Instant::now();
            let p = rules::decode(&bytes, |natural| rules::decode_size(natural, room, fit, growing), true, rules::MOVING)?;
            let tiny = p.frames.first().and_then(rules::tiny);
            tracing::debug!("decoded {:?} at {:?} in {:?}", p.natural, p.frames.first().map(|f| (f.width, f.height)), t.elapsed());
            Ok((p, tiny))
        });
        cx.spawn(async move |cx| {
            let made: Result<_, String> = made.await;
            cx.update(|cx| {
                decoded(id, made, cx);
                work(cx);
            });
        })
        .detach();
    }
}

fn read_in(s: &mut Store, id: Id, bytes: Vec<u8>) {
    // Forgotten while it was read: nothing of it stays.
    let Some(a) = s.asked.get_mut(&id) else { return };
    let bytes = Arc::new(bytes);
    if matches!(a.stage, Stage::Reading | Stage::ToRead) {
        a.stage = Stage::ToDecode(bytes.clone());
    }
    s.read.put(id, bytes.clone(), bytes.len());
    s.read.trim(|_| false);
}

fn decoded(id: Id, made: Result<(rules::Picture, Option<Frame>), String>, cx: &mut App) {
    let (store, now) = (store(cx), cx.background_executor().now());
    let mut gone = vec![];
    let views = {
        let mut s = store.borrow_mut();
        s.decoding -= 1;
        // Forgotten while it was decoded: nothing of it stays.
        let Some(Asked { views, .. }) = s.asked.remove(&id) else { return };
        let (p, tiny) = match made {
            Ok(made) => made,
            Err(e) => return s.failed(&id, now, &e),
        };
        let (natural, plays_on) = (p.natural, p.plays_on);
        let size = p.frames.first().map_or((0, 0), |f| (f.width, f.height));
        let bytes = p.frames.iter().map(|f| f.pixels.len()).sum();
        // Not translated: for the log.
        let Some(picture) = ready(p.frames) else { return s.failed(&id, now, "no pixels") };
        gone.extend(s.kept.put((id.clone(), size), picture, bytes));
        let k = s.known.entry(id.clone()).or_default();
        k.sizes.retain(|x| *x != size);
        k.sizes.push(size);
        (k.natural, k.plays_on, k.failed) = (natural, plays_on, None);
        if let Some(t) = tiny.filter(|_| s.tiny.peek(&id).is_none()) {
            let bytes = t.pixels.len();
            gone.extend(ready(vec![t]).and_then(|t| s.tiny.put(id, t, bytes)));
        }
        views
    };
    gone.into_iter().for_each(|p| cx.drop_image(p, None));
    views.into_iter().for_each(|v| cx.notify(v));
}

/// Decoded frames as GPUI takes them.
fn ready(frames: Vec<Frame>) -> Option<Arc<RenderImage>> {
    let frames: Option<Vec<image::Frame>> = frames
        .into_iter()
        .map(|f| Some(image::Frame::from_parts(image::RgbaImage::from_raw(f.width, f.height, f.pixels)?, 0, 0, image::Delay::from_numer_denom_ms(f.delay_ms, 1))))
        .collect();
    frames.filter(|f| !f.is_empty()).map(|f| Arc::new(RenderImage::new(f)))
}

/// Decode an animation's frames on a thread of its own, one ahead of the
/// one shown; it ends when nobody takes them.
fn play_apart(bytes: Vec<u8>, size: (u32, u32)) -> Option<Receiver<Frame>> {
    // A browser's page has no such thread: the first frame stays.
    if cfg!(target_arch = "wasm32") {
        return None;
    }
    let (to, from) = std::sync::mpsc::sync_channel(1);
    let thread = std::thread::Builder::new().name("animation".into()).spawn(move || rules::play(&bytes, size, true, |f| to.send(f).is_ok()));
    thread.is_ok().then_some(from)
}

// ------------------------------------------------------------ letting go

/// Nothing of this one stays: a view-once photo, once it's closed.
pub fn forget(held: &Held, cx: &mut App) {
    let store = store(cx);
    let gone = {
        let mut s = store.borrow_mut();
        let sizes = s.known.remove(&held.id).map(|k| k.sizes).unwrap_or_default();
        s.read.take(&held.id);
        s.asked.remove(&held.id);
        let mut gone: Vec<_> = sizes.into_iter().filter_map(|size| s.kept.take(&(held.id.clone(), size))).collect();
        gone.extend(s.tiny.take(&held.id));
        gone.extend(s.stop(&held.id));
        gone
    };
    gone.into_iter().for_each(|p| cx.drop_image(p, None));
}

/// The system runs short of memory: everything that isn't on the screen.
pub fn let_go(cx: &mut App) {
    let store = store(cx);
    let gone = {
        let mut s = store.borrow_mut();
        s.read.empty(|_| false);
        s.trim(true)
    };
    gone.into_iter().for_each(|p| cx.drop_image(p, None));
}

/// Another budget than core's, to measure it (shots/picture_load.rs).
#[cfg(feature = "screenshot")]
pub fn keep(most: usize, cx: &mut App) {
    let store = store(cx);
    let mut s = store.borrow_mut();
    s.known.clear();
    s.kept = Shelf::new(most);
}

/// Decoded pictures held, in bytes: all of them, and those that aren't on
/// the screen.
#[cfg(any(test, feature = "screenshot"))]
pub fn held(cx: &mut App) -> (usize, usize) {
    let store = store(cx);
    let s = store.borrow();
    let shown: usize = s.known.iter().flat_map(|(id, k)| k.sizes.iter().map(move |z| (id.clone(), *z))).filter(|k| Store::in_use(&s.windows, k)).filter_map(|k| s.kept.peek(&k).map(size_of)).sum();
    (s.kept.bytes(), s.kept.bytes() - shown)
}

/// Whether it's been read and decoded, so it's drawn.
#[cfg(test)]
pub fn has(cx: &mut App, held: &Held) -> bool {
    store(cx).borrow().known.get(&held.id).is_some_and(|k| !k.sizes.is_empty())
}

#[cfg(any(test, feature = "screenshot"))]
fn size_of(p: &Arc<RenderImage>) -> usize {
    (0..p.frame_count()).filter_map(|i| p.as_bytes(i)).map(<[u8]>::len).sum()
}

#[cfg(test)]
#[path = "pictures/tests.rs"]
mod tests;
