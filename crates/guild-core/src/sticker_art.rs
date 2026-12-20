//! Decoding a sticker for the screen (see DESIGN.md, Stickers): every
//! frame of a PNG, APNG, WebP or GIF (still or animated), scaled down to the
//! size it's drawn at. Signal's stickers are 512 px; a picker cell needs a
//! quarter of that, so decoding at full size held 16 times the memory.
//! Here rather than in the desktop app so it's built optimised there even
//! in a debug build (the image crate's generic code is compiled where it's
//! used), and tested once.

use image::AnimationDecoder as _;

/// One frame, ready to draw.
#[derive(Clone, Debug)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// Pixels, 4 bytes each: BGRA if asked for (GPUI's order), else RGBA.
    pub pixels: Vec<u8>,
    /// How long it shows.
    pub delay_ms: u32,
}

/// Frames shorter than this show for 100 ms instead, as browsers treat
/// GIFs that ask for 0 or 10 ms.
const MIN_DELAY_MS: u32 = 20;

/// Decode `bytes` to fit `px` square (never enlarged).
pub fn decode(bytes: &[u8], px: u32, bgra: bool) -> Result<Vec<Frame>, String> {
    let cursor = || std::io::Cursor::new(bytes);
    let frames: Vec<image::Frame> = match crate::emoji::image_format(bytes) {
        Some(crate::emoji::ImageFormat::Apng) => image::codecs::png::PngDecoder::new(cursor())
            .and_then(|d| d.apng())
            .and_then(|d| d.into_frames().collect_frames())
            .map_err(|e| e.to_string())?,
        Some(crate::emoji::ImageFormat::Webp) => {
            let d = image::codecs::webp::WebPDecoder::new(cursor()).map_err(|e| e.to_string())?;
            if d.has_animation() {
                d.into_frames().collect_frames().map_err(|e| e.to_string())?
            } else {
                vec![image::Frame::new(image::DynamicImage::from_decoder(d).map_err(|e| e.to_string())?.to_rgba8())]
            }
        }
        // A GIF sent as a picture (the chat's GIFs, playback.rs on the desktop).
        _ if bytes.starts_with(b"GIF8") => image::codecs::gif::GifDecoder::new(cursor())
            .and_then(|d| d.into_frames().collect_frames())
            .map_err(|e| e.to_string())?,
        _ => vec![image::Frame::new(image::load_from_memory(bytes).map_err(|e| e.to_string())?.to_rgba8())],
    };
    if frames.is_empty() {
        return Err("no frames".into());
    }
    Ok(frames
        .into_iter()
        .map(|f| {
            let (n, d) = f.delay().numer_denom_ms();
            let ms = if d == 0 { 0 } else { n / d };
            let buf = f.into_buffer();
            let (w, h) = buf.dimensions();
            let scale = (px as f32 / w.max(h) as f32).min(1.0);
            let mut buf = if scale < 1.0 {
                let (nw, nh) = (((w as f32 * scale).round() as u32).max(1), ((h as f32 * scale).round() as u32).max(1));
                // Area averaging: as smooth as a filter when shrinking, and
                // several times quicker than resize's Triangle.
                image::imageops::thumbnail(&buf, nw, nh)
            } else {
                buf
            };
            if bgra {
                for p in buf.chunks_exact_mut(4) {
                    p.swap(0, 2);
                }
            }
            let (width, height) = buf.dimensions();
            Frame { width, height, pixels: buf.into_raw(), delay_ms: if ms < MIN_DELAY_MS { 100 } else { ms } }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::png::{bouncing_emoji, draw_emoji, Face};

    #[test]
    fn animated_stickers_decode_every_frame_at_the_size_asked() {
        let apng = bouncing_emoji(256, 0xFF6B6B, Face::Smile, 5);
        let f = decode(&apng, 64, true).unwrap();
        assert_eq!(f.len(), 5);
        assert!(f.iter().all(|f| (f.width, f.height, f.pixels.len(), f.delay_ms) == (64, 64, 64 * 64 * 4, 80)));
        // Frames differ: it moves.
        assert_ne!(f[0].pixels, f[1].pixels);
    }

    #[test]
    fn gifs_decode_every_frame() {
        use image::codecs::gif::{GifEncoder, Repeat};
        let mut out = vec![];
        {
            let mut enc = GifEncoder::new(&mut out);
            enc.set_repeat(Repeat::Infinite).unwrap();
            for (i, c) in [[255u8, 0, 0, 255], [0, 0, 255, 255]].iter().enumerate() {
                let buf = image::RgbaImage::from_pixel(40, 20, image::Rgba(*c));
                enc.encode_frame(image::Frame::from_parts(buf, 0, 0, image::Delay::from_numer_denom_ms(50 + i as u32 * 10, 1))).unwrap();
            }
        }
        let f = decode(&out, 20, true).unwrap();
        assert_eq!(f.len(), 2);
        assert_eq!((f[0].width, f[0].height, f[0].delay_ms, f[1].delay_ms), (20, 10, 50, 60));
        // BGRA: red's red byte third.
        assert!(f[0].pixels[2] > 200 && f[0].pixels[0] < 50, "{:?}", &f[0].pixels[..4]);
    }

    #[test]
    fn still_ones_are_one_frame_never_enlarged_and_bgra_on_request() {
        let png = draw_emoji(32, 0x3D5AFE, Face::Star);
        let rgba = decode(&png, 128, false).unwrap();
        let bgra = decode(&png, 128, true).unwrap();
        assert_eq!((rgba.len(), rgba[0].width, rgba[0].delay_ms), (1, 32, 100));
        // The disc's blue sits in byte 2 as RGBA and in byte 0 as BGRA.
        let mid = ((16 * 32 + 16) * 4) as usize;
        assert_eq!(rgba[0].pixels[mid + 2], bgra[0].pixels[mid]);
        assert!(decode(b"not an image", 64, true).is_err());
    }
}
