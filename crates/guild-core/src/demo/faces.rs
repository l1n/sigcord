//! The demo's people have faces: small drawn portraits, made up here, so
//! the friend map and the lists look as they do with real profile photos.
//! Nobody real, and no files.

const SIZE: u32 = 224;

#[derive(Clone, Copy)]
enum Hair {
    Bob,
    Bun,
    Curls,
    Short,
    Long,
    Cap,
}

struct Looks {
    /// Behind them, from the top down.
    sky: (u32, u32),
    skin: u32,
    hair: (Hair, u32),
    top: u32,
    glasses: bool,
    beard: bool,
}

/// The demo's own people as drawn by hand; anyone else is put together
/// from their name.
fn looks(name: &str) -> Looks {
    let l = |sky, skin, hair, top, glasses, beard| Looks { sky, skin, hair, top, glasses, beard };
    match name {
        "You" => l((0x7FD1C7, 0x2E8C8A), 0xE9B48E, (Hair::Short, 0x3A2A22), 0xF6C453, false, false),
        "Ada" => l((0xF7B267, 0xF4845F), 0xF3C9A5, (Hair::Bun, 0x5B2E1F), 0x6D4FA3, false, false),
        "Grace" => l((0x8EC5FC, 0x5B7FE0), 0x8D5A3B, (Hair::Curls, 0x1F1613), 0xF25F5C, true, false),
        "Linus" => l((0xC9E4A6, 0x6FA86B), 0xF0C8A0, (Hair::Cap, 0x2F4858), 0xD9643A, false, true),
        "Mara" => l((0xFFC6D9, 0xD45D9C), 0xF2C6A0, (Hair::Long, 0xA63D2F), 0x355070, true, false),
        "Theo" => l((0xE9D8A6, 0xCA8A35), 0xCB8E62, (Hair::Short, 0x231815), 0x588157, false, true),
        "Kofi" => l((0xBDE0FE, 0x4D8FD1), 0x7C4B2E, (Hair::Short, 0x1B1412), 0xF4D35E, false, false),
        "Ines" => l((0xD0BDF4, 0x7B6CD9), 0xE8B48C, (Hair::Bob, 0x4A2C1D), 0xEAAC8B, false, false),
        _ => {
            let h = name.bytes().fold(0x811C_9DC5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
            let of = |shift: u32, n: usize| (h >> shift) as usize % n;
            const SKIES: [(u32, u32); 8] = [
                (0xFFD6A5, 0xF28482),
                (0xA0E7E5, 0x3D9DB3),
                (0xD0BDF4, 0x7B6CD9),
                (0xFDFFB6, 0x9BC53D),
                (0xFFC6D9, 0xD45D9C),
                (0xBDE0FE, 0x4D8FD1),
                (0xE9D8A6, 0xCA8A35),
                (0xB8F2C8, 0x3FA37A),
            ];
            const SKIN: [u32; 6] = [0xF6D3B3, 0xE8B48C, 0xCB8E62, 0xA56B43, 0x7C4B2E, 0xF2C6A0];
            const HAIR: [u32; 6] = [0x231815, 0x4A2C1D, 0x8C5A2B, 0xD9A441, 0xA63D2F, 0x6E6A70];
            const TOPS: [u32; 6] = [0x355070, 0xB56576, 0xEAAC8B, 0x588157, 0x6A4C93, 0xF4D35E];
            const STYLES: [Hair; 6] = [Hair::Bob, Hair::Bun, Hair::Curls, Hair::Short, Hair::Long, Hair::Cap];
            l(SKIES[of(0, 8)], SKIN[of(4, 6)], (STYLES[of(8, 6)], HAIR[of(12, 6)]), TOPS[of(16, 6)], of(20, 3) == 0, of(23, 5) == 0)
        }
    }
}

struct Canvas(Vec<[f32; 3]>);

fn rgb(c: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| ((c >> s) & 0xFF) as f32)
}

fn shade(c: u32, by: f32) -> u32 {
    rgb(c).iter().fold(0, |out, v| (out << 8) | (v * by).clamp(0.0, 255.0) as u32)
}

impl Canvas {
    /// Everywhere `inside` (how far within the edge, in pixels) is over 0,
    /// smoothed over the pixel at the edge.
    fn fill(&mut self, color: u32, inside: impl Fn(f32, f32) -> f32) {
        let c = rgb(color);
        for (i, px) in self.0.iter_mut().enumerate() {
            let (x, y) = ((i as u32 % SIZE) as f32 + 0.5, (i as u32 / SIZE) as f32 + 0.5);
            let a = (inside(x, y) + 0.5).clamp(0.0, 1.0);
            if a > 0.0 {
                *px = std::array::from_fn(|k| px[k] + (c[k] - px[k]) * a);
            }
        }
    }

    fn oval(&mut self, color: u32, cx: f32, cy: f32, rx: f32, ry: f32) {
        self.fill(color, |x, y| oval(x, y, cx, cy, rx, ry));
    }
}

fn oval(x: f32, y: f32, cx: f32, cy: f32, rx: f32, ry: f32) -> f32 {
    let (dx, dy) = ((x - cx) / rx, (y - cy) / ry);
    (1.0 - dx.hypot(dy)) * rx.min(ry)
}

/// `name`'s portrait, a square PNG.
pub fn portrait(name: &str) -> Vec<u8> {
    let l = looks(name);
    let (a, b) = (rgb(l.sky.0), rgb(l.sky.1));
    let mut c = Canvas(
        (0..SIZE * SIZE)
            .map(|i| {
                let t = (i / SIZE) as f32 / SIZE as f32;
                std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
            })
            .collect(),
    );
    let (style, hair) = l.hair;
    let mid = SIZE as f32 / 2.0;
    let head = (mid, 104.0, 46.0, 54.0);
    // Behind the head.
    match style {
        Hair::Long => {
            c.oval(hair, mid, 92.0, 64.0, 66.0);
            c.fill(hair, |x, y| (64.0 - (x - mid).abs()).min(y - 92.0).min(190.0 - y));
        }
        Hair::Bob => {
            c.oval(hair, mid, 94.0, 62.0, 62.0);
            c.fill(hair, |x, y| (62.0 - (x - mid).abs()).min(y - 94.0).min(144.0 - y));
        }
        Hair::Bun => {
            c.oval(hair, mid, 32.0, 25.0, 23.0);
            c.oval(hair, mid, 88.0, 55.0, 56.0);
        }
        Hair::Curls => {
            for (x, y, r) in [(62.0, 84.0, 27.0), (72.0, 56.0, 27.0), (98.0, 40.0, 27.0), (128.0, 40.0, 27.0), (153.0, 57.0, 27.0), (162.0, 86.0, 27.0), (60.0, 112.0, 23.0), (164.0, 112.0, 23.0)] {
                c.oval(hair, x, y, r, r);
            }
            c.oval(hair, mid, 80.0, 52.0, 44.0);
        }
        Hair::Short | Hair::Cap => c.oval(hair, mid, 88.0, 52.0, 52.0),
    }
    // Shoulders, neck, ears, head.
    c.oval(l.top, mid, 232.0, 92.0, 62.0);
    c.fill(shade(l.skin, 0.86), |x, y| (19.0 - (x - mid).abs()).min(y - 120.0).min(182.0 - y));
    c.oval(shade(l.skin, 0.86), mid, 180.0, 24.0, 10.0);
    c.oval(l.skin, mid - 46.0, 108.0, 9.0, 13.0);
    c.oval(l.skin, mid + 46.0, 108.0, 9.0, 13.0);
    c.oval(l.skin, head.0, head.1, head.2, head.3);
    if l.beard {
        let color = if matches!(style, Hair::Cap) { 0x6B4A35 } else { hair };
        c.fill(color, |x, y| oval(x, y, head.0, head.1 + 1.0, head.2 + 1.0, head.3 + 3.0).min(y - 116.0).min(-oval(x, y, mid, 112.0, 33.0, 18.0)));
    }
    // The fringe, or a cap.
    match style {
        Hair::Cap => {
            c.fill(hair, |x, y| oval(x, y, mid, 82.0, 51.0, 46.0).min(80.0 - y));
            c.fill(shade(hair, 0.75), |x, y| oval(x, y, mid + 14.0, 80.0, 56.0, 7.0));
        }
        Hair::Curls => {
            for (x, r) in [(78.0, 15.0), (98.0, 17.0), (120.0, 17.0), (142.0, 16.0)] {
                c.oval(hair, x, 58.0, r, r);
            }
        }
        Hair::Short => c.fill(hair, |x, y| oval(x, y, mid, 84.0, 49.0, 42.0).min(78.0 - y - (x - mid) * 0.18)),
        _ => c.fill(hair, |x, y| oval(x, y, mid, 90.0, 50.0, 48.0).min(oval(x, y, 78.0, 48.0, 78.0, 42.0).max(oval(x, y, 168.0, 56.0, 40.0, 40.0)))),
    }
    // Eyes, brows, cheeks, a smile.
    for s in [-1.0, 1.0] {
        c.oval(0x2A2026, mid + s * 18.0, 108.0, 4.6, 5.6);
        c.oval(0xFFFFFF, mid + s * 18.0 + 1.6, 106.0, 1.5, 1.7);
        c.fill(shade(if matches!(style, Hair::Cap) { 0x5A4636 } else { hair }, 0.9), |x, y| 1.7 - (y - 94.0 - ((x - mid - s * 18.0) / 9.0).powi(2) * 2.4).abs().max((x - mid - s * 18.0).abs() - 8.0));
        if !l.beard {
            let (skin, red) = (rgb(l.skin), rgb(0xE8604C));
            let warm = (0..3).fold(0, |out, k| (out << 8) | (skin[k] * 0.78 + red[k] * 0.22) as u32);
            c.oval(warm, mid + s * 28.0, 122.0, 8.0, 6.0);
        }
    }
    c.fill(shade(l.skin, 0.62), |x, y| {
        let r = (x - mid).hypot(y - 116.0);
        (2.2 - (r - 18.0).abs()).min(y - 124.0)
    });
    if l.glasses {
        for s in [-1.0, 1.0] {
            c.fill(0x2A2026, |x, y| 1.7 - ((x - mid - s * 18.0).hypot(y - 108.0) - 14.0).abs());
        }
        c.fill(0x2A2026, |x, y| (4.5 - (x - mid).abs()).min(1.6 - (y - 106.0).abs()));
    }
    let px: Vec<u8> = c.0.iter().flat_map(|p| [p[0] as u8, p[1] as u8, p[2] as u8, 255]).collect();
    crate::png::encode_rgba(SIZE, SIZE, &px)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everyone_has_their_own_face() {
        let names = ["You", "Ada", "Grace", "Linus", "Mara", "Theo", "Kofi", "Ines", "Mina", "Otto", "Priya", "Sam"];
        let all: std::collections::HashSet<_> = names.map(portrait).into();
        assert_eq!(all.len(), names.len());
        assert_eq!(portrait("Mina"), portrait("Mina"));
        // To look at them: SG_FACES=<folder> cargo test everyone_has
        if let Ok(dir) = std::env::var("SG_FACES") {
            for n in names {
                std::fs::write(std::path::Path::new(&dir).join(format!("{n}.png")), portrait(n)).unwrap();
            }
        }
    }
}
