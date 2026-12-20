//! The demo's stories (see DESIGN.md, Stories): Ada's and Grace's to
//! their connections, Linus's to Family, and one of ours from our phone
//! that Ada and Grace have seen. Their times are spread over the last few
//! hours, so the list shows Signal's order and ages.

use crate::backend::{Attachment, Backend, LinkPreview};
use crate::client::Client;
use crate::ids::GroupId;
use crate::mock::{MockBackend, MockNetwork};
use crate::stories::*;
use std::time::Duration;

const MIN: u64 = 60_000;

fn text(text: &str, style: TextStyle, background: Background) -> StoryContent {
    StoryContent { body: StoryBody::Text(TextStory { text: text.into(), style, background, ..Default::default() }), allows_replies: true }
}

fn file(attachment: Attachment, caption: &str) -> StoryContent {
    StoryContent { body: StoryBody::File { attachment, caption: caption.into(), ranges: vec![] }, allows_replies: true }
}

/// A made-up photo, portrait as phones take them: a night sky (or with
/// `dawn`, a sunrise) over hills, with a moon or sun.
pub fn sky_picture(dawn: bool) -> Vec<u8> {
    const W: u32 = 360;
    const H: u32 = 640;
    let (top, bottom, disc, hills): ([f32; 3], [f32; 3], [u8; 3], [u8; 3]) = if dawn {
        ([0x2C as f32, 0x3E as f32, 0x7A as f32], [0xFF as f32, 0xB0 as f32, 0x6A as f32], [0xFF, 0xE0, 0x8A], [0x3B, 0x2A, 0x3F])
    } else {
        ([0x0B as f32, 0x10 as f32, 0x2A as f32], [0x3A as f32, 0x3F as f32, 0x7A as f32], [0xF4, 0xEE, 0xD0], [0x12, 0x16, 0x22])
    };
    let mut px = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        for x in 0..W {
            let t = y as f32 / H as f32;
            let mut c: [u8; 3] = std::array::from_fn(|i| (top[i] * (1. - t) + bottom[i] * t) as u8);
            let (dx, dy) = (x as f32 - 250., y as f32 - if dawn { 430. } else { 170. });
            if (dx * dx + dy * dy).sqrt() < 42. {
                c = disc;
            } else if !dawn && (x * 7919 + y * 104_729) % 997 == 0 {
                c = [0xFF, 0xFF, 0xFF];
            }
            let fx = x as f32 / W as f32;
            let ridge = H as f32 * (0.74 + 0.05 * (fx * 7.).sin() + 0.03 * (fx * 17. + 1.).sin());
            if y as f32 > ridge {
                c = hills;
            }
            let i = ((y * W + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    crate::png::encode_rgba(W, H, &px)
}

fn picture(net: &MockNetwork, dawn: bool) -> Attachment {
    Attachment { width: 360, height: 640, ..net.put_attachment(sky_picture(dawn), "image/png") }
}

/// Posts the demo's stories. Returns ours (from our phone), which Grace's
/// phone then answers.
pub async fn populate(net: &MockNetwork, (you, you_b): (&Client, &MockBackend), [(ada, ada_b), (grace, grace_b)]: [(&Client, &MockBackend); 2], linus: &MockBackend, family: &GroupId) -> u64 {
    let now = crate::now_ms();
    let everyone = [you.me(), ada.me(), grace.me(), linus.me()];
    let to = |who: &MockBackend| everyone.iter().filter(|a| **a != who.me()).cloned().collect::<Vec<_>>();
    let b = backgrounds();

    net.story(ada_b, &to(ada_b), None, now - 5 * 60 * MIN, text("2am build party tonight. who's in? 🦉", TextStyle::Regular, b[6].clone()));
    net.story(ada_b, &to(ada_b), None, now - 40 * MIN, file(picture(net, false), "the moon over the bay tonight"));
    let preview = LinkPreview { url: "https://example.org/owls".into(), title: "How owls see in the dark".into(), description: "Big eyes, many rods".into(), image: None };
    let link = TextStory { text: "the talk I mentioned".into(), style: TextStyle::Script, background: b[4].clone(), preview: Some(preview), ..Default::default() };
    net.story(grace_b, &to(grace_b), None, now - 2 * 60 * MIN, StoryContent { body: StoryBody::Text(link), allows_replies: true });
    let (w, h) = super::clips::FLIGHT_SIZE;
    let video = Attachment { width: w, height: h, file_name: Some(super::clips::FLIGHT_NAME.into()), ..net.put_attachment(super::clips::FLIGHT.to_vec(), "video/mp4") };
    net.story(grace_b, &to(grace_b), None, now - 20 * MIN, file(video, ""));
    net.story(linus, &[], Some(*family), now - 60 * MIN, text("sunday: lasagna. bring dessert 🍰", TextStyle::Serif, b[2].clone()));

    // Ours, from our phone, which Ada and Grace have seen (they talk with
    // us, so we're among their connections).
    if let Some(dm) = crate::ids::dm_group(&you.me()) {
        for c in [ada, grace] {
            let _ = c.answer_request(&dm, crate::backend::RequestAnswer::Accept).await;
        }
    }
    let ours = now - 3 * 60 * MIN;
    net.story(you_b, &to(you_b), None, ours, file(picture(net, true), "sunrise from the roof"));
    let mine = StoryRef { author: you.me(), sent_at: ours };
    for c in [ada, grace] {
        let got = wait(|| c.stories().rows.iter().any(|r| r.stories.iter().any(|s| s.sent_at == ours))).await;
        if got {
            c.view_story(&mine);
        }
    }
    // Family's story, seen already on our phone: its row goes last.
    let _ = wait(|| you.stories().rows.iter().any(|r| r.chat == *family)).await;
    net.viewed_sync(you_b, &[(linus.me(), now - 60 * MIN)]);
    ours
}

async fn wait(f: impl Fn() -> bool) -> bool {
    for _ in 0..100 {
        if f() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}
