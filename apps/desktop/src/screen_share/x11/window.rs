//! One window's frames from the X server: its own picture, which the server
//! keeps apart from the screen's once asked (its Composite extension), so
//! what lies over it isn't in it. Without that extension no window is
//! offered: the screen where the window is would show the others too.
//!
//! One trap: a new picture of a window starts as a copy of the screen in
//! its place, others' windows and all, until its program has drawn it
//! again. That's when we first ask, at each new size, and when it's back
//! from being minimised. So we keep count of what's been drawn since (the
//! Damage extension), and the rest is never sent.
//!
//! Not translated: causes for us.

use super::*;
use guild_core::capture::SeenWindow;
use std::time::{Duration, Instant};
use x11rb::protocol::composite::{ConnectionExt as _, Redirect};
use x11rb::protocol::damage::{ConnectionExt as _, ReportLevel};
use x11rb::protocol::xproto::{AtomEnum, ChangeWindowAttributesAux, EventMask, MapState, Rectangle, WindowClass};
use x11rb::protocol::Event;

/// How long a window has to draw itself again before it's sent with what's
/// still missing black. Meanwhile its last picture stays.
const DRAWN_WITHIN: Duration = Duration::from_millis(500);

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        UTF8_STRING,
        WM_STATE,
        _NET_CLIENT_LIST,
        _NET_CLIENT_LIST_STACKING,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_STATE,
        _NET_WM_STATE_HIDDEN,
        _NET_WM_STATE_SKIP_TASKBAR,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DIALOG,
        _NET_WM_WINDOW_TYPE_NORMAL,
    }
}

/// Reads windows' properties.
struct Reader<'a> {
    conn: &'a RustConnection,
    root: Window,
    atoms: Atoms,
}

impl Reader<'_> {
    fn new(conn: &RustConnection, root: Window) -> Option<Reader<'_>> {
        Some(Reader { conn, root, atoms: Atoms::new(conn).ok()?.reply().ok()? })
    }

    fn numbers(&self, w: Window, property: u32) -> Vec<u32> {
        let got = self.conn.get_property(false, w, property, AtomEnum::ANY, 0, 4096).ok().and_then(|c| c.reply().ok());
        got.and_then(|r| r.value32().map(Iterator::collect)).unwrap_or_default()
    }

    fn text(&self, w: Window, property: u32) -> String {
        let Some(r) = self.conn.get_property(false, w, property, AtomEnum::ANY, 0, 1024).ok().and_then(|c| c.reply().ok()) else { return String::new() };
        if r.type_ == u32::from(AtomEnum::STRING) {
            // Latin-1, by X's own rule.
            return r.value.iter().map(|b| char::from(*b)).collect();
        }
        String::from_utf8_lossy(&r.value).into_owned()
    }

    fn owner(&self, w: Window) -> u32 {
        self.numbers(w, self.atoms._NET_WM_PID).first().copied().unwrap_or_default()
    }

    /// The programs' windows, the frontmost first: the window manager's own
    /// list, or, where it keeps none, what's on the screen.
    fn windows(&self) -> Vec<Window> {
        for list in [self.atoms._NET_CLIENT_LIST_STACKING, self.atoms._NET_CLIENT_LIST] {
            let mut there = self.numbers(self.root, list);
            if !there.is_empty() {
                there.reverse();
                return there;
            }
        }
        let Some(tree) = self.conn.query_tree(self.root).ok().and_then(|c| c.reply().ok()) else { return vec![] };
        tree.children.into_iter().rev().map(|w| self.inside_frame(w)).collect()
    }

    /// The program's window in a window manager's frame `w`: the one with
    /// the state that managers put on it. `w` itself if none has it.
    fn inside_frame(&self, w: Window) -> Window {
        let mut layer = vec![w];
        for _ in 0..3 {
            if let Some(found) = layer.iter().find(|w| !self.numbers(**w, self.atoms.WM_STATE).is_empty()) {
                return *found;
            }
            layer = layer.iter().filter_map(|w| self.conn.query_tree(*w).ok()?.reply().ok()).flat_map(|t| t.children).collect();
        }
        w
    }

    /// None if it's gone meanwhile.
    fn look(&self, w: Window) -> Option<SeenWindow> {
        let a = &self.atoms;
        let about = self.conn.get_window_attributes(w).ok()?.reply().ok()?;
        let size = self.conn.get_geometry(w).ok()?.reply().ok()?;
        let states = self.numbers(w, a._NET_WM_STATE);
        let kinds = self.numbers(w, a._NET_WM_WINDOW_TYPE);
        let usual = kinds.is_empty() || kinds.iter().any(|k| [a._NET_WM_WINDOW_TYPE_NORMAL, a._NET_WM_WINDOW_TYPE_DIALOG].contains(k));
        let title = Some(self.text(w, a._NET_WM_NAME)).filter(|t| !t.is_empty()).unwrap_or_else(|| self.text(w, AtomEnum::WM_NAME.into()));
        // "navigator\0Firefox\0": which of its windows, then the program.
        let class = self.text(w, AtomEnum::WM_CLASS.into());
        // 3 is ICCCM's IconicState.
        let iconic = self.numbers(w, a.WM_STATE).first() == Some(&3);
        Some(SeenWindow {
            title,
            app: class.split('\0').nth(1).unwrap_or_default().into(),
            w: size.width.into(),
            h: size.height.into(),
            ours: ours(self.owner(w)),
            minimised: iconic || states.contains(&a._NET_WM_STATE_HIDDEN),
            hidden: about.map_state != MapState::VIEWABLE || about.class == WindowClass::INPUT_ONLY,
            helper: about.override_redirect || !usual || states.contains(&a._NET_WM_STATE_SKIP_TASKBAR),
        })
    }
}

/// Whether the process is sigcord: this one, or another of the same program.
fn ours(process: u32) -> bool {
    let file = |of: &str| std::fs::read_link(format!("/proc/{of}/exe")).ok();
    process == std::process::id() || process != 0 && file(&process.to_string()).is_some_and(|f| Some(f) == file("self"))
}

/// The windows there are, the frontmost first; none where the server
/// couldn't give one's own picture.
pub fn seen(conn: &RustConnection, root: Window) -> Vec<(At, SeenWindow)> {
    if !apart(conn) {
        return vec![];
    }
    let Some(r) = Reader::new(conn, root) else { return vec![] };
    r.windows().into_iter().filter_map(|w| Some((At::Window { id: w as usize, owner: r.owner(w) }, r.look(w)?))).collect()
}

/// Whether the server has what a window's own picture takes. (Asking its
/// version is also what lets us use each.)
fn apart(conn: &RustConnection) -> bool {
    let composite = conn.composite_query_version(0, 4).ok().and_then(|c| c.reply().ok()).is_some_and(|v| (v.major_version, v.minor_version) >= (0, 2));
    // Damage speaks of XFixes' regions.
    let fixes = conn.xfixes_query_version(5, 0).ok().and_then(|c| c.reply().ok()).is_some();
    composite && fixes && conn.damage_query_version(1, 1).ok().and_then(|c| c.reply().ok()).is_some()
}

/// A part of the window's picture: left, top, right, bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Part(i32, i32, i32, i32);

impl Part {
    fn of(r: Rectangle) -> Part {
        let (x, y) = (i32::from(r.x), i32::from(r.y));
        Part(x, y, x + i32::from(r.width), y + i32::from(r.height))
    }
    /// What's left of it without `o`: at most four parts.
    fn without(self, o: Part) -> impl Iterator<Item = Part> {
        let Part(l, t, r, b) = self;
        let (il, it, ir, ib) = (l.max(o.0), t.max(o.1), r.min(o.2), b.min(o.3));
        let left = if il >= ir || it >= ib { [Some(self), None, None, None] } else { [Part(l, t, r, it), Part(l, ib, r, b), Part(l, it, il, ib), Part(ir, it, r, ib)].map(Some) };
        left.into_iter().flatten().filter(|p| p.0 < p.2 && p.1 < p.3)
    }
}

/// `drawn` is there now, so it's missing no more.
fn cover(missing: &mut Vec<Part>, drawn: Part) {
    *missing = missing.iter().flat_map(|p| p.without(drawn)).collect();
    // Drawn in crumbs: count what's around them all as missing again,
    // rather than keep thousands.
    if missing.len() > 2000 {
        let all = missing.iter().copied().reduce(|a, b| Part(a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)));
        *missing = all.into_iter().collect();
    }
}

/// Its inside, and the border X may draw round it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Size {
    w: u16,
    h: u16,
    border: u16,
}

/// One window's frames.
pub struct Grabber {
    conn: RustConnection,
    root: Window,
    win: Window,
    /// It, its frame, and so on up to the one right on the screen: any of
    /// them minimised takes its picture away.
    up: Vec<Window>,
    damage: u32,
    size: Size,
    /// Counts its pictures, each of which starts as the screen's.
    turn: u32,
    since: Instant,
    /// What its program hasn't drawn of this one yet.
    missing: Vec<Part>,
    shared: Option<Shared>,
}

impl Grabber {
    /// `owner`'s window `win`, as it was listed.
    pub fn open(win: Window, owner: u32) -> Result<Grabber, ScreenTrouble> {
        let (conn, root) = connect()?;
        if !apart(&conn) {
            return Err(ScreenTrouble::Failed("this X server can't show a window by itself.".into()));
        }
        // Another's by now: the one that was picked is gone.
        if Reader::new(&conn, root).is_none_or(|r| r.owner(win) != owner) {
            return Err(ScreenTrouble::Ended);
        }
        let damage = conn.generate_id().map_err(failed)?;
        let size = Size { w: 0, h: 0, border: 0 };
        let mut g = Grabber { conn, root, win, up: vec![], damage, size, turn: 0, since: Instant::now(), missing: vec![], shared: None };
        g.begin().map_err(|e| g.gone_or(e))?;
        Ok(g)
    }

    /// Have the server keep its picture apart, and tell us of it.
    fn begin(&mut self) -> Result<(), String> {
        let text = |e: &dyn std::fmt::Display| e.to_string();
        let conn = &self.conn;
        let g = conn.get_geometry(self.win).map_err(|e| text(&e))?.reply().map_err(|e| text(&e))?;
        if let Err(ScreenTrouble::Failed(e)) = readable(conn, g.depth) {
            return Err(e);
        }
        self.size = Size { w: g.width, h: g.height, border: g.border_width };
        self.follow();
        // Nothing of anyone's in between: what counts as drawn is what's
        // drawn once the picture is apart. The first news of the damage is
        // the whole window, drawn or not, so that's thrown away.
        let conn = &self.conn;
        conn.grab_server().map_err(|e| text(&e))?;
        let done = (|| -> Result<bool, String> {
            let pixmap = conn.generate_id().map_err(|e| text(&e))?;
            // A compositor keeps it apart already, and it's long been drawn.
            let already = conn.composite_name_window_pixmap(self.win, pixmap).map_err(|e| text(&e))?.check().is_ok();
            if already {
                let _ = conn.free_pixmap(pixmap);
            }
            conn.damage_create(self.damage, self.win, ReportLevel::RAW_RECTANGLES).map_err(|e| text(&e))?.check().map_err(|e| text(&e))?;
            while conn.poll_for_event().map_err(|e| text(&e))?.is_some() {}
            conn.composite_redirect_window(self.win, Redirect::AUTOMATIC).map_err(|e| text(&e))?.check().map_err(|e| text(&e))?;
            Ok(already)
        })();
        let _ = conn.ungrab_server().map(|c| c.check());
        if !done? {
            self.anew();
        }
        Ok(())
    }

    /// Hear of the window and of those it's in.
    fn follow(&mut self) {
        self.up = vec![];
        let mut at = self.win;
        while at != self.root && at != x11rb::NONE && self.up.len() < 32 {
            self.up.push(at);
            let _ = self.conn.change_window_attributes(at, &ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY)).map(|c| c.ignore_error());
            match self.conn.query_tree(at).ok().and_then(|c| c.reply().ok()) {
                Some(t) => at = t.parent,
                None => return,
            }
        }
    }

    /// Another picture of it, of which nothing's been drawn.
    fn anew(&mut self) {
        self.turn = self.turn.wrapping_add(1);
        self.since = Instant::now();
        self.missing = vec![Part(0, 0, self.size.w.into(), self.size.h.into())];
    }

    /// What's happened, in the order it did: the server tells of a new
    /// size, or of its being back, before any of it is drawn.
    fn hear(&mut self) -> Result<(), ScreenTrouble> {
        while let Some(e) = self.conn.poll_for_event().map_err(failed)? {
            // Window managers send some of these themselves.
            if e.sent_event() {
                continue;
            }
            match e {
                Event::DestroyNotify(d) if d.window == self.win => return Err(ScreenTrouble::Ended),
                Event::ConfigureNotify(c) if c.window == self.win => {
                    let size = Size { w: c.width, h: c.height, border: c.border_width };
                    if size != self.size {
                        self.size = size;
                        self.anew();
                    }
                }
                Event::MapNotify(m) if self.up.contains(&m.window) => self.anew(),
                Event::UnmapNotify(u) if self.up.contains(&u.window) => self.anew(),
                Event::ReparentNotify(r) if self.up.contains(&r.window) => {
                    self.follow();
                    self.anew();
                }
                Event::DamageNotify(d) if d.damage == self.damage => cover(&mut self.missing, Part::of(d.area)),
                _ => {}
            }
        }
        Ok(())
    }

    /// Its picture now. None while it isn't drawn (minimised, say).
    fn look(&mut self) -> Result<Option<Pixels>, String> {
        let Size { w, h, border } = self.size;
        let (wide, high) = (usize::from(w), usize::from(h));
        let about = self.conn.get_window_attributes(self.win).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?;
        if about.map_state != MapState::VIEWABLE || wide < 2 || high < 2 {
            return Ok(None);
        }
        let pixmap = self.conn.generate_id().map_err(|e| e.to_string())?;
        self.conn.composite_name_window_pixmap(self.win, pixmap).map_err(|e| e.to_string())?.check().map_err(|e| e.to_string())?;
        let got = self.read(pixmap, border as i16, w, h);
        let _ = self.conn.free_pixmap(pixmap).map(|c| c.ignore_error());
        let mut own;
        let px = match got? {
            Some(px) => {
                own = px;
                &mut own[..]
            }
            // SAFETY: the server has finished writing, and writes again
            // only when asked; `read` made it at least this long.
            None => unsafe { std::slice::from_raw_parts_mut(self.shared.as_ref().ok_or("no memory")?.at as *mut u8, wide * high * 4) },
        };
        if px.len() < wide * high * 4 {
            return Err("a short picture".into());
        }
        for Part(l, t, r, b) in &self.missing {
            for y in *t as usize..*b as usize {
                px[(y * wide + *l as usize) * 4..(y * wide + *r as usize) * 4].fill(0);
            }
        }
        if let Some(corner) = self.pointer_in() {
            add_pointer(&self.conn, px, wide, high, corner);
        }
        Ok(Some(packed(px, wide, high)))
    }

    /// Read `pixmap` inside its border: into the shared memory (None), or
    /// through the socket.
    fn read(&mut self, pixmap: u32, border: i16, w: u16, h: u16) -> Result<Option<Vec<u8>>, String> {
        let (format, len) = (ImageFormat::Z_PIXMAP, usize::from(w) * usize::from(h) * 4);
        if self.shared.as_ref().is_none_or(|s| s.len < len) {
            if let Some(old) = self.shared.take() {
                let _ = self.conn.shm_detach(old.seg);
            }
            self.shared = Shared::new(&self.conn, len);
        }
        if let Some(s) = &self.shared {
            self.conn.shm_get_image(pixmap, border, border, w, h, !0, format.into(), s.seg, 0).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?;
            return Ok(None);
        }
        let got = self.conn.get_image(format, pixmap, border, border, w, h, !0).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?;
        Ok(Some(got.data))
    }

    /// Where the window's inside is on the screen, while the pointer is on
    /// it and not on another over it.
    fn pointer_in(&self) -> Option<(i32, i32)> {
        let p = self.conn.query_pointer(self.root).ok()?.reply().ok()?;
        if self.up.last() != Some(&p.child) {
            return None;
        }
        let at = self.conn.translate_coordinates(self.win, self.root, 0, 0).ok()?.reply().ok()?;
        Some((at.dst_x.into(), at.dst_y.into()))
    }

    /// An error: the window closed, or this.
    fn gone_or(&self, e: String) -> ScreenTrouble {
        match self.conn.get_window_attributes(self.win).ok().and_then(|c| c.reply().ok()) {
            Some(_) => ScreenTrouble::Failed(e),
            None => ScreenTrouble::Ended,
        }
    }
}

impl Grab for Grabber {
    fn grab(&mut self) -> Result<Option<Pixels>, ScreenTrouble> {
        self.hear()?;
        if !self.missing.is_empty() && self.since.elapsed() < DRAWN_WITHIN {
            return Ok(None);
        }
        let turn = self.turn;
        let got = self.look();
        // It changed while we looked, so what we have may be the next
        // picture, by the last one's count: not sent.
        self.hear()?;
        if self.turn != turn {
            return Ok(None);
        }
        got.map_err(|e| self.gone_or(e))
    }
}

#[cfg(test)]
pub(super) mod tests;
