//! The demo's two clips (see DESIGN.md, Videos and GIFs), made once by
//! `assets/demo/make-clips.swift` and checked in (no encoder at build
//! time): a short video, and a GIF as Signal sends one, a looping silent
//! MP4. Neither has sound, so nothing that plays them in a test or a
//! screenshot reaches a speaker.

use crate::client::Client;
use crate::ids::GroupId;
use std::path::Path;

/// 4 s, 480×270: a moon crossing a night sky while an owl watches.
pub const FLIGHT: &[u8] = include_bytes!("../../assets/demo/owl-flight.mp4");
pub const FLIGHT_NAME: &str = "owl-flight.mp4";
pub const FLIGHT_SIZE: (u32, u32) = (480, 270);

/// 2 s, 240×240: an owl that blinks, looped.
pub const BLINK: &[u8] = include_bytes!("../../assets/demo/owl-blink.mp4");
pub const BLINK_NAME: &str = "owl-blink.mp4";

/// `video_from` posts the video with a caption, then `gif_from` the GIF,
/// in `group`; the files are written to `dir` for sending and taken away
/// after.
pub async fn post(video_from: &Client, gif_from: &Client, group: &GroupId, dir: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir)?;
    let video = dir.join(FLIGHT_NAME);
    std::fs::write(&video, FLIGHT)?;
    let r = video_from.send_attachment(group, &video.to_string_lossy(), "moonrise from the owl cam 🌕").await;
    let _ = std::fs::remove_file(&video);
    r?;
    let gif = dir.join(BLINK_NAME);
    std::fs::write(&gif, BLINK)?;
    let r = gif_from.send_gif_file(group, &gif.to_string_lossy()).await;
    let _ = std::fs::remove_file(&gif);
    r?;
    Ok(())
}
