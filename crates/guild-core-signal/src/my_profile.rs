//! Editing our own Signal profile: name, About, its emoji and photo.
//!
//! Signal's rules: a first (given) name is required. Each name part is at
//! most 26 characters, as Signal's apps limit them, and 128 bytes, as
//! libsignal's profile does; About is at most 140 characters and 512
//! bytes; its emoji is one emoji. A photo is cropped square, scaled down to
//! at most 640 px and re-encoded as JPEG, as Signal's apps send one.
//! Re-encoding keeps only the pixels, so EXIF (GPS, camera, dates), XMP,
//! IPTC, comments and colour profiles are all gone. The EXIF rotation is
//! applied first, so a phone photo stays the right way up.

use crate::backend::{AvatarUpdate, ProfileUpdate};
use crate::{lang, tr, tr_n};
use image::{DynamicImage, ImageDecoder as _, ImageFormat};
use serde::{Deserialize, Serialize};
use std::io::Cursor;
use unicode_segmentation::UnicodeSegmentation;

pub const NAME_MAX_CHARS: usize = 26;
pub const NAME_MAX_BYTES: usize = 128;
pub const ABOUT_MAX_CHARS: usize = 140;
pub const ABOUT_MAX_BYTES: usize = 512;
pub const EMOJI_MAX_BYTES: usize = 32;
/// The photo's side, as Signal's apps send it.
pub const PHOTO_SIZE: u32 = 640;
/// The biggest picked file we read.
pub const PHOTO_MAX_INPUT: usize = 40 << 20;
/// The crop's preview: the picture the right way up, at most this big.
pub const PREVIEW_SIZE: u32 = 1024;
const JPEG_QUALITY: u8 = 85;
/// Decoding limits, so a huge or hostile file can't take the phone's memory.
const MAX_SIDE: u32 = 16_384;
const MAX_DECODE_BYTES: u64 = 320 << 20;
/// The smallest crop, as a share of the shorter side.
const MIN_CROP: f64 = 0.05;

/// What the person typed and picked in "My Profile".
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProfileEdit {
    pub given_name: String,
    #[serde(default)]
    pub family_name: String,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub about_emoji: String,
    #[serde(default)]
    pub photo: PhotoEdit,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum PhotoEdit {
    #[default]
    Keep,
    Remove,
    /// A picked picture (JPEG, PNG, WebP or GIF) and the square to keep
    /// (none: the largest one, centred).
    Set {
        #[serde(skip)]
        image: Vec<u8>,
        #[serde(default)]
        crop: Option<SquareCrop>,
    },
}

/// A square inside the picture, after its EXIF rotation: `x` and `y` are its
/// left and top edges as shares of the picture's width and height, `size`
/// its side as a share of the shorter side (1 is the largest square).
/// Anything out of range is pulled back inside.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SquareCrop {
    pub x: f64,
    pub y: f64,
    pub size: f64,
}

impl SquareCrop {
    /// The largest square, centred, in a `w` × `h` picture.
    pub fn centred(w: u32, h: u32) -> SquareCrop {
        let short = w.min(h).max(1) as f64;
        SquareCrop { x: (1.0 - short / w.max(1) as f64) / 2.0, y: (1.0 - short / h.max(1) as f64) / 2.0, size: 1.0 }
    }

    /// (left, top, side) in pixels, inside a `w` × `h` picture.
    pub fn pixels(&self, w: u32, h: u32) -> (u32, u32, u32) {
        let fallback = SquareCrop::centred(w, h);
        let ok = |v: f64, d: f64| if v.is_finite() { v } else { d };
        let short = w.min(h).max(1);
        let size = ok(self.size, 1.0).clamp(MIN_CROP, 1.0);
        let side = ((size * short as f64).round() as u32).clamp(1, short);
        let left = (ok(self.x, fallback.x).clamp(0.0, 1.0) * w as f64).round() as u32;
        let top = (ok(self.y, fallback.y).clamp(0.0, 1.0) * h as f64).round() as u32;
        (left.min(w.saturating_sub(side)), top.min(h.saturating_sub(side)), side)
    }
}

/// Our profile as the "My Profile" form starts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MyProfileView {
    pub given_name: String,
    pub family_name: String,
    pub about: String,
    pub about_emoji: String,
    pub has_avatar: bool,
}

/// A box of the form with text in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    FirstName,
    LastName,
    About,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileError {
    NameMissing,
    TooLong { field: Field, max: usize },
    Control { field: Field },
    NotEmoji,
    /// A backend was handed text that [`check`] would have trimmed.
    Untrimmed,
    PhotoFormat,
    PhotoTooBig,
    PhotoUnreadable(String),
    /// A backend was handed a photo that didn't come from [`prepare_photo`].
    PhotoNotPrepared,
}

/// For the person whose profile it is, in their language.
impl std::fmt::Display for ProfileError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            ProfileError::NameMissing => tr!("Enter a first name: Signal needs one."),
            ProfileError::TooLong { field, max } => {
                return f.write_str(&match field {
                    Field::FirstName => tr_n!(max = *max, "First name is too long: Signal allows {max} characters."),
                    Field::LastName => tr_n!(max = *max, "Last name is too long: Signal allows {max} characters."),
                    Field::About => tr_n!(max = *max, "About is too long: Signal allows {max} characters.", in "the line about yourself in your profile"),
                })
            }
            ProfileError::Control { field: Field::FirstName } => tr!("First name can't have line breaks or control characters."),
            ProfileError::Control { field: Field::LastName } => tr!("Last name can't have line breaks or control characters."),
            ProfileError::Control { field: Field::About } => tr!("About can't have line breaks or control characters.", in "the line about yourself in your profile"),
            ProfileError::NotEmoji => tr!("About's emoji must be a single emoji.", in "the line about yourself in your profile"),
            ProfileError::PhotoFormat => tr!("That picture isn't a JPEG, PNG, WebP or GIF."),
            ProfileError::PhotoTooBig => tr!("That picture is too big: pick one under 40 MB."),
            ProfileError::PhotoUnreadable(why) => return f.write_str(&lang::because(tr!("Couldn't read that picture"), why)),
            // Not translated: an app handed on what it hadn't checked.
            ProfileError::Untrimmed => "Names and About can't start or end with spaces.",
            // Not translated: the same.
            ProfileError::PhotoNotPrepared => "The photo isn't ready to upload (a square JPEG of at most 640 px, without metadata).",
        })
    }
}

impl std::error::Error for ProfileError {}

/// Characters as Signal counts them for its limits (as people see them: a
/// flag or a family emoji is one), after trimming.
pub fn length(s: &str) -> usize {
    s.trim().graphemes(true).count()
}

fn text(field: Field, s: &str, max_chars: usize, max_bytes: usize) -> Result<String, ProfileError> {
    let s = s.trim();
    if s.chars().any(char::is_control) {
        return Err(ProfileError::Control { field });
    }
    if s.graphemes(true).count() > max_chars || s.len() > max_bytes {
        return Err(ProfileError::TooLong { field, max: max_chars });
    }
    Ok(s.to_string())
}

fn some(s: String) -> Option<String> {
    Some(s).filter(|s| !s.is_empty())
}

/// The text fields, checked and trimmed: (given, family, about, emoji).
fn check_text(given: &str, family: &str, about: &str, emoji: &str) -> Result<(String, Option<String>, Option<String>, Option<String>), ProfileError> {
    let given = text(Field::FirstName, given, NAME_MAX_CHARS, NAME_MAX_BYTES)?;
    if given.is_empty() {
        return Err(ProfileError::NameMissing);
    }
    let family = text(Field::LastName, family, NAME_MAX_CHARS, NAME_MAX_BYTES)?;
    let about = text(Field::About, about, ABOUT_MAX_CHARS, ABOUT_MAX_BYTES)?;
    let emoji = emoji.trim();
    if !emoji.is_empty() && (emoji.len() > EMOJI_MAX_BYTES || emoji.graphemes(true).count() != 1 || !crate::emoji::is_signal_reaction_emoji(emoji)) {
        return Err(ProfileError::NotEmoji);
    }
    Ok((given, some(family), some(about), some(emoji.to_string())))
}

/// Check what the person entered and get the photo ready (decoding and
/// re-encoding it: run it off the async threads).
pub fn check(edit: &ProfileEdit) -> Result<ProfileUpdate, ProfileError> {
    let (given_name, family_name, about, about_emoji) = check_text(&edit.given_name, &edit.family_name, &edit.about, &edit.about_emoji)?;
    let avatar = match &edit.photo {
        PhotoEdit::Keep => AvatarUpdate::Keep,
        PhotoEdit::Remove => AvatarUpdate::Remove,
        PhotoEdit::Set { image, crop } => AvatarUpdate::Set(prepare_photo(image, *crop)?),
    };
    Ok(ProfileUpdate { given_name, family_name, about, about_emoji, avatar })
}

/// What a backend checks before writing: the same text rules, and a photo
/// that [`prepare_photo`] made.
pub fn check_update(u: &ProfileUpdate) -> Result<(), ProfileError> {
    let (given, family, about, emoji) = check_text(
        &u.given_name,
        u.family_name.as_deref().unwrap_or(""),
        u.about.as_deref().unwrap_or(""),
        u.about_emoji.as_deref().unwrap_or(""),
    )?;
    // Already trimmed, as `check` leaves them.
    if (given.as_str(), family.as_deref(), about.as_deref(), emoji.as_deref())
        != (u.given_name.as_str(), u.family_name.as_deref(), u.about.as_deref(), u.about_emoji.as_deref())
    {
        return Err(ProfileError::Untrimmed);
    }
    if let AvatarUpdate::Set(jpeg) = &u.avatar {
        match jpeg_info(jpeg) {
            Some(j) if j.clean && j.width == j.height && (1..=PHOTO_SIZE).contains(&j.width) => {}
            _ => return Err(ProfileError::PhotoNotPrepared),
        }
    }
    Ok(())
}

fn format_of(bytes: &[u8]) -> Result<ImageFormat, ProfileError> {
    match image::guess_format(bytes) {
        Ok(f @ (ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP | ImageFormat::Gif)) => Ok(f),
        _ => Err(ProfileError::PhotoFormat),
    }
}

/// The picture, the right way up (its first frame, if it moves).
pub fn decode(bytes: &[u8]) -> Result<DynamicImage, ProfileError> {
    decode_with(bytes).map(|(img, _)| img)
}

/// [`decode`], and the colour profile its numbers are in, if it names one.
pub(crate) fn decode_with(bytes: &[u8]) -> Result<(DynamicImage, Option<Vec<u8>>), ProfileError> {
    if bytes.len() > PHOTO_MAX_INPUT {
        return Err(ProfileError::PhotoTooBig);
    }
    let unreadable = |e: image::ImageError| match e {
        image::ImageError::Limits(_) => ProfileError::PhotoTooBig,
        e => ProfileError::PhotoUnreadable(e.to_string()),
    };
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format_of(bytes)?);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(unreadable)?;
    // A broken EXIF block only costs the rotation.
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let icc = decoder.icc_profile().ok().flatten();
    let mut img = DynamicImage::from_decoder(decoder).map_err(unreadable)?;
    img.apply_orientation(orientation);
    if img.width() == 0 || img.height() == 0 {
        return Err(ProfileError::PhotoUnreadable(tr!("it has no pixels", in "why a picture couldn't be read").into()));
    }
    Ok((img, icc))
}

/// Pixels only, as JPEG. Transparent parts go on white, as JPEG has no
/// transparency.
fn encode_jpeg(img: &DynamicImage) -> Result<Vec<u8>, ProfileError> {
    let rgb = if img.color().has_alpha() {
        let rgba = img.to_rgba8();
        image::RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
            let [r, g, b, a] = rgba.get_pixel(x, y).0;
            let on_white = |c: u8| ((c as u32 * a as u32 + 255 * (255 - a as u32) + 127) / 255) as u8;
            image::Rgb([on_white(r), on_white(g), on_white(b)])
        })
    } else {
        img.to_rgb8()
    };
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
        .encode_image(&rgb)
        .map_err(|e| ProfileError::PhotoUnreadable(e.to_string()))?;
    Ok(out)
}

/// The photo Signal gets: the square `crop` (or the largest centred one),
/// scaled down to at most 640 × 640, as a JPEG with no metadata.
pub fn prepare_photo(bytes: &[u8], crop: Option<SquareCrop>) -> Result<Vec<u8>, ProfileError> {
    let img = decode(bytes)?;
    let (w, h) = (img.width(), img.height());
    let (left, top, side) = crop.unwrap_or_else(|| SquareCrop::centred(w, h)).pixels(w, h);
    let square = img.crop_imm(left, top, side, side);
    let out = side.min(PHOTO_SIZE);
    let square = if out < side { square.resize_exact(out, out, image::imageops::FilterType::Triangle) } else { square };
    encode_jpeg(&square)
}

/// A picked picture, the right way up, for choosing the square on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhotoSource {
    /// Its size after the EXIF rotation (what [`SquareCrop`] measures).
    pub width: u32,
    pub height: u32,
    /// The whole picture as a JPEG, at most [`PREVIEW_SIZE`] on its longer
    /// side.
    pub preview: Vec<u8>,
}

pub fn open_photo(bytes: &[u8]) -> Result<PhotoSource, ProfileError> {
    let img = decode(bytes)?;
    let (width, height) = (img.width(), img.height());
    let img = if width.max(height) > PREVIEW_SIZE { img.resize(PREVIEW_SIZE, PREVIEW_SIZE, image::imageops::FilterType::Triangle) } else { img };
    Ok(PhotoSource { width, height, preview: encode_jpeg(&img)? })
}

/// What a JPEG's headers say, up to its image data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JpegInfo {
    pub width: u32,
    pub height: u32,
    /// No EXIF, XMP, ICC, IPTC or other APPn block but JFIF's, and no
    /// comment.
    pub clean: bool,
}

/// Walk a JPEG's segments up to the image data. `None` if it isn't one.
pub fn jpeg_info(b: &[u8]) -> Option<JpegInfo> {
    if !b.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let (mut i, mut size, mut clean) = (2usize, None, true);
    loop {
        if *b.get(i)? != 0xFF {
            return None;
        }
        let marker = *b.get(i + 1)?;
        if marker == 0xFF {
            i += 1;
            continue;
        }
        if marker == 0xDA {
            let (width, height) = size?;
            return Some(JpegInfo { width, height, clean });
        }
        let len = u16::from_be_bytes([*b.get(i + 2)?, *b.get(i + 3)?]) as usize;
        let body = b.get(i + 4..i + 2 + len)?;
        match marker {
            // APP0 is JFIF's header, which holds no metadata worth hiding.
            0xE0 => {}
            0xE1..=0xEF | 0xFE => clean = false,
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF if body.len() >= 5 => {
                let h = u16::from_be_bytes([body[1], body[2]]) as u32;
                let w = u16::from_be_bytes([body[3], body[4]]) as u32;
                size = Some((w, h));
            }
            _ => {}
        }
        i += 2 + len;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(given: &str) -> ProfileEdit {
        ProfileEdit { given_name: given.into(), ..Default::default() }
    }

    /// A `w` × `h` picture whose left half is red and right half blue.
    fn halves(w: u32, h: u32, format: ImageFormat) -> Vec<u8> {
        let img = image::RgbImage::from_fn(w, h, |x, _| if x < w / 2 { image::Rgb([220, 30, 30]) } else { image::Rgb([30, 30, 220]) });
        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(img).write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    /// A JPEG carrying EXIF (an orientation and a GPS-looking blob) and a
    /// comment, as a phone camera writes one.
    fn jpeg_with_exif(w: u32, h: u32, orientation: u16) -> Vec<u8> {
        let plain = halves(w, h, ImageFormat::Jpeg);
        // A little-endian TIFF block: one IFD entry, Orientation (0x0112),
        // plus a GPS IFD pointer (0x8825) we never read.
        let mut tiff = b"II*\0\x08\0\0\0".to_vec();
        tiff.extend_from_slice(&2u16.to_le_bytes());
        tiff.extend_from_slice(&0x0112u16.to_le_bytes());
        tiff.extend_from_slice(&3u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&(orientation as u32).to_le_bytes());
        tiff.extend_from_slice(&0x8825u16.to_le_bytes());
        tiff.extend_from_slice(&4u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&0u32.to_le_bytes());
        tiff.extend_from_slice(&0u32.to_le_bytes());
        tiff.extend_from_slice(b"GPS 51.5N 0.12W");
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend_from_slice(&tiff);
        let comment = b"taken at home";
        let mut out = vec![0xFF, 0xD8];
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&((app1.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(&app1);
        out.extend_from_slice(&[0xFF, 0xFE]);
        out.extend_from_slice(&((comment.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(comment);
        out.extend_from_slice(&plain[2..]);
        out
    }

    fn rgb_at(jpeg: &[u8], x: u32, y: u32) -> [u8; 3] {
        image::load_from_memory(jpeg).unwrap().to_rgb8().get_pixel(x, y).0
    }

    fn reddish(p: [u8; 3]) -> bool {
        p[0] > 150 && p[2] < 100
    }

    fn bluish(p: [u8; 3]) -> bool {
        p[2] > 150 && p[0] < 100
    }

    #[test]
    fn names_follow_signals_rules() {
        assert_eq!(check(&edit("")), Err(ProfileError::NameMissing));
        assert_eq!(check(&edit("   ")), Err(ProfileError::NameMissing));
        let u = check(&ProfileEdit { given_name: "  Ada ".into(), family_name: " Lovelace".into(), ..Default::default() }).unwrap();
        assert_eq!((u.given_name.as_str(), u.family_name.as_deref(), u.about.as_deref(), u.avatar.clone()), ("Ada", Some("Lovelace"), None, AvatarUpdate::Keep));
        assert_eq!(u.joined_name(), "Ada Lovelace");
        // 26 characters, counted as people see them (a flag is one).
        assert!(check(&edit(&"a".repeat(26))).is_ok());
        assert_eq!(check(&edit(&"a".repeat(27))), Err(ProfileError::TooLong { field: Field::FirstName, max: 26 }));
        assert!(check(&edit(&"🇳🇴".repeat(13))).is_ok(), "13 flags are 13 characters and 104 bytes");
        assert_eq!((length(" 🇳🇴🇳🇴 "), length("👩‍👩‍👧‍👦"), length("Ada")), (2, 1, 3));
        // ... and 128 bytes, whichever comes first.
        assert_eq!(check(&edit(&"👩‍👩‍👧‍👦".repeat(6))), Err(ProfileError::TooLong { field: Field::FirstName, max: 26 }), "6 families are 150 bytes");
        let long_family = ProfileEdit { given_name: "Ada".into(), family_name: "b".repeat(27), ..Default::default() };
        assert_eq!(check(&long_family), Err(ProfileError::TooLong { field: Field::LastName, max: 26 }));
        // The name's two parts are joined by a NUL in the profile: no
        // control characters, so a part can't fake one.
        assert_eq!(check(&edit("Ada\0Mallory")), Err(ProfileError::Control { field: Field::FirstName }));
        assert_eq!(check(&edit("Ada\nLovelace")), Err(ProfileError::Control { field: Field::FirstName }));
    }

    #[test]
    fn about_and_its_emoji() {
        let with = |about: &str, emoji: &str| check(&ProfileEdit { given_name: "Ada".into(), about: about.into(), about_emoji: emoji.into(), ..Default::default() });
        let u = with(" engines ", "⚙️").unwrap();
        assert_eq!((u.about.as_deref(), u.about_emoji.as_deref()), (Some("engines"), Some("⚙️")));
        assert!(with(&"x".repeat(140), "").is_ok());
        assert_eq!(with(&"x".repeat(141), ""), Err(ProfileError::TooLong { field: Field::About, max: 140 }));
        assert_eq!(with(&"é".repeat(140), "").map(|_| ()), Ok(()), "140 characters, 280 bytes");
        assert_eq!(with(&"👍🏽".repeat(70), ""), Err(ProfileError::TooLong { field: Field::About, max: 140 }), "70 characters but 560 bytes");
        assert_eq!(with("line\nbreak", ""), Err(ProfileError::Control { field: Field::About }));
        assert!(with("", "👍🏽").is_ok());
        for bad in ["a", "🦉🦉", ":owl:", "🦉 x"] {
            assert_eq!(with("", bad), Err(ProfileError::NotEmoji), "{bad}");
        }
    }

    #[test]
    fn a_photo_becomes_a_640_square_jpeg_without_metadata() {
        let wide = halves(1600, 900, ImageFormat::Png);
        let jpeg = prepare_photo(&wide, None).unwrap();
        let info = jpeg_info(&jpeg).unwrap();
        assert_eq!((info.width, info.height, info.clean), (640, 640, true));
        // The centred square of a red | blue picture is half and half.
        assert!(reddish(rgb_at(&jpeg, 20, 320)) && bluish(rgb_at(&jpeg, 620, 320)));

        // A square from the left edge is red but for its last 100 of 900
        // px; from the right edge, blue but for its first 100.
        let left = prepare_photo(&wide, Some(SquareCrop { x: 0.0, y: 0.0, size: 1.0 })).unwrap();
        assert!(reddish(rgb_at(&left, 20, 20)) && reddish(rgb_at(&left, 500, 600)) && bluish(rgb_at(&left, 630, 600)));
        let right = prepare_photo(&wide, Some(SquareCrop { x: 1.0, y: 0.0, size: 1.0 })).unwrap();
        assert!(reddish(rgb_at(&right, 20, 20)) && bluish(rgb_at(&right, 200, 20)) && bluish(rgb_at(&right, 630, 630)));
        // Zoomed in: a quarter of the short side, 225 px, isn't scaled up.
        let small = prepare_photo(&wide, Some(SquareCrop { x: 0.1, y: 0.1, size: 0.25 })).unwrap();
        assert_eq!(jpeg_info(&small).map(|i| (i.width, i.height)), Some((225, 225)));
        // Nonsense numbers fall back inside the picture.
        let odd = prepare_photo(&wide, Some(SquareCrop { x: f64::NAN, y: -4.0, size: 9.0 })).unwrap();
        assert_eq!(jpeg_info(&odd).map(|i| i.width), Some(640));

        // WebP and GIF are read too.
        for f in [ImageFormat::WebP, ImageFormat::Gif, ImageFormat::Jpeg] {
            let p = prepare_photo(&halves(700, 700, f), None).unwrap();
            assert_eq!(jpeg_info(&p).map(|i| (i.width, i.clean)), Some((640, true)), "{f:?}");
        }
    }

    #[test]
    fn exif_and_comments_are_dropped_and_the_rotation_applied() {
        // Orientation 6: the camera was held on its side, so the stored
        // 800 × 400 picture is shown 400 × 800, its left (red) half on top.
        let phone = jpeg_with_exif(800, 400, 6);
        let before = jpeg_info(&phone).unwrap();
        assert!(!before.clean, "the test picture carries EXIF and a comment");
        let src = open_photo(&phone).unwrap();
        assert_eq!((src.width, src.height), (400, 800));
        assert!(jpeg_info(&src.preview).unwrap().clean);

        let top = prepare_photo(&phone, Some(SquareCrop { x: 0.0, y: 0.0, size: 1.0 })).unwrap();
        let info = jpeg_info(&top).unwrap();
        assert_eq!((info.width, info.height, info.clean), (400, 400, true));
        assert!(reddish(rgb_at(&top, 200, 200)), "the top square of the turned photo is its red half");
        let bottom = prepare_photo(&phone, Some(SquareCrop { x: 0.0, y: 1.0, size: 1.0 })).unwrap();
        assert!(bluish(rgb_at(&bottom, 200, 200)));
        // No trace of the EXIF text survives.
        assert!(!top.windows(3).any(|w| w == b"GPS") && !top.windows(4).any(|w| w == b"Exif"));
        assert!(!top.windows(13).any(|w| w == b"taken at home"));
    }

    #[test]
    fn transparency_goes_on_white() {
        let img = image::RgbaImage::from_pixel(100, 100, image::Rgba([0, 0, 0, 0]));
        let mut png = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(img).write_to(&mut png, ImageFormat::Png).unwrap();
        let jpeg = prepare_photo(&png.into_inner(), None).unwrap();
        assert!(rgb_at(&jpeg, 50, 50).iter().all(|c| *c > 245));
    }

    #[test]
    fn what_isnt_a_picture_is_refused() {
        assert_eq!(prepare_photo(b"not a picture at all", None), Err(ProfileError::PhotoFormat));
        // HEIC (an iPhone's own format): the iOS picker hands us JPEG instead.
        assert_eq!(prepare_photo(b"\0\0\0\x18ftypheic\0\0\0\0mif1heic", None), Err(ProfileError::PhotoFormat));
        assert!(matches!(prepare_photo(&halves(64, 64, ImageFormat::Png)[..40], None), Err(ProfileError::PhotoUnreadable(_))));
        let mut huge = vec![0u8; PHOTO_MAX_INPUT + 1];
        huge[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        assert_eq!(prepare_photo(&huge, None), Err(ProfileError::PhotoTooBig));
        let set = |image: Vec<u8>| ProfileEdit { given_name: "Ada".into(), photo: PhotoEdit::Set { image, crop: None }, ..Default::default() };
        let err = check(&set(b"GIF89a nope".to_vec())).unwrap_err();
        assert!(matches!(err, ProfileError::PhotoUnreadable(_)), "{err:?}");
        assert!(err.to_string().starts_with("Couldn't read that picture: "));
    }

    #[test]
    fn backends_refuse_photos_that_were_not_prepared() {
        let ok = check(&ProfileEdit { given_name: "Ada".into(), photo: PhotoEdit::Set { image: halves(900, 700, ImageFormat::Png), crop: None }, ..Default::default() }).unwrap();
        assert!(check_update(&ok).is_ok());
        let raw = ProfileUpdate { avatar: AvatarUpdate::Set(jpeg_with_exif(300, 300, 1)), ..ok.clone() };
        assert_eq!(check_update(&raw), Err(ProfileError::PhotoNotPrepared));
        let big = ProfileUpdate { avatar: AvatarUpdate::Set(halves(800, 800, ImageFormat::Jpeg)), ..ok.clone() };
        assert_eq!(check_update(&big), Err(ProfileError::PhotoNotPrepared), "over 640 px");
        let png = ProfileUpdate { avatar: AvatarUpdate::Set(halves(64, 64, ImageFormat::Png)), ..ok.clone() };
        assert_eq!(check_update(&png), Err(ProfileError::PhotoNotPrepared));
        assert_eq!(check_update(&ProfileUpdate { given_name: String::new(), ..ok.clone() }), Err(ProfileError::NameMissing));
        assert_eq!(check_update(&ProfileUpdate { given_name: " Ada".into(), ..ok }), Err(ProfileError::Untrimmed));
    }

    #[test]
    fn crops_stay_inside_the_picture() {
        assert_eq!(SquareCrop::centred(1600, 900).pixels(1600, 900), (350, 0, 900));
        assert_eq!(SquareCrop::centred(400, 800).pixels(400, 800), (0, 200, 400));
        assert_eq!(SquareCrop { x: 0.9, y: 0.9, size: 0.5 }.pixels(1000, 1000), (500, 500, 500));
        assert_eq!(SquareCrop { x: 0.0, y: 0.0, size: 0.0 }.pixels(1000, 500), (0, 0, 25), "at least 5%");
        assert_eq!(SquareCrop { x: f64::INFINITY, y: f64::NAN, size: f64::NAN }.pixels(10, 10), (0, 0, 10));
        assert_eq!(SquareCrop { x: 0.5, y: 0.5, size: 1.0 }.pixels(1, 1), (0, 0, 1));
    }
}
