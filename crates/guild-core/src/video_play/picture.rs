//! A decoded frame made into the picture that's drawn: shrunk to the size
//! it's drawn at, its colours turned to BGRA, and the right way up. The
//! Mac's player has the system do this on the way to the GPU.

use super::mp4::{Colour, Turn};

/// A frame ready to draw: BGRA, opaque, rows back to back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

/// One plane's samples, as the decoders give them.
pub(super) enum Plane {
    Bytes(Vec<u8>),
    Words(Vec<u16>),
    /// 16-bit, little-endian.
    Pairs(Vec<u8>),
}

impl Plane {
    fn len(&self) -> usize {
        match self {
            Plane::Bytes(v) => v.len(),
            Plane::Words(v) => v.len(),
            Plane::Pairs(v) => v.len() / 2,
        }
    }

    /// Add the `sum.len()` samples from `at` on to `sum`.
    fn add(&self, at: usize, sum: &mut [u32]) {
        let n = sum.len();
        match self {
            Plane::Bytes(v) => sum.iter_mut().zip(&v[at..at + n]).for_each(|(s, x)| *s += u32::from(*x)),
            Plane::Words(v) => sum.iter_mut().zip(&v[at..at + n]).for_each(|(s, x)| *s += u32::from(*x)),
            Plane::Pairs(v) => sum.iter_mut().zip(v[2 * at..2 * (at + n)].chunks_exact(2)).for_each(|(s, x)| *s += u32::from(u16::from_le_bytes([x[0], x[1]]))),
        }
    }
}

/// A decoded frame.
pub(super) struct Yuv {
    pub w: usize,
    pub h: usize,
    /// The colour planes are smaller by these powers of two, across and
    /// down.
    pub sub: (u32, u32),
    /// Bits a sample.
    pub depth: u8,
    pub y: Plane,
    /// Cb and Cr; none in black and white.
    pub planes: Option<(Plane, Plane)>,
}

impl Yuv {
    /// This frame, if its planes hold what its size says.
    pub fn whole(self) -> Option<Self> {
        let (cw, ch) = self.colour_size();
        let ok = self.w > 0 && self.h > 0 && self.y.len() >= self.w * self.h && self.planes.as_ref().is_none_or(|(u, v)| cw > 0 && ch > 0 && u.len().min(v.len()) >= cw * ch);
        ok.then_some(self)
    }

    fn colour_size(&self) -> (usize, usize) {
        (self.w >> self.sub.0, self.h >> self.sub.1)
    }

    /// As it's shown: the pixels' shape and the turn applied to its size.
    pub fn upright(&self, pixel: (u32, u32), turn: Turn) -> (u32, u32) {
        let (pw, ph) = (u64::from(pixel.0.max(1)), u64::from(pixel.1.max(1)));
        // Narrower, never wider: no more pixels than were decoded.
        let (w, h) = if pw >= ph { (self.w as u64, self.h as u64 * ph / pw) } else { (self.w as u64 * pw / ph, self.h as u64) };
        let (w, h) = (w.max(1) as u32, h.max(1) as u32);
        if turn.sideways() {
            (h, w)
        } else {
            (w, h)
        }
    }

    /// The picture, `size` (upright) pixels big. A big one is made in bands,
    /// each on a thread of its own: a frame of 1080p would else take a
    /// quarter of the time there is for it.
    pub fn picture(&self, size: (u32, u32), turn: Turn, colour: Option<Colour>) -> Picture {
        let (w, h) = if turn.sideways() { (size.1, size.0) } else { size };
        let (w, h) = (w.max(1) as usize, h.max(1) as usize);
        let matrix = Matrix::of(colour, self.h);
        let luma = Shrink::new((self.w, self.h), (w, h));
        let chroma = Shrink::new(self.colour_size(), (w, h));
        let mut bgra = vec![255u8; w * h * 4];
        let bands = if (self.w * self.h).max(w * h) < BANDS_FROM { 1 } else { std::thread::available_parallelism().map_or(1, |n| n.get() / 2).clamp(1, MOST_BANDS) };
        let rows = h.div_ceil(bands);
        let make = |i: usize, band: &mut [u8]| {
            let mut y = Rows::new(&self.y, &luma, self.depth);
            let mut uv = self.planes.as_ref().map(|(u, v)| (Rows::new(u, &chroma, self.depth), Rows::new(v, &chroma, self.depth)));
            for (r, out) in band.chunks_exact_mut(w * 4).enumerate() {
                let at = i * rows + r;
                to_bgra(y.row(at), uv.as_mut().map(|(u, v)| (u.row(at), v.row(at))), &matrix, out);
            }
        };
        std::thread::scope(|s| {
            let mut parts = bgra.chunks_mut(rows * w * 4).enumerate();
            let first = parts.next();
            for (i, band) in parts {
                s.spawn(move || make(i, band));
            }
            if let Some((i, band)) = first {
                make(i, band);
            }
        });
        Picture { w: size.0.max(1), h: size.1.max(1), bgra: if turn == Turn::NONE { bgra } else { turned(&bgra, w, h, turn) } }
    }
}

/// Pictures this big (stored or drawn) are made in bands, at most this many.
const BANDS_FROM: usize = 640 * 480;
const MOST_BANDS: usize = 4;

/// A plane made smaller: each pixel is the mean of those it covers (or the
/// one it falls in, where it's no smaller than they are).
struct Shrink {
    from: usize,
    /// The columns, and the rows, each pixel covers.
    across: Vec<(usize, usize)>,
    down: Vec<(usize, usize)>,
}

impl Shrink {
    fn new(from: (usize, usize), to: (usize, usize)) -> Self {
        let spans = |from: usize, to: usize| -> Vec<(usize, usize)> { (0..to).map(|i| (i * from / to, ((i + 1) * from / to).max(i * from / to + 1).min(from))).collect() };
        Shrink { from: from.0, across: spans(from.0, to.0), down: spans(from.1, to.1) }
    }
}

/// A plane's rows as they're drawn, 8 bits a sample, asked for in order.
struct Rows<'a> {
    plane: &'a Plane,
    by: &'a Shrink,
    /// Bits beyond 8.
    shift: u32,
    sum: Vec<u32>,
    row: Vec<u8>,
    /// The rows `row` is made from: a colour plane drawn bigger than it is
    /// has the same ones again.
    made: Option<(usize, usize)>,
    /// One over each pixel's count, for a count of rows (one or two of them).
    ones: Vec<(usize, Vec<u64>)>,
}

impl<'a> Rows<'a> {
    fn new(plane: &'a Plane, by: &'a Shrink, depth: u8) -> Self {
        Rows { plane, by, shift: u32::from(depth.saturating_sub(8)), sum: vec![0; by.from], row: vec![0; by.across.len()], made: None, ones: vec![] }
    }

    fn row(&mut self, at: usize) -> &[u8] {
        let (y0, y1) = self.by.down[at];
        if self.made == Some((y0, y1)) {
            return &self.row;
        }
        self.made = Some((y0, y1));
        self.sum.fill(0);
        for y in y0..y1 {
            self.plane.add(y * self.by.from, &mut self.sum);
        }
        let rows = y1 - y0;
        if self.row.len() == self.sum.len() {
            let one = scale(rows, self.shift);
            self.row.iter_mut().zip(&self.sum).for_each(|(o, s)| *o = mean(u64::from(*s), one));
            return &self.row;
        }
        let i = self.ones.iter().position(|(r, _)| *r == rows).unwrap_or_else(|| {
            self.ones.push((rows, self.by.across.iter().map(|(x0, x1)| scale(rows * (x1 - x0), self.shift)).collect()));
            self.ones.len() - 1
        });
        let sum = &self.sum;
        for ((o, (x0, x1)), one) in self.row.iter_mut().zip(&self.by.across).zip(&self.ones[i].1) {
            let s = match x1 - x0 {
                1 => u64::from(sum[*x0]),
                2 => u64::from(sum[*x0]) + u64::from(sum[*x0 + 1]),
                _ => sum[*x0..*x1].iter().map(|s| u64::from(*s)).sum(),
            };
            *o = mean(s, *one);
        }
        &self.row
    }
}

/// One over the number of samples (and what's beyond 8 bits), in 1/2^32.
fn scale(n: usize, shift: u32) -> u64 {
    (1u64 << 32) / ((n as u64) << shift)
}

fn mean(sum: u64, one: u64) -> u8 {
    ((sum * one + (1 << 31)) >> 32).min(255) as u8
}

/// Y'CbCr to R'G'B', in 1/65536.
struct Matrix {
    y0: i32,
    y: i32,
    rv: i32,
    gu: i32,
    gv: i32,
    bu: i32,
}

impl Matrix {
    /// By what the file says (H.273's numbers), else by its height, as
    /// players do: BT.709 for HD, BT.601 below.
    fn of(colour: Option<Colour>, height: usize) -> Self {
        let (kr, kb) = match colour.map_or(2, |c| c.matrix) {
            1 => (0.2126, 0.0722),
            4 => (0.30, 0.11),
            5 | 6 => (0.299, 0.114),
            7 => (0.212, 0.087),
            9 | 10 => (0.2627, 0.0593),
            _ if height >= 720 => (0.2126, 0.0722),
            _ => (0.299, 0.114),
        };
        let kg = 1. - kr - kb;
        let full = colour.is_some_and(|c| c.full);
        let (ys, cs) = if full { (1., 1.) } else { (255. / 219., 255. / 224.) };
        let i = |v: f64| (v * 65536.).round() as i32;
        Matrix { y0: if full { 0 } else { 16 }, y: i(ys), rv: i(cs * 2. * (1. - kr)), gu: i(-cs * 2. * (1. - kb) * kb / kg), gv: i(-cs * 2. * (1. - kr) * kr / kg), bu: i(cs * 2. * (1. - kb)) }
    }
}

/// A row of pixels, opaque already.
fn to_bgra(y: &[u8], uv: Option<(&[u8], &[u8])>, m: &Matrix, out: &mut [u8]) {
    let px = |v: i32| ((v + 32768) >> 16).clamp(0, 255) as u8;
    match uv {
        Some((u, v)) => {
            for ((o, y), (u, v)) in out.chunks_exact_mut(4).zip(y).zip(u.iter().zip(v)) {
                let (l, u, v) = ((i32::from(*y) - m.y0) * m.y, i32::from(*u) - 128, i32::from(*v) - 128);
                o[0] = px(l + m.bu * u);
                o[1] = px(l + m.gu * u + m.gv * v);
                o[2] = px(l + m.rv * v);
            }
        }
        None => {
            for (o, y) in out.chunks_exact_mut(4).zip(y) {
                o[..3].fill(px((i32::from(*y) - m.y0) * m.y));
            }
        }
    }
}

/// A `w`×`h` picture turned and flipped the way its track says.
fn turned(px: &[u8], w: usize, h: usize, t: Turn) -> Vec<u8> {
    let (ow, oh) = if t.sideways() { (h, w) } else { (w, h) };
    let mut out = Vec::with_capacity(px.len());
    // The matrix takes (x, y) to (a·x + c·y, b·x + d·y), kept on the page;
    // turning and flipping only, so its transpose goes back.
    let back = |p: i8, q: i8, x: usize, y: usize, size: usize| -> usize {
        let v = i64::from(p) * x as i64 + i64::from(q) * y as i64;
        (if p + q < 0 { size as i64 - 1 + v } else { v }) as usize
    };
    for y in 0..oh {
        for x in 0..ow {
            let at = (back(t.c, t.d, x, y, h) * w + back(t.a, t.b, x, y, w)) * 4;
            out.extend_from_slice(&px[at..at + 4]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(w: usize, h: usize, y: u8, u: u8, v: u8) -> Yuv {
        Yuv { w, h, sub: (1, 1), depth: 8, y: Plane::Bytes(vec![y; w * h]), planes: Some((Plane::Bytes(vec![u; w * h / 4]), Plane::Bytes(vec![v; w * h / 4]))) }
    }

    fn at(p: &Picture, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * p.w + x) * 4) as usize;
        [p.bgra[i + 2], p.bgra[i + 1], p.bgra[i]]
    }

    fn near(a: [u8; 3], b: [u8; 3]) -> bool {
        a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2)
    }

    #[test]
    fn colours_by_the_files_matrix_or_its_height() {
        // Red, limited range: BT.601's numbers, then BT.709's.
        assert!(near(at(&flat(16, 16, 81, 90, 240).picture((16, 16), Turn::NONE, None), 3, 3), [255, 0, 0]));
        let hd = Some(Colour { matrix: 1, full: false });
        assert!(near(at(&flat(16, 16, 63, 102, 240).picture((16, 16), Turn::NONE, hd), 3, 3), [255, 0, 0]));
        // Full range: 76, 85, 255 is BT.601's red.
        let full = Some(Colour { matrix: 6, full: true });
        assert!(near(at(&flat(16, 16, 76, 85, 255).picture((16, 16), Turn::NONE, full), 3, 3), [254, 0, 0]));
        // Black and white.
        let grey = Yuv { planes: None, ..flat(4, 4, 126, 0, 0) };
        assert!(near(at(&grey.picture((4, 4), Turn::NONE, None), 1, 1), [128, 128, 128]));
    }

    #[test]
    fn ten_bits_are_the_same_colours() {
        let wide = |v: u8, n: usize| vec![u16::from(v) << 2; n];
        let words = Yuv { depth: 10, y: Plane::Words(wide(81, 64)), planes: Some((Plane::Words(wide(90, 16)), Plane::Words(wide(240, 16)))), ..flat(8, 8, 0, 0, 0) };
        let pairs = |v: u8, n: usize| Plane::Pairs(wide(v, n).iter().flat_map(|w| w.to_le_bytes()).collect());
        let bytes = Yuv { depth: 10, y: pairs(81, 64), planes: Some((pairs(90, 16), pairs(240, 16))), ..flat(8, 8, 0, 0, 0) };
        for f in [words, bytes] {
            for size in [(8, 8), (4, 2)] {
                assert!(near(at(&f.picture(size, Turn::NONE, None), 1, 1), [255, 0, 0]), "{size:?}");
            }
        }
    }

    fn shrink(p: &Plane, from: (usize, usize), to: (usize, usize), depth: u8) -> Vec<u8> {
        let by = Shrink::new(from, to);
        let mut rows = Rows::new(p, &by, depth);
        (0..to.1).flat_map(|y| rows.row(y).to_vec()).collect()
    }

    /// A big picture made in bands is the picture made whole.
    #[test]
    fn bands_join_up() {
        let (w, h) = (1280, 720);
        let ramp = |n: usize, by: usize| Plane::Bytes((0..n).map(|i| (i / by % 251) as u8).collect());
        let big = Yuv { w, h, sub: (1, 1), depth: 8, y: ramp(w * h, 7), planes: Some((ramp(w * h / 4, 11), ramp(w * h / 4, 13))) };
        for size in [(1280, 720), (1000, 563), (64, 36)] {
            let p = big.picture(size, Turn::NONE, None);
            assert_eq!(p.bgra.len(), (size.0 * size.1 * 4) as usize);
            let to = (size.0 as usize, size.1 as usize);
            let y = shrink(&big.y, (w, h), to, 8);
            let (u, v) = big.planes.as_ref().unwrap();
            let (u, v) = (shrink(u, (w / 2, h / 2), to, 8), shrink(v, (w / 2, h / 2), to, 8));
            let mut whole = vec![255u8; p.bgra.len()];
            to_bgra(&y, Some((&u, &v)), &Matrix::of(None, h), &mut whole);
            assert!(p.bgra == whole, "{size:?}");
        }
    }

    #[test]
    fn shrinks_by_the_mean() {
        // Columns of 0 and 200 become 100.
        let p = Plane::Bytes((0..64).map(|i| if i % 2 == 0 { 0 } else { 200 }).collect());
        assert_eq!(shrink(&p, (8, 8), (4, 4), 8), [100; 16]);
        // To a size that doesn't divide: every pixel is still from the plane.
        assert!(shrink(&Plane::Bytes(vec![7; 35]), (7, 5), (3, 4), 8).iter().all(|v| *v == 7));
        // Drawn bigger: the nearest.
        assert_eq!(shrink(&Plane::Bytes(vec![1, 2, 3, 4]), (2, 2), (4, 4), 8), [1, 1, 2, 2, 1, 1, 2, 2, 3, 3, 4, 4, 3, 3, 4, 4]);
    }

    #[test]
    fn the_right_way_up() {
        // 1 2 3
        // 4 5 6
        let px: Vec<u8> = (1..=6u8).flat_map(|v| [v; 4]).collect();
        let show = |t: Turn| turned(&px, 3, 2, t).chunks(4).map(|c| c[0]).collect::<Vec<_>>();
        let t = |a, b, c, d| Turn { a, b, c, d };
        assert_eq!(show(t(1, 0, 0, 1)), [1, 2, 3, 4, 5, 6]);
        // A quarter turn clockwise (a phone held upright).
        assert_eq!(show(t(0, 1, -1, 0)), [4, 1, 5, 2, 6, 3]);
        assert_eq!(show(t(0, -1, 1, 0)), [3, 6, 2, 5, 1, 4]);
        assert_eq!(show(t(-1, 0, 0, -1)), [6, 5, 4, 3, 2, 1]);
        // Mirrored.
        assert_eq!(show(t(-1, 0, 0, 1)), [3, 2, 1, 6, 5, 4]);
        let f = flat(16, 8, 81, 90, 240);
        assert_eq!(f.upright((1, 1), t(0, 1, -1, 0)), (8, 16));
        assert_eq!(f.upright((2, 1), Turn::NONE), (16, 4));
        let p = f.picture((8, 16), t(0, 1, -1, 0), None);
        assert_eq!((p.w, p.h, p.bgra.len()), (8, 16, 8 * 16 * 4));
    }

    #[test]
    fn a_frame_short_of_its_size_is_no_frame() {
        assert!(flat(16, 16, 0, 0, 0).whole().is_some());
        assert!(Yuv { h: 32, ..flat(16, 16, 0, 0, 0) }.whole().is_none());
        assert!(Yuv { sub: (0, 0), ..flat(16, 16, 0, 0, 0) }.whole().is_none());
    }
}
