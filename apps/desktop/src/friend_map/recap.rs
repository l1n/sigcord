//! A month as a card to share: the picture is all that's shared, and what's
//! on it is chosen first. It's drawn as one SVG, and the PNG made of that
//! is what's shown and what's saved, so what's seen is what's sent. (An SVG
//! itself isn't a picture that `pictures::img` can show.) A browser gives
//! us no font for it, so there are no months there.

use super::*;
use crate::pictures::Held;
use gpui_kit::component::switch::Switch;
use guild_core::friend_map::explored::Recap;

const WIDE: f32 = 420.0;
const PAD: f32 = 24.0;
// Not translated: fonts' names.
const FONT: &str = "Helvetica Neue, Segoe UI, Noto Sans, sans-serif";
/// The PNG's pixels to one of the card's.
const SCALE: f32 = 1.5;

pub(super) struct Card {
    recap: Recap,
    names: bool,
    /// Off: a shape can say more than its owner noticed.
    squares: bool,
    svg: Arc<String>,
    tall: f32,
    pub(super) picture: Held,
}

fn safe(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// `text` in lines no wider than `most`, as `wide` measures them.
fn wrap(text: &str, most: f32, wide: &dyn Fn(&str) -> f32) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for word in text.split_whitespace() {
        match out.last_mut() {
            Some(line) if wide(&format!("{line} {word}")) <= most => {
                line.push(' ');
                line.push_str(word);
            }
            _ => out.push(word.to_string()),
        }
    }
    out
}

/// The quilt core made of the month's numbers.
fn quilt(pieces: &[(u8, u8)], side: f32) -> String {
    let across = guild_core::friend_map::explored::QUILT;
    let step = side / across as f32;
    let mut d = String::new();
    for (i, (what, turn)) in pieces.iter().enumerate() {
        let (x, y) = (PAD + (i % across) as f32 * step + step * 0.05, PAD + (i / across) as f32 * step + step * 0.05);
        let s = step * 0.9;
        let round = |r: f32| {
            let (cx, cy) = (x + s / 2., y + s / 2.);
            format!("M{} {cy}a{r} {r} 0 1 1 {} 0a{r} {r} 0 1 1 {} 0Z", cx - r, 2. * r, -2. * r)
        };
        d += &match what {
            // A quarter of a circle, from a corner.
            0..=2 => {
                let (cx, cy) = [(x, y), (x + s, y), (x + s, y + s), (x, y + s)][*turn as usize % 4];
                let ((ax, ay), (bx, by)) = [((1., 0.), (0., 1.)), ((0., 1.), (-1., 0.)), ((-1., 0.), (0., -1.)), ((0., -1.), (1., 0.))][*turn as usize % 4];
                format!("M{cx} {cy}L{} {}A{s} {s} 0 0 1 {} {}Z", cx + ax * s, cy + ay * s, cx + bx * s, cy + by * s)
            }
            3 => round(s / 2. - step * 0.12),
            4 => square(x, y, s, step * 0.28),
            5 => round((s / 2. - step * 0.34).max(1.)),
            _ => String::new(),
        };
    }
    d
}

fn square(x: f32, y: f32, s: f32, r: f32) -> String {
    let e = s - 2. * r;
    format!("M{} {y}h{e}a{r} {r} 0 0 1 {r} {r}v{e}a{r} {r} 0 0 1 {} {r}h{}a{r} {r} 0 0 1 {} {}v{}a{r} {r} 0 0 1 {r} {}Z", x + r, -r, -e, -r, -r, -e, -r)
}

/// The month's squares as a shape: no map under it, no scale beside it.
fn shape(cells: &[(u32, u32)], side: f32) -> String {
    let span = |f: fn(&(u32, u32)) -> u32| (cells.iter().map(f).min().unwrap_or(0), cells.iter().map(f).max().unwrap_or(0));
    let ((x0, x1), (y0, y1)) = (span(|c| c.0), span(|c| c.1));
    let (w, h) = ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32);
    let s = (side / w).min(side / h).min(44.);
    let (left, top) = (PAD + (side - s * w) / 2., PAD + (side - s * h) / 2.);
    cells.iter().map(|(x, y)| square(left + (x - x0) as f32 * s + s * 0.05, top + (y - y0) as f32 * s + s * 0.05, s * 0.9, s * 0.25)).collect()
}

/// The card, and how tall it came out.
fn draw(r: &Recap, names: bool, squares: bool, wide: &dyn Fn(&str, f32, &str) -> f32) -> (String, f32) {
    let side = WIDE - 2. * PAD;
    let ours = squares && !r.shape.is_empty();
    let art = if ours { shape(&r.shape, side) } else { quilt(&r.quilt, side) };
    let mut y = PAD + side + 20.;
    let mut words = String::new();
    let mut text = |x: f32, base: f32, size: f32, weight: &str, ink: &str, end: bool, said: &str| {
        words += &format!(r##"<text x="{x}" y="{base}" font-family="{FONT}" font-size="{size}" font-weight="{weight}" fill="{ink}"{}>{}</text>"##, if end { r#" text-anchor="end""# } else { "" }, safe(said));
    };
    const PAPER: &str = "#FFF6EA";
    const QUIET: &str = "#C3B9DA";
    for line in wrap(&r.title, side, &|t| wide(t, 30., "800")) {
        text(PAD, y + 26., 30., "800", PAPER, false, &line);
        y += 33.;
    }
    y += 12.;
    let mut x = PAD;
    for s in &r.stats {
        let w = wide(&s.value, 24., "800").max(wide(&s.label, 13., "400"));
        // Each as wide as its words, so none crowds the next.
        if x > PAD && x + w > PAD + side {
            (x, y) = (PAD, y + 60.);
        }
        text(x, y + 22., 24., "800", PAPER, false, &s.value);
        text(x, y + 42., 13., "400", QUIET, false, &s.label);
        x += w + 24.;
    }
    y += 50.;
    if let Some(n) = r.names.as_ref().filter(|_| names) {
        y += 10.;
        for line in wrap(n, side, &|t| wide(t, 15., "400")) {
            text(PAD, y + 15., 15., "400", PAPER, false, &line);
            y += 21.;
        }
    }
    text(WIDE - PAD, y + 26., 13., "700", QUIET, true, "sigcord");
    let tall = (y + 32. + PAD).ceil();
    let (p, q) = (PAD, PAD + side);
    let glow = if ours { format!(r#"<path d="{art}" fill="url(#l)" filter="url(#b)"/>"#) } else { String::new() };
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDE}" height="{tall}" viewBox="0 0 {WIDE} {tall}"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#2B1B4D"/><stop offset="1" stop-color="#14233F"/></linearGradient><linearGradient id="l" gradientUnits="userSpaceOnUse" x1="{p}" y1="{p}" x2="{q}" y2="{q}"><stop offset="0" stop-color="#FFC46B"/><stop offset=".33" stop-color="#FF6F7D"/><stop offset=".67" stop-color="#B07BFF"/><stop offset="1" stop-color="#4CC9F0"/></linearGradient><filter id="b" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="7"/></filter></defs><rect width="{WIDE}" height="{tall}" fill="url(#g)"/>{glow}<path d="{art}" fill="url(#l)"/>{words}</svg>"##
    );
    (svg, tall)
}

fn card(recap: Recap, names: bool, squares: bool, cx: &App) -> Card {
    let pen = cx.svg_renderer();
    let wide = |text: &str, size: f32, weight: &str| pen.measure_text_width(text, &SvgTextFont { family: FONT, size, weight, style: "normal" }).unwrap_or(text.chars().count() as f32 * size * 0.55);
    let (svg, tall) = draw(&recap, names, squares, &wide);
    let svg = Arc::new(svg);
    // Not translated: what the store of pictures knows it by.
    let name = format!("recap {}", hash_of(&svg));
    let (drawn, back) = (svg.clone(), cx.background_executor().clone());
    let picture = Held::named(name, move || {
        let (pen, svg) = (pen.clone(), drawn.clone());
        Box::pin(back.spawn(async move { png(&pen, &svg) }))
    });
    Card { recap, names, squares, svg, tall, picture }
}

fn hash_of(svg: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash as _, Hasher as _};
    let mut h = DefaultHasher::new();
    svg.hash(&mut h);
    h.finish()
}

/// The card as a PNG.
fn png(pen: &SvgRenderer, svg: &str) -> Result<Vec<u8>, String> {
    let drawn = pen.parse_svg(svg.as_bytes()).and_then(|p| pen.render_parsed(&p, SvgSize::ScaleFactor(SCALE))).map_err(|e| e.to_string())?;
    let size = drawn.size(0);
    let mut rgba = drawn.as_bytes(0).ok_or(guild_core::tr!("it's empty", in "why a picture couldn't be saved, after a colon"))?.to_vec();
    // It's kept as the screen wants it, blue first.
    rgba.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
    Ok(guild_core::png::encode_rgba(size.width.0 as u32, size.height.0 as u32, &rgba))
}

impl MapScreen {
    pub(super) fn open_recap(&mut self, month: u32, cx: &mut Context<Self>) {
        let Some(r) = self.client.map_recap(month) else { return };
        let card = card(r, true, false, cx);
        if let Some(e) = self.explored.as_mut() {
            e.recap = Some(card);
        }
        self.tab = Tab::Recap;
        self.panel_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    #[cfg_attr(not(feature = "screenshot"), allow(dead_code))]
    pub(super) fn debug_squares(&mut self, cx: &mut Context<Self>) {
        self.set_recap(true, true, cx);
    }

    pub(super) fn recap(&self) -> Option<&Card> {
        self.explored.as_ref()?.recap.as_ref()
    }

    pub(super) fn recap_title(&self) -> SharedString {
        self.recap().map(|c| c.recap.title.clone()).unwrap_or_default().into()
    }

    fn set_recap(&mut self, names: bool, squares: bool, cx: &mut Context<Self>) {
        let Some(r) = self.recap().map(|c| c.recap.clone()) else { return };
        let card = card(r, names, squares, cx);
        if let Some(e) = self.explored.as_mut() {
            e.recap = Some(card);
        }
        cx.notify();
    }

    /// The card, over the map: smaller where the window's low.
    pub(super) fn render_recap_card(&self, w: f64, h: f64) -> Option<Div> {
        let c = self.recap().filter(|_| self.tab == Tab::Recap)?;
        let left = (panel::width(w) + 2.0 * panel::GAP) as f32;
        let k = ((h as f32 - 48.) / c.tall).min((w as f32 - left - 24.) / WIDE).clamp(0.3, 1.);
        Some(
            div().absolute().left(px(left)).right_0().top_0().bottom_0().flex().items_center().justify_center().child(
                pins::lifted(div().rounded(px(10.)).overflow_hidden(), 24.).debug_selector(|| "map-recap".into()).child(img(c.picture.clone()).w(px(WIDE * k)).h(px(c.tall * k))),
            ),
        )
    }

    pub(super) fn render_recap(&mut self, cx: &mut Context<Self>) -> Div {
        let Some(c) = self.recap() else { return div() };
        let (w, names, squares, any) = (c.recap.words, c.names, c.squares, c.recap.names.is_some());
        let line = |label: &'static str, s: Div| div().flex().items_center().gap_2().child(div().flex_1().min_w_0().text_color(t::text_strong()).words(label)).child(s);
        let name_switch = div().debug_selector(|| "map-recap-names".into()).child(Switch::new("map-recap-names").accessibility_label(w.names.text()).checked(names).on_click(cx.listener(move |s, on: &bool, _, cx| s.set_recap(*on, squares, cx))));
        let square_switch = div().debug_selector(|| "map-recap-squares".into()).child(Switch::new("map-recap-squares").accessibility_label(w.squares.text()).checked(squares).on_click(cx.listener(move |s, on: &bool, _, cx| s.set_recap(names, *on, cx))));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .when(any, |d| d.child(line(w.names.text(), name_switch)))
            .child(line(w.squares.text(), square_switch))
            .child(note(w.note.text()))
            .child(div().pt_1().flex().child(Button::new("map-recap-save").small().primary().label(w.save.text()).on_click(cx.listener(|s, _, _, cx| s.save_recap(cx)))))
    }

    /// Ask where to, and write it there: from a file it goes anywhere.
    fn save_recap(&mut self, cx: &mut Context<Self>) {
        let Some((svg, id)) = self.recap().map(|c| (c.svg.clone(), c.recap.id)) else { return };
        // Not translated: a file's name.
        let rx = crate::dialogs::save(&crate::media::downloads_dir(), Some(&format!("sigcord-{id}.png")), cx);
        let pen = cx.svg_renderer();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else { return };
            let to = path.clone();
            let r = cx.background_spawn(async move { png(&pen, &svg).and_then(|b| std::fs::write(&to, b).map_err(|e| e.to_string())) }).await;
            match r {
                Ok(()) => crate::dialogs::saved(&path),
                Err(e) => {
                    let _ = this.update(cx, |s, cx| {
                        s.said = Some((guild_core::chat_pages::media::not_saved(&path.display().to_string(), &e), true));
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use guild_core::friend_map::explored::Stat;

    #[gpui_kit::test]
    fn a_months_card(cx: &mut TestAppContext) {
        let r = Recap {
            id: 202611,
            title: "November <2026>".into(),
            stats: (0..5).map(|i| Stat { value: format!("{i}00"), label: "new squares".into() }).collect(),
            names: Some("New: France, Paris, Lyon, Marseille & many more places than one line of it holds".into()),
            shape: vec![(5, 5), (6, 5), (6, 6)],
            quilt: vec![(0, 0), (3, 1), (4, 2), (5, 3)],
            words: guild_core::friend_map::explored::RECAP_WORDS,
        };
        let wide = |t: &str, size: f32, _: &str| t.chars().count() as f32 * size * 0.55;
        let (all, tall) = draw(&r, true, false, &wide);
        assert!(all.contains("November &lt;2026&gt;") && all.contains("Marseille &amp;") && !all.contains("filter=\"url"));
        // Left off, they're not in it at all.
        let (some, less) = draw(&r, false, true, &wide);
        assert!(!some.contains("France") && less < tall && some.contains("filter=\"url"));
        // And it's a picture.
        let pen = cx.update(|cx| cx.svg_renderer());
        let bytes = png(&pen, &all).unwrap();
        assert!(bytes.starts_with(b"\x89PNG") && bytes.len() > 5_000);
    }
}
