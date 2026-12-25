//! The map turned, for the desktop: GPUI can't turn a picture, and drawing
//! a city's streets anew takes longer than a frame. So the ground's pictures
//! (its friend_map/cells.rs) are
//! read at an angle into one the size of the window, by a few threads at
//! once and within the frame, so that the ground never trails the faces.
//! At one pixel for each of the window's: sharp again once it's still.

/// `d` turned clockwise on screen.
pub fn turned(d: (f64, f64), degrees: f64) -> (f64, f64) {
    let (s, c) = degrees.to_radians().sin_cos();
    (d.0 * c - d.1 * s, d.0 * s + d.1 * c)
}

/// Pictures of one zoom, side by side, lying as they were drawn.
pub struct Layer<'a> {
    /// The first one's place among all of that zoom, and how many across.
    pub first: (i64, i64),
    pub across: i64,
    /// Each one's bytes, row by row; None: not here.
    pub squares: Vec<Option<&'a [u8]>>,
    /// The window's middle, in squares, and a square's side as shown.
    pub mid: (f64, f64),
    pub shown: f64,
    /// A picture's side in its own pixels, but for its edge: that many
    /// more all round, the neighbours' first ones.
    pub side: usize,
    pub edge: usize,
}

/// Fixed point: this many bits after the point.
const BITS: u32 = 16;
const ONE: f64 = (1 << BITS) as f64;
/// Rows a thread takes at a time.
const ROWS: usize = 32;
/// And pixels along, before the next row: at an angle a whole row reads
/// from as many others, and what it read is out of the cache by the next.
const ALONG: usize = 32;

/// `a` to `b` by `f` 256ths, four colours at once.
#[inline(always)]
fn mix(a: u32, b: u32, f: u32) -> u32 {
    const HALF: u32 = 0x00FF_00FF;
    let two = |a: u32, b: u32| ((a & HALF) * (256 - f) + (b & HALF) * f) >> 8 & HALF;
    two(a, b) | two(a >> 8, b >> 8) << 8
}

/// One row's way through a layer: where it is, in the layer's own pixels,
/// and the square it's in.
struct Walk<'a> {
    layer: &'a Layer<'a>,
    at: (i64, i64),
    step: (i64, i64),
    /// The square's first pixel, and its bytes.
    square: (i64, i64),
    from: Option<&'a [u8]>,
}

impl<'a> Walk<'a> {
    fn new(layer: &'a Layer<'a>, start: (f64, f64), step: (f64, f64)) -> Self {
        let side = layer.side as f64;
        let k = side / layer.shown;
        // Colours are a pixel's middle's.
        let at = |mid: f64, first: i64, d: f64| (((mid - first as f64) * side + d * k - 0.5) * ONE) as i64;
        let mut w = Walk {
            layer,
            at: (at(layer.mid.0, layer.first.0, start.0), at(layer.mid.1, layer.first.1, start.1)),
            step: ((step.0 * k * ONE) as i64, (step.1 * k * ONE) as i64),
            square: (0, 0),
            from: None,
        };
        w.enter(w.at.0 >> BITS, w.at.1 >> BITS);
        w
    }

    fn enter(&mut self, x: i64, y: i64) {
        let side = self.layer.side as i64;
        let (i, j) = (x.div_euclid(side), y.div_euclid(side));
        self.square = (i * side, j * side);
        self.from = if i < 0 || j < 0 || i >= self.layer.across { None } else { self.layer.squares.get((j * self.layer.across + i) as usize).copied().flatten() };
    }

    /// The colour `n` steps along.
    #[inline(always)]
    fn read(&mut self, n: usize) -> Option<u32> {
        let (x, y) = (self.at.0 + self.step.0 * n as i64, self.at.1 + self.step.1 * n as i64);
        let (px, py) = (x >> BITS, y >> BITS);
        let side = self.layer.side as i64;
        if (px - self.square.0) as u64 >= side as u64 || (py - self.square.1) as u64 >= side as u64 {
            self.enter(px, py);
        }
        let (from, edge) = (self.from?, self.layer.edge);
        let row = (self.layer.side + 2 * edge) * 4;
        let o = ((py - self.square.1) as usize + edge) * row + ((px - self.square.0) as usize + edge) * 4;
        let two = |o: usize| from.get(o..o + 8).map(|b| (u32::from_le_bytes([b[0], b[1], b[2], b[3]]), u32::from_le_bytes([b[4], b[5], b[6], b[7]])));
        let ((a, b), (c, d)) = (two(o)?, two(o + row)?);
        let f = |v: i64| (v >> (BITS - 8) & 255) as u32;
        Some(mix(mix(a, b, f(x)), mix(c, d, f(x)), f(y)))
    }
}

/// `layers`, the sharpest first, turned by `by` degrees clockwise on screen
/// into a `w` × `h` picture; bare `land` where there's none.
pub fn spin(layers: &[&Layer], by: f64, w: usize, h: usize, land: [u8; 4]) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    if out.is_empty() {
        return out;
    }
    let bare = u32::from_le_bytes(land);
    let step = turned((1.0, 0.0), -by);
    let draw = |first: usize, out: &mut [u8]| {
        let rows = out.len() / (w * 4);
        for left in (0..w).step_by(ALONG) {
            let right = (left + ALONG).min(w);
            for n in 0..rows {
                let y = (first + n) as f64 + 0.5 - h as f64 / 2.0;
                let start = turned((left as f64 + 0.5 - w as f64 / 2.0, y), -by);
                let row = &mut out[(n * w + left) * 4..(n * w + right) * 4];
                let Some((sharp, rest)) = layers.split_first() else {
                    row.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&land));
                    continue;
                };
                let mut walk = Walk::new(sharp, start, step);
                for (x, p) in row.chunks_exact_mut(4).enumerate() {
                    let c = walk.read(x).or_else(|| rest.iter().find_map(|l| Walk::new(l, start, step).read(x)));
                    p.copy_from_slice(&c.unwrap_or(bare).to_le_bytes());
                }
            }
        }
    };
    // Whoever is free takes the next rows, this thread too: it would only
    // wait, and on a busy machine the others may be late.
    let parts = std::sync::Mutex::new(out.chunks_mut(ROWS * w * 4).enumerate());
    let work = || loop {
        let next = parts.lock().unwrap().next();
        match next {
            Some((i, part)) => draw(i * ROWS, part),
            None => break,
        }
    };
    let others = if cfg!(target_arch = "wasm32") { 0 } else { std::thread::available_parallelism().map_or(1, |n| n.get()).min(8) - 1 };
    if others == 0 {
        work();
    } else {
        std::thread::scope(|s| {
            for _ in 0..others {
                s.spawn(work);
            }
            work();
        });
    }
    drop(parts);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_mix() {
        assert_eq!((mix(0xFF00FF00, 0xFFFFFFFF, 0), mix(0xFF00FF00, 0xFFFFFFFF, 128)), (0xFF00FF00, 0xFF7FFF7F));
    }

    /// By hand: `cargo test --release -p guild-map spin -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement"]
    fn how_long_a_window_takes() {
        let one = vec![120u8; 510 * 510 * 4];
        let all: Vec<Vec<u8>> = (0..100).map(|_| one.clone()).collect();
        let layer = Layer { first: (0, 0), across: 10, squares: all.iter().map(|a| Some(&a[..])).collect(), mid: (5.0, 5.0), shown: 254.0, side: 508, edge: 1 };
        let bare = Layer { squares: vec![None; 100], ..layer };
        let whole = Layer { squares: all.iter().map(|a| Some(&a[..])).collect(), ..bare };
        for (by, layers) in [(0.0, vec![&whole]), (5.0, vec![&whole]), (90.0, vec![&whole]), (5.0, vec![&bare, &whole])] {
            let mut ms: Vec<f64> = (0..20)
                .map(|_| {
                    let t = std::time::Instant::now();
                    std::hint::black_box(spin(&layers, by, 1728, 1080, [0; 4]));
                    t.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            ms.sort_by(f64::total_cmp);
            println!("turned {by}, {} layers: {:.1} ms, best {:.1}", layers.len(), ms[10], ms[0]);
        }
    }

    /// Two squares side by side, not turned: each pixel where it was; and a
    /// quarter turn takes the right one to the bottom.
    #[test]
    fn squares_go_where_they_belong() {
        let square = |v: u8| [v, v, v, 255].repeat(10 * 10);
        let (a, b) = (square(10), square(200));
        let layer = |squares| Layer { first: (4, 7), across: 2, squares, mid: (5.0, 7.5), shown: 8.0, side: 8, edge: 1 };
        let flat = spin(&[&layer(vec![Some(&a[..]), Some(&b[..])])], 0.0, 12, 6, [1, 2, 3, 255]);
        let red = |m: &[u8], w: usize, x: usize, y: usize| m[(y * w + x) * 4];
        assert_eq!((red(&flat, 12, 0, 3), red(&flat, 12, 5, 0), red(&flat, 12, 6, 0), red(&flat, 12, 11, 5)), (10, 10, 200, 200));
        let turned = spin(&[&layer(vec![Some(&a[..]), Some(&b[..])])], 90.0, 6, 12, [1, 2, 3, 255]);
        assert_eq!((red(&turned, 6, 3, 1), red(&turned, 6, 3, 10)), (10, 200));
        // One that isn't here: the wider one under it, or land.
        let holed = spin(&[&layer(vec![Some(&a[..]), None])], 0.0, 12, 6, [1, 2, 3, 255]);
        assert_eq!(holed[(3 * 12 + 9) * 4..][..4], [1, 2, 3, 255]);
        let under = [layer(vec![Some(&a[..]), None]), layer(vec![Some(&b[..]), Some(&b[..])])];
        assert_eq!(red(&spin(&[&under[0], &under[1]], 0.0, 12, 6, [1, 2, 3, 255]), 12, 9, 3), 200);
    }
}
