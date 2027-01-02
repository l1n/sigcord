use super::posts::{Link, Post, Site, Video};
use super::*;
use crate::backend::{LinkPreview, Quote};
use crate::ids::Aci;

// What the two sites answer, with a post nobody wrote.
const FX: &str = include_str!("fx.json");
const VX: &str = include_str!("vx.json");
const LINK: &str = "https://fixupx.com/owl_county_parks/status/1000000000000000021";

fn link(url: &str) -> Link {
    Link::of(url).unwrap()
}

#[test]
fn links_to_posts() {
    for (url, site, user, id) in [
        ("https://x.com/owls/status/21", Site::X, "owls", "21"),
        ("https://twitter.com/owls/status/21?s=20&t=abc", Site::X, "owls", "21"),
        ("https://mobile.twitter.com/owls/statuses/21/photo/1", Site::X, "owls", "21"),
        ("https://x.com/i/web/status/21", Site::X, "i", "21"),
        ("http://www.fxtwitter.com/owls/status/21/en", Site::Fx, "owls", "21"),
        ("https://FixupX.com/i/status/21#m", Site::Fx, "i", "21"),
        ("https://vxtwitter.com/owls/status/21/", Site::Vx, "owls", "21"),
        ("https://fixvx.com/owls/status/21/video/1", Site::Vx, "owls", "21"),
    ] {
        assert_eq!(Link::of(url), Some(Link { site, user: user.into(), id: id.into() }), "{url}");
    }
    for url in [
        "https://x.com/owls",
        "https://x.com/owls/status/",
        "https://x.com/owls/status/21a",
        "https://x.com/owls/status/123456789012345678901",
        "https://x.com/owls/likes/21",
        "https://x.com/o%2Fwls/status/21",
        "https://x.com/../status/21",
        "https://x.com@evil.example/owls/status/21",
        "https://x.com.evil.example/owls/status/21",
        "https://notx.com/owls/status/21",
        "ftp://x.com/owls/status/21",
        "x.com/owls/status/21",
        "",
    ] {
        assert_eq!(Link::of(url), None, "{url}");
    }
}

/// Who shares a link is told to nobody the link doesn't name.
#[test]
fn only_the_links_own_site_is_asked() {
    assert_eq!(link("https://x.com/owls/status/21").ask(), None);
    assert_eq!(link("https://twitter.com/owls/status/21").ask(), None);
    assert_eq!(link("https://fxtwitter.com/owls/status/21").ask().as_deref(), Some("https://api.fxtwitter.com/owls/status/21"));
    assert_eq!(link("https://fixvx.com/owls/status/21").ask().as_deref(), Some("https://api.vxtwitter.com/owls/status/21"));
    for url in ["https://fixupx.com/owls/status/21", "https://vxtwitter.com/i/status/21"] {
        assert!(allowed(&link(url).ask().unwrap()), "{url}");
    }
}

#[test]
fn only_known_places_are_asked() {
    for url in ["https://video.twimg.com/a.mp4", "https://pbs.twimg.com/a.jpg?name=small", "https://api.fxtwitter.com/a/status/1"] {
        assert!(allowed(url), "{url}");
    }
    for url in [
        "http://video.twimg.com/a.mp4",
        "https://video.twimg.com:8443/a.mp4",
        "https://video.twimg.com@evil.example/a.mp4",
        "https://evil.example\\@video.twimg.com/a.mp4",
        "https://video.twimg.com.evil.example/a.mp4",
        "https://evil.example/?https://video.twimg.com/a.mp4",
        "https://127.0.0.1/a.mp4",
        "https://[::1]/a.mp4",
        "https:///video.twimg.com/a.mp4",
        "file:///etc/hosts",
        "",
    ] {
        assert!(!allowed(url), "{url}");
    }
}

#[test]
fn answers_are_read() {
    let post = link(LINK).read(FX.as_bytes()).unwrap();
    assert_eq!(post.title(), "Owl County Parks (@owl_county_parks)");
    assert_eq!(post.text, "The barn owls are back 🦉\nFirst of this winter, filmed from the hide.");
    assert_eq!(post.picture(), Some("https://pbs.twimg.com/amplify_video_thumb/21/img/still.jpg"));
    let v = post.playable().unwrap();
    let names: Vec<&str> = v.files.iter().map(|f| f.rsplit('/').next().unwrap()).collect();
    assert_eq!((v.gif, names), (false, vec!["good.mp4?tag=14", "middle.mp4?tag=14", "small.mp4?tag=14"]), "H.264 on X's own servers, 720 lines at most, the best first");

    let gif = link("https://vxtwitter.com/a/status/1000000000000000022").read(VX.as_bytes()).unwrap();
    assert_eq!(gif.playable(), Some(&Video { gif: true, files: vec!["https://video.twimg.com/tweet_video/landing.mp4".into()] }));
    assert_eq!((gif.title().as_str(), gif.picture()), ("Owl County Parks (@owl_county_parks)", Some("https://pbs.twimg.com/tweet_video_thumb/landing.jpg")));

    // Of another post, or the other site's: not an answer to this.
    assert_eq!(link("https://fixupx.com/a/status/22").read(FX.as_bytes()), None);
    assert_eq!(link("https://vxtwitter.com/a/status/1000000000000000021").read(FX.as_bytes()), None);
    assert_eq!(link("https://x.com/a/status/1000000000000000021").read(FX.as_bytes()), None);
}

/// What a site says, changed at `at` (a path into fx.json) to `to`.
fn said(at: &str, to: serde_json::Value) -> Option<Post> {
    let mut v: serde_json::Value = serde_json::from_str(FX).unwrap();
    *v.pointer_mut(at).unwrap() = to;
    link(LINK).read(v.to_string().as_bytes())
}

#[test]
fn a_sensitive_post_has_neither_still_nor_video() {
    let post = said("/tweet/possibly_sensitive", true.into()).unwrap();
    assert!(post.video.is_some() && post.still.is_some());
    assert_eq!((post.picture(), post.playable()), (None, None));
    assert_eq!(post.title(), "Owl County Parks (@owl_county_parks)");
}

#[test]
fn odd_answers_are_harmless() {
    for odd in ["", "{", "[]", "null", "3", "{}", r#"{"code":404,"message":"NOT_FOUND"}"#, r#"{"tweet":[]}"#, r#"{"tweet":{"id":1000000000000000021}}"#] {
        for url in [LINK, "https://fixvx.com/a/status/21"] {
            assert_eq!(link(url).read(odd.as_bytes()), None, "{odd}");
        }
    }
    let list = "/tweet/media/videos/0/formats";
    for none in [serde_json::json!([]), serde_json::json!([{"url": 7}, {}, 3]), serde_json::json!([{"url": "https://video.twimg.com/a.m3u8"}, {"url": "http://video.twimg.com/a.mp4"}])] {
        let post = said(list, none).unwrap();
        assert!(post.playable().is_none() && post.picture().is_some());
    }
    assert!(said("/tweet/media", serde_json::Value::Null).unwrap().video.is_none());
    assert_eq!(said("/tweet/media/videos/0/thumbnail_url", "https://evil.example/a.jpg".into()).unwrap().picture(), None);
    // Only big ones: the smallest first. A list without end isn't tried out.
    let big = |n: u32| serde_json::json!({"url": format!("https://video.twimg.com/1/vid/{}x{}/a.mp4", 1920 + n, 1080 + n), "bitrate": 9_000_000 - n});
    let v = said(list, serde_json::json!([big(200), big(0), big(100)])).unwrap().video.unwrap();
    assert!(v.files[0].contains("/1920x1080/") && v.files.len() == 3);
    assert!(said(list, (0..5000).map(big).collect()).unwrap().video.unwrap().files.len() <= 6);
    let long = said("/tweet/text", "🦉".repeat(6000).into()).unwrap().text;
    assert_eq!(long.chars().count(), 1001);
    assert!(said("/tweet/author/name", "".into()).unwrap().title() == "@owl_county_parks");
}

fn words(at: u64) -> StoredMessage {
    StoredMessage {
        author: Aci("ada".into()),
        sent_at: at,
        previews: vec![LinkPreview { url: LINK.into(), ..Default::default() }],
        body: format!("look {LINK}"),
        ..blank()
    }
}

fn blank() -> StoredMessage {
    serde_json::from_value(serde_json::json!({"author": "ada", "sent_at": 0, "received_at": 0, "body": ""})).unwrap()
}

fn video(at: u64) -> StoredMessage {
    StoredMessage {
        sent_at: at + 1,
        quote: Some(Quote { author: Aci("ada".into()), sent_at: at, ..Default::default() }),
        attachments: vec![Attachment { id: "v".into(), content_type: "video/mp4".into(), file_name: Some(file_name(LINK, "x", "owl_county_parks")), ..Default::default() }],
        ..blank()
    }
}

/// A row that isn't shown is a way to hide things from people: only
/// exactly this goes in a card.
#[test]
fn only_a_cards_own_video_goes_in_it() {
    assert!(may_belong(&video(100)) && belongs(&video(100), &words(100)));
    let (v, w) = (video(100), words(100));
    let quote = v.quote.clone().unwrap();
    let file = v.attachments[0].clone();
    let other = |a: Attachment| StoredMessage { attachments: vec![a], ..v.clone() };
    for (why, video) in [
        ("someone else's", StoredMessage { author: Aci("bob".into()), ..v.clone() }),
        ("words", StoredMessage { body: "psst".into(), ..v.clone() }),
        ("a reply to nothing", StoredMessage { quote: None, ..v.clone() }),
        ("a reply to someone else", StoredMessage { quote: Some(Quote { author: Aci("bob".into()), ..quote.clone() }), ..v.clone() }),
        ("a reply to another", StoredMessage { quote: Some(Quote { sent_at: 99, ..quote }), ..v.clone() }),
        ("later", StoredMessage { sent_at: 102, ..v.clone() }),
        ("two files", StoredMessage { attachments: vec![file.clone(), file.clone()], ..v.clone() }),
        ("no file", StoredMessage { attachments: vec![], ..v.clone() }),
        ("a picture", other(Attachment { content_type: "image/jpeg".into(), ..file.clone() })),
        ("a recording", other(Attachment { voice: true, ..file.clone() })),
        ("no name", other(Attachment { file_name: None, ..file.clone() })),
        ("another link's", other(Attachment { file_name: Some(file_name("https://x.com/a/status/1", "x", "owl_county_parks")), ..file })),
        ("view-once", StoredMessage { view_once: true, ..v.clone() }),
        ("deleted", StoredMessage { deleted: true, ..v.clone() }),
        ("edited", StoredMessage { edited: true, ..v.clone() }),
        ("a card of its own", StoredMessage { previews: w.previews.clone(), ..v.clone() }),
    ] {
        assert!(!belongs(&video, &w), "{why}");
    }
    for (why, words) in [
        ("no card", StoredMessage { previews: vec![], ..w.clone() }),
        ("another card", StoredMessage { previews: vec![LinkPreview { url: "https://x.com/a/status/1".into(), ..Default::default() }], ..w.clone() }),
        ("deleted", StoredMessage { deleted: true, ..w.clone() }),
        ("view-once", StoredMessage { view_once: true, ..w.clone() }),
    ] {
        assert!(!belongs(&v, &words), "{why}");
    }
}

#[test]
fn a_cards_video_says_whose_it_is_and_which_link() {
    let name = file_name(LINK, "x", "owl_county_parks");
    assert!(is_named(&name) && name.starts_with("x-owl_county_parks-") && name.len() == 31, "{name}");
    assert_ne!(name, file_name("https://fixupx.com/owl_county_parks/status/1000000000000000022", "x", "owl_county_parks"));
    for odd in ["", "../../etc/passwd", "a b-c/d", "ふくろう"] {
        let name = file_name(LINK, "x", odd);
        assert!(is_named(&name) && !name.contains(['/', ' ']), "{name}");
    }
    // What a bridge has from elsewhere, and the one way it can say it loops.
    let plain = Attachment { content_type: "video/mp4".into(), ..Default::default() };
    for (site, gif) in [("x", false), ("link", false), ("gif", true)] {
        let name = file_name(LINK, site, "pictures.example.org");
        assert!(is_named(&name) && name.starts_with(&format!("{site}-pictures.example.org-")), "{name}");
        assert_eq!(loops(&Attachment { file_name: Some(name), ..plain.clone() }), gif);
    }
    assert!(loops(&Attachment { gif: true, ..plain.clone() }) && !loops(&Attachment { file_name: Some("gif-owl.mp4".into()), ..plain }));
    for not in ["x-owls-1A2B3C4D.mp4", "holiday-owls-1a2b3c4d.mp4", "GIF-owls-1a2b3c4d.mp4", "x-owls-1a2b3c4.mp4", "x-owls-1a2b3c4d.mov", "x--1a2b3c4d.mp4", "x-1a2b3c4d.mp4", "IMG-20240101.mp4", "VID-20240101-20240101.mp4", "holiday.mp4", ""] {
        assert!(!is_named(not), "{not}");
    }
    assert_eq!((video_at(5), card_at(6), card_at(0)), (6, 5, 0));
    assert!(is_mp4(b"\0\0\0\x20ftypisom\0\0\x02\0"));
    for not in [&b"<html>"[..], b"", b"\x1A\x45\xDF\xA3webm", b"\0\0\0\x20ftypheic"] {
        assert!(!is_mp4(not));
    }
}

/// A bridge tells by the words alone whether Discord has the video anyway.
#[test]
fn a_video_is_told_by_a_link_in_the_words() {
    let name = file_name(LINK, "x", "owls");
    for words in [LINK.to_string(), format!("🪝 Dee\nlook: {LINK}"), format!("(see {LINK}).\nhttps://example.org"), format!("https://example.org {LINK}!")] {
        assert!(is_named_for(&name, &words), "{words}");
    }
    for words in ["", "look", "https://", "https://example.org", &format!("{LINK}0"), &format!("{LINK}/photo/1"), &LINK.replace("https", "http")] {
        assert!(!is_named_for(&name, words), "{words}");
    }
    assert!(!is_named_for("owls.mp4", LINK));
}
