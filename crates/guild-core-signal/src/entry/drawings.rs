//! The way in's little line drawings, as paths like the pictures that move
//! ([`super::moving`]), and its own colours: sigcord's coral on ink or on
//! cream, as the device is dark or light. The theme someone picks later has
//! no say here: before they're in, they haven't picked one.

use super::moving::{line, path, rounded, Cmd, Ink, Path};
use super::{Icon, Tap};
use serde::Serialize;

/// 0xAARRGGBB each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Colours {
    pub back: u32,
    /// Cards, notes and quiet pills.
    pub card: u32,
    /// Under a picture that moves.
    pub stage: u32,
    pub rule: u32,
    pub head: u32,
    pub text: u32,
    pub faint: u32,
    pub accent: u32,
    pub on_accent: u32,
    /// A button that's only words.
    pub link: u32,
    pub glow: u32,
}

pub fn colours(dark: bool) -> Colours {
    if dark {
        Colours {
            back: 0xFF17_181C,
            card: 0xFF22_242A,
            stage: 0xFF1F_2026,
            rule: 0xFF33_363E,
            head: 0xFFF8_F8F5,
            text: 0xFFA6_A8AE,
            faint: 0xFF8D_9098,
            accent: 0xFFE8_503A,
            on_accent: 0xFF17_181C,
            link: 0xFFFF_8F78,
            glow: 0xFFFF_C53D,
        }
    } else {
        Colours {
            back: 0xFFFC_FCFA,
            card: 0xFFF1_F0EA,
            stage: 0xFFF3_F2EC,
            rule: 0xFFDA_D9D1,
            head: 0xFF17_181C,
            text: 0xFF5B_5E67,
            faint: 0xFF6A_6D76,
            accent: 0xFFE8_503A,
            on_accent: 0xFF17_181C,
            link: 0xFFB3_361F,
            glow: 0xFFD9_8E00,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Drawing {
    pub size: (f32, f32),
    pub paths: Vec<Path>,
}

fn stroke(d: Vec<Cmd>, ink: Ink, w: f32) -> Path {
    path(d, Some((ink, w)), None)
}

fn circle(x: f32, y: f32, r: f32) -> Vec<Cmd> {
    rounded(x - r, y - r, 2. * r, 2. * r, r)
}

fn square(x: f32, y: f32, s: f32) -> Vec<Cmd> {
    rounded(x, y, s, s, 0.6)
}

pub fn icon(i: Icon) -> Drawing {
    const W: f32 = 2.6;
    let phone = |x, y, w, h, ink| stroke(rounded(x, y, w, h, 4.), ink, W);
    let paths = match i {
        Icon::Computer => {
            let foot = vec![Cmd::M(3., 34.), Cmd::L(49., 34.), Cmd::C(48.4, 37.4, 47., 38., 45., 38.), Cmd::L(7., 38.), Cmd::C(5., 38., 3.6, 37.4, 3., 34.), Cmd::Z];
            vec![stroke(rounded(8., 5., 36., 25., 3.5), Ink::Line, W), stroke(foot, Ink::Line, W), stroke(square(22., 13., 8.), Ink::Ours, W)]
        }
        Icon::Screens => vec![phone(5., 4., 26., 36., Ink::Line), phone(34., 14., 14., 26., Ink::Line), stroke(square(14., 18., 8.), Ink::Ours, W)],
        Icon::Phones => vec![
            phone(4., 5., 18., 34., Ink::Line),
            phone(31., 5., 18., 34., Ink::Ours),
            stroke(square(37., 19., 6.), Ink::Ours, W),
            stroke(line(&[(25., 22.), (25.1, 22.)]), Ink::Glow, W),
            stroke(line(&[(28.5, 22.), (28.6, 22.)]), Ink::Glow, W),
        ],
        Icon::Phone => vec![phone(17., 4., 19., 36., Ink::Line), stroke(line(&[(24., 9.), (29., 9.)]), Ink::Line, W)],
        Icon::NoConnection => {
            let arc = |x: f32, y: f32, up: f32| vec![Cmd::M(26. - x, y), Cmd::C(26. - x * 0.45, y - up, 26. + x * 0.45, y - up, 26. + x, y)];
            vec![
                stroke(arc(18., 17., 14.), Ink::Line, 3.2),
                stroke(arc(11.5, 24.5, 9.), Ink::Line, 3.2),
                stroke(arc(5., 31.5, 4.), Ink::Line, 3.2),
                stroke(line(&[(10., 39.), (40., 5.)]), Ink::Ours, 4.),
            ]
        }
        Icon::Clock => vec![stroke(circle(26., 22., 16.), Ink::Rule, 6.), stroke(vec![Cmd::M(26., 6.), Cmd::C(27.4, 6., 28.7, 6.2, 30., 6.5)], Ink::Glow, 6.)],
    };
    Drawing { size: (52., 44.), paths }
}

/// Signal's screen at a step, as little of it as says where to tap.
pub fn tap(t: Tap) -> Drawing {
    let muted = |p: &[(f32, f32)]| stroke(line(p), Ink::Muted, 2.);
    let faint = |p: &[(f32, f32)]| stroke(line(p), Ink::Faint, 2.);
    let button = |x, y, w, h, r| path(rounded(x, y, w, h, r), None, Some(Ink::Ours));
    let label = |x: f32, to: f32, y: f32| stroke(line(&[(x, y), (to, y)]), Ink::Code, 2.);
    let finger = |x, y| stroke(circle(x, y, 7.5), Ink::Glow, 1.8);
    let dot = |y| path(circle(12., y, 2.5), None, Some(Ink::Faint));
    let mut paths = vec![path(rounded(3., 2., 42., 60., 7.), Some((Ink::Line, 2.2)), Some(Ink::Screen)), stroke(line(&[(21., 6.5), (27., 6.5)]), Ink::Line, 2.2)];
    paths.extend(match t {
        Tap::Continue => vec![
            stroke(rounded(8., 20., 32., 25., 4.), Ink::Muted, 1.6),
            faint(&[(13., 27.), (31., 27.)]),
            faint(&[(13., 32.), (26., 32.)]),
            button(24., 36., 13., 6., 3.),
            finger(31., 39.),
        ],
        Tap::Settings => vec![
            muted(&[(9., 14.), (23., 14.)]),
            dot(24.),
            faint(&[(18., 24.), (36., 24.)]),
            button(7., 30., 34., 10., 4.),
            label(12., 28., 35.),
            dot(47.),
            faint(&[(18., 47.), (32., 47.)]),
            finger(34., 35.),
        ],
        Tap::LinkNew => vec![
            stroke(rounded(15., 16., 12., 9., 1.), Ink::Muted, 1.8),
            muted(&[(12., 27.), (30., 27.)]),
            button(8., 33., 32., 8., 4.),
            label(15., 33., 37.),
            faint(&[(10., 49.), (30., 49.)]),
            faint(&[(10., 55.), (25., 55.)]),
            finger(33., 37.),
        ],
        Tap::Point => {
            let corner = |x: f32, y: f32, dx: f32, dy: f32| stroke(line(&[(x, y + dy), (x, y), (x + dx, y)]), Ink::Glow, 2.4);
            let mut l = vec![corner(11., 17., 7., 7.), corner(37., 17., -7., 7.), corner(37., 47., -7., -7.), corner(11., 47., 7., -7.)];
            l.extend([(17., 23.), (26., 23.), (17., 32.)].map(|(x, y)| stroke(square(x, y, 5.), Ink::Line, 1.8)));
            l.extend([(27., 33.), (31., 33.), (29., 37.)].map(|(x, y)| stroke(line(&[(x, y), (x + 1., y)]), Ink::Line, 2.2)));
            l
        }
        Tap::History => vec![
            faint(&[(12., 14.), (34., 14.)]),
            faint(&[(12., 20.), (27., 20.)]),
            stroke(line(&[(4., 31.), (44., 31.)]), Ink::Rule, 2.),
            button(8., 35., 32., 10., 4.),
            label(13., 28., 40.),
            stroke(rounded(8., 48., 32., 8., 4.), Ink::Faint, 1.4),
            finger(34., 40.),
        ],
    });
    Drawing { size: (48., 64.), paths }
}

pub const ICONS: [Icon; 6] = [Icon::Computer, Icon::Screens, Icon::Phones, Icon::Phone, Icon::NoConnection, Icon::Clock];
pub const TAPS: [Tap; 5] = [Tap::Continue, Tap::Settings, Tap::LinkNew, Tap::Point, Tap::History];

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing is cut off at its edge.
    #[test]
    fn everything_fits_its_box() {
        for d in ICONS.map(icon).into_iter().chain(TAPS.map(tap)) {
            for p in &d.paths {
                let half = p.stroke.map_or(0., |s| s.1 / 2.);
                for c in &p.d {
                    let points: Vec<(f32, f32)> = match *c {
                        Cmd::M(x, y) | Cmd::L(x, y) => vec![(x, y)],
                        Cmd::C(a, b, c, d, x, y) => vec![(a, b), (c, d), (x, y)],
                        Cmd::Z => vec![],
                    };
                    for (x, y) in points {
                        assert!(x - half >= 0. && y - half >= 0. && x + half <= d.size.0 && y + half <= d.size.1, "{x},{y} in {:?}", d.size);
                    }
                }
            }
        }
    }

    fn contrast(a: u32, b: u32) -> f64 {
        let light = |c: u32| {
            let part = |shift: u32| {
                let v = ((c >> shift) & 0xFF) as f64 / 255.;
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0) + 0.05
        };
        let (a, b) = (light(a), light(b));
        a.max(b) / a.min(b)
    }

    /// Words can be read on what they're on (WCAG's 4.5).
    #[test]
    fn words_stand_out() {
        for dark in [true, false] {
            let c = colours(dark);
            let on = [(c.head, c.back), (c.text, c.back), (c.faint, c.back), (c.link, c.back), (c.head, c.card), (c.text, c.card), (c.on_accent, c.accent)];
            for (word, back) in on {
                assert!(contrast(word, back) >= 4.5, "{word:x} on {back:x}: {:.2}", contrast(word, back));
            }
        }
    }
}
