//! The demo's two clips (see DESIGN.md, Videos and GIFs), made once by
//! `assets/demo/make-clips.swift` and checked in (no encoder at build
//! time): a short video, and a GIF as Signal sends one, a looping silent
//! MP4. Neither has sound, so nothing that plays them in a test or a
//! screenshot reaches a speaker. They're also the videos of an invented
//! account's two posts, shared as links (docs/design/card-videos.md).

use crate::backend::{Attachment, Backend as _, LinkPreview, OutgoingMessage, Quote};
use crate::client::Client;
use crate::forward::Picture;
use crate::ids::GroupId;
use crate::mock::{MockBackend, MockNetwork};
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

/// The link of the invented account's post with the video, and of the one
/// with the GIF.
pub fn post_link(gif: bool) -> String {
    format!("https://fixupx.com/owl_cam/status/100000000000000000{}", if gif { 2 } else { 1 })
}

/// What the site of those links says of them, and their files: whoever
/// shares one in the demo has its video in the card.
pub fn post_site(net: &MockNetwork) {
    for (gif, clip, (w, h)) in [(false, FLIGHT, FLIGHT_SIZE), (true, BLINK, (240, 240))] {
        let file = format!("https://video.twimg.com/{}/{w}x{h}/owl.mp4", if gif { "tweet_video" } else { "amplify_video" });
        let link = post_link(gif);
        let said = serde_json::json!({"tweet": {
            "id": link.rsplit('/').next(), "text": "Moonrise from the owl cam", "author": {"name": "Owl Cam", "screen_name": "owl_cam"}, "possibly_sensitive": false,
            "media": {"videos": [{"type": if gif { "gif" } else { "video" }, "width": w, "height": h, "duration": 4.0,
                "formats": [{"url": file, "container": "mp4", "codec": "h264", "bitrate": 832_000}]}]},
        }});
        net.set_http(&link.replace("https://fixupx.com/", "https://api.fxtwitter.com/"), said.to_string().into_bytes());
        net.set_http(&file, clip.to_vec());
    }
}

/// `from` shares one of those posts, as an app that asks the site sends
/// it: the words with the card and its still, then the video in it.
/// `dir`: see [`post`]. When the words were sent.
pub async fn share_post(from: &MockBackend, group: &GroupId, gif: bool, dir: &Path) -> anyhow::Result<u64> {
    let (clip, (w, h)) = if gif { (BLINK, (240, 240)) } else { (FLIGHT, FLIGHT_SIZE) };
    let still = Picture { id: "still".into(), content_type: "image/png".into(), bytes: night(w, h), width: w, height: h };
    let url = post_link(gif);
    let card = LinkPreview {
        url: url.clone(),
        title: "Owl Cam (@owl_cam)".into(),
        description: if gif { "Good evening." } else { "Moonrise from the owl cam, and somebody came to look." }.into(),
        image: Some(Attachment { id: still.id.clone(), ..Default::default() }),
    };
    let body = format!("{} {url}", if gif { "mood" } else { "look who's up" });
    let at = from.send(group, OutgoingMessage { body: body.clone(), previews: vec![card], pictures: vec![still], ..Default::default() }).await?;
    std::fs::create_dir_all(dir)?;
    let file = dir.join(crate::card_video::file_name(&url, "x", "owl_cam"));
    std::fs::write(&file, crate::clean_media::clean(clip.to_vec()).map_err(|e| anyhow::anyhow!("{e}"))?)?;
    let quote = Quote { author: from.me(), sent_at: at, text: body, ranges: vec![], group: None };
    let sent_at = Some(crate::card_video::video_at(at));
    let r = from.send(group, OutgoingMessage { quote: Some(quote), attachments: vec![file.to_string_lossy().into_owned()], gif, sent_at, ..Default::default() }).await;
    let _ = std::fs::remove_file(&file);
    r?;
    Ok(at)
}

/// A still for them: the moon over a dark hill.
fn night(w: u32, h: u32) -> Vec<u8> {
    let (fw, fh) = (w as f32, h as f32);
    let px = |x: u32, y: u32| {
        let (x, y) = (x as f32, y as f32);
        let moon = (x - fw * 0.7).hypot(y - fh * 0.3) < fh * 0.12;
        let hill = y > fh * 0.8 - (x / fw * 3.0).sin() * fh * 0.1;
        if moon { [0xF4, 0xEB, 0xC8, 0xFF] } else if hill { [0x12, 0x18, 0x24, 0xFF] } else { [0x1C, 0x2A + (y / fh * 40.0) as u8, 0x58, 0xFF] }
    };
    crate::png::encode_rgba(w, h, &(0..h).flat_map(|y| (0..w).flat_map(move |x| px(x, y))).collect::<Vec<u8>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the demo's posts say is read as a real one's is, and what
    /// `share_post` sends is a card with its video.
    #[tokio::test]
    async fn a_shared_post_has_its_video_in_the_card() {
        let net = MockNetwork::new();
        let (owl, moth) = (net.account("Owl"), net.account("Moth"));
        let you = Client::start(std::sync::Arc::new(moth.clone()), Default::default()).await;
        let g = owl.create_group("Cam", "", &[moth.me()]).await.unwrap().id;
        let dir = std::env::temp_dir().join(format!("sg-clips-{}", uuid::Uuid::new_v4().simple()));
        for gif in [false, true] {
            let at = share_post(&owl, &g, gif, &dir).await.unwrap();
            let card = || you.messages(&g, 9, None).into_iter().find(|m| m.sent_at == at).and_then(|m| m.card_video);
            for _ in 0..500 {
                if card().is_some() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            assert_eq!(card().expect("in the card").attachments[0].gif, gif);
        }
        post_site(&net);
        let _ = std::fs::remove_dir(&dir);
        for gif in [false, true] {
            let link = crate::card_video::posts::Link::of(&post_link(gif)).unwrap();
            let said = owl.http_get(&link.ask().unwrap(), 1 << 20).await.unwrap();
            let video = link.read(&said).and_then(|p| p.playable().cloned()).expect("a video");
            assert_eq!(video.gif, gif);
            assert!(owl.http_file(&video.files[0], crate::card_video::MAX_BYTES).await.unwrap().is_some());
        }
    }
}
