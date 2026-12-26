//! Attachments: recognising images, sizing thumbnails, and saving or
//! opening what was received.

use gpui_kit::ImageFormat;
use std::path::{Path, PathBuf};

/// The format of an image GPUI can draw, judged by its bytes rather than
/// the sender's claimed content type.
pub fn image_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some(ImageFormat::Webp)
    } else if bytes.starts_with(b"GIF8") {
        Some(ImageFormat::Gif)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(ImageFormat::Jpeg)
    } else {
        None
    }
}

/// [`image_format`] of a file, from its first bytes: New Post asks as it
/// draws, and a camera's photo is too much to read each time.
pub fn image_head(path: &Path) -> Option<ImageFormat> {
    use std::io::Read as _;
    let mut head = vec![];
    std::fs::File::open(path).ok()?.take(16).read_to_end(&mut head).ok()?;
    image_format(&head)
}

/// A custom emoji or sticker for `img()`. GPUI plays GIF and animated
/// WebP itself but would show an APNG's first frame, so an APNG's frames
/// are decoded here (and its first frame is what reduced motion shows).
pub fn emoji_source(bytes: Vec<u8>) -> gpui_kit::ImageSource {
    use gpui_kit::{Image, ImageSource, RenderImage};
    use std::sync::Arc;
    if guild_core::emoji::image_format(&bytes) == Some(guild_core::emoji::ImageFormat::Apng) {
        match apng_frames(&bytes) {
            Ok(frames) if !frames.is_empty() => return ImageSource::Render(Arc::new(RenderImage::new(frames))),
            Ok(_) => {}
            Err(e) => tracing::warn!("APNG emoji didn't decode, showing its first frame: {e}"),
        }
    }
    let format = image_format(&bytes).unwrap_or(ImageFormat::Png);
    ImageSource::Image(Arc::new(Image::from_bytes(format, bytes)))
}

/// An APNG's frames, composed, in GPUI's BGRA order.
fn apng_frames(bytes: &[u8]) -> image::ImageResult<Vec<image::Frame>> {
    use image::AnimationDecoder as _;
    let dec = image::codecs::png::PngDecoder::new(std::io::Cursor::new(bytes))?.apng()?;
    let mut frames = dec.into_frames().collect_frames()?;
    for f in &mut frames {
        for px in f.buffer_mut().chunks_exact_mut(4) {
            px.swap(0, 2);
        }
    }
    Ok(frames)
}

/// The image types an emoji may be: PNG, APNG or WebP (by extension, as
/// the file picker can't filter).
pub fn emoji_file_ok(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "apng" | "webp"))
}

pub fn extension(f: ImageFormat) -> &'static str {
    match f {
        ImageFormat::Png => "png",
        ImageFormat::Jpeg => "jpg",
        ImageFormat::Webp => "webp",
        ImageFormat::Gif => "gif",
        _ => "img",
    }
}

/// Pixel size from the image header (PNG, GIF, JPEG, WebP), as it's shown:
/// a JPEG its EXIF lays on its side has the two the other way round, as GPUI
/// turns it when it decodes it.
pub fn image_dims(b: &[u8]) -> Option<(u32, u32)> {
    let be32 = |i: usize| b.get(i..i + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]));
    let le16 = |i: usize| b.get(i..i + 2).map(|s| u16::from_le_bytes([s[0], s[1]]) as u32);
    let be16 = |i: usize| b.get(i..i + 2).map(|s| u16::from_be_bytes([s[0], s[1]]) as u32);
    let le24 = |i: usize| b.get(i..i + 3).map(|s| s[0] as u32 | (s[1] as u32) << 8 | (s[2] as u32) << 16);
    let dims = match image_format(b)? {
        ImageFormat::Png => (be32(16)?, be32(20)?),
        ImageFormat::Gif => (le16(6)?, le16(8)?),
        ImageFormat::Webp => match b.get(12..16)? {
            b"VP8 " => (le16(26)? & 0x3FFF, le16(28)? & 0x3FFF),
            b"VP8L" => {
                let bits = u32::from_le_bytes(b.get(21..25)?.try_into().ok()?);
                ((bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1)
            }
            b"VP8X" => (le24(24)? + 1, le24(27)? + 1),
            _ => return None,
        },
        ImageFormat::Jpeg => {
            // Walk the segments to the first start-of-frame marker.
            let mut i = 2;
            let mut on_side = false;
            loop {
                if *b.get(i)? != 0xFF {
                    return None;
                }
                let marker = *b.get(i + 1)?;
                if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
                    let (w, h) = (be16(i + 7)?, be16(i + 5)?);
                    break if on_side { (h, w) } else { (w, h) };
                }
                if marker == 0xE1 {
                    if let Some(o) = b.get(i + 4..i + 2 + be16(i + 2)? as usize).and_then(exif_orientation) {
                        on_side = (5..=8).contains(&o);
                    }
                }
                i += 2 + be16(i + 2)? as usize;
            }
        }
        _ => return None,
    };
    (dims.0 > 0 && dims.1 > 0).then_some(dims)
}

/// The Orientation tag in a JPEG's EXIF segment (1 to 8; 5 and up lie on
/// their side), if it has one.
fn exif_orientation(seg: &[u8]) -> Option<u16> {
    let t = seg.strip_prefix(b"Exif\0\0")?;
    let le = match t.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |i: usize| t.get(i..i.checked_add(2)?).map(|s| if le { u16::from_le_bytes([s[0], s[1]]) } else { u16::from_be_bytes([s[0], s[1]]) });
    let ifd = t.get(4..8).map(|s| [s[0], s[1], s[2], s[3]]).map(|s| if le { u32::from_le_bytes(s) } else { u32::from_be_bytes(s) })? as usize;
    (0..u16_at(ifd)? as usize).map(|n| ifd + 2 + n * 12).find(|&e| u16_at(e) == Some(0x0112)).and_then(|e| u16_at(e + 8))
}

/// Fit `(w, h)` inside `max`, never enlarging.
pub fn fit(dims: (u32, u32), max: (f32, f32)) -> (f32, f32) {
    let (w, h) = (dims.0 as f32, dims.1 as f32);
    let scale = (max.0 / w).min(max.1 / h).min(1.0);
    ((w * scale).max(16.), (h * scale).max(16.))
}

/// A file name that is safe to suggest in a save dialog: no directories,
/// no leading dots.
pub fn safe_name(name: Option<&str>, content_type: &str) -> String {
    let base = name
        .and_then(|n| Path::new(n).file_name())
        .map(|n| n.to_string_lossy().trim_start_matches('.').to_string())
        .filter(|n| !n.is_empty());
    // Photos and videos come without one.
    base.unwrap_or_else(|| guild_core::file_types::plain_name(content_type))
}

pub fn downloads_dir() -> PathBuf {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Downloads")).unwrap_or_else(std::env::temp_dir)
}

/// Write a received image somewhere the system viewer can open it. The
/// extension comes from the bytes, never from the sender's file name, so a
/// file called `x.command` can't be made to run.
pub fn viewer_copy(id: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let f = image_format(bytes).ok_or_else(|| std::io::Error::other("not an image"))?;
    let dir = std::env::temp_dir().join("signal-guilds-attachments");
    std::fs::create_dir_all(&dir)?;
    let stem: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(64).collect();
    let path = dir.join(format!("{}.{}", if stem.is_empty() { "image" } else { &stem }, extension(f)));
    std::fs::write(&path, bytes)?;
    Ok(path)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_dims_and_fit() {
        let png = guild_core::png::encode_rgba(300, 120, &vec![0u8; 300 * 120 * 4]);
        assert_eq!(image_dims(&png), Some((300, 120)));
        assert_eq!(fit((800, 400), (400., 300.)), (400., 200.));
        assert_eq!(fit((100, 50), (400., 300.)), (100., 50.));
    }

    /// A phone's portrait photo: its pixels on their side, its EXIF saying so.
    #[test]
    fn a_turned_photo_has_its_shown_size() {
        let mut plain = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(40, 20).write_to(&mut plain, image::ImageFormat::Jpeg).unwrap();
        let plain = plain.into_inner();
        assert_eq!(image_dims(&plain), Some((40, 20)));
        let turned = |o: u8, le: bool| {
            let tiff: Vec<u8> = if le {
                [&b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0"[..], &[o, 0, 0, 0, 0, 0, 0, 0]].concat()
            } else {
                [&b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01"[..], &[0, o, 0, 0, 0, 0, 0, 0]].concat()
            };
            let len = (tiff.len() + 8) as u16;
            [&plain[..2], &[0xFF, 0xE1], &len.to_be_bytes(), b"Exif\0\0", &tiff, &plain[2..]].concat()
        };
        for le in [true, false] {
            for o in 1..=8 {
                let want = if o >= 5 { (20, 40) } else { (40, 20) };
                let photo = turned(o, le);
                assert_eq!(image_dims(&photo), Some(want), "orientation {o}");
            }
        }
        // Cut short or nonsense: no turn, and no panic.
        assert_eq!(exif_orientation(b"Exif\0\0MM\0*\xff\xff\xff\xff"), None);
        assert_eq!(exif_orientation(b"Exif\0\0II"), None);
    }

    #[test]
    fn names() {
        assert_eq!(safe_name(Some("../../.evil.sh"), "x"), "evil.sh");
        assert_eq!(safe_name(None, "image/png"), "photo.png");
        assert_eq!(safe_name(None, "video/quicktime"), "video.mov");
        assert_eq!(safe_name(None, "application/pdf"), "attachment.pdf");
    }
}
