//! The names on the map: which show, and where, is guild_map::labels',
//! asked again as the map settles and now and then while it moves; between
//! answers each stays on its spot. New ones fade in and old ones out.
//! Names stand upright; a street's lies along it, whichever way the map is
//! turned.

use super::*;
use guild_core::map_stage::{Camera, Frame};
use guild_map::labels::{self, Shown};
use guild_map::palette::Palette;

/// Asked no more often than this (ms).
const EVERY: f64 = 200.0;
const FADE: f64 = 160.0;

struct Drawn {
    name: Shown,
    since: f64,
    going: Option<f64>,
}

#[derive(Default)]
pub(super) struct Names {
    drawn: Vec<Drawn>,
    /// The view last asked about.
    asked: Option<(Camera, (f64, f64), Vec<[i32; 4]>, usize)>,
    at: f64,
    asking: bool,
    /// Tiles that have come, all told: more may have names.
    pub(super) tiles: usize,
}

impl Names {
    fn take(&mut self, now: f64, still: bool, names: Vec<Shown>) {
        for d in &mut self.drawn {
            let stays = names.iter().any(|n| n.id == d.name.id);
            d.going = if stays { None } else { d.going.or(Some(now)) };
        }
        for name in names {
            if !self.drawn.iter().any(|d| d.name.id == name.id) {
                self.drawn.push(Drawn { name, since: if still { f64::MIN } else { now }, going: None });
            }
        }
        if still {
            self.drawn.retain(|d| d.going.is_none());
        }
    }

    fn fading(&self, now: f64) -> bool {
        self.drawn.iter().any(|d| d.going.is_some() || now - d.since < FADE)
    }

    /// Each that shows, with how much of it does.
    fn showing(&mut self, now: f64) -> Vec<(Shown, f32)> {
        self.drawn.retain(|d| d.going.is_none_or(|g| now - g < FADE));
        self.drawn
            .iter()
            .map(|d| {
                let out = d.going.map_or(1.0, |g| 1.0 - (now - g) / FADE);
                (d.name.clone(), out.min((now - d.since) / FADE).clamp(0.0, 1.0) as f32)
            })
            .collect()
    }
}

impl MapScreen {
    /// Ask again if the view has changed. How soon (ms) to come back for
    /// more: 0 while something fades.
    pub(super) fn name_the_map(&mut self, frame: &Frame, w: f64, h: f64, now: f64, still: bool, cx: &mut Context<Self>) -> Option<f64> {
        let over: Vec<[i32; 4]> = frame.covered.iter().map(|o| o.map(|v| (v / 8.0).round() as i32)).collect();
        let view = (frame.camera, (w, h), over, self.names.tiles);
        let mut next = self.names.fading(now).then_some(0.0);
        if self.names.asked.as_ref() == Some(&view) || frame.tiles.is_empty() {
            return next;
        }
        let wait = EVERY - (now - self.names.at);
        if self.names.asking || (wait > 0.0 && self.names.asked.is_some()) {
            next = next.or(Some(wait.max(16.0)));
            return next;
        }
        (self.names.asked, self.names.at, self.names.asking) = (Some(view), now, true);
        let placed = frame.tiles.clone();
        let (camera, over) = (frame.camera, frame.covered.iter().map(|o| o.map(|v| v as f32)).collect::<Vec<_>>());
        let keep: Vec<u32> = self.names.drawn.iter().filter(|d| d.going.is_none()).map(|d| d.name.id).collect();
        let all = tiles();
        let found = cx.background_spawn(async move {
            let tiles = all.labelled(placed.iter().map(|p| (p.z, p.x, p.y, p.left as f32, p.top as f32, p.size as f32)));
            labels::place(&tiles, w as f32, h as f32, camera.zoom as f32, -camera.bearing as f32, &keep, &over)
        });
        cx.spawn(async move |this, cx| {
            let names = found.await;
            let _ = this.update(cx, |s, cx| {
                s.names.asking = false;
                let now = s.now();
                s.names.take(now, still, names);
                cx.notify();
            });
        })
        .detach();
        next
    }

    /// The names' layer, over the ground and under everyone.
    pub(super) fn render_names(&mut self, camera: Camera, palette: Arc<Palette>, now: f64) -> impl IntoElement {
        let names = self.names.showing(now);
        canvas(|_, _, _| {}, move |b, _, window, cx| paint_names(b, &camera, &names, &palette, window, cx)).absolute().size_full()
    }

    /// The names on the map now.
    #[cfg(test)]
    pub fn debug_names(&self) -> Vec<String> {
        self.names.drawn.iter().filter(|d| d.going.is_none()).map(|d| d.name.text.replace('\n', " ")).collect()
    }
}

/// Written along its street: how far it's turned on screen, never on its
/// head.
fn upright(angle: f64, bearing: f64) -> f64 {
    let a = (angle - bearing).rem_euclid(180.0);
    if a > 90.0 { a - 180.0 } else { a }
}

fn paint_names(bounds: Bounds<Pixels>, camera: &Camera, names: &[(Shown, f32)], palette: &Palette, window: &mut Window, cx: &mut App) {
    let (w, h) = (f64::from(bounds.size.width), f64::from(bounds.size.height));
    let font = window.text_style().font();
    for (n, shown) in names {
        let (lat, lon) = guild_map::tile_lat_lon(n.x, n.y, 0);
        let (x, y) = camera.to_screen(lat, lon, w, h);
        if x < -120.0 || y < -60.0 || x > w + 120.0 || y > h + 60.0 {
            continue;
        }
        let at = bounds.origin + point(px(x as f32), px(y as f32));
        let ink: Hsla = alpha(paint::map_color(n.color, palette), *shown).into();
        let edge: Hsla = alpha(paint::map_color(guild_map::style::LAND, palette), 0.85 * shown).into();
        if n.along {
            along(at, upright(n.angle as f64, camera.bearing), n, ink, edge, window, cx);
            continue;
        }
        if n.dot {
            for (r, c) in [(4.2, edge), (2.8, ink)] {
                let b = Bounds { origin: at - point(px(r), px(r)), size: size(px(2. * r), px(2. * r)) };
                window.paint_quad(fill(b, c).corner_radii(px(r)));
            }
        }
        let font = Font { weight: if n.size >= 13 { FontWeight::BOLD } else { FontWeight::SEMIBOLD }, ..font.clone() };
        let (tall, lines) = (px(n.size as f32 * 1.15), n.text.lines().count().max(1) as f32);
        let mut top = if n.dot { at.y + px(labels::UNDER) } else { at.y - tall * lines / 2. };
        for text in n.text.lines() {
            let line = |color: Hsla, window: &Window| {
                let run = TextRun { len: text.len(), font: font.clone(), color, background_color: None, underline: None, strikethrough: None };
                window.text_system().shape_line(SharedString::from(text.to_string()), px(n.size as f32), &[run], None)
            };
            // An edge of the land's colour, so it reads over anything.
            let (under, over) = (line(edge, window), line(ink, window));
            let left = at.x - over.width() / 2.;
            for (dx, dy) in [(-1.2, 0.), (1.2, 0.), (0., -1.2), (0., 1.2)] {
                let _ = under.paint(point(left + px(dx), top + px(dy)), tall, TextAlign::Left, None, window, cx);
            }
            let _ = over.paint(point(left, top), tall, TextAlign::Left, None, window, cx);
            top += tall;
        }
    }
}

/// GPUI turns pictures, not text: a street's name is a small picture of
/// itself, kept by GPUI from then on. In a browser there's no font to draw
/// one with, so there streets go unnamed.
fn along(at: Point<Pixels>, turn: f64, n: &Shown, ink: Hsla, edge: Hsla, window: &mut Window, cx: &mut App) {
    if cfg!(target_arch = "wasm32") {
        return;
    }
    let (wide, tall) = (labels::width(&n.text, n.size as f32).ceil() + 10., (n.size as f32 * 1.8).ceil());
    let b = Bounds { origin: at - point(px(wide / 2.), px(tall / 2.)), size: size(px(wide), px(tall)) };
    let k = window.scale_factor();
    let mid = b.center();
    let spun = TransformationMatrix::unit()
        .translate(mid.scale(k))
        .rotate(radians((turn as f32).to_radians()))
        .translate(point(-mid.x, -mid.y).scale(k));
    for (edged, color) in [(true, edge), (false, ink)] {
        let key = SharedString::from(format!("map-street/{edged}/{}/{}", n.size, n.text));
        let _ = window.paint_svg(b, key, Some(street_svg(&n.text, n.size, wide, tall, edged).as_bytes()), spun, color, cx);
    }
}

fn street_svg(text: &str, size: u8, wide: f32, tall: f32, edged: bool) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let edge = if edged { r##" stroke="#000" stroke-width="2.6" stroke-linejoin="round""## } else { "" };
    let base = tall / 2.0 + size as f32 * 0.35;
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{wide}" height="{tall}" viewBox="0 0 {wide} {tall}"><text x="{}" y="{base}" text-anchor="middle" font-family="Helvetica Neue, Segoe UI, Noto Sans, sans-serif" font-weight="600" font-size="{size}" fill="#000"{edge}>{text}</text></svg>"##,
        wide / 2.0
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn shown(id: u32) -> Shown {
        Shown { id, text: format!("Place {id}"), x: 0.1, y: 0.2, angle: 0.0, size: 12, color: 0x333333FF, dot: false, along: false }
    }

    #[test]
    fn names_fade_in_and_out() {
        let mut n = Names::default();
        n.take(1000.0, false, vec![shown(1), shown(2)]);
        assert!(n.fading(1000.0) && n.showing(1000.0).iter().all(|(_, a)| *a == 0.0));
        assert!(!n.fading(1200.0) && n.showing(1200.0).iter().all(|(_, a)| *a == 1.0));
        n.take(2000.0, false, vec![shown(2), shown(3)]);
        let half: Vec<_> = n.showing(2080.0).into_iter().map(|(n, a)| (n.id, a)).collect();
        assert_eq!(half, [(1, 0.5), (2, 1.0), (3, 0.5)]);
        // Wanted again on its way out: it stays.
        n.take(2100.0, false, vec![shown(1), shown(2)]);
        assert_eq!(n.showing(2400.0).iter().map(|(n, _)| n.id).collect::<Vec<_>>(), [1, 2]);
        // Less motion: here, or not.
        n.take(3000.0, true, vec![shown(4)]);
        assert_eq!(n.showing(3000.0).iter().map(|(n, a)| (n.id, *a)).collect::<Vec<_>>(), [(4, 1.0)]);
        assert!(!n.fading(3000.0));
    }

    #[test]
    fn streets_are_read_from_below() {
        assert_eq!((upright(30.0, 0.0), upright(30.0, 180.0), upright(80.0, -40.0), upright(-80.0, 40.0)), (30.0, 30.0, -60.0, 60.0));
        let svg = street_svg("A & B <St>", 11, 90.0, 20.0, true);
        assert!(svg.contains("A &amp; B &lt;St&gt;") && svg.contains("stroke-width"));
        assert!(!svg.contains("A & B"));
    }
}
