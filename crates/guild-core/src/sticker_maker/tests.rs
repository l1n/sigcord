use super::art::{self, Mask, Source, SourceFrame};
use super::*;
use image::{Rgba, RgbaImage};

fn still(img: RgbaImage) -> Source {
    Source { frames: vec![SourceFrame { image: img, delay_ms: 0 }] }
}

/// A picture `w` × `h`: its left half red, its right half blue.
fn halves(w: u32, h: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, _| if x < w / 2 { Rgba([220, 20, 20, 255]) } else { Rgba([20, 20, 220, 255]) })
}

/// A photo-like picture no lossless encoder squeezes much: smooth colour
/// and a deterministic grain on every pixel.
fn grainy(w: u32, h: u32, seed: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        let mut v = x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263) ^ seed.wrapping_mul(2_246_822_519);
        v = (v ^ (v >> 13)).wrapping_mul(1_274_126_177);
        let g = (v >> 24) as u8 / 3;
        Rgba([((x * 255 / w) as u8).saturating_add(g), ((y * 255 / h) as u8).saturating_add(g), (128u8).saturating_add(g), 255])
    })
}

fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf29ce484222325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x100000001b3))
}

fn sticker(id: &str) -> DraftSticker {
    DraftSticker { id: id.into(), emoji: vec![], edit: StickerEdit::default(), width: 100, height: 100, animated: false, has_mask: false }
}

fn draft() -> Draft {
    let mut d = Draft::new("ab".into(), "Ada", 1);
    for id in ["a1", "b2", "c3"] {
        d.push(sticker(id)).unwrap();
    }
    d
}

fn toggle(d: &mut Draft, s: &str, e: &str) -> Result<(), MakerError> {
    d.apply(Change::ToggleEmoji { sticker: s.into(), emoji: e.into() })
}

#[test]
fn signals_limits_as_its_sticker_creator_has_them() {
    assert_eq!((MAX_STICKERS, SIZE, MIN_SIDE, MAX_BYTES), (200, 512, 10, 307_200));
}

#[test]
fn a_draft_says_what_stops_it_being_published() {
    let mut d = Draft::new("ab".into(), "  ", 1);
    assert_eq!(d.problems(), vec![Problem::NoTitle, Problem::NoAuthor, Problem::NoStickers]);
    assert_eq!(d.view().problems, vec!["Give the pack a title.", "Add an author: Signal shows it under the title.", "Add at least one sticker."]);
    assert!(!d.view().can_publish);
    d.apply(Change::Title { title: "x".repeat(TITLE_MAX + 1) }).unwrap();
    d.apply(Change::Author { author: "Ada\n".into() }).unwrap();
    assert_eq!(d.author, "Ada", "control characters go as typed");
    d.push(sticker("a1")).unwrap();
    d.push(sticker("b2")).unwrap();
    toggle(&mut d, "a1", "🦉").unwrap();
    assert_eq!(d.problems(), vec![Problem::TitleTooLong, Problem::NeedsEmoji(2)]);
    assert_eq!(d.view().problems, vec!["The title is too long: at most 64 characters.", "Sticker 2 needs an emoji."]);
    assert_eq!(d.view().stickers[1].problem.as_deref(), Some("Needs an emoji"));
    // A flag or a family is one character, as people count them.
    d.apply(Change::Title { title: format!("  {}  ", "🇬🇧".repeat(TITLE_MAX)) }).unwrap();
    toggle(&mut d, "b2", "⭐").unwrap();
    assert!(d.problems().is_empty());
    let v = d.view();
    assert!(v.can_publish && v.problems.is_empty());
    assert_eq!((v.count.as_str(), v.heading.chars().count()), ("2 of 200 stickers", 2 * TITLE_MAX));
}

#[test]
fn stickers_take_one_to_three_real_emoji() {
    let mut d = draft();
    toggle(&mut d, "a1", "🦉").unwrap();
    toggle(&mut d, "a1", " 💜 ").unwrap();
    toggle(&mut d, "a1", "👍🏽").unwrap();
    assert_eq!(d.stickers[0].emoji, vec!["🦉", "💜", "👍🏽"]);
    assert_eq!(toggle(&mut d, "a1", "⭐"), Err(MakerError::TooManyEmoji));
    toggle(&mut d, "a1", "💜").unwrap();
    assert_eq!(d.stickers[0].emoji, vec!["🦉", "👍🏽"], "a second tap takes it off");
    assert_eq!(toggle(&mut d, "a1", "owl"), Err(MakerError::NotEmoji("owl".into())));
    assert_eq!(toggle(&mut d, "a1", "🦉🦉"), Err(MakerError::NotEmoji("🦉🦉".into())));
    assert_eq!(toggle(&mut d, "zz", "🦉"), Err(MakerError::NoSticker));
    d.apply(Change::Emoji { sticker: "b2".into(), emoji: vec!["⭐".into(), "⭐".into(), "🎉".into()] }).unwrap();
    assert_eq!(d.stickers[1].emoji, vec!["⭐", "🎉"], "repeats count once");
    assert_eq!(d.apply(Change::Emoji { sticker: "b2".into(), emoji: vec!["1".into(), "2".into(), "3".into(), "4".into()] }), Err(MakerError::NotEmoji("1".into())));
}

#[test]
fn order_and_cover() {
    let mut d = draft();
    assert_eq!(d.cover_id(), Some("a1"), "the first, unless chosen");
    d.apply(Change::Cover { sticker: "c3".into() }).unwrap();
    d.apply(Change::Move { sticker: "c3".into(), to: 0 }).unwrap();
    d.apply(Change::Move { sticker: "a1".into(), to: 99 }).unwrap();
    let ids: Vec<&str> = d.stickers.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["c3", "b2", "a1"]);
    let v = d.view();
    assert_eq!(v.stickers.iter().map(|s| (s.number, s.cover, s.can_move_up, s.can_move_down)).collect::<Vec<_>>(), vec![(1, true, false, true), (2, false, true, true), (3, false, true, false)]);
    d.apply(Change::Remove { sticker: "c3".into() }).unwrap();
    assert_eq!((d.cover.as_deref(), d.cover_id()), (None, Some("b2")), "the cover gone, the first is");
    assert_eq!(d.apply(Change::Cover { sticker: "c3".into() }), Err(MakerError::NoSticker));
}

#[test]
fn the_cutout_needs_a_mask_and_a_still_and_undoes() {
    let mut d = draft();
    let cut = |d: &mut Draft, on| d.apply(Change::Cutout { sticker: "a1".into(), on });
    assert_eq!(cut(&mut d, true), Err(MakerError::NoMask));
    d.stickers[0].has_mask = true;
    cut(&mut d, true).unwrap();
    assert_eq!(d.stickers[0].edit.frame, Frame::Subject, "the whole picture becomes the subject");
    let v = d.view().stickers[0].clone();
    assert_eq!((v.cutout.on, v.cutout.label.as_str()), (true, "Undo remove background"));
    assert!(v.frames.iter().any(|f| f.kind == "subject" && f.selected && f.enabled));
    cut(&mut d, false).unwrap();
    assert_eq!(d.stickers[0].edit, StickerEdit::default(), "undone");
    let v = d.view().stickers[0].clone();
    assert_eq!((v.cutout.label.as_str(), v.cutout.kept), ("Remove background", true), "on again without the model");
    // Without the cut-out there's no subject to fit.
    d.apply(Change::Frame { sticker: "a1".into(), frame: Frame::Subject }).unwrap();
    assert_eq!(d.stickers[0].edit.frame, Frame::Whole);
    // A square chosen stays when the background goes.
    let sq = Frame::Square { crop: Some(SquareCrop { x: 0.1, y: 0.0, size: 0.5 }) };
    d.apply(Change::Frame { sticker: "a1".into(), frame: sq }).unwrap();
    cut(&mut d, true).unwrap();
    assert_eq!(d.stickers[0].edit.frame, sq);
    d.stickers[1].animated = true;
    d.stickers[1].has_mask = true;
    assert_eq!(d.apply(Change::Cutout { sticker: "b2".into(), on: true }), Err(MakerError::Animated));
    let v = d.view().stickers[1].clone();
    assert_eq!((v.cutout.can, v.cutout.note.as_deref()), (false, Some("Background removal works on still pictures.")));
}

#[test]
fn padding_is_kept_in_range_to_a_hundredth() {
    let mut d = draft();
    let pad = |d: &mut Draft, p: f32| {
        d.apply(Change::Padding { sticker: "a1".into(), padding: p }).unwrap();
        d.stickers[0].edit.padding
    };
    assert_eq!(pad(&mut d, 0.123), 0.12);
    assert_eq!(pad(&mut d, 2.0), 0.3);
    assert_eq!(pad(&mut d, -1.0), 0.0);
    assert_eq!(pad(&mut d, f32::NAN), 0.0);
    pad(&mut d, 0.1);
    assert_eq!(d.view().stickers[0].padding_label, "Space around: 10%");
}

#[test]
fn a_published_draft_is_fixed() {
    let mut d = draft();
    d.published = Some(Published { pack: PackRef { pack_id: "00".repeat(16), pack_key: "11".repeat(32) }, title: "T".into(), at_ms: 2 });
    assert_eq!(d.apply(Change::Title { title: "New".into() }), Err(MakerError::Locked));
    assert_eq!(d.push(sticker("d4")), Err(MakerError::Locked));
    let v = d.view();
    assert!(v.locked && !v.can_publish && !v.can_add && v.problems.is_empty());
    assert_eq!(v.published.unwrap().link, format!("https://signal.art/addstickers/#pack_id={}&pack_key={}", "00".repeat(16), "11".repeat(32)));
    assert_eq!(d.summary().line, "3 stickers · published");
}

#[test]
fn delete_asks_first() {
    let mut d = draft();
    let q = d.summary().delete;
    assert_eq!((q.title.as_str(), q.action.as_str(), q.danger), ("Delete Sticker Pack", "Delete", true));
    assert_eq!(q.body, format!("Are you sure you want to delete {}? Its pictures and choices are deleted from this device.", d.view().heading));
    d.published = Some(Published { pack: PackRef { pack_id: "00".repeat(16), pack_key: "11".repeat(32) }, title: "T".into(), at_ms: 2 });
    assert!(d.summary().delete.body.ends_with(" The pack stays on Signal: people with its link can still add it."));
}

#[test]
fn a_pack_holds_two_hundred() {
    let mut d = Draft::new("ab".into(), "Ada", 1);
    for i in 0..MAX_STICKERS {
        d.push(sticker(&format!("{i:x}"))).unwrap();
    }
    assert_eq!(d.push(sticker("fff")), Err(MakerError::Full));
    assert!(!d.view().can_add);
}

// ------------------------------------------------------------------ pixels

fn alpha_rows(img: &RgbaImage, x: u32) -> (u32, u32) {
    let ys: Vec<u32> = (0..img.height()).filter(|&y| img.get_pixel(x, y).0[3] > 0).collect();
    (ys[0], *ys.last().unwrap())
}

#[test]
fn the_whole_picture_is_fitted_and_padded() {
    let src = still(halves(200, 100));
    let f = art::compose(&src, None, &StickerEdit::default(), SIZE);
    let img = &f[0].0;
    assert_eq!(img.dimensions(), (512, 512));
    assert_eq!(alpha_rows(img, 256), (128, 383), "512 × 256, in the middle");
    assert_eq!(img.get_pixel(10, 256).0, [220, 20, 20, 255]);
    assert_eq!(img.get_pixel(500, 256).0, [20, 20, 220, 255]);
    assert_eq!(img.get_pixel(256, 10).0, [0, 0, 0, 0], "transparent around it");
    let padded = art::compose(&src, None, &StickerEdit { padding: 0.1, ..Default::default() }, SIZE);
    // 51 px each side: 410 × 205.
    assert_eq!(alpha_rows(&padded[0].0, 256), (153, 357));
    assert_eq!(padded[0].0.get_pixel(50, 256).0[3], 0);
    assert_eq!(padded[0].0.get_pixel(52, 256).0[3], 255);
}

#[test]
fn a_square_crop_keeps_just_that_square() {
    let src = still(halves(200, 100));
    let left = StickerEdit { frame: Frame::Square { crop: Some(SquareCrop { x: 0.0, y: 0.0, size: 1.0 }) }, ..Default::default() };
    let img = &art::compose(&src, None, &left, SIZE)[0].0;
    assert!(img.pixels().all(|p| p.0 == [220, 20, 20, 255]), "all of it, all red");
    let centred = StickerEdit { frame: Frame::Square { crop: None }, ..Default::default() };
    let img = &art::compose(&src, None, &centred, SIZE)[0].0;
    assert_eq!((img.get_pixel(10, 10).0, img.get_pixel(500, 500).0), ([220, 20, 20, 255], [20, 20, 220, 255]));
}

#[test]
fn the_mask_cuts_out_and_the_subject_is_fitted() {
    let src = still(halves(200, 100));
    // A mask at half the size: a 20 × 20 block of the red half.
    let mut alpha = vec![0u8; 100 * 50];
    for y in 10..30 {
        for x in 10..30 {
            alpha[y * 100 + x] = 255;
        }
    }
    let mask = Mask::new(100, 50, alpha).unwrap();
    let cut = StickerEdit { cutout: true, frame: Frame::Subject, ..Default::default() };
    let img = &art::compose(&src, Some(&mask), &cut, SIZE)[0].0;
    // The block (about 40 px of the picture) fills the sticker.
    assert_eq!(img.get_pixel(256, 256).0, [220, 20, 20, 255]);
    assert!(img.get_pixel(40, 256).0[3] > 200 && img.get_pixel(470, 256).0[3] > 200, "edge to edge");
    // Cut out but framed whole: the block small, in place, the rest clear.
    let whole = StickerEdit { cutout: true, ..Default::default() };
    let img = &art::compose(&src, Some(&mask), &whole, SIZE)[0].0;
    assert_eq!(img.get_pixel(400, 256).0, [0, 0, 0, 0]);
    assert_eq!(img.get_pixel(102, 230).0, [220, 20, 20, 255]);
    // Not cut out: the mask is kept but not used.
    let img = &art::compose(&src, Some(&mask), &StickerEdit::default(), SIZE)[0].0;
    assert_eq!(img.get_pixel(400, 256).0, [20, 20, 220, 255]);
    assert_eq!(Mask::new(10, 10, vec![0; 99]), Err(MakerError::BadMask));
}

#[test]
fn edges_scaled_down_keep_their_colour() {
    // A red square on clear pixels that are black underneath: scaled down,
    // its soft edge must stay red, not darken.
    let img = RgbaImage::from_fn(1000, 1000, |x, y| if (300..700).contains(&x) && (300..700).contains(&y) { Rgba([255, 0, 0, 255]) } else { Rgba([0, 0, 0, 0]) });
    let out = &art::compose(&still(img), None, &StickerEdit::default(), SIZE)[0].0;
    for p in out.pixels().filter(|p| p.0[3] > 0) {
        assert!(p.0[0] >= 250 && p.0[1] <= 5, "{:?}", p.0);
    }
}

#[test]
fn the_outline_is_white_and_as_wide_as_asked() {
    // A 100 × 100 black square in the middle of a clear 512 picture.
    let img = RgbaImage::from_fn(512, 512, |x, y| if (206..306).contains(&x) && (206..306).contains(&y) { Rgba([0, 0, 0, 255]) } else { Rgba([0, 0, 0, 0]) });
    // Framed whole with no padding, it stays where it is but for the
    // outline's room: 10 px each side, the picture scaled to 492.
    let edit = StickerEdit { outline: true, ..Default::default() };
    let out = &art::compose(&still(img), None, &edit, SIZE)[0].0;
    let row = 256;
    let left = (0..512).find(|&x| out.get_pixel(x, row).0 == [0, 0, 0, 255]).unwrap();
    assert_eq!(out.get_pixel(left - 5, row).0, [255, 255, 255, 255], "white just outside");
    assert_eq!(out.get_pixel(left - 9, row).0, [255, 255, 255, 255]);
    assert_eq!(out.get_pixel(left - 12, row).0, [0, 0, 0, 0], "clear past its width");
    assert_eq!(art::outline_width(512), 10);
    assert_eq!(art::outline_width(320), 7);
}

#[test]
fn stills_are_lossless_webp_when_they_fit() {
    let edit = StickerEdit { outline: true, padding: 0.05, ..Default::default() };
    let src = still(halves(300, 200));
    let out = art::render(&src, None, &edit).unwrap();
    let info = art::check_sticker(&out.bytes).unwrap();
    assert_eq!((info.format, info.width, info.height), (crate::emoji::ImageFormat::Webp, 512, 512));
    // Lossless: what's encoded is what was composed.
    assert_eq!(art::first_frame(&out.bytes).unwrap(), art::compose(&src, None, &edit, SIZE)[0].0);
    // Golden: the same bytes on every platform and both apps.
    assert_eq!((out.bytes.len(), fnv(&out.bytes)), (570, 74645120370467167), "the encoder's output changed");
}

#[test]
fn a_grainy_photo_is_brought_under_300_kb() {
    let img = grainy(512, 512, 1);
    // Losslessly it doesn't fit.
    let mut lossless = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut lossless).encode(img.as_raw(), 512, 512, image::ExtendedColorType::Rgba8).unwrap();
    assert!(lossless.len() > MAX_BYTES, "the test picture must be too big losslessly: {}", lossless.len());
    let out = art::render(&still(img.clone()), None, &StickerEdit::default()).unwrap();
    let info = art::check_sticker(&out.bytes).unwrap();
    assert!(info.bytes <= MAX_BYTES && info.width == 512);
    assert_eq!((out.format, out.bytes.len(), fnv(&out.bytes)), (crate::emoji::ImageFormat::Png, 229302, 16459950319943029942), "the encoder's output changed");
    // 256 colours, dithered: close to the picture on average.
    let back = art::first_frame(&out.bytes).unwrap();
    let diff: u64 = back.as_raw().iter().zip(img.as_raw()).map(|(a, b)| a.abs_diff(*b) as u64).sum();
    assert!(diff / back.as_raw().len() as u64 <= 6, "mean error {}", diff / back.as_raw().len() as u64);
}

#[test]
fn animations_become_apng_that_loops_and_fits() {
    let bytes = crate::png::bouncing_emoji(200, 0x3D5AFE, crate::png::Face::Star, 6);
    let src = art::open(&bytes).unwrap();
    assert!(src.animated());
    assert_eq!((src.frames.len(), src.frames[0].delay_ms), (6, 80));
    let out = art::render(&src, None, &StickerEdit { outline: true, ..Default::default() }).unwrap();
    let info = art::check_sticker(&out.bytes).unwrap();
    assert_eq!((info.format, info.width), (crate::emoji::ImageFormat::Apng, 512));
    let frames = crate::sticker_art::decode(&out.bytes, 512, false).unwrap();
    assert_eq!(frames.iter().map(|f| f.delay_ms).collect::<Vec<_>>(), vec![80; 6]);
    // Grain on every frame: made smaller until it fits.
    let big = Source { frames: (0..12).map(|i| SourceFrame { image: grainy(512, 512, i), delay_ms: 100 }).collect() };
    let out = art::render(&big, None, &StickerEdit::default()).unwrap();
    let info = art::check_sticker(&out.bytes).unwrap();
    assert!(out.side < 512 && info.width == out.side && info.bytes <= MAX_BYTES, "{} px, {} bytes", out.side, info.bytes);
}

#[test]
fn long_animations_keep_fifty_frames_and_their_time() {
    let frames: Vec<SourceFrame> = (0..130).map(|i| SourceFrame { image: RgbaImage::from_pixel(4, 4, Rgba([i as u8, 0, 0, 255])), delay_ms: 40 }).collect();
    let png = {
        let refs: Vec<Vec<u8>> = frames.iter().map(|f| f.image.as_raw().clone()).collect();
        crate::png::encode_apng(4, 4, &refs, 40)
    };
    let src = art::open(&png).unwrap();
    assert!(src.frames.len() <= art::MAX_FRAMES);
    assert_eq!(src.frames.iter().map(|f| f.delay_ms).sum::<u32>(), 130 * 40);
}

#[test]
fn finished_stickers_are_checked_against_signals_rules() {
    let webp = |img: &RgbaImage| {
        let mut out = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut out).encode(img.as_raw(), img.width(), img.height(), image::ExtendedColorType::Rgba8).unwrap();
        out
    };
    assert_eq!(art::check_sticker(&webp(&halves(512, 256))), Err(MakerError::NotSquare));
    assert_eq!(art::check_sticker(&webp(&halves(8, 8))), Err(MakerError::WrongSize));
    assert_eq!(art::check_sticker(&webp(&halves(600, 600))), Err(MakerError::WrongSize));
    assert_eq!(art::check_sticker(b"GIF89a....").unwrap_err(), MakerError::NotStickerFormat);
    assert_eq!(art::check_sticker(&vec![0u8; 10]), Err(MakerError::NotStickerFormat));
    // An APNG that plays once.
    let mut once = Vec::new();
    {
        let mut e = png::Encoder::new(&mut once, 16, 16);
        e.set_color(png::ColorType::Rgba);
        e.set_animated(2, 1).unwrap();
        let mut w = e.write_header().unwrap();
        for _ in 0..2 {
            w.write_image_data(&[255; 16 * 16 * 4]).unwrap();
        }
        w.finish().unwrap();
    }
    assert_eq!(art::check_sticker(&once), Err(MakerError::MustLoop));
    assert!(art::check_sticker(&crate::png::bouncing_emoji(64, 0xFF0000, crate::png::Face::Smile, 3)).is_ok());
}

#[test]
fn the_outline_follows_the_exact_distance() {
    // Against brute force on a scattered picture.
    let (w, h) = (23u32, 17u32);
    let img = RgbaImage::from_fn(w, h, |x, y| if (x * 7 + y * 13) % 29 == 0 || (x == 11 && y == 8) { Rgba([0, 0, 0, 255]) } else { Rgba([0, 0, 0, 0]) });
    let solid: Vec<(i64, i64)> = img.enumerate_pixels().filter(|(_, _, p)| p.0[3] == 255).map(|(x, y, _)| (x as i64, y as i64)).collect();
    let r = 3.0;
    let out = art::outlined(&img, r);
    for (x, y, p) in out.enumerate_pixels() {
        if img.get_pixel(x, y).0[3] == 255 {
            assert_eq!(p.0, [0, 0, 0, 255], "the picture stays on top");
            continue;
        }
        let d = solid.iter().map(|&(sx, sy)| (((sx - x as i64).pow(2) + (sy - y as i64).pow(2)) as f64).sqrt()).fold(f64::MAX, f64::min);
        let want = ((r + 0.5 - d).clamp(0.0, 1.0) * 255.0).round() as u8;
        assert_eq!(p.0[3], want, "({x},{y}) at {d:.2}");
        if want > 0 {
            assert_eq!(&p.0[..3], &[255, 255, 255], "white");
        }
    }
}

// ------------------------------------------------------------------ drafts

fn temp_dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("sg-sticker-maker-{name}-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn jpeg(img: &RgbaImage) -> Vec<u8> {
    let rgb = image::DynamicImage::ImageRgba8(img.clone()).to_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90).encode_image(&rgb).unwrap();
    out
}

#[test]
fn drafts_survive_a_restart_and_render_what_was_chosen() {
    let dir = temp_dir("restart");
    let drafts = Drafts::new(&dir);
    let d = drafts.create("Ada").unwrap();
    assert_eq!(d.author, "Ada");
    let d = drafts.add_picture(&d.id, &jpeg(&halves(400, 200))).unwrap();
    let d = drafts.add_picture(&d.id, &crate::png::bouncing_emoji(64, 0xFF0000, crate::png::Face::Smile, 3)).unwrap();
    assert_eq!(drafts.add_picture(&d.id, b"not a picture"), Err(MakerError::NotPicture));
    let (a, b) = (d.stickers[0].id.clone(), d.stickers[1].id.clone());
    assert_eq!((d.stickers[0].width, d.stickers[0].height, d.stickers[0].animated, d.stickers[1].animated), (400, 200, false, true));
    for c in [
        Change::Title { title: "Owls".into() },
        Change::ToggleEmoji { sticker: a.clone(), emoji: "🦉".into() },
        Change::ToggleEmoji { sticker: a.clone(), emoji: "💜".into() },
        Change::ToggleEmoji { sticker: b.clone(), emoji: "⭐".into() },
        Change::Cover { sticker: b.clone() },
        Change::Outline { sticker: a.clone(), on: true },
    ] {
        drafts.change(&d.id, c).unwrap();
    }

    // Another run reads the same draft.
    let again = Drafts::new(&dir);
    let d2 = again.load(&d.id).unwrap();
    assert_eq!((d2.title.as_str(), d2.cover.as_deref(), d2.stickers[0].edit.outline), ("Owls", Some(b.as_str()), true));
    assert_eq!(again.list().iter().map(|s| (s.heading.as_str(), s.line.as_str())).collect::<Vec<_>>(), vec![("Owls", "2 stickers · draft")]);

    // Rendered once per choice: the file is kept until something changes.
    let first = again.render(&d.id, &a).unwrap();
    let out = dir.join(&d.id).join(format!("{a}.out"));
    std::fs::write(&out, b"kept").unwrap();
    assert_eq!(again.render(&d.id, &a).unwrap(), b"kept");
    again.change(&d.id, Change::Padding { sticker: a.clone(), padding: 0.1 }).unwrap();
    let padded = again.render(&d.id, &a).unwrap();
    assert!(padded != first && padded != b"kept");

    let up = again.upload(&d.id).unwrap();
    assert_eq!((up.title.as_str(), up.author.as_str(), up.cover), ("Owls", "Ada", Some(1)));
    assert_eq!(up.stickers.iter().map(|(_, e)| e.as_str()).collect::<Vec<_>>(), vec!["🦉💜", "⭐"], "a sticker's emoji go as one text");
    assert_eq!(crate::emoji::image_format(&up.stickers[1].0), Some(crate::emoji::ImageFormat::Apng));

    // Removing a sticker takes its files too.
    again.change(&d.id, Change::Remove { sticker: a.clone() }).unwrap();
    assert!(!dir.join(&d.id).join(format!("{a}.src.png")).exists());
    again.delete(&d.id).unwrap();
    assert!(again.list().is_empty());
    assert_eq!(again.load(&d.id), Err(MakerError::NoDraft));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_unready_draft_is_not_uploaded_and_ids_stay_inside() {
    let dir = temp_dir("unready");
    let drafts = Drafts::new(&dir);
    let d = drafts.create("Ada").unwrap();
    assert_eq!(drafts.upload(&d.id), Err(MakerError::NotReady("Give the pack a title.".into())));
    for bad in ["../x", "", "a/b", "ZZ", &"a".repeat(33)] {
        assert_eq!(drafts.load(bad), Err(MakerError::NoDraft), "{bad}");
    }
    assert_eq!(drafts.source(&d.id, "../draft"), Err(MakerError::NoSticker));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_mask_is_kept_and_undone() {
    let dir = temp_dir("mask");
    let drafts = Drafts::new(&dir);
    let d = drafts.create("Ada").unwrap();
    let d = drafts.add_picture(&d.id, &crate::png::encode_rgba(300, 200, halves(300, 200).as_raw())).unwrap();
    let s = d.stickers[0].id.clone();
    // A mask of another shape is refused.
    assert_eq!(drafts.set_mask(&d.id, &s, Mask::new(100, 100, vec![255; 100 * 100]).unwrap()), Err(MakerError::BadMask));
    let mut alpha = vec![0u8; 300 * 200];
    for y in 50..150 {
        for x in 20..120 {
            alpha[y * 300 + x] = 255;
        }
    }
    let d = drafts.set_mask(&d.id, &s, Mask::new(300, 200, alpha).unwrap()).unwrap();
    assert!(d.stickers[0].has_mask && d.stickers[0].edit.cutout && d.stickers[0].edit.frame == Frame::Subject);
    let cut = image::load_from_memory(&drafts.preview(&d.id, &s, 128, None).unwrap()).unwrap().to_rgba8();
    assert_eq!(cut.dimensions(), (128, 128));
    assert!(cut.pixels().filter(|p| p.0[3] == 255).all(|p| p.0[0] == 220), "only the red block is left");
    let d = drafts.change(&d.id, Change::Cutout { sticker: s.clone(), on: false }).unwrap();
    assert_eq!(d.stickers[0].edit, StickerEdit::default());
    let whole = image::load_from_memory(&drafts.preview(&d.id, &s, 128, None).unwrap()).unwrap().to_rgba8();
    assert!(whole.pixels().any(|p| p.0 == [20, 20, 220, 255]), "the background is back");
    // And again, from the kept mask.
    drafts.change(&d.id, Change::Cutout { sticker: s.clone(), on: true }).unwrap();
    assert!(drafts.mask(&d.id, &s).is_some());
    let _ = std::fs::remove_dir_all(dir);
}
