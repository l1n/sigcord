//! What pictures cost in memory, for both apps (docs/design/picture-memory.md):
//! the size one is decoded at, how much is kept of those not on the screen,
//! and what goes first. The desktop decodes with it too; a phone's system
//! decodes there. Drawing is each app's own. Here rather than in the desktop
//! app because people's build optimises core and not the app.

use crate::emoji::ImageFormat;
use crate::sticker_art::Frame;
use image::{AnimationDecoder as _, ImageDecoder as _};
use std::collections::HashMap;
use std::hash::Hash;

/// Decoded pictures kept that aren't on the screen, in bytes: a dozen
/// screens of photos either way on a sharp display. Measured, and why:
/// docs/design/picture-memory.md, The budget.
pub const KEPT: usize = 64 << 20;
/// A phone's, in all: what's on its screen is a few MB.
pub const KEPT_ON_A_PHONE: usize = 48 << 20;
/// An animated picture's frames, together: smaller ones (an emoji, a
/// sticker) are kept whole, bigger ones are decoded as they play.
pub const MOVING: usize = 4 << 20;
/// The longest side of the copy that stands in for a picture that went,
/// until it's decoded again: 3 KB for a photo.
pub const TINY: u32 = 32;

/// The most of one that's ever decoded: a side a graphics card takes, and
/// as many pixels as the biggest phone photo.
const MOST_SIDE: f32 = 8192.;
const MOST_PIXELS: f32 = 50_000_000.;
/// Sizes between a picture and one of twice its sides, for one that grows
/// (zooming in, a window made bigger), so not every step decodes it again.
const STEPS: f32 = 8.;
/// Smaller pictures (an emoji) are decoded as they are: one copy does for
/// every size they're drawn at.
const SMALL: u32 = 128;

/// How a picture fills its box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// All of it within.
    Contain,
    /// All of the box covered.
    Cover,
}

/// The size to decode a picture of `natural` pixels at, for a box of
/// `room` pixels: as many as it's drawn with, and never more than it has.
/// `growing`: it's here already, smaller, so a bit more than it needs now.
pub fn decode_size(natural: (u32, u32), room: (f32, f32), fit: Fit, growing: bool) -> (u32, u32) {
    let (w, h) = (natural.0.max(1) as f32, natural.1.max(1) as f32);
    let (x, y) = (room.0.max(1.) / w, room.1.max(1.) / h);
    let mut scale = if fit == Fit::Contain { x.min(y) } else { x.max(y) };
    if growing {
        scale = ((scale.log2() * STEPS).ceil() / STEPS).exp2();
    }
    if natural.0.max(natural.1) <= SMALL {
        scale = 1.;
    }
    let most = (MOST_SIDE / w.max(h)).min((MOST_PIXELS / (w * h)).sqrt()).min(1.);
    let scale = scale.min(most);
    // A rounding error isn't a pixel more.
    let side = |n: f32| ((n * scale - 0.01).ceil() as u32).max(1);
    (side(w), side(h))
}

/// Whether a copy of `have` pixels does where `want` are drawn.
pub fn does(have: (u32, u32), want: (u32, u32)) -> bool {
    have.0 + 1 >= want.0 && have.1 + 1 >= want.1
}

/// A decoded picture.
pub struct Picture {
    /// Its own size, turned as it's shown.
    pub natural: (u32, u32),
    /// Its frames, or the first alone ([`Picture::plays_on`]).
    pub frames: Vec<Frame>,
    /// It moves, and its frames are more than was asked for: [`play`] it.
    pub plays_on: bool,
}

/// Every frame of an animated picture, one at a time. None: it's still.
fn frames(bytes: &[u8]) -> Result<Option<image::Frames<'_>>, String> {
    let at = || std::io::Cursor::new(bytes);
    let err = |e: image::ImageError| e.to_string();
    Ok(match crate::emoji::image_format(bytes) {
        Some(ImageFormat::Apng) => Some(image::codecs::png::PngDecoder::new(at()).and_then(|d| d.apng()).map_err(err)?.into_frames()),
        Some(ImageFormat::Webp | ImageFormat::AnimatedWebp) => {
            let d = image::codecs::webp::WebPDecoder::new(at()).map_err(err)?;
            d.has_animation().then(|| d.into_frames())
        }
        _ if bytes.starts_with(b"GIF8") => Some(image::codecs::gif::GifDecoder::new(at()).map_err(err)?.into_frames()),
        _ => None,
    })
}

/// Frames shorter than this show for 100 ms instead, as browsers treat
/// GIFs that ask for 0 or 10 ms.
const MIN_DELAY_MS: u32 = 20;

/// A frame at `size`, in the order asked for.
fn frame(f: image::Frame, size: (u32, u32), bgra: bool) -> Frame {
    let (n, d) = f.delay().numer_denom_ms();
    let ms = if d == 0 { 0 } else { n / d };
    let buf = f.into_buffer();
    // Area averaging: as smooth as a filter when shrinking, and several
    // times quicker than resize's Triangle.
    let buf = if buf.dimensions() == size { buf } else { image::DynamicImage::ImageRgba8(buf).thumbnail_exact(size.0, size.1).into_rgba8() };
    pixels(buf, if ms < MIN_DELAY_MS { 100 } else { ms }, bgra)
}

fn pixels(mut buf: image::RgbaImage, delay_ms: u32, bgra: bool) -> Frame {
    if bgra {
        for p in buf.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
    }
    let (width, height) = buf.dimensions();
    Frame { width, height, pixels: buf.into_raw(), delay_ms }
}

/// Decode `bytes` at the size `size` says for the picture's own. An
/// animated one's frames, up to `moving` bytes of them.
pub fn decode(bytes: &[u8], size: impl FnOnce((u32, u32)) -> (u32, u32), bgra: bool, moving: usize) -> Result<Picture, String> {
    if let Some(mut all) = frames(bytes)? {
        // Not translated: for our log.
        let first = all.next().ok_or("no frames")?.map_err(|e| e.to_string())?;
        let natural = first.buffer().dimensions();
        let size = size(natural);
        let one = size.0 as usize * size.1 as usize * 4;
        let mut out = vec![frame(first, size, bgra)];
        // One cut short plays as far as it goes.
        for f in all.map_while(Result::ok) {
            if one * (out.len() + 1) > moving {
                out.truncate(1);
                return Ok(Picture { natural, frames: out, plays_on: true });
            }
            out.push(frame(f, size, bgra));
        }
        return Ok(Picture { natural, frames: out, plays_on: false });
    }
    let mut d = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?.into_decoder().map_err(|e| e.to_string())?;
    // A phone's photo lies on its side, and says so.
    let turn = d.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let whole = image::DynamicImage::from_decoder(d).map_err(|e| e.to_string())?;
    let on_its_side = {
        use image::metadata::Orientation::*;
        matches!(turn, Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH)
    };
    let turned = |s: (u32, u32)| if on_its_side { (s.1, s.0) } else { s };
    let natural = turned((whole.width(), whole.height()));
    let (w, h) = turned(size(natural));
    let mut small = if (w, h) == (whole.width(), whole.height()) { whole } else { whole.thumbnail_exact(w, h) };
    small.apply_orientation(turn);
    Ok(Picture { natural, frames: vec![pixels(small.into_rgba8(), 100, bgra)], plays_on: false })
}

/// The frames of an animated picture at `size`, over and over, decoded one
/// by one as `each` takes them, until it says no. Its caller gives it a
/// thread.
pub fn play(bytes: &[u8], size: (u32, u32), bgra: bool, mut each: impl FnMut(Frame) -> bool) {
    while let Ok(Some(all)) = frames(bytes) {
        let mut some = false;
        for f in all.map_while(Result::ok) {
            some = true;
            if !each(frame(f, size, bgra)) {
                return;
            }
        }
        if !some {
            return;
        }
    }
}

/// A copy of a decoded frame at most [`TINY`] pixels long.
pub fn tiny(f: &Frame) -> Option<Frame> {
    let long = f.width.max(f.height);
    if long <= TINY {
        return None;
    }
    let buf = image::RgbaImage::from_raw(f.width, f.height, f.pixels.clone())?;
    let side = |n: u32| (n * TINY).div_ceil(long).max(1);
    Some(pixels(image::DynamicImage::ImageRgba8(buf).thumbnail_exact(side(f.width), side(f.height)).into_rgba8(), f.delay_ms, false))
}

/// Pixels (BGRA) as a file, for one that's kept long and shown now and
/// then: a video's first frame.
pub fn as_jpeg(w: u32, h: u32, bgra: Vec<u8>) -> Option<Vec<u8>> {
    let rgb = bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
    let mut out = vec![];
    image::RgbImage::from_raw(w, h, rgb)?.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)).ok()?;
    Some(out)
}

/// Things that can be made again, up to so many bytes of those not in use:
/// the least recently used go first. One that takes an eighth of the room
/// by itself (a photo opened at its full size) isn't kept at all.
pub struct Shelf<K, V> {
    most: usize,
    used: u64,
    all: HashMap<K, Kept<V>>,
}

struct Kept<V> {
    it: V,
    bytes: usize,
    used: u64,
}

impl<K: Eq + Hash + Clone, V> Shelf<K, V> {
    pub fn new(most: usize) -> Self {
        Shelf { most, used: 0, all: HashMap::new() }
    }

    pub fn put(&mut self, k: K, it: V, bytes: usize) -> Option<V> {
        self.used += 1;
        self.all.insert(k, Kept { it, bytes, used: self.used }).map(|old| old.it)
    }

    /// It, used now.
    pub fn get(&mut self, k: &K) -> Option<&V> {
        self.used += 1;
        let used = self.used;
        self.all.get_mut(k).map(|x| {
            x.used = used;
            &x.it
        })
    }

    /// It, without that counting as a use.
    pub fn peek(&self, k: &K) -> Option<&V> {
        self.all.get(k).map(|x| &x.it)
    }

    pub fn take(&mut self, k: &K) -> Option<V> {
        self.all.remove(k).map(|x| x.it)
    }

    /// Everything on it, in bytes.
    pub fn bytes(&self) -> usize {
        self.all.values().map(|x| x.bytes).sum()
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// Let go of what's too much. `in_use`: on the screen, so it stays
    /// however much it is, and isn't counted.
    pub fn trim(&mut self, in_use: impl Fn(&K) -> bool) -> Vec<(K, V)> {
        self.trim_to(self.most, in_use)
    }

    /// Everything not in use.
    pub fn empty(&mut self, in_use: impl Fn(&K) -> bool) -> Vec<(K, V)> {
        self.trim_to(0, in_use)
    }

    fn trim_to(&mut self, most: usize, in_use: impl Fn(&K) -> bool) -> Vec<(K, V)> {
        let mut idle: Vec<(u64, usize, &K)> = self.all.iter().filter(|(k, _)| !in_use(k)).map(|(k, x)| (x.used, x.bytes, k)).collect();
        let mut left: usize = idle.iter().map(|x| x.1).sum();
        if left <= most && idle.iter().all(|x| x.1 < self.most / 8) {
            return vec![];
        }
        idle.sort_unstable_by_key(|x| x.0);
        let mut go = vec![];
        for (_, bytes, k) in idle {
            if left > most || bytes >= self.most / 8 {
                left -= bytes;
                go.push(k.clone());
            }
        }
        go.into_iter().filter_map(|k| self.all.remove(&k).map(|x| (k, x.it))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const PHOTO: (u32, u32) = (4000, 3000);

    #[test]
    fn a_photo_is_decoded_at_the_size_its_drawn() {
        // A chat's box on a sharp screen: 400 by 300 points.
        assert_eq!(decode_size(PHOTO, (800., 600.), Fit::Contain, false), (800, 600));
        // A round face from a tall picture covers its circle.
        assert_eq!(decode_size((1000, 2000), (80., 80.), Fit::Cover, false), (80, 160));
        // Never more than there is, and an emoji as it is.
        assert_eq!(decode_size((300, 200), (3000., 3000.), Fit::Contain, false), (300, 200));
        assert_eq!(decode_size((72, 72), (40., 40.), Fit::Contain, false), (72, 72));
        // Whole when it's zoomed into, but not a poster's 200 megapixels.
        assert_eq!(decode_size(PHOTO, (9000., 9000.), Fit::Contain, true), PHOTO);
        let (w, h) = decode_size((16000, 12000), (99999., 99999.), Fit::Contain, false);
        assert!(w <= 8192 && w as u64 * h as u64 <= 50_100_000, "{w} {h}");
    }

    #[test]
    fn zooming_in_decodes_a_few_times_not_at_every_step() {
        let mut have = decode_size(PHOTO, (800., 600.), Fit::Contain, false);
        let mut decoded = 0;
        for i in 0..=300 {
            let room = 800. + i as f32 * (3200. / 300.);
            let want = decode_size(PHOTO, (room, room * 0.75), Fit::Contain, false);
            if !does(have, want) {
                have = decode_size(PHOTO, (room, room * 0.75), Fit::Contain, true);
                assert!(does(have, want), "{have:?} {want:?}");
                decoded += 1;
            }
        }
        assert_eq!(have, PHOTO);
        assert!(decoded <= 19, "{decoded}");
    }

    fn jpeg(w: u32, h: u32, orientation: Option<u8>) -> Vec<u8> {
        // Red on the left, blue on the right.
        let img = image::RgbImage::from_fn(w, h, |x, _| if x < w / 2 { image::Rgb([250, 10, 10]) } else { image::Rgb([10, 10, 250]) });
        let mut out = std::io::Cursor::new(vec![]);
        img.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
        let out = out.into_inner();
        let Some(o) = orientation else { return out };
        let tiff = [&b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01"[..], &[0, o, 0, 0, 0, 0, 0, 0]].concat();
        [&out[..2], &[0xFF, 0xE1], &((tiff.len() + 8) as u16).to_be_bytes(), b"Exif\0\0", &tiff, &out[2..]].concat()
    }

    #[test]
    fn decoded_small_the_right_way_up_and_in_the_order_asked() {
        let p = decode(&jpeg(400, 200, None), |n| decode_size(n, (100., 100.), Fit::Contain, false), true, MOVING).unwrap();
        let f = &p.frames[0];
        assert_eq!((p.natural, f.width, f.height, p.plays_on), ((400, 200), 100, 50, false));
        assert!(f.pixels[2] > 200 && f.pixels[0] < 60, "red at the left, blue first: {:?}", &f.pixels[..4]);
        // On its side (6: turn it right to show it): red is then on top.
        let p = decode(&jpeg(400, 200, Some(6)), |n| decode_size(n, (100., 100.), Fit::Contain, false), false, MOVING).unwrap();
        let f = &p.frames[0];
        assert_eq!((p.natural, f.width, f.height), ((200, 400), 50, 100));
        let at = |x: usize, y: usize| &f.pixels[(y * 50 + x) * 4..][..3];
        assert!(at(25, 5)[0] > 200 && at(25, 95)[2] > 200, "{:?} {:?}", at(25, 5), at(25, 95));
        assert!(decode(b"not a picture", |n| n, true, MOVING).is_err());
    }

    #[test]
    fn a_small_animation_is_kept_whole_and_a_big_one_played() {
        let apng = crate::png::bouncing_emoji(256, 0xFF6B6B, crate::png::Face::Smile, 5);
        let size = |_| (64, 64);
        let p = decode(&apng, size, true, MOVING).unwrap();
        assert_eq!((p.frames.len(), p.plays_on, p.natural), (5, false, (256, 256)));
        // Room for three frames: the first, to show until it plays.
        let q = decode(&apng, size, true, 3 * 64 * 64 * 4).unwrap();
        assert_eq!((q.frames.len(), q.plays_on), (1, true));
        assert_eq!(q.frames[0].pixels, p.frames[0].pixels);
        let mut seen = vec![];
        play(&apng, (64, 64), true, |f| {
            seen.push(f.pixels);
            seen.len() < 12
        });
        assert_eq!(seen.len(), 12);
        for (i, f) in seen.iter().enumerate() {
            assert!(*f == p.frames[i % 5].pixels, "frame {i}");
        }
        // One that doesn't move ends by itself.
        play(&crate::png::draw_emoji(32, 0, crate::png::Face::Star), (32, 32), true, |_| panic!("it's still"));
    }

    #[test]
    fn whats_left_of_a_photo_is_tiny() {
        let f = Frame { width: 800, height: 600, pixels: [10, 20, 30, 255].repeat(800 * 600), delay_ms: 100 };
        let t = tiny(&f).unwrap();
        assert_eq!((t.width, t.height, &t.pixels[..4]), (32, 24, &[10, 20, 30, 255][..]));
        assert!(tiny(&t).is_none());
    }

    #[test]
    fn a_full_size_photo_goes_as_soon_as_its_closed() {
        let mut s = Shelf::new(KEPT);
        s.put("chat", (), 800 * 600 * 4);
        s.put("viewer", (), 4000 * 3000 * 4);
        assert!(s.trim(|k| *k == "viewer").is_empty());
        assert_eq!(s.trim(|_| false), vec![("viewer", ())]);
        assert_eq!(s.bytes(), 800 * 600 * 4);
        assert_eq!(s.empty(|_| false).len(), 1);
        assert!(s.is_empty());
    }

    proptest! {
        /// Whatever is shown stays; what isn't is never over the budget, and
        /// went only for something used after it.
        #[test]
        fn the_oldest_not_on_the_screen_go_first(steps in proptest::collection::vec((0u8..40, 1usize..12, any::<bool>()), 1..200), shown in proptest::collection::btree_set(0u8..40, 0..8)) {
            let mut s: Shelf<u8, u8> = Shelf::new(100);
            let mut last: HashMap<u8, usize> = HashMap::new();
            for (at, (k, bytes, put)) in steps.into_iter().enumerate() {
                if put {
                    s.put(k, k, bytes);
                    last.insert(k, at);
                } else if s.get(&k).is_some() {
                    last.insert(k, at);
                }
                let gone = s.trim(|k| shown.contains(k));
                for (g, v) in &gone {
                    prop_assert_eq!(g, v);
                    prop_assert!(!shown.contains(g));
                    let when = last[g];
                    let older = s.all.keys().filter(|k| !shown.contains(k) && last[k] < when).count();
                    prop_assert_eq!(older, 0);
                }
                let idle: usize = s.all.iter().filter(|(k, _)| !shown.contains(k)).map(|(_, x)| x.bytes).sum();
                prop_assert!(idle <= 100);
            }
        }
    }
}
