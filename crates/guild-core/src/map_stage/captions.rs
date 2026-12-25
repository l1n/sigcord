//! Where each pin's words go: under the photo, or over or beside it when
//! something's there. What a friend is doing is what the map is for, and
//! who they are comes before it: a line is given, nearest first, only where
//! it costs nobody after them their name. A name with no side free lies
//! across the foot of its own photo, so everyone in a crowd has theirs. Our
//! own pin never costs a friend their words.

use super::{Spot, ME};
use serde::Serialize;

/// Where a pin's words are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    Below,
    Above,
    Right,
    Left,
    /// The name alone, on the photo itself.
    On,
}

const SIDES: [Side; 4] = [Side::Below, Side::Above, Side::Right, Side::Left];
/// A photo's half, with its ring; each more in a gathered pin adds to it.
const FACE: f64 = 31.0;
const MORE: f64 = 17.0;
/// A marker at the screen's edge.
const EDGE: f64 = 28.0;
/// Between a photo and its words.
const GAP: f64 = 4.0;
/// Words the app didn't give are taken to be as wide as most are; it cuts
/// all off at `WIDEST`.
const WIDE: f64 = 116.0;
const WIDEST: f64 = 156.0;
const NAME: f64 = 17.0;
const LINE: f64 = 23.0;
/// How many after someone their line gives way to: whoever's farther
/// down the row is seldom beside them, and this is worked out each frame.
const AHEAD: usize = 10;
/// The line's mark, and the room about both.
const MARK: f64 = 34.0;

/// How wide a pin's name and its line are at the usual size of text (no
/// line: none to show).
#[derive(Clone, Copy, Debug)]
pub(super) struct Said {
    name: f64,
    line: Option<f64>,
}

impl Said {
    pub(super) fn new(name: &str, line: &str) -> Self {
        match name {
            "" => Said { name: WIDE, line: Some(WIDE) },
            _ => Said { name: wide(name, 13.5), line: (!line.is_empty()).then(|| wide(line, 11.5) + MARK) },
        }
    }
}

/// About how wide `text` is, and rather more than less: the phones' fonts
/// differ.
fn wide(text: &str, size: f64) -> f64 {
    let ems: f64 = text
        .chars()
        .map(|c| match c {
            'i' | 'j' | 'l' | 't' | 'f' | 'r' | 'I' | ' ' | '.' | ',' | '\'' | '’' => 0.38,
            'm' | 'w' | 'M' | 'W' => 0.95,
            c if c.is_uppercase() => 0.72,
            c if (c as u32) < 0x2000 => 0.6,
            _ => 1.0,
        })
        .sum();
    ems * size + 4.0
}

#[derive(Clone, Copy)]
struct Area(f64, f64, f64, f64);

impl Area {
    fn about(x: f64, y: f64, hw: f64, hh: f64) -> Self {
        Area(x - hw, y - hh, x + hw, y + hh)
    }
    fn meets(&self, o: &Area) -> bool {
        self.0 < o.2 && o.0 < self.2 && self.1 < o.3 && o.1 < self.3
    }
}

fn face(s: &Spot) -> Area {
    Area::about(s.x, s.y, FACE + MORE * (s.keys.len().min(4) - 1) as f64, FACE)
}

fn words(s: &Spot, said: &Said, side: Side, line: bool, text: f64) -> Area {
    let f = face(s);
    let line = said.line.filter(|_| line);
    let w = (said.name.max(line.unwrap_or(0.0)) * text).min(WIDEST);
    let h = (NAME + if line.is_some() { LINE } else { 0.0 }) * text;
    match side {
        Side::Below => Area(s.x - w / 2.0, f.3 + GAP, s.x + w / 2.0, f.3 + GAP + h),
        Side::Above => Area(s.x - w / 2.0, f.1 - GAP - h, s.x + w / 2.0, f.1 - GAP),
        Side::Right => Area(f.2 + GAP, s.y - h / 2.0, f.2 + GAP + w, s.y + h / 2.0),
        Side::Left => Area(f.0 - GAP - w, s.y - h / 2.0, f.0 - GAP, s.y + h / 2.0),
        Side::On => Area(f.0, f.3 - h, f.2, f.3),
    }
}

/// The map, for its words: how wide it is, how large the phone's text is
/// set (1 is usual), where those off the screen are marked, and the buttons
/// over it (left, top, right, bottom).
pub(super) struct Room<'a> {
    pub width: f64,
    pub text: f64,
    pub edges: &'a [(f64, f64)],
    pub buttons: &'a [[f64; 4]],
}

/// Gives each of `spots` its side, and whether its line is shown. `far`
/// says who chooses first (the smallest), `said` how wide their words are.
/// Answers with all that's covered by faces and words, for the map's own
/// names to keep clear of.
pub(super) fn place(spots: &mut [Spot], room: &Room, far: impl Fn(&Spot) -> f64, said: impl Fn(&Spot) -> Said) -> Vec<[f64; 4]> {
    let ours = |s: &Spot| s.keys.len() == 1 && s.keys[0] == ME;
    let faces: Vec<(Area, bool)> = spots.iter().map(|s| (face(s), ours(s))).collect();
    let said: Vec<Said> = spots.iter().map(said).collect();
    let mut order: Vec<usize> = (0..spots.len()).filter(|i| !faces[*i].1).collect();
    order.sort_by(|a, b| far(&spots[*a]).total_cmp(&far(&spots[*b])));
    let mut taken: Vec<Area> = room.edges.iter().map(|(x, y)| Area::about(*x, *y, EDGE, EDGE)).collect();
    taken.extend(room.buttons.iter().map(|[l, t, r, b]| Area(*l, *t, *r, *b)));

    // The sides free for one's words, the best first: off our own face too,
    // if there's such a one.
    let free = |spots: &[Spot], i: usize, line: bool, taken: &[Area]| -> Vec<(Side, Area)> {
        let of = |over_us: bool| -> Vec<(Side, Area)> {
            let clear = |side: &Side, a: &Area| {
                // Beside the photo, not off the screen.
                (matches!(side, Side::Below | Side::Above) || a.0 >= 0.0 && a.2 <= room.width)
                    && !taken.iter().any(|t| t.meets(a))
                    && !faces.iter().enumerate().any(|(j, (f, us))| j != i && !(over_us && *us) && f.meets(a))
            };
            SIDES.into_iter().map(|side| (side, words(&spots[i], &said[i], side, line, room.text))).filter(|(side, a)| clear(side, a)).collect()
        };
        let mut all = of(false);
        let more: Vec<_> = of(true).into_iter().filter(|(s, _)| !all.iter().any(|(t, _)| t == s)).collect();
        all.extend(more);
        // Under a photo near the edge they'd be cut off: beside it first.
        all.sort_by_key(|(_, a)| a.0 < 0.0 || a.2 > room.width);
        all
    };
    // How many of these would find a side for their name.
    let names = |spots: &[Spot], who: &[usize], mut taken: Vec<Area>| {
        who.iter().filter(|i| free(spots, **i, false, &taken).first().map(|(_, a)| taken.push(*a)).is_some()).count()
    };
    for (n, &i) in order.iter().enumerate() {
        let rest = &order[n + 1..order.len().min(n + 1 + AHEAD)];
        let with = |a: &Area| {
            let mut t = taken.clone();
            t.push(*a);
            names(spots, rest, t)
        };
        let bare = free(spots, i, false, &taken).into_iter().map(|(side, a)| (with(&a), side, a)).reduce(|best, x| if x.0 > best.0 { x } else { best });
        let most = bare.map_or_else(|| names(spots, rest, taken.clone()), |b| b.0);
        let full = free(spots, i, true, &taken).into_iter().find(|(_, a)| with(a) >= most);
        let (side, line, area) = match (full, bare) {
            (Some((side, a)), _) => (side, true, a),
            (None, Some((_, side, a))) => (side, false, a),
            (None, None) => (Side::On, false, words(&spots[i], &said[i], Side::On, false, room.text)),
        };
        taken.push(area);
        (spots[i].side, spots[i].line) = (side, line);
    }
    taken.into_iter().chain(faces.iter().map(|(f, _)| *f)).map(|Area(l, t, r, b)| [l, t, r, b]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(key: &str, x: f64, y: f64) -> Spot {
        Spot { keys: vec![key.into()], x, y, from: None, heading: None, side: Side::Below, line: true }
    }

    fn room(text: f64) -> Room<'static> {
        Room { width: 400.0, text, edges: &[], buttons: &[] }
    }

    fn placed(mut s: Vec<Spot>, text: f64) -> Vec<(Side, bool)> {
        // As listed: the first is the nearest.
        let order: Vec<_> = s.iter().map(|s| s.keys[0].clone()).collect();
        place(&mut s, &room(text), |s| order.iter().position(|k| *k == s.keys[0]).unwrap() as f64, |_| Said::new("", ""));
        s.iter().map(|s| (s.side, s.line)).collect()
    }

    #[test]
    fn our_pin_never_hides_a_friends_words() {
        for (dx, dy) in [(0.0, 72.0), (30.0, 60.0), (72.0, 0.0), (-50.0, -50.0), (0.0, 47.0)] {
            for text in [1.0, 1.3, 2.0] {
                assert!(placed(vec![at("ada", 200.0, 200.0), at(ME, 200.0 + dx, 200.0 + dy)], text)[0].1, "{dx} {dy} {text}");
            }
        }
        assert_eq!(placed(vec![at("ada", 200.0, 200.0), at(ME, 200.0, 272.0)], 1.0)[0], (Side::Above, true));
    }

    #[test]
    fn words_move_before_theyre_dropped() {
        // One above the other: the upper one's go over it.
        assert_eq!(placed(vec![at("ada", 200.0, 200.0), at("bea", 200.0, 270.0)], 1.0), [(Side::Above, true), (Side::Below, true)]);
        // Side by side, far enough for both.
        assert_eq!(placed(vec![at("ada", 100.0, 200.0), at("bea", 220.0, 200.0)], 1.0), [(Side::Below, true), (Side::Below, true)]);
        // Nearer: one of them goes above.
        assert_eq!(placed(vec![at("ada", 160.0, 200.0), at("bea", 230.0, 200.0)], 1.0), [(Side::Below, true), (Side::Above, true)]);
    }

    /// A party: nine faces nearly touching. Everyone has a name to read,
    /// none over another, and whoever's at the rim what they're doing too.
    #[test]
    fn everyone_in_a_crowd_has_a_name() {
        let who = [("Ada", "Walking"), ("Grace", "Nearly there"), ("Ines", "Around here"), ("Kofi", "With you"), ("Linus", "At the viewpoint"), ("Mara", "At Dolores Park"), ("Theo", "With Mara"), ("Maximiliana", "Cycling"), ("Bo", "")];
        let said = |s: &Spot| who.iter().find(|w| w.0 == s.keys[0]).map(|w| Said::new(w.0, w.1)).unwrap();
        for apart in [48.0, 64.0, 80.0, 110.0] {
            let mut s: Vec<Spot> = who.iter().enumerate().map(|(i, w)| at(w.0, 200.0 + apart * [0.0, 0.0, 0.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0][i], 300.0 + apart * [0.0, 1.0, -1.0, 0.0, 0.0, 1.0, -1.0, -1.0, 1.0][i])).collect();
            place(&mut s, &room(1.0), |s| (s.x - 200.0).hypot(s.y - 300.0), said);
            let (on, lines) = (s.iter().filter(|s| s.side == Side::On).count(), s.iter().filter(|s| s.line).count());
            // Only whoever's hemmed in on every side has theirs on the photo.
            assert!(on <= 1 && lines >= if apart < 70.0 { 5 } else { 4 }, "{apart}: {s:?}");
            for (i, a) in s.iter().enumerate() {
                let mine = words(a, &said(a), a.side, a.line, 1.0);
                assert!(!s.iter().enumerate().any(|(j, b)| j != i && a.side != Side::On && (face(b).meets(&mine) || b.side != Side::On && words(b, &said(b), b.side, b.line, 1.0).meets(&mine))), "{apart}: {a:?}");
            }
        }
    }

    #[test]
    fn beside_a_photo_is_only_on_the_screen() {
        let edge = placed(vec![at("ada", 360.0, 200.0), at("a", 360.0, 264.0), at("b", 360.0, 136.0)], 1.0);
        assert_eq!(edge[0], (Side::Left, true));
    }

    #[test]
    fn words_near_the_edge_arent_cut_off() {
        assert_eq!(placed(vec![at("ada", 375.0, 200.0)], 1.0)[0], (Side::Left, true));
        assert_eq!(placed(vec![at("ada", 20.0, 200.0)], 1.0)[0], (Side::Right, true));
        // Nowhere beside it: cut off is better than not at all.
        assert_eq!(placed(vec![at("ada", 375.0, 200.0), at("bea", 300.0, 200.0)], 1.0)[0], (Side::Below, true));
    }

    #[test]
    fn a_marker_at_the_edge_isnt_written_under() {
        let mut s = [at("ada", 200.0, 200.0)];
        place(&mut s, &Room { edges: &[(170.0, 250.0)], ..room(1.0) }, |_| 0.0, |_| Said::new("", ""));
        assert_eq!((s[0].side, s[0].line), (Side::Above, true));
    }

    #[test]
    fn words_dont_go_under_a_button() {
        let mut s = [at("ada", 200.0, 200.0)];
        place(&mut s, &Room { buttons: &[[0.0, 230.0, 180.0, 300.0]], ..room(1.0) }, |_| 0.0, |_| Said::new("", ""));
        assert_eq!((s[0].side, s[0].line), (Side::Above, true));
    }

    #[test]
    fn nothing_covers_words_that_are_shown() {
        let mut s: Vec<Spot> = (0..12).map(|i| at(&format!("f{i}"), 40.0 + (i * 97 % 330) as f64, 60.0 + (i * 53 % 400) as f64)).collect();
        place(&mut s, &room(1.0), |s| s.x, |_| Said::new("", ""));
        for (i, a) in s.iter().enumerate().filter(|(_, s)| s.line) {
            for (j, b) in s.iter().enumerate().filter(|(j, _)| *j != i) {
                assert!(!words(a, &Said::new("", ""), a.side, true, 1.0).meets(&face(b)), "{i} {j}");
                assert!(!b.line || !words(a, &Said::new("", ""), a.side, true, 1.0).meets(&words(b, &Said::new("", ""), b.side, true, 1.0)), "{i} {j}");
            }
        }
    }
}
