//! The handle at the edge of the sidebar, the member list, a thread and what a
//! search found, towards the chat (docs/design/navigation.md, The sidebar's
//! width): dragged it makes that pane wider or narrower, a double click puts
//! it back, and with the keyboard on it ← and → move it. How wide each may be
//! is core's (`guild_core::pane_width`), and what there's room for narrow.rs's.
//! The choice belongs to this computer: it's kept in `panes.json` beside the
//! app's data and read before any window opens.

use super::*;
use guild_core::pane_width::{self as rule, Change, Pane, Picked};
use std::path::{Path, PathBuf};

/// All of it inside its pane, in the margin every row there has (8): what's
/// in the chat beside it, its scroll bar too, takes its own presses.
const GRIP: f32 = 6.;
/// The line it shows.
const LINE: f32 = 2.;
/// A press that shakes by less isn't a drag.
const SHAKE: f32 = 2.;
/// What a key moves it.
const STEP: f32 = 10.;

/// A handle that's held.
#[derive(Clone, Copy)]
pub(super) struct Held {
    began: Change,
    /// Where the pointer was.
    from: Pixels,
    moved: bool,
}

#[derive(Default)]
struct Kept {
    picked: Picked,
    /// None for the screenshots and tests: nothing is kept.
    file: Option<PathBuf>,
}

impl Global for Kept {}

/// Before the first window: what was picked last time.
pub fn init(file: Option<PathBuf>, cx: &mut App) {
    let picked = file.as_deref().map(read).unwrap_or_default();
    cx.set_global(Kept { picked, file });
}

pub(super) fn picked(cx: &App) -> Picked {
    cx.try_global::<Kept>().map(|k| k.picked).unwrap_or_default()
}

fn read(file: &Path) -> Picked {
    std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).map(|v| Picked::read(&v)).unwrap_or_default()
}

fn write(cx: &App) {
    let Some((file, picked)) = cx.try_global::<Kept>().and_then(|k| Some((k.file.as_ref()?, k.picked))) else { return };
    let kept = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(file, picked.kept().to_string()));
    if let Err(e) = kept {
        tracing::warn!("couldn't keep how wide the panes are: {e}");
    }
}

/// Its edge towards the chat is the pane's left one. The other way round in
/// a window that's laid out from right to left, once there is one
/// (docs/design/languages.md, From right to left).
fn at_left(pane: Pane) -> bool {
    pane != Pane::Channels
}

const CONTEXT: &str = "pane";

/// The handle that has the keyboard.
pub(super) fn focused(window: &Window) -> Option<Pane> {
    let stack = window.context_stack();
    let key = stack.iter().rev().find_map(|c| c.get(CONTEXT).cloned())?;
    Pane::ALL.into_iter().find(|p| p.key() == key.as_ref())
}

impl GuildApp {
    /// `pane`'s handle, for a pane that's beside the chat; its parent is
    /// `relative`.
    pub(super) fn pane_handle(&self, pane: Pane, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let held = self.nav.narrow.held.is_some_and(|h| h.began.pane == pane);
        let (me, room) = (cx.entity().downgrade(), window.viewport_size());
        let group: SharedString = format!("pane-handle-{}", pane.key()).into();
        let selector = group.to_string();
        let mut context = KeyContext::default();
        context.set(CONTEXT, pane.key());
        let edge = |d: Div| if at_left(pane) { d.left_0() } else { d.right_0() };
        // Wherever the pointer goes, as it's ahead of the handle or past the
        // window's edge.
        let follows = canvas(|_, _, _| {}, move |_, _, window, _| {
            if held {
                window.set_window_cursor_style(CursorStyle::ResizeColumn);
            }
            let on = me.clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                if phase.capture() {
                    let _ = on.update(cx, |a, cx| a.pull_handle(pane, ev, cx));
                }
            });
            window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
                if phase.capture() && ev.button == MouseButton::Left {
                    let _ = me.update(cx, |a, cx| a.let_handle_go(pane, cx));
                }
            });
        });
        // Nothing under the pointer lights up meanwhile.
        let over = held.then(|| deferred(anchored().position(Point::default()).child(div().w(room.width).h(room.height).occlude())).with_priority(200));
        let line = edge(div().absolute().top_0().bottom_0().w(px(LINE))).map(|d| if held { d.bg(t::accent()) } else { d.group_hover(group.clone(), |s| s.bg(t::accent())) });
        let widen = |by: f32| {
            let me = cx.entity().downgrade();
            move |_: Option<&accesskit::ActionData>, _: &mut Window, cx: &mut App| {
                let _ = me.update(cx, |a, cx| a.widen(pane, by, cx));
            }
        };
        edge(div().absolute().top_0().bottom_0().w(px(GRIP)))
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector.clone())
            .group(group)
            .key_context(context)
            .cursor_col_resize()
            // The wheel still turns the list.
            .block_mouse_except_scroll()
            .child(line)
            .child(follows.absolute().size_0())
            .children(over)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| match ev.click_count {
                    2 => this.usual_width(pane, cx),
                    _ => {
                        this.nav.narrow.held = Some(Held { began: this.change(pane), from: ev.position.x, moved: false });
                        cx.notify();
                    }
                }),
            )
            .says_row(Role::Splitter, pane.handle())
            .aria_description(rule::how())
            .aria_orientation(Orientation::Vertical)
            .aria_min_numeric_value(pane.least().into())
            .aria_max_numeric_value(pane.most().into())
            .aria_numeric_value(self.pane_width(pane).into())
            .on_a11y_action(AccessibleAction::Increment, widen(STEP))
            .on_a11y_action(AccessibleAction::Decrement, widen(-STEP))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                if ev.is_keyboard() {
                    this.usual_width(pane, cx);
                }
            }))
            .into_any_element()
    }

    fn change(&self, pane: Pane) -> Change {
        Change { pane, drawn: self.pane_width(pane), picked: self.nav.narrow.picked.of(pane) }
    }

    /// True if that's seen: nothing is drawn again for less.
    fn pick_width(&mut self, pane: Pane, width: f32, cx: &mut Context<Self>) -> bool {
        let was = (self.pane_width(pane), self.nav.narrow.picked);
        let picked = was.1.with(pane, width);
        self.nav.narrow.picked = picked;
        cx.default_global::<Kept>().picked = picked;
        let seen = self.pane_width(pane) != was.0;
        if seen {
            cx.notify();
        }
        seen
    }

    fn pull_handle(&mut self, pane: Pane, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(mut held) = self.nav.narrow.held.filter(|h| h.began.pane == pane) else { return };
        if !ev.dragging() {
            // Let go where nobody told us.
            return self.let_handle_go(pane, cx);
        }
        let by = f32::from(ev.position.x - held.from);
        held.moved |= by.abs() > SHAKE;
        self.nav.narrow.held = Some(held);
        if held.moved {
            let to = held.began.drawn + if at_left(pane) { -by } else { by };
            self.pick_width(pane, held.began.to(to, |w| self.pane_width_if(pane, w)), cx);
        }
    }

    /// Kept now, not at every step on the way.
    fn let_handle_go(&mut self, pane: Pane, cx: &mut Context<Self>) {
        let Some(held) = self.nav.narrow.held.take_if(|h| h.began.pane == pane) else { return };
        if self.nav.narrow.picked.of(pane) != held.began.picked {
            write(cx);
        }
        cx.notify();
    }

    fn usual_width(&mut self, pane: Pane, cx: &mut Context<Self>) {
        self.nav.narrow.held = None;
        self.pick_width(pane, pane.usual(), cx);
        write(cx);
        cx.notify();
    }

    fn widen(&mut self, pane: Pane, by: f32, cx: &mut Context<Self>) {
        let now = self.change(pane);
        if self.pick_width(pane, now.to(now.drawn + by, |w| self.pane_width_if(pane, w)), cx) {
            write(cx);
        }
    }

    /// The screenshots' widths, and the handle that's held.
    #[cfg(feature = "screenshot")]
    pub fn debug_panes(&mut self, to: fn(Pane) -> f32, held: Option<Pane>, cx: &mut Context<Self>) {
        for pane in Pane::ALL {
            self.pick_width(pane, to(pane), cx);
        }
        self.nav.narrow.held = held.map(|pane| Held { began: self.change(pane), from: px(0.), moved: true });
        cx.notify();
    }

    #[cfg(feature = "screenshot")]
    pub fn debug_on_handle(&self, window: &Window) -> bool {
        focused(window).is_some()
    }

    #[cfg(feature = "screenshot")]
    pub fn debug_sidebar_width(&self) -> u32 {
        self.pane_width(Pane::Channels) as u32
    }

    /// ← or → on the handle that has the keyboard.
    pub(super) fn handle_by_key(&mut self, right: bool, window: &Window, cx: &mut Context<Self>) {
        if let Some(pane) = focused(window) {
            self.widen(pane, if right != at_left(pane) { STEP } else { -STEP }, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{read, Pane, Picked};

    #[test]
    fn a_file_that_cant_be_read_is_the_usual_widths() {
        let dir = std::env::temp_dir().join(format!("sg-panes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("panes.json");
        assert_eq!(read(&f), Picked::default(), "none kept yet");
        for (kept, channels) in [(r#"{"channels":300}"#, 300.), ("{\"channels\":30", 240.), ("", 240.)] {
            std::fs::write(&f, kept).unwrap();
            assert_eq!(read(&f).of(Pane::Channels), channels, "{kept:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
