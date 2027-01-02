//! The first window on real Signal: link this computer as a secondary
//! device. Shows the code the phone scans, then says hello and hands the new
//! client to the main window. Which screens there are, and their words, are
//! core's (guild_core::entry); their pieces are in entry.rs. See
//! docs/design/linking.md.

use crate::entry::moving::MovingPicture;
use crate::entry::{button, code, drawing, ringed, said, steps, title, Kind, Look};
use crate::says::{Says as _, Words as _};
use crate::theme as t;
use gpui_kit::component::{Icon, IconName};
use gpui_kit::prelude::FluentBuilder as _;
use crate::pictures::img;
use gpui_kit::*;
use guild_core::entry::{after, drawings, screen, At, Choice, Facts, Go, Moving, On, Screen, ASKING};
use guild_core::linking::{Fresh, Registered, Trouble, Waiting, SETTING_UP};
use guild_core::Client;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use tokio::sync::Notify;

/// The window's size, for its first screen.
pub const SIZE: (f32, f32) = (940., 640.);

/// How wide the first screen's two columns need the window.
const TWO_COLUMNS: f32 = 800.;

/// A code's side here.
const CODE_SIDE: f32 = 266.;

/// Two of core's drawn people, looking over the code (made from the .svg
/// beside it, as the phone's are).
static PEEKING: LazyLock<Arc<Image>> = LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Png, include_bytes!("../../../mobile/app/assets/entry/peeking.png").to_vec())));

type OnDemo = Rc<dyn Fn(&Entity<LinkView>, &mut App)>;

pub struct LinkView {
    at: At,
    facts: Facts,
    code: Option<Rc<(usize, Vec<bool>)>>,
    moving: Option<(Moving, Entity<MovingPicture>)>,
    /// Asks for a brand new code, or to try again.
    ask: Option<Ask>,
    /// A store's build: the demo, under linking (guild_core::flavour).
    demo: Option<OnDemo>,
    /// Something is under way, in these words, and there's nothing to press.
    busy: Option<&'static str>,
    /// Linked, and the account is open: into the app.
    enter: Option<Box<dyn FnOnce(&mut App)>>,
    /// Linked to a fresh install: offer an encrypted backup first.
    restore: Option<Entity<crate::backup::RestoreForm>>,
    /// Not as the system is (the shots').
    #[cfg(any(test, feature = "screenshot"))]
    pub dark: Option<bool>,
    /// The pictures stand still (the shots').
    pub still: bool,
}

impl LinkView {
    pub fn new(ask: Option<Ask>) -> Self {
        let facts = Facts { on: On::Computer, way: Some(At::Window), ..Default::default() };
        LinkView {
            at: At::Window,
            facts,
            code: None,
            moving: None,
            ask,
            demo: None,
            busy: None,
            enter: None,
            restore: None,
            #[cfg(any(test, feature = "screenshot"))]
            dark: None,
            still: false,
        }
    }

    /// Offer the demo; `on_demo` opens it.
    pub fn offer_demo(&mut self, on_demo: OnDemo) {
        self.facts.demo = true;
        self.demo = Some(on_demo);
    }

    /// What there is to scan has changed.
    pub fn waiting(&mut self, w: Waiting, cx: &mut Context<Self>) {
        match w {
            Waiting::Code(c) => {
                // Also print it, so a terminal user can paste it into `qrencode -t ansiutf8`.
                eprintln!("link URL (scan the QR in the window): {}", c.url);
                self.code = qr_modules(&c.url).map(Rc::new).inspect_err(|e| tracing::error!("could not draw the link code: {e}")).ok();
                if self.at == At::Offline {
                    self.at = At::Window;
                }
            }
            Waiting::Offline => {
                self.code = None;
                // Not over help being read.
                if self.at == At::Window {
                    self.at = At::Offline;
                }
            }
        }
        cx.notify();
    }

    /// The phone said yes.
    pub fn linked(&mut self, history: bool, cx: &mut Context<Self>) {
        self.code = None;
        self.restore = None;
        self.facts.history = history;
        self.at = At::Hello;
        self.busy = Some(SETTING_UP.text());
        cx.notify();
    }

    pub fn name(&mut self, name: String, cx: &mut Context<Self>) {
        self.facts.name = Some(name);
        cx.notify();
    }

    pub fn restore(&mut self, form: Entity<crate::backup::RestoreForm>, cx: &mut Context<Self>) {
        self.restore = Some(form);
        cx.notify();
    }

    /// Restored, or gone on without.
    pub fn restored(&mut self, cx: &mut Context<Self>) {
        self.restore = None;
        cx.notify();
    }

    #[cfg_attr(not(feature = "screenshot"), allow(dead_code))]
    pub fn restoring(&self) -> Option<Entity<crate::backup::RestoreForm>> {
        self.restore.clone()
    }

    /// The account is open; `enter` shows it.
    pub fn ready(&mut self, enter: Box<dyn FnOnce(&mut App)>, cx: &mut Context<Self>) {
        self.busy = None;
        self.enter = Some(enter);
        cx.notify();
    }

    pub fn stopped(&mut self, t: Trouble, cx: &mut Context<Self>) {
        self.code = None;
        self.busy = None;
        self.at = after(&t);
        cx.notify();
    }

    /// Straight to a screen (shots and tests).
    #[cfg(any(test, feature = "screenshot"))]
    pub fn show(&mut self, at: At, cx: &mut Context<Self>) {
        self.go(Go::To { at }, cx);
    }

    /// The demo was chosen instead.
    pub fn opening_demo(&mut self, cx: &mut Context<Self>) {
        self.busy = Some(guild_core::start_words::STARTING_DEMO.text());
        cx.notify();
    }

    /// It didn't start, and linking stopped for it.
    pub fn no_demo(&mut self, cx: &mut Context<Self>) {
        self.busy = Some(guild_core::tr!("The demo didn’t start. Quit sigcord and open it again."));
        cx.notify();
    }

    fn go(&mut self, go: Go, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let ask = |v: &Self| {
            if let Some(a) = &v.ask {
                a.now();
            }
        };
        match go {
            Go::To { at } => self.at = at,
            Go::NewCode { at } => {
                self.at = at;
                self.code = None;
                ask(self);
            }
            Go::TryNow => ask(self),
            Go::Reopen => {
                self.at = At::Hello;
                self.busy = Some(SETTING_UP.text());
                ask(self);
            }
            Go::Demo => {
                if let Some(demo) = self.demo.clone() {
                    let view = cx.entity();
                    cx.defer(move |cx| demo(&view, cx));
                }
            }
            Go::Enter => {
                if let Some(enter) = self.enter.take() {
                    cx.defer(enter);
                }
            }
            // A phone's: this computer has no Signal app to open, nor an old
            // sigcord to move from.
            Go::SendCode { .. } | Go::SharePicture { .. } | Go::OpenSignal | Go::GetSignal { .. } | Go::OpenOld | Go::WithoutOld | Go::StandIn => {}
        }
        cx.notify();
    }

    fn picture(&mut self, m: Moving, width: f32, look: Look, cx: &mut Context<Self>) -> Entity<MovingPicture> {
        let p = match &self.moving {
            Some((was, p)) if *was == m => p.clone(),
            _ => {
                let p = cx.new(|_| MovingPicture::new(m, width, look));
                self.moving = Some((m, p.clone()));
                p
            }
        };
        let held = self.still;
        p.update(cx, |p, _| {
            p.set_look(look);
            p.held = held;
        });
        p
    }

    fn buttons(&self, s: &Screen, look: &Look, cx: &mut Context<Self>) -> Vec<AnyElement> {
        // Nothing to go into until the account is open.
        if s.at == At::Hello && self.enter.is_none() {
            return vec![];
        }
        [("entry-main", &s.main, Kind::Main), ("entry-other", &s.other, Kind::Other), ("entry-link", &s.link, Kind::Link)]
            .into_iter()
            .filter_map(|(id, b, kind)| b.as_ref().map(|b| (id, b, kind)))
            .map(|(id, b, kind)| {
                let go = b.go.clone();
                button(id, &b.label, kind, look, cx.listener(move |v, _, _, cx| v.go(go.clone(), cx))).into_any_element()
            })
            .collect()
    }

    /// The first screen: what sigcord is and what to do on the phone on the
    /// left, the code on the right.
    fn window(&mut self, s: &Screen, look: Look, cx: &mut Context<Self>) -> AnyElement {
        let moving = s.moving.map(|m| self.picture(m, 330., look, cx));
        let mut says = s.says.iter();
        // Until there's a code, what it waits for.
        let under = if self.code.is_some() { s.small.clone() } else { Some(ASKING.text().into()) };
        let left = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .pt(px(22.))
            .pr(px(30.))
            .pb(px(20.))
            .pl(px(40.))
            .child(title(&s.title, 32., &look))
            .children(says.next().map(|l| div().mt(px(8.)).child(said(l, 15.5, 22., &look))))
            .children(moving.map(|m| div().mt(px(18.)).child(m)))
            .children(says.map(|l| div().mt(px(14.)).child(said(l, 15., 21., &look))))
            .child(div().mt(px(12.)).debug_selector(|| "entry-steps".into()).child(steps(&s.steps, &look)))
            .child(div().flex_1().min_h(px(12.)))
            .children(fine(s, &look));
        const FRAME: f32 = 332.;
        let right = div()
            .flex_none()
            .w(px(FRAME + 40.))
            .pr(px(40.))
            .pb(px(16.))
            .flex()
            .flex_col()
            .items_center()
            // The code covers the edge they look over.
            .child(img(ImageSource::Image(PEEKING.clone())).w(px(FRAME)).h(px(98.)).flex_none())
            .child(div().mt(px(-3.)).child(code(self.code.clone(), CODE_SIDE, look)))
            .children(under.map(|w: String| div().mt(px(14.)).text_size(px(13.5)).line_height(px(18.)).text_color(look.text()).text_center().words(w)))
            .child(div().flex_1().min_h(px(12.)))
            .children(self.busy.map(|b| div().text_size(px(14.5)).text_color(look.text()).words(b)))
            .when(self.busy.is_none(), |d| d.children(self.buttons(s, &look, cx)));
        div().flex().min_h_full().child(left).child(right).into_any_element()
    }

    /// The same in one column, the code before what to do with it: zoomed
    /// in, or just made small (docs/design/zoom.md).
    fn narrow_window(&mut self, s: &Screen, look: Look, cx: &mut Context<Self>) -> AnyElement {
        let mut says = s.says.iter();
        let under = if self.code.is_some() { s.small.clone() } else { Some(ASKING.text().into()) };
        div()
            .px(px(30.))
            .py(px(22.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(title(&s.title, 27., &look))
            .children(says.next().map(|l| said(l, 15., 21., &look)))
            .child(div().flex().justify_center().child(code(self.code.clone(), CODE_SIDE, look)))
            .children(under.map(|w: String| div().text_size(px(13.5)).line_height(px(18.)).text_center().words(w)))
            .children(says.map(|l| said(l, 15., 21., &look)))
            .child(div().debug_selector(|| "entry-steps".into()).child(steps(&s.steps, &look)))
            .children(self.busy.map(|b| div().text_size(px(14.5)).words(b)))
            .when(self.busy.is_none(), |d| d.children(self.buttons(s, &look, cx)))
            .children(fine(s, &look))
            .into_any_element()
    }

    /// Every other screen: one column in the middle.
    fn column(&mut self, s: &Screen, look: Look, cx: &mut Context<Self>) -> AnyElement {
        let back = s.back.filter(|_| self.busy.is_none()).map(|at| {
            div()
                .id("entry-back")
                .debug_selector(|| "entry-back".into())
                .absolute()
                .top(px(12.))
                .left(px(16.))
                .size(px(36.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .text_color(look.head())
                .hover(|d| d.bg(look.card()))
                .child(Icon::new(IconName::ArrowLeft).size(px(18.)))
                .says_tip(guild_core::button_words::BACK.text())
                .on_click(cx.listener(move |v, _, _, cx| v.go(Go::To { at }, cx)))
        });
        let choices = s.choices.iter().enumerate().map(|(i, c)| choice(i, c, look, cx)).collect::<Vec<_>>();
        let body = div()
            .w(px(460.))
            .max_w_full()
            // Hello is said to the middle, under its tick.
            .when(s.at == At::Hello, |d| d.text_center())
            .flex()
            .flex_col()
            .gap(px(14.))
            .children(s.icon.map(|i| {
                div().size(px(84.)).rounded_full().bg(look.card()).flex().items_center().justify_center().child(drawing(drawings::icon(i), 52., look))
            }))
            .children((s.at == At::Hello).then(|| hello(look, self.still || crate::entry::moving::still(cx))))
            .child(title(&s.title, 26., &look))
            .children(s.says.iter().map(|l| said(l, 15., 21., &look)))
            .children((!choices.is_empty()).then(|| div().flex().flex_col().gap(px(10.)).children(choices)))
            .children((!s.steps.is_empty()).then(|| steps(&s.steps, &look)))
            .children(s.note.as_ref().map(|n| div().rounded(px(14.)).bg(look.card()).px(px(14.)).py(px(11.)).child(said(n, 13.5, 19., &look))))
            .children(self.busy.map(|b| div().text_size(px(14.5)).text_color(look.text()).words(b)))
            .children((self.busy.is_none()).then(|| div().mt(px(6.)).flex().flex_col().gap(px(4.)).children(self.buttons(s, &look, cx))));
        div().relative().min_h_full().flex().items_center().justify_center().px(px(30.)).py(px(56.)).children(back).child(body).into_any_element()
    }
}

fn fine(s: &Screen, look: &Look) -> Option<impl IntoElement> {
    s.fine.as_ref().map(|f| div().debug_selector(|| "link-independent".into()).text_size(px(12.)).line_height(px(16.)).text_color(look.faint()).words(f.clone()))
}

fn choice(i: usize, c: &Choice, look: Look, cx: &mut Context<LinkView>) -> impl IntoElement {
    let go = c.go.clone();
    div()
        .id(("entry-choice", i))
        .debug_selector(move || format!("entry-choice-{i}"))
        .flex()
        .items_center()
        .gap(px(14.))
        .px(px(16.))
        .py(px(12.))
        .rounded(px(18.))
        .bg(look.card())
        .border_2()
        .border_color(if c.first { look.accent() } else { look.card() })
        .cursor_pointer()
        .hover(move |d| d.border_color(look.rule()))
        .children(c.icon.map(|i| drawing(drawings::icon(i), 52., look)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_size(px(15.5)).line_height(px(20.)).font_weight(FontWeight::BOLD).text_color(look.head()).child(c.title.clone()))
                .child(div().text_size(px(13.5)).line_height(px(18.)).text_color(look.text()).child(c.line.clone())),
        )
        .says(guild_core::spoken::line([c.title.to_string(), c.line.to_string()]))
        .on_click(cx.listener(move |v, _, _, cx| v.go(go.clone(), cx)))
}

/// The moment itself: a tick, and rays that open around it once.
fn hello(look: Look, still: bool) -> AnyElement {
    use guild_core::entry::moving::Ink;
    let at = move |t: f32| {
        canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                let mid = b.center();
                let stroke = |window: &mut Window, points: &[(f32, f32)], width: f32, colour: Rgba| {
                    let mut p = PathBuilder::stroke(px(width)).with_style(PathStyle::Stroke(StrokeOptions { line_width: width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() }));
                    for (i, (x, y)) in points.iter().enumerate() {
                        let to = mid + point(px(*x), px(*y));
                        if i == 0 { p.move_to(to) } else { p.line_to(to) }
                    }
                    if let Ok(p) = p.build() {
                        window.paint_path(p, colour);
                    }
                };
                for i in 0..12 {
                    let (sin, cos) = (std::f32::consts::TAU * i as f32 / 12. + 0.2).sin_cos();
                    let (from, to) = (58. + 8. * t, 58. + 22. * t);
                    stroke(window, &[(from * cos, from * sin), (to * cos, to * sin)], 5., if i % 2 == 0 { look.glow() } else { look.accent() });
                }
                let r = px(46. * t);
                window.paint_quad(fill(Bounds::centered_at(mid, size(r * 2., r * 2.)), look.shade(Ink::Good)).corner_radii(r));
                stroke(window, &[(-19. * t, 2. * t), (-5. * t, 16. * t), (21. * t, -14. * t)], 10. * t, look.shade(Ink::White));
            },
        )
        .w(px(220.))
        .h(px(170.))
    };
    let place = div().flex().justify_center();
    if still {
        return place.child(at(1.)).into_any_element();
    }
    place.with_animation("hello", Animation::new(Duration::from_millis(700)).with_easing(ease_out_quint()), move |d, t| d.child(at(t))).into_any_element()
}

impl Render for LinkView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::says::afresh();
        let zoomed = crate::zoom::note(window, cx);
        if let Some(form) = &self.restore {
            let form = div().min_h_full().flex().flex_col().items_center().justify_center().child(form.clone());
            return page(t::chat(), t::text(), form.into_any_element()).children(zoomed).into_any_element();
        }
        let look = Look::of(cx);
        #[cfg(any(test, feature = "screenshot"))]
        let look = self.dark.map_or(look, Look::new);
        let s = screen(self.at, &self.facts);
        let narrow = window.viewport_size().width < px(TWO_COLUMNS);
        let body = ringed(&look, || match s.at {
            At::Window if narrow => self.narrow_window(&s, look, cx),
            At::Window => self.window(&s, look, cx),
            _ => self.column(&s, look, cx),
        });
        page(look.back(), look.text(), body).children(zoomed).into_any_element()
    }
}

/// All there is in the window; what's lower than it (zoomed in on a small
/// screen) scrolls.
fn page(back: Rgba, text: Rgba, body: AnyElement) -> Div {
    div().relative().size_full().bg(back).text_color(text).child(div().id("entry").size_full().overflow_y_scroll().child(body))
}

/// Asks the linking under way for a brand new code; or, once it stopped,
/// for another try.
#[derive(Clone, Default)]
pub struct Ask {
    pub fresh: Fresh,
    pub again: Arc<Notify>,
}

impl Ask {
    pub fn now(&self) {
        self.fresh.ask();
        self.again.notify_waiters();
    }
}

/// Linking under way: what it says, and how to stop it.
#[cfg_attr(not(feature = "presage"), allow(dead_code))]
pub struct Linking {
    pub progress: tokio::sync::mpsc::UnboundedReceiver<LinkProgress>,
    pub stop: Stop,
    pub ask: Ask,
}

/// Stops linking while nothing is linked yet.
#[derive(Clone)]
pub struct Stop {
    registered: Registered,
    task: tokio::task::AbortHandle,
}

impl Stop {
    #[cfg_attr(not(any(feature = "presage", test)), allow(dead_code))]
    pub fn new(registered: Registered, task: tokio::task::AbortHandle) -> Stop {
        Stop { registered, task }
    }

    /// False, and nothing stopped, once the phone has said yes: this
    /// computer is on its list by then (guild_core::linking).
    pub fn now(&self) -> bool {
        if self.registered.get() {
            return false;
        }
        self.task.abort();
        true
    }
}

/// What the link window waits on: a code to show, then a ready client.
#[cfg_attr(not(feature = "presage"), allow(dead_code))]
pub enum LinkProgress {
    Waiting(Waiting),
    Linked { history: bool },
    Name(String),
    /// A fresh data dir: ask about a backup, then answer `reply`.
    OfferRestore { me: guild_core::Aci, dir: std::path::PathBuf, vault: guild_core::at_rest::Vault, reply: tokio::sync::oneshot::Sender<()> },
    Ready(Client),
    /// Linking ended, and starts again when asked ([`Ask`]).
    Stopped(Trouble),
}

/// A QR code's modules, row by row (true is dark).
pub fn qr_modules(text: &str) -> Result<(usize, Vec<bool>), qrcode::types::QrError> {
    let code = qrcode::QrCode::new(text.as_bytes())?;
    Ok((code.width(), code.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect()))
}

/// Draw a QR code as a grid of squares with a 4-module quiet zone.
pub fn qr_grid(size: usize, modules: &[bool], cell: f32) -> Div {
    let quiet = 4;
    let side = (size + 2 * quiet) as f32 * cell;
    let mut grid = div().relative().flex_none().size(px(side)).bg(rgb(0xffffff)).rounded(px(8.));
    for y in 0..size {
        for x in 0..size {
            if modules[y * size + x] {
                grid = grid.child(
                    div()
                        .absolute()
                        .left(px((x + quiet) as f32 * cell))
                        .top(px((y + quiet) as f32 * cell))
                        .size(px(cell))
                        .bg(rgb(0x000000)),
                );
            }
        }
    }
    grid
}

#[cfg(test)]
mod ui_tests;
