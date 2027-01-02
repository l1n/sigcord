//! What our own share picker lists, on the desktops whose system has none:
//! the screens, then the windows. A system says what it sees; which of its
//! windows count, their order and the words are decided here, so they're
//! the same everywhere (docs/design/desktop-capture.md, Single windows).

use crate::lang::Word;
use crate::{tr, word};

/// The longest title listed: a program can give its window any.
const TITLE_MAX: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShareKind {
    Screen { main: bool },
    /// The program it belongs to, or "".
    Window { app: String },
}

/// A screen or a window that may be shared, as the picker shows it. The
/// size is in its own pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareChoice {
    pub kind: ShareKind,
    pub name: String,
    pub w: u32,
    pub h: u32,
}

impl ShareChoice {
    pub fn screen(name: impl Into<String>, w: u32, h: u32, main: bool) -> ShareChoice {
        ShareChoice { kind: ShareKind::Screen { main }, name: name.into(), w, h }
    }
    pub fn window(title: impl Into<String>, app: impl Into<String>, w: u32, h: u32) -> ShareChoice {
        ShareChoice { kind: ShareKind::Window { app: app.into() }, name: title.into(), w, h }
    }
    pub fn is_window(&self) -> bool {
        matches!(self.kind, ShareKind::Window { .. })
    }
    pub fn is_main(&self) -> bool {
        self.kind == ShareKind::Screen { main: true }
    }
    /// The line under its name.
    pub fn detail(&self) -> String {
        let size = format!("{} × {}", self.w, self.h);
        match &self.kind {
            ShareKind::Window { app } if !app.is_empty() && *app != self.name => crate::lang::facts([app, &size]),
            _ => size,
        }
    }
}

/// A window as a system tells of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeenWindow {
    pub title: String,
    pub app: String,
    pub w: u32,
    pub h: u32,
    /// sigcord's own, this one's or another's: the call would show itself
    /// in itself.
    pub ours: bool,
    pub minimised: bool,
    /// Not drawn anywhere now, though the system counts it as open: cloaked
    /// on Windows, on another workspace on some of X11's.
    pub hidden: bool,
    /// A tool window, panel, dock, menu or the like, not one a person
    /// would say they have open.
    pub helper: bool,
}

impl SeenWindow {
    /// How it's listed; None if it isn't.
    fn listed(&self) -> Option<ShareChoice> {
        let title = one_line(&self.title);
        let no = self.ours || self.minimised || self.hidden || self.helper || self.w < 2 || self.h < 2 || title.is_empty();
        (!no).then(|| ShareChoice::window(title, one_line(&self.app), self.w, self.h))
    }
}

/// Other programs choose these words: one line, without what would turn
/// ours round or break it.
fn one_line(s: &str) -> String {
    let turns = |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let plain: String = s.chars().filter(|c| !turns(*c)).map(|c| if c.is_control() { ' ' } else { c }).collect();
    let line = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(TITLE_MAX).collect()
}

/// The picker's list: the screens as they come (the main one first), then
/// the windows that count, which come with the frontmost first. `T` is how
/// the system finds each again.
pub fn share_list<T>(screens: Vec<(T, ShareChoice)>, windows: Vec<(T, SeenWindow)>) -> Vec<(T, ShareChoice)> {
    let windows = windows.into_iter().filter_map(|(t, w)| Some((t, w.listed()?)));
    screens.into_iter().chain(windows).collect()
}

/// A screen the system has no name for, by its number.
pub fn numbered(n: usize) -> String {
    tr!("Screen {n}", in "one of a computer's screens, by its number")
}

/// The same of a camera.
pub fn camera_numbered(n: usize) -> String {
    tr!("Camera {n}", in "one of a computer's cameras, by its number")
}

/// Why there's nothing to share (after `ScreenTrouble::words`'s "Couldn't
/// share your screen").
pub const NO_SCREEN: Word = word!("there's no screen to share.", in "after: Couldn't share your screen:");
/// The desktop was asked and said no.
pub const REFUSED: Word = word!("your desktop refused.", in "after: Couldn't share your screen:");

/// Over the picker's list.
pub fn share_note(list: &[ShareChoice]) -> &'static str {
    if list.iter().any(ShareChoice::is_window) {
        tr!("Everyone in the call sees the screen or window you pick, until you stop sharing.")
    } else {
        tr!("Everyone in the call sees the screen you pick, until you stop sharing.")
    }
}

/// The heading that goes over entry `i`: each kind's first, once there are
/// windows to tell from screens.
pub fn share_heading(list: &[ShareChoice], i: usize) -> Option<&'static str> {
    let window = list.get(i)?.is_window();
    let first = i == 0 || list[i - 1].is_window() != window;
    (first && list.iter().any(ShareChoice::is_window)).then_some(if window { tr!("Windows", in "a heading in a list: what can be shared in a call, the apps' windows") } else { tr!("Screens", in "a heading in a list: what can be shared in a call") })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(title: &str) -> SeenWindow {
        SeenWindow { title: title.into(), app: "Writer".into(), w: 800, h: 600, ..Default::default() }
    }

    #[test]
    fn screens_then_the_windows_a_person_has_open() {
        let screens = vec![(0, ShareChoice::screen("Screen 1", 1920, 1080, true)), (1, ShareChoice::screen("Screen 2", 1280, 720, false))];
        let windows = vec![
            (10, seen("Report")),
            (11, SeenWindow { ours: true, ..seen("sigcord") }),
            (12, SeenWindow { minimised: true, ..seen("Minimised") }),
            (13, SeenWindow { hidden: true, ..seen("Cloaked") }),
            (14, SeenWindow { helper: true, ..seen("Panel") }),
            (15, seen("")),
            (16, seen(" \n\u{202e}")),
            (17, SeenWindow { h: 1, ..seen("A line") }),
            (18, seen("Letter")),
        ];
        let list = share_list(screens, windows);
        assert_eq!(list.iter().map(|(t, _)| *t).collect::<Vec<_>>(), [0, 1, 10, 18]);
        let list: Vec<ShareChoice> = list.into_iter().map(|(_, c)| c).collect();
        assert!(list[0].is_main() && !list[1].is_main() && !list[2].is_main() && list[2].is_window());
        let heads: Vec<_> = (0..5).map(|i| share_heading(&list, i)).collect();
        assert_eq!(heads, [Some("Screens"), None, Some("Windows"), None, None]);
        assert!(share_note(&list).contains("screen or window"));
        // Screens alone, as before macOS 14: no headings.
        assert!(share_heading(&list[..2], 0).is_none() && !share_note(&list[..2]).contains("window"));
    }

    #[test]
    fn what_a_program_calls_its_window_stays_one_line() {
        let w = SeenWindow { app: "Wri\tter".into(), ..seen("  Q3\r\nreport\u{202e}fdp.exe\0 ") };
        let c = w.listed().unwrap();
        assert_eq!((c.name.as_str(), c.detail().as_str()), ("Q3 reportfdp.exe", "Wri ter · 800 × 600"));
        assert_eq!(seen(&"é".repeat(9000)).listed().unwrap().name.chars().count(), TITLE_MAX);
    }

    #[test]
    fn the_line_under_it() {
        assert_eq!(ShareChoice::screen("Screen 1", 1920, 1080, true).detail(), "1920 × 1080");
        assert_eq!(ShareChoice::window("Report", "Writer", 800, 600).detail(), "Writer · 800 × 600");
        assert_eq!(ShareChoice::window("Report", "", 800, 600).detail(), "800 × 600");
        assert_eq!(ShareChoice::window("Clock", "Clock", 80, 60).detail(), "80 × 60");
    }
}
