//! The player on Linux and Windows: core's (guild_core::video_play), which
//! decodes the same files the same way on both. What's here is what the
//! system has a part in: its pictures as GPUI's images, and the sound
//! output (sound/stream.rs).
//!
//! GPUI's `surface()` takes only a Mac's buffers, so each picture is an
//! image of its own, uploaded once and let go with the next (GPUI's atlas
//! drops an image once nothing holds it).

use super::{Opts, Probe, Status};
use gpui_kit::RenderImage;
use guild_core::video_play::{self, Picture};
use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;

pub type Frame = Arc<RenderImage>;

pub struct Player {
    core: video_play::Player,
    /// The newest picture, kept to draw again until the next.
    frame: RefCell<Option<Frame>>,
}

impl Player {
    /// Open `path` (paused). It's read on a thread of its own: `status`
    /// says when it's ready, or that it can't play.
    pub fn open(path: &Path, opts: Opts) -> Result<Player, String> {
        let core = video_play::Player::open(path, opts, Some(Box::new(crate::sound::stream::open)));
        Ok(Player { core, frame: RefCell::new(None) })
    }

    pub fn play(&self) {
        self.core.play()
    }

    pub fn pause(&self) {
        self.core.pause()
    }

    pub fn seek(&self, secs: f64) {
        self.core.seek(secs)
    }

    pub fn set_muted(&self, on: bool) {
        self.core.set_muted(on)
    }

    pub fn status(&self) -> Status {
        self.core.status()
    }

    /// Core's starts over by itself.
    pub fn tick(&self) {}

    /// The picture to draw now: a new one if it's come, else the last.
    pub fn frame(&self) -> Option<Frame> {
        if let Some(new) = self.core.picture().and_then(image) {
            *self.frame.borrow_mut() = Some(new);
        }
        self.frame.borrow().clone()
    }

    /// There's something to draw that `frame` hasn't given yet.
    pub fn waiting(&self) -> bool {
        self.core.waiting()
    }

    /// Why it can't play, in core's words, once it has failed.
    pub fn why(&self) -> Option<String> {
        self.core.why().map(|w| w.say())
    }

    /// Why a video with sound plays without it, in core's words.
    pub fn silent(&self) -> Option<String> {
        self.core.silent()
    }
}

/// GPUI's image of a picture: both are BGRA, so no copy.
fn image(p: Picture) -> Option<Frame> {
    let buf = image::RgbaImage::from_raw(p.w, p.h, p.bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buf)])))
}

/// Read a video file: its upright size, length and first frame, the frame
/// fitted inside `max` pixels, or why it can't play in core's words. It
/// decodes, so not on the UI thread.
pub fn probe(path: &Path, max: (u32, u32)) -> Result<Probe, String> {
    video_play::probe(path, max).map_err(|w| w.say())
}
