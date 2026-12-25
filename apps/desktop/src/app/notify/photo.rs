//! The picture on a chat's system notification: the sender's profile
//! photo, round, else their initials on their colour, as the app draws
//! them; a message request's, the initials. (Core reads no group photos,
//! so a group's shows the sender too, as on iOS.) macOS attaches a file,
//! so each picture is written as a PNG to our own cache folder, readable
//! by us alone; macOS takes the file when it shows the notification, and
//! any left an hour later go. Windows' toasts read a file too, for as long
//! as they're up, so toast.rs deletes each with its toast. Linux takes the
//! pixels, so nothing is written there.

// Each system uses part of this; on the Mac only the presage build posts
// with pictures. The tests use the rest.
#![cfg_attr(not(all(target_os = "macos", feature = "presage")), allow(dead_code))]

use crate::app::{avatar_color, initials};
use gpui_kit::{size, DevicePixels, Image, RenderImage, SvgRenderer, SvgSize};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Its side in pixels; macOS shows it at about 40 points.
const SIDE: u32 = 128;
/// A leftover older than this is from a notification that wasn't shown.
const STALE: Duration = Duration::from_secs(3600);

/// The picture for a message from `aci`, written out for macOS to attach.
pub(super) async fn for_sender(client: guild_core::Client, svg: SvgRenderer, aci: String, name: String, webhook_picture: Option<guild_core::Attachment>, with_photo: bool) -> Option<PathBuf> {
    let img = drawn(client, svg, aci, name, webhook_picture, with_photo).await?;
    tokio::task::spawn_blocking(move || write(&png(&img))).await.ok().flatten()
}

/// The picture for a message from `aci`. A webhook's or bridged author's
/// post (`webhook_picture`) shows the picture its host sent, not the
/// host's photo. Without `with_photo`, their initials, and their photo
/// isn't even fetched.
pub(super) async fn drawn(client: guild_core::Client, svg: SvgRenderer, aci: String, name: String, webhook_picture: Option<guild_core::Attachment>, with_photo: bool) -> Option<image::RgbaImage> {
    let photo = if with_photo { sender_photo(&client, &aci, webhook_picture.as_ref()).await } else { None };
    tokio::task::spawn_blocking(move || picture(&svg, photo.as_deref(), &aci, &name)).await.ok().flatten()
}

/// Their profile photo, or a webhook post's picture (an attachment, cached
/// like any other); `None` if it can't be had in time.
async fn sender_photo(client: &guild_core::Client, aci: &str, webhook_picture: Option<&guild_core::Attachment>) -> Option<Vec<u8>> {
    // A slow fetch mustn't hold the notification up for long.
    let wait = Duration::from_secs(3);
    match webhook_picture {
        Some(a) => tokio::time::timeout(wait, client.attachment(&a.id)).await.ok()?.ok(),
        None => tokio::time::timeout(wait, client.avatar(&guild_core::Aci(aci.to_string()))).await.ok().flatten().map(|p| p.to_vec()),
    }
}

/// The photo if there's one we can read, else the initials.
fn picture(svg: &SvgRenderer, photo: Option<&[u8]>, aci: &str, name: &str) -> Option<image::RgbaImage> {
    photo.and_then(|p| round_photo(svg, p)).or_else(|| initials_image(svg, aci, name))
}

pub(super) fn png(img: &image::RgbaImage) -> Vec<u8> {
    guild_core::png::encode_rgba(img.width(), img.height(), img.as_raw())
}

/// The photo's middle square, scaled to `SIDE` and cut round.
fn round_photo(svg: &SvgRenderer, bytes: &[u8]) -> Option<image::RgbaImage> {
    let format = crate::media::image_format(bytes)?;
    let img = rgba(Image::from_bytes(format, bytes.to_vec()).to_image_data(svg.clone()).ok()?)?;
    let (w, h) = img.dimensions();
    let side = w.min(h);
    if side == 0 {
        return None;
    }
    let square = image::imageops::crop_imm(&img, (w - side) / 2, (h - side) / 2, side, side).to_image();
    let mut out = image::imageops::resize(&square, SIDE, SIDE, image::imageops::FilterType::Triangle);
    let r = SIDE as f32 / 2.0;
    for (x, y, p) in out.enumerate_pixels_mut() {
        // Coverage of the circle, so its edge is smooth.
        let d = ((x as f32 + 0.5 - r).powi(2) + (y as f32 + 0.5 - r).powi(2)).sqrt();
        p.0[3] = (p.0[3] as f32 * (r - d + 0.5).clamp(0.0, 1.0)).round() as u8;
    }
    Some(out)
}

/// The in-app avatar: initials, white and bold, on the account's colour.
fn initials_image(svg: &SvgRenderer, aci: &str, name: &str) -> Option<image::RgbaImage> {
    let c = avatar_color(aci);
    let hex = |v: f32| (v * 255.0).round() as u8;
    let half = SIDE / 2;
    // `initials` gives letters and digits, an emoji or "?": nothing to escape.
    let doc = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{SIDE}" height="{SIDE}"><circle cx="{half}" cy="{half}" r="{half}" fill="#{:02x}{:02x}{:02x}"/><text x="{half}" y="{half}" dy="0.35em" text-anchor="middle" font-family="sans-serif" font-weight="bold" font-size="{}" fill="#ffffff">{}</text></svg>"##,
        hex(c.r),
        hex(c.g),
        hex(c.b),
        SIDE * 42 / 100,
        initials(name)
    );
    let tree = svg.parse_svg(doc.as_bytes()).ok()?;
    let side = DevicePixels(SIDE as i32);
    rgba(svg.render_parsed(&tree, SvgSize::ExactSize(size(side, side))).ok()?)
}

/// GPUI's decoded image (BGRA, first frame) as RGBA.
fn rgba(img: Arc<RenderImage>) -> Option<image::RgbaImage> {
    let s = img.size(0);
    let mut px = img.as_bytes(0)?.to_vec();
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    image::RgbaImage::from_raw(s.width.0 as u32, s.height.0 as u32, px)
}

/// notification-photos in our cache folder (on a Mac,
/// ~/Library/Caches/signal-guilds), ours alone.
pub(super) fn dir() -> Option<PathBuf> {
    let d = crate::places::cache_root().join("notification-photos");
    std::fs::create_dir_all(&d).ok()?;
    #[cfg(unix)]
    std::fs::set_permissions(&d, std::os::unix::fs::PermissionsExt::from_mode(0o700)).ok()?;
    Some(d)
}

/// Write one notification's picture, clearing out stale ones first.
pub(super) fn write(png: &[u8]) -> Option<PathBuf> {
    write_in(&dir()?, png).inspect_err(|e| tracing::warn!("notification picture: {e}")).ok()
}

fn write_in(dir: &Path, png: &[u8]) -> std::io::Result<PathBuf> {
    sweep(dir, STALE);
    write_new(dir, png)
}

/// Write one, leaving the others be.
pub(super) fn write_new(dir: &Path, png: &[u8]) -> std::io::Result<PathBuf> {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    // One file per notification (macOS takes it); one copy runs per
    // account, so the process id keeps theirs apart.
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = dir.join(format!("{}-{}-{n}.png", std::process::id(), super::now_ms()));
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    open.open(&path)?.write_all(png)?;
    Ok(path)
}

/// Delete pictures older than `age`.
fn sweep(dir: &Path, age: Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > age);
        if old && e.path().extension().is_some_and(|x| x == "png") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// At start: what an earlier run left.
pub(super) fn sweep_stale() {
    if let Some(d) = dir() {
        sweep(&d, STALE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn svg() -> SvgRenderer {
        SvgRenderer::new(Arc::new(()))
    }

    fn decode(png: &[u8]) -> image::RgbaImage {
        image::load_from_memory_with_format(png, image::ImageFormat::Png).unwrap().to_rgba8()
    }

    fn drawn_png(photo: Option<&[u8]>, aci: &str, name: &str) -> Vec<u8> {
        png(&picture(&svg(), photo, aci, name).unwrap())
    }

    fn color_of(aci: &str) -> [u8; 3] {
        let c = avatar_color(aci);
        [c.r, c.g, c.b].map(|v| (v * 255.0).round() as u8)
    }

    fn near(a: [u8; 4], b: [u8; 3]) -> bool {
        a[3] == 255 && a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 2)
    }

    #[test]
    fn without_a_photo_its_their_initials_on_their_colour() {
        let img = decode(&drawn_png(None, "aci-ada", "Ada Lovelace"));
        assert_eq!(img.dimensions(), (SIDE, SIDE));
        assert_eq!(img.get_pixel(1, 1).0[3], 0, "round: the corners are clear");
        assert!(near(img.get_pixel(12, SIDE / 2).0, color_of("aci-ada")), "{:?}", img.get_pixel(12, SIDE / 2));
        // The letters: white in the middle band.
        let white = (SIDE / 4..SIDE * 3 / 4).flat_map(|x| (SIDE / 3..SIDE * 2 / 3).map(move |y| (x, y))).filter(|&(x, y)| near(img.get_pixel(x, y).0, [255, 255, 255])).count();
        assert!(white > 100, "initials drawn ({white} white pixels)");
    }

    #[test]
    fn a_photo_is_cropped_square_and_round() {
        // 200 × 100: red on the left, blue on the right. The middle square
        // is half of each.
        let (w, h) = (200u32, 100u32);
        let px: Vec<u8> = (0..w * h).flat_map(|i| if i % w < w / 2 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }).collect();
        let photo = guild_core::png::encode_rgba(w, h, &px);
        let img = decode(&drawn_png(Some(&photo), "aci-ada", "Ada"));
        assert_eq!(img.dimensions(), (SIDE, SIDE));
        assert!(near(img.get_pixel(SIDE / 4, SIDE / 2).0, [255, 0, 0]));
        assert!(near(img.get_pixel(SIDE * 3 / 4, SIDE / 2).0, [0, 0, 255]));
        assert_eq!(img.get_pixel(0, 0).0[3], 0);
        assert_eq!(img.get_pixel(SIDE - 1, SIDE - 1).0[3], 0);
    }

    /// A bridged Discord author's notification (the demo's Dee) shows the
    /// picture the bridge sent, fetched as an attachment, not the photo of
    /// the account that posted it.
    #[test]
    fn a_bridged_author_shows_their_own_picture() {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let demo = guild_core::demo::start(None, false).await.unwrap();
            let you = &demo.you;
            let general = you.channels(demo.server.as_str()).categories.into_iter().flat_map(|c| c.channels).find(|c| c.name == "general").unwrap().group;
            let general = guild_core::client::group_id(&general).unwrap();
            let dee = || you.messages(&general, 50, None).into_iter().find(|m| m.webhook.is_some() && m.webhook_avatar.is_some());
            let start = std::time::Instant::now();
            while dee().is_none() && start.elapsed() < crate::test_wait::WAIT {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let m = dee().expect("the demo's bridged author, with a picture");
            let got = sender_photo(you, &m.author, m.webhook_avatar.as_ref()).await;
            assert_eq!(got.as_deref(), Some(guild_core::demo::bridged_picture().as_slice()));
            // Drawn round: the face's yellow in the middle, not the initials.
            let img = decode(&drawn_png(got.as_deref(), &m.author, "Dee"));
            assert!(near(img.get_pixel(SIDE / 2, SIDE / 2).0, [0xFF, 0xC5, 0x3D]), "{:?}", img.get_pixel(SIDE / 2, SIDE / 2));
            assert_eq!(img.get_pixel(1, 1).0[3], 0);
            // A member's post still asks for their profile photo.
            let ada = sender_photo(you, &demo.bots[0].me().0, None).await;
            assert!(ada.as_deref() == Some(guild_core::demo::faces::portrait("Ada").as_slice()), "Ada's own, {:?} bytes", ada.map(|p| p.len()));
            let linus = you.contacts().await.into_iter().find(|p| p.name == "Linus").unwrap().aci;
            assert!(sender_photo(you, &linus.0, None).await.is_none(), "Linus has no photo in the demo");
        });
    }

    #[test]
    fn a_photo_we_cant_read_gives_the_initials() {
        let img = decode(&drawn_png(Some(b"\xFF\xD8\xFFnot really a jpeg"), "aci-sam", "Sam"));
        assert!(near(img.get_pixel(12, SIDE / 2).0, color_of("aci-sam")));
    }

    #[test]
    fn pictures_are_private_and_stale_ones_go() {
        let dir = std::env::temp_dir().join(format!("sg-notify-photos-{}-{}", std::process::id(), super::super::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = write_in(&dir, b"png").unwrap();
        let b = write_in(&dir, b"png").unwrap();
        assert_ne!(a, b, "one file per notification");
        assert_eq!(std::fs::read(&a).unwrap(), b"png");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&a).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let other = dir.join("notes.txt");
        std::fs::write(&other, "not ours").unwrap();
        sweep(&dir, STALE);
        assert!(a.exists() && b.exists(), "fresh ones stay");
        std::thread::sleep(Duration::from_millis(20));
        sweep(&dir, Duration::from_millis(1));
        assert!(!a.exists() && !b.exists(), "stale ones go");
        assert!(other.exists(), "only our pictures");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
