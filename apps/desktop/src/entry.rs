//! The way in on the desktop: sigcord's own colours, core's drawings and the
//! picture that moves, and the pieces its screens are made of. What's on a
//! screen, and in what words, is core's (guild_core::entry); link.rs is the
//! first window, arrived.rs a code from the phone.

use crate::says::{self, Says as _, Words as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use guild_core::entry::drawings::{self, Colours, Drawing};
use guild_core::entry::moving::{Cmd, Ink, Path as Drawn, Pose};
use guild_core::entry::{countdown, Line, Step};
use std::rc::Rc;

pub mod arrived;
pub mod moving;

/// 0xAARRGGBB, as core has them.
fn argb(c: u32) -> Rgba {
    rgba(c << 8 | c >> 24)
}

fn faded(c: u32, by: f32) -> Rgba {
    let mut c = argb(c);
    c.a *= by;
    c
}

/// The way in's colours, dark or light as the computer is: whoever sees
/// these hasn't picked a theme yet.
#[derive(Clone, Copy)]
pub struct Look {
    pub dark: bool,
    c: Colours,
}

impl Look {
    pub fn of(cx: &App) -> Look {
        Look::new(matches!(cx.window_appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark))
    }

    pub fn new(dark: bool) -> Look {
        Look { dark, c: drawings::colours(dark) }
    }

    pub fn back(&self) -> Rgba {
        argb(self.c.back)
    }
    pub fn card(&self) -> Rgba {
        argb(self.c.card)
    }
    pub fn stage(&self) -> Rgba {
        argb(self.c.stage)
    }
    pub fn rule(&self) -> Rgba {
        argb(self.c.rule)
    }
    pub fn head(&self) -> Rgba {
        argb(self.c.head)
    }
    pub fn text(&self) -> Rgba {
        argb(self.c.text)
    }
    pub fn faint(&self) -> Rgba {
        argb(self.c.faint)
    }
    pub fn accent(&self) -> Rgba {
        argb(self.c.accent)
    }
    pub fn on_accent(&self) -> Rgba {
        argb(self.c.on_accent)
    }
    pub fn link(&self) -> Rgba {
        argb(self.c.link)
    }
    pub fn glow(&self) -> Rgba {
        argb(self.c.glow)
    }
    pub fn shade(&self, i: Ink) -> Rgba {
        self.ink(i, 1.)
    }
    fn ink(&self, i: Ink, alpha: f32) -> Rgba {
        faded(i.argb(self.dark), alpha)
    }
}

/// Draws one of core's paths where `pose` puts it, `scale` pixels to one of
/// core's, from `origin`.
fn paint(p: &Drawn, pose: &Pose, alpha: f32, scale: f32, origin: Point<Pixels>, look: &Look, window: &mut Window) {
    let (sin, cos) = pose.turn.to_radians().sin_cos();
    let at = |x: f32, y: f32| {
        let (x, y) = (x * pose.scale, y * pose.scale);
        origin + point(px((pose.x + x * cos - y * sin) * scale), px((pose.y + x * sin + y * cos) * scale))
    };
    let mut put = |mut b: PathBuilder, ink: Ink| {
        for c in &p.d {
            match *c {
                Cmd::M(x, y) => b.move_to(at(x, y)),
                Cmd::L(x, y) => b.line_to(at(x, y)),
                Cmd::C(ax, ay, bx, by, x, y) => b.cubic_bezier_to(at(x, y), at(ax, ay), at(bx, by)),
                Cmd::Z => b.close(),
            }
        }
        if let Ok(path) = b.build() {
            window.paint_path(path, look.ink(ink, alpha));
        }
    };
    if let Some(ink) = p.fill {
        put(PathBuilder::fill().with_style(PathStyle::Fill(FillOptions { fill_rule: FillRule::NonZero })), ink);
    }
    if let Some((ink, width)) = p.stroke {
        let width = width * pose.scale * scale;
        let round = StrokeOptions { line_width: width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
        put(PathBuilder::stroke(px(width)).with_style(PathStyle::Stroke(round)), ink);
    }
}

/// An icon, or a step's little picture, `width` wide. What it shows is said
/// beside it.
pub fn drawing(d: Drawing, width: f32, look: Look) -> impl IntoElement {
    let scale = width / d.size.0;
    let still = Pose { x: 0., y: 0., scale: 1., turn: 0., alpha: 1. };
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            for p in &d.paths {
                paint(p, &still, 1., scale, b.origin, &look, window);
            }
        },
    )
    .flex_none()
    .w(px(width))
    .h(px(d.size.1 * scale))
}

/// The code's squares, dark on white whatever the theme (cameras want it
/// so), in sigcord's coral bubble; `side` is the code's own.
pub fn code(modules: Option<Rc<(usize, Vec<bool>)>>, side: f32, look: Look) -> impl IntoElement {
    let words = if modules.is_some() { guild_core::entry::CODE } else { guild_core::entry::CODE_COMING };
    let squares = canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let Some(m) = &modules else { return };
            let (size, dark) = &**m;
            let cell = b.size.width / *size as f32;
            // Whole pixels, and each run of squares in one piece: with a
            // hair between them a camera has more to guess.
            let edge = |n: usize| (cell * n as f32).round();
            for (y, row) in dark.chunks(*size).enumerate() {
                let mut x = 0;
                while x < *size {
                    let run = row[x..].iter().take_while(|on| **on).count();
                    if run > 0 {
                        let from = b.origin + point(edge(x), edge(y));
                        let to = b.origin + point(edge(x + run), edge(y + 1));
                        window.paint_quad(fill(Bounds::from_corners(from, to), rgb(0x17181C)));
                    }
                    x += run.max(1);
                }
            }
        },
    )
    .size(px(side));
    div()
        .id("the-code")
        .debug_selector(|| "link-code".into())
        .role(Role::Image)
        .aria_label(words)
        .flex_none()
        .p(px(18.))
        .bg(look.accent())
        .rounded(px(32.))
        .rounded_bl(px(6.))
        .child(div().p(px(15.)).bg(rgb(0xFFFFFF)).rounded(px(20.)).child(squares))
}

/// Core's line: words, some of them bold.
pub fn line(l: &Line, size: f32, high: f32, look: &Look) -> Div {
    let plain = l.plain();
    let mut from = 0;
    let bold = l.0.iter().filter_map(|s| {
        let range = from..from + s.text.len();
        from = range.end;
        s.bold.then(|| (range, HighlightStyle { font_weight: Some(FontWeight::BOLD), color: Some(look.head().into()), ..Default::default() }))
    });
    let drawn = StyledText::new(plain).with_highlights(bold.collect::<Vec<_>>());
    div().text_size(px(size)).line_height(px(high)).text_color(look.text()).child(drawn)
}

/// The same, and read aloud.
pub fn said(l: &Line, size: f32, high: f32, look: &Look) -> impl IntoElement {
    div().words_as(&l.plain(), line(l, size, high, look))
}

pub fn title(t: &str, size: f32, look: &Look) -> impl IntoElement {
    let drawn = div().text_size(px(size)).line_height(px(size * 1.2)).font_weight(FontWeight::EXTRA_BOLD).text_color(look.head()).child(t.to_string());
    div().debug_selector(|| "entry-title".into()).words_as(t, drawn)
}

/// Where to tap on the phone, each step under its little picture, or its
/// number beside it where it has none. A screen reader hears each as one
/// sentence.
pub fn steps(steps: &[Step], look: &Look) -> Div {
    let number = |i: usize| (i + 1).to_string();
    if steps.iter().any(|s| s.tap.is_some()) {
        return div().flex().gap(px(12.)).children(steps.iter().enumerate().map(|(i, s)| {
            let drawn = div()
                .flex()
                .flex_col()
                .children(s.tap.map(|t| drawing(drawings::tap(t), 50., *look)))
                .child(div().mt(px(6.)).text_size(px(12.)).line_height(px(16.)).font_weight(FontWeight::EXTRA_BOLD).text_color(look.text()).child(number(i)))
                .child(line(&s.line, 12.8, 17., look));
            div().flex_1().min_w_0().words_as(&s.aloud, drawn)
        }));
    }
    div().flex().flex_col().gap(px(13.)).children(steps.iter().enumerate().map(|(i, s)| {
        let (back, front) = if i == 0 { (look.accent(), look.on_accent()) } else { (look.card(), look.head()) };
        let drawn = div()
            .flex()
            .gap(px(12.))
            .child(div().flex_none().size(px(24.)).rounded_full().bg(back).flex().items_center().justify_center().text_size(px(13.)).font_weight(FontWeight::BOLD).text_color(front).child(number(i)))
            .child(div().flex_1().min_w_0().pt(px(2.)).child(line(&s.line, 14.5, 20., look)));
        div().words_as(&s.aloud, drawn)
    }))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Main,
    Other,
    /// Only words.
    Link,
}

pub fn button(id: &'static str, label: &str, kind: Kind, look: &Look, press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> impl IntoElement {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .w_full()
        .flex()
        .justify_center()
        .text_center()
        .cursor_pointer()
        .rounded(px(16.))
        .px(px(16.))
        .map(|d| match kind {
            Kind::Main => d.py(px(13.)).bg(look.accent()).text_color(look.on_accent()).text_size(px(16.)).font_weight(FontWeight::BOLD).hover(|s| s.opacity(0.92)),
            Kind::Other => {
                let over = look.card();
                d.py(px(11.)).border_2().border_color(look.rule()).text_color(look.head()).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).hover(move |s| s.bg(over))
            }
            Kind::Link => d.py(px(10.)).text_color(look.link()).text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).hover(|s| s.opacity(0.8)),
        })
        .child(label.to_string())
        .says(label.to_string())
        .on_click(press)
}

/// How long the code still works: a ring that empties, and the time.
pub fn left(until: u64, now: u64, look: Look) -> impl IntoElement {
    let l = countdown::left(until, now);
    let part = l.part;
    let ring = canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            const W: f32 = 3.6;
            let (mid, r) = (b.center(), f32::from(b.size.width) / 2. - W / 2.);
            let mut arc = |share: f32, colour: Rgba| {
                let mut p = PathBuilder::stroke(px(W));
                let n = (48. * share).ceil().max(1.) as usize;
                for i in 0..=n {
                    let a = std::f32::consts::TAU * share * i as f32 / n as f32;
                    let to = mid + point(px(r * a.sin()), px(-r * a.cos()));
                    if i == 0 { p.move_to(to) } else { p.line_to(to) }
                }
                if let Ok(p) = p.build() {
                    window.paint_path(p, colour);
                }
            };
            arc(1., look.rule());
            if part > 0. {
                arc(part, look.glow());
            }
        },
    )
    .flex_none()
    .size(px(20.));
    let words = Line(vec![
        guild_core::entry::Span { text: format!("{} ", l.before), bold: false },
        guild_core::entry::Span { text: l.time, bold: true },
        guild_core::entry::Span { text: format!(" {}", l.after), bold: false },
    ]);
    let drawn = div().flex().items_center().gap(px(8.)).pl(px(8.)).pr(px(13.)).py(px(6.)).rounded(px(20.)).bg(look.card()).child(ring).child(line(&words, 13.5, 18., &look));
    div().flex_none().words_as(l.aloud, drawn)
}

/// The focus line in a colour that shows on these screens, whatever the
/// theme's is.
pub fn ringed<R>(look: &Look, draw: impl FnOnce() -> R) -> R {
    says::ringed(look.head(), draw)
}
