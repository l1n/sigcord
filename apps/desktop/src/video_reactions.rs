//! Reactions drawn into our own video, as Google Meet does (a 1:1 call has
//! no reactions of its own, unlike a group call's): an emoji floats up from
//! the bottom of the picture and fades, for 2.5 s. It's in the pixels we
//! send, so whoever we call sees it in any app, and our preview shows it
//! too. The emoji is Twemoji's PNG, never a font.
//!
//! The drawing and what's live are the guild-video-reactions crate's, which
//! the iPhone draws with too (through guild-ffi). Here: our frames' formats
//! (guild-core's), and Twemoji's pictures by emoji. [`Overlay`] is shared
//! with the threads our frames come from (see `app/video.rs`).

use guild_core::calls::PixelFormat;
use guild_video_reactions::{self as shared, Sprite};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// A frame to draw into: `px` laid out as `format` says, tightly packed
/// (NV12's and I420's chroma rounded up for odd sizes). `full_range`: YUV
/// in 0–255 (else video range, 16–235).
pub struct Frame<'a> {
    pub w: usize,
    pub h: usize,
    pub format: PixelFormat,
    pub full_range: bool,
    pub px: &'a mut [u8],
}

impl<'a> Frame<'a> {
    fn shared(self) -> shared::Frame<'a> {
        let format = match self.format {
            PixelFormat::Rgba => shared::PixelFormat::Rgba,
            PixelFormat::Bgra => shared::PixelFormat::Bgra,
            PixelFormat::I420 => shared::PixelFormat::I420,
            PixelFormat::Nv12 => shared::PixelFormat::Nv12,
        };
        shared::Frame { w: self.w, h: self.h, format, full_range: self.full_range, px: self.px }
    }
}

/// What's floating up our video now, and the pictures read so far.
#[derive(Default)]
pub struct Overlay {
    live: shared::Overlay,
    sprites: Mutex<HashMap<String, Option<Arc<Sprite>>>>,
}

impl Overlay {
    /// Float `emoji` up our video; false if there's no picture for it.
    pub fn add(&self, emoji: &str) -> bool {
        match self.sprite(emoji) {
            Some(s) => {
                self.live.add_sprite(s, Instant::now());
                true
            }
            None => false,
        }
    }

    /// Whether any is floating up now.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn showing(&self) -> bool {
        self.live.showing(Instant::now())
    }

    pub fn clear(&self) {
        self.live.clear();
    }

    /// Draw what's live into `frame` (nothing to do: untouched); true if
    /// anything was drawn.
    pub fn paint(&self, frame: Frame<'_>) -> bool {
        self.live.paint_at(frame.shared(), Instant::now())
    }

    /// `emoji`'s Twemoji picture, read once.
    fn sprite(&self, emoji: &str) -> Option<Arc<Sprite>> {
        let mut cache = self.sprites.lock().unwrap();
        cache
            .entry(emoji.to_string())
            .or_insert_with(|| {
                let dir = crate::twemoji::dir()?;
                let s = guild_core::emoji::twemoji_files(emoji).iter().find_map(|f| std::fs::read(dir.join(f)).ok()).and_then(|b| Sprite::from_png(&b));
                if s.is_none() {
                    tracing::warn!("no Twemoji picture for a video reaction");
                }
                s.map(Arc::new)
            })
            .clone()
    }
}

// The drawing's own tests are the crate's.
#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn our_formats_reach_the_drawing() {
        let o = Overlay::default();
        let px: Vec<u8> = (0..16 * 16).flat_map(|_| [255, 0, 0, 255]).collect();
        o.live.add_sprite(Arc::new(Sprite::from_rgba(16, 16, &px).unwrap()), Instant::now() - std::time::Duration::from_millis(500));
        let (w, h) = (64, 48);
        // Red comes out in each format's own order, or as its luma.
        let mut seen = vec![];
        for (format, full_range, len) in
            [(PixelFormat::Rgba, true, w * h * 4), (PixelFormat::Bgra, true, w * h * 4), (PixelFormat::Nv12, true, w * h * 3 / 2), (PixelFormat::I420, false, w * h * 3 / 2)]
        {
            let mut px = vec![0u8; len];
            assert!(o.paint(Frame { w, h, format, full_range, px: &mut px }), "{format:?}");
            let strongest = match format {
                PixelFormat::Rgba | PixelFormat::Bgra => px.chunks_exact(4).map(|p| [p[0], p[1], p[2]]).max_by_key(|p| p[0] as u32 + p[2] as u32).unwrap(),
                _ => [*px[..w * h].iter().max().unwrap(), 0, 0],
            };
            seen.push(strongest);
        }
        assert_eq!(seen, [[255, 0, 0], [0, 0, 255], [76, 0, 0], [81, 0, 0]]);
        o.clear();
        assert!(!o.paint(Frame { w, h, format: PixelFormat::Rgba, full_range: true, px: &mut vec![0u8; w * h * 4] }));
    }

    #[test]
    fn the_reaction_bar_has_its_pictures() {
        // Twemoji comes from scripts/fetch-twemoji.sh: nothing to check without it.
        if crate::twemoji::dir().is_none() {
            return;
        }
        let o = Overlay::default();
        for e in ["👍", "❤️", "😂", "😮", "🎉", "👏"] {
            assert!(o.add(e), "{e}");
        }
        let s = o.sprite("👍").unwrap();
        assert_eq!(s.size(), (72, 72));
        assert!(s.pixels().chunks_exact(4).any(|p| p[3] == 255));
        assert!(!o.add("not an emoji"));
    }
}
