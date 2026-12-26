//! The squares of a chat's pictures: each decoded once, small, off the
//! UI's thread. Whole ones (the chat's, `attachment_image`) would keep some
//! 8 MB each for as long as the app runs, and there can be thousands here.
//! Those not drawn lately go past a budget, and all of them with the list.

use super::*;

/// A square's side on a 2× screen, about.
const SIDE: u32 = 270;
/// How many are kept: about 80 MB, several screens' worth.
const KEEP: usize = 280;

#[derive(Clone)]
pub(super) enum Thumb {
    Ready(Arc<gpui_kit::RenderImage>),
    /// Not a picture we can draw.
    No,
    /// Asked for again then, as a chat's picture is.
    Failed { times: u32, until: Instant },
}

#[derive(Default)]
pub(super) struct Thumbs {
    /// With when it was last drawn, counted in draws.
    made: HashMap<String, (Thumb, u64)>,
    asked: HashSet<String>,
    draws: u64,
}

impl Thumbs {
    pub(super) fn clear(&mut self, cx: &mut Context<GuildApp>) {
        for (_, (t, _)) in self.made.drain() {
            if let Thumb::Ready(p) = t {
                cx.drop_image(p, None);
            }
        }
    }

    /// How many are pictures to draw.
    #[cfg(test)]
    pub(super) fn ready(&self) -> usize {
        self.made.values().filter(|(t, _)| matches!(t, Thumb::Ready(_))).count()
    }

    /// Those drawn longest ago go; a screen's worth is far below the budget.
    fn trim(&mut self, cx: &mut Context<GuildApp>) {
        while self.made.len() > KEEP {
            let Some(k) = self.made.iter().min_by_key(|(_, (_, at))| *at).map(|(k, _)| k.clone()) else { return };
            if let Some((Thumb::Ready(p), _)) = self.made.remove(&k) {
                cx.drop_image(p, None);
            }
        }
    }
}

/// The first frame, shown the right way up, no bigger than its square
/// needs, as GPUI draws one (BGRA).
fn small(bytes: &[u8]) -> Option<image::RgbaImage> {
    use image::ImageDecoder as _;
    let mut decoder = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let turned = decoder.orientation().ok()?;
    let mut picture = image::DynamicImage::from_decoder(decoder).ok()?;
    let (w, h) = (picture.width().max(1), picture.height().max(1));
    // To cover the square, not to fit in it; one very long and thin keeps
    // to a sensible size.
    let by = (SIDE as f32 / w.min(h) as f32).min(4. * SIDE as f32 / w.max(h) as f32);
    if by < 1. {
        picture = picture.thumbnail_exact(((w as f32 * by) as u32).max(1), ((h as f32 * by) as u32).max(1));
    }
    picture.apply_orientation(turned);
    let mut px = picture.into_rgba8();
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    Some(px)
}

impl GuildApp {
    /// A picture's square, fetched and made when first drawn.
    pub(super) fn media_thumb(&mut self, a: &Attachment, cx: &mut Context<Self>) -> Option<Thumb> {
        let now = cx.background_executor().now();
        let m = self.chat_media.as_mut()?;
        m.thumbs.draws += 1;
        let draws = m.thumbs.draws;
        let had = m.thumbs.made.get_mut(&a.id).map(|(t, at)| {
            *at = draws;
            t.clone()
        });
        let times = match &had {
            Some(Thumb::Failed { times, until }) if *until <= now => *times,
            Some(_) => return had,
            None => 0,
        };
        if !m.thumbs.asked.insert(a.id.clone()) {
            return had;
        }
        let (key, bytes) = (a.id.clone(), self.att_bytes(&AttSrc::Remote(a.clone())));
        cx.spawn(async move |this, cx| {
            let got = bytes.await.map_err(|e| e.to_string()).and_then(|r| r);
            let (thumb, wait) = match got {
                Ok(b) => {
                    let made = cx.background_executor().spawn(async move { small(&b) }).await;
                    (made.map_or(Thumb::No, |p| Thumb::Ready(Arc::new(gpui_kit::RenderImage::new(vec![image::Frame::new(p)])))), None)
                }
                Err(e) => {
                    tracing::warn!("attachment fetch failed: {e}");
                    let wait = picture_wait(times + 1);
                    (Thumb::Failed { times: times + 1, until: cx.background_executor().now() + wait }, Some(wait))
                }
            };
            let _ = this.update(cx, |this, cx| {
                // Closed since, or another tab: nothing to keep it in.
                let Some(m) = this.chat_media.as_mut() else { return };
                if !m.thumbs.asked.remove(&key) {
                    return;
                }
                m.thumbs.made.insert(key, (thumb, draws));
                m.thumbs.trim(cx);
                cx.notify();
            });
            // Drawn then, if it's still on screen, it's asked for again.
            if let Some(wait) = wait {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
        had
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(vec![]);
        image::RgbaImage::from_pixel(w, h, image::Rgba([200, 10, 30, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_square_is_small_and_covers() {
        let p = small(&png(1600, 1200)).unwrap();
        assert_eq!(p.dimensions(), (360, 270));
        assert_eq!(p.get_pixel(5, 5).0, [30, 10, 200, 255], "BGRA");
        assert_eq!(small(&png(100, 50)).unwrap().dimensions(), (100, 50), "never enlarged");
        assert_eq!(small(&png(4000, 40)).unwrap().dimensions(), (1080, 10), "a long one");
        assert!(small(b"not a picture").is_none());
    }
}
