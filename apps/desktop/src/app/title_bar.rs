//! The main window's title bar (docs/design/title-bar.md): ours to draw, on
//! a Mac beside the system's traffic lights, on Windows and Linux with
//! buttons of the component library's. In it is Signal's own chats (Home):
//! sigcord's icon, or the faces of who's waiting there, and how many
//! messages. The phone's is on its rail (`lib/home_button.dart`). Core says
//! who and whose photo may show (docs/design/app-badge.md, Who's waiting).

use super::*;
use gpui_kit::component::{window_paddings, TitleBar};
use guild_core::views::{waiting, ServerView};
use std::sync::LazyLock;

#[cfg(test)]
mod ui_tests;

/// In points, as all of the bar's lengths: see [`still`].
pub const HIGH: f32 = 36.;
/// A face, and sigcord's icon.
const FACE: f32 = 24.;
/// From one face to the next, which is under it by the rest: an initial is
/// still whole.
const STEP: f32 = 19.;
/// Between faces that overlap, in the bar's colour.
const RING: f32 = 2.;
/// The traffic lights: the first one's left, and each one's side. Three of
/// them, 23 apart on macOS 26 (20 before), are as wide as the rail with it.
const LIGHTS: f32 = 12.;
const LIGHT: f32 = 14.;

/// The phone's file: square, 48 points at 4x (scripts/app-icon.py).
static ICON: LazyLock<Arc<Image>> = LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Png, include_bytes!("../../../../mobile/app/assets/brand/home.png").to_vec())));

/// What the pointer is over, for the rings, which are the colour of what's
/// behind them.
const OVER: &str = "server-home";

/// A length in the bar. A Mac's traffic lights are one size, whatever the
/// app's zoom (zoom.rs), so the bar around them is too. Elsewhere the
/// window's buttons are drawn in the bar, and zoomed as all we draw is.
fn still(points: f32, window: &Window) -> Pixels {
    px(if cfg!(target_os = "macos") { points / window.window_zoom() } else { points })
}

/// The main window's: no bar of the system's over it. It keeps its name, for
/// the Window menu, Mission Control and a screen reader.
pub fn ours(opts: &mut WindowOptions) {
    let title = opts.titlebar.take().and_then(|t| t.title);
    opts.titlebar = Some(TitlebarOptions { title, traffic_light_position: Some(point(px(LIGHTS), px((HIGH - LIGHT) / 2.))), ..TitleBar::title_bar_options() });
    // Or a Mac would move the window from Home too, and answer a double
    // click a second time.
    opts.app_owns_titlebar_drag = true;
    // Or Linux would put its own over ours. (A desktop that can't leave it
    // to us still does, and then ours has no buttons.)
    opts.window_decorations = Some(WindowDecorations::Client);
}

/// The screenshots' full screen, which would take the real one.
#[cfg(feature = "screenshot")]
pub static AS_FULL_SCREEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn full(window: &Window) -> bool {
    #[cfg(feature = "screenshot")]
    if AS_FULL_SCREEN.load(std::sync::atomic::Ordering::Relaxed) {
        return true;
    }
    window.is_fullscreen()
}

/// The bar, with nothing of the app's in it: it moves the window, a double
/// click does what the system's would, and it has the system's buttons.
pub fn bare(window: &Window) -> TitleBar {
    // A full screen has no traffic lights. On Linux the library moves what's
    // in the bar by as much as this then.
    let start = match () {
        _ if cfg!(target_os = "macos") && !full(window) => 82.,
        _ if cfg!(target_os = "linux") && window.is_fullscreen() => 0.,
        _ => 12.,
    };
    TitleBar::new().h(still(HIGH, window)).pl(still(start, window)).bg(t::rail()).border_b_0()
}

/// What's under the bar, in the window: what covers the app is laid out in it.
pub fn room(window: &Window) -> Bounds<Pixels> {
    // Linux: round it, the window's own shadow.
    let (all, edge) = (window.viewport_size(), window_paddings(window));
    let bar = still(HIGH, window);
    Bounds::new(point(edge.left, edge.top + bar), size(all.width - edge.left - edge.right, all.height - edge.top - edge.bottom - bar))
}

/// `app` under `bar`.
pub(super) fn under(bar: AnyElement, app: Div) -> Div {
    div().size_full().flex().flex_col().child(bar).child(div().relative().w_full().flex_1().min_h(px(0.)).child(app))
}

impl GuildApp {
    pub(super) fn title_bar(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let home = self.servers.iter().find(|s| s.id == HOME).cloned().map(|s| self.home_button(&s, window, cx));
        // The first of the servers, for F6 and the arrows (by_keyboard.rs).
        let servers = div().h_full().flex().items_center().key_context(Part::Rail.context()).child(self.part(Part::Rail, cx)).children(home);
        // Home opens at a double click's first press, and is narrower then:
        // the second can be on the bar, which would make the window bigger.
        div()
            .flex_none()
            .capture_any_mouse_down(cx.listener(|this, ev: &MouseDownEvent, _, cx| match ev.click_count {
                0 | 1 => this.rail.home_pressed = false,
                _ if this.rail.home_pressed => cx.stop_propagation(),
                _ => {}
            }))
            .child(bare(window).child(servers))
            .into_any_element()
    }

    /// With what covers the app put away: the bar is above it, and Home
    /// would open out of sight. (A sticker pack being made is kept as a
    /// draft.)
    fn go_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_viewer(cx);
        self.close_stories(cx);
        if let Some(code) = self.code_here.clone() {
            code.update(cx, |c, cx| c.close(window, cx));
        }
        self.close_switcher(window, cx);
        self.close_screen_picker(cx);
        self.maker = None;
        self.select_server(HOME.into(), cx);
        // In a narrow window its list is wanted, not the chat last open.
        self.show_channels(true, cx);
    }

    fn home_button(&mut self, s: &ServerView, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.map.is_none() && s.id == self.selected_server;
        let at = |points| still(points, window);
        // Open, the list under it says who: no count, and no faces either.
        let faces = if selected { vec![] } else { s.waiting.faces.clone() };
        let count = s.badge.clone().filter(|_| !selected);
        div()
            .id("server-home")
            .group(OVER)
            // The bar behind it moves the window, and has its menu.
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, _| this.rail.home_pressed = true))
            .flex_none()
            .h(at(28.))
            .px(at(4.))
            // Wider, and its icon square as an open server's is on the rail;
            // the icon stays where it is.
            .when(selected, |d| d.px(at(8.)).mx(at(-4.)).bg(t::selected()))
            .flex()
            .items_center()
            .gap(at(6.))
            .rounded(at(if selected { 9. } else { 14. }))
            .cursor_pointer()
            .when(!selected, |d| d.hover(|st| st.bg(t::selected())))
            .tooltip_text(s.name.clone())
            .child(match faces.is_empty() {
                true => img(ICON.clone()).flex_none().size(at(FACE)).rounded(at(if selected { 7. } else { FACE / 2. })).debug_selector(|| "home-icon".into()).into_any_element(),
                false => self.home_faces(&faces, window, cx),
            })
            .children(count.map(|b| {
                div()
                    .flex_none()
                    .min_w(at(17.))
                    .h(at(17.))
                    .px(at(5.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(t::danger())
                    .text_color(t::on_fill())
                    .text_size(at(11.))
                    .line_height(at(17.))
                    .font_weight(FontWeight::BOLD)
                    .child(b.text)
                    .debug_selector(|| "home-count".into())
            }))
            .debug_selector(|| "home-button".into())
            .says_tab(s.spoken.clone(), selected)
            .on_click(cx.listener(|this, _, window, cx| this.go_home(window, cx)))
            .into_any_element()
    }

    /// In a row, the newest at its left and in front.
    fn home_faces(&mut self, faces: &[waiting::Face], window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let at = |points| still(points, window);
        let ring = if faces.len() > 1 { RING } else { 0. };
        let mut row = div().relative().flex_none().h(at(FACE)).w(at(FACE + STEP * (faces.len() - 1) as f32));
        // What's in front is drawn last.
        for (i, f) in faces.iter().enumerate().rev() {
            let who = &f.person;
            let photo = f.photo.then(|| self.photo(&who.aci.0, cx)).flatten();
            let face = match photo {
                Some(photo) => img(photo).size(at(FACE)).rounded(at(FACE / 2.)).object_fit(ObjectFit::Cover).into_any_element(),
                // (Its letters have a least size, which would zoom.)
                None => dm::avatar(&who.aci.0, &who.name, f32::from(at(FACE))).text_size(at(FACE * 0.42)).into_any_element(),
            };
            let selector = format!("home-face-{}", who.name);
            row = row.child(
                div()
                    .absolute()
                    .left(at(i as f32 * STEP - ring))
                    .top(at(-ring))
                    .p(at(ring))
                    .rounded_full()
                    .when(ring > 0., |d| d.bg(t::rail()).group_hover(OVER, |st| st.bg(t::selected())))
                    .child(face)
                    .debug_selector(move || selector.clone()),
            );
        }
        row.into_any_element()
    }
}
