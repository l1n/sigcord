//! Decoding a sticker for the screen (see DESIGN.md, Stickers): every
//! frame of a PNG, APNG, WebP or GIF (still or animated), scaled down to the
//! size it's drawn at. Signal's stickers are 512 px; a picker cell needs a
//! quarter of that, so decoding at full size held 16 times the memory. The
//! decoding itself is every picture's (pictures.rs).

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

/// Decode `bytes` to fit `px` square (never enlarged).
pub fn decode(bytes: &[u8], px: u32, bgra: bool) -> Result<Vec<Frame>, String> {
    let fit = |(w, h): (u32, u32)| {
        let scale = (px as f32 / w.max(h) as f32).min(1.0);
        let side = |n: u32| ((n as f32 * scale).round() as u32).max(1);
        (side(w), side(h))
    };
    Ok(crate::pictures::decode(bytes, fit, bgra, usize::MAX)?.frames)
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
