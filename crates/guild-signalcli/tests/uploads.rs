//! Files put on Signal's servers without a message, against a stand-in for
//! those servers on this computer (support/signal_files.rs). Nothing here
//! goes to Signal.

#[path = "support/signal_files.rs"]
mod signal_files;

use guild_core_signal::ids::Aci;
use guild_signalcli::uploads::{same_file, seal, Pace, Pointer, Trouble, Uploader, What};
use signal_files::{signal_cli_folder, Bad, SignalFiles};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const ME: &str = "3f6e0e2c-0000-4000-8000-00000000000a";

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sg-uploads-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    signal_cli_folder(&dir, ME);
    dir
}

fn quick() -> Pace {
    Pace { gap: Duration::from_millis(1), bytes: 1 << 40, waits: vec![Duration::from_millis(5); 3] }
}

fn uploader(net: &SignalFiles, dir: &std::path::Path, pace: Pace) -> Uploader {
    Uploader::new(net.servers(), Some(dir.into()), Aci(ME.into()), pace).unwrap()
}

fn photo() -> What {
    What { content_type: "image/png".into(), dimensions: Some((640, 480)), ..Default::default() }
}

fn noise(len: usize) -> Vec<u8> {
    (0..len as u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect()
}

/// On both of Signal's file servers, a file goes up encrypted, and comes
/// back the same through its pointer alone.
#[tokio::test]
async fn a_file_goes_up_and_comes_back() {
    let dir = folder("back");
    for cdn in [2, 3] {
        let net = SignalFiles::start(cdn, ME).await;
        let up = uploader(&net, &dir, quick());
        up.ready().await.unwrap();
        let file = noise(300_000);
        let sent = up.upload(&photo(), file.clone()).await.unwrap();
        let a = &sent.attachment;
        assert_eq!((a.content_type.as_str(), a.size, a.width, a.height, a.voice, a.gif), ("image/png", 300_000, 640, 480, false, false));
        let p = Pointer::of(&a.id).unwrap();
        assert_eq!((p.cdn_number, p.cdn_key(), p.upload_timestamp.is_some()), (Some(cdn), Some("made-up-1"), true));
        assert_eq!(up.download(&a.id).await.unwrap(), file, "on file server {cdn}");
        let s = net.state();
        assert_eq!(s.forms[0].1, seal::sealed_len(300_000), "the form is for what goes up");
        assert!(!s.files["made-up-1"].windows(32).any(|w| w == &file[..32]), "Signal can't read it");
        assert_eq!(s.wrong, Vec::<String>::new());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file that Signal has deleted goes up again as the very same one: the
/// pointer a member has opens it, at the place they're told. Another file
/// under its name doesn't go up at all.
#[tokio::test]
async fn a_deleted_file_goes_up_again() {
    use guild_core_signal::files_again::Place;
    let dir = folder("deleted");
    let net = SignalFiles::start(3, ME).await;
    let up = uploader(&net, &dir, quick());
    let file = noise(30_000);
    let sent = up.upload(&photo(), file.clone()).await.unwrap();
    let old = Pointer::of(&sent.attachment.id).unwrap();
    let was = net.state().files.remove("made-up-1").unwrap();
    assert!(up.download(&sent.attachment.id).await.is_err());
    for (id, other, seal) in [(&sent.attachment.id[..], noise(29_999), sent.seal), (&sent.attachment.id, file.clone(), [0; 20]), ("not an id", file.clone(), sent.seal)] {
        assert_eq!(up.again(id, other, seal).await, Err(Trouble::OtherFile));
    }
    assert_eq!(net.state().forms.len(), 1, "nothing was asked for those");

    let at = Pointer::of(&up.again(&sent.attachment.id, file.clone(), sent.seal).await.unwrap()).unwrap();
    assert!(net.state().files["made-up-2"] == was, "the same encrypted bytes");
    assert_eq!((&at.key, &at.digest, &at.content_type, at.width, at.cdn_key()), (&old.key, &old.digest, &old.content_type, old.width, Some("made-up-2")));
    let told = at.told().unwrap().to_string();
    let theirs = old.at(Place::read(&told).unwrap()).attachment();
    assert_eq!(theirs.id, at.attachment().id);
    assert_eq!(up.download(&theirs.id).await.unwrap(), file);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A voice message, a GIF that loops and a document keep what they are.
#[tokio::test]
async fn the_pointer_says_what_it_is() {
    let dir = folder("what");
    let net = SignalFiles::start(3, ME).await;
    let up = uploader(&net, &dir, quick());
    let what = What { content_type: "audio/aac".into(), file_name: Some("voice-message.m4a".into()), voice: true, ..Default::default() };
    let a = up.upload(&what, noise(900)).await.unwrap().attachment;
    assert_eq!((a.voice, a.gif, a.file_name.as_deref(), a.width), (true, false, Some("voice-message.m4a"), 0));
    let a = up.upload(&What { content_type: "video/mp4".into(), gif: true, ..Default::default() }, noise(900)).await.unwrap().attachment;
    assert_eq!((a.voice, a.gif, a.file_name), (false, true, None));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A connection that breaks on the way costs only what hadn't arrived: the
/// upload goes on from there, on the same form.
#[tokio::test]
async fn goes_on_where_it_broke_off() {
    let dir = folder("broke");
    for cdn in [2, 3] {
        let net = SignalFiles::start(cdn, ME).await;
        let up = uploader(&net, &dir, quick());
        net.state().bad.extend([Bad::Break(100_000), Bad::Break(0), Bad::Break(50_000)]);
        let file = noise(300_000);
        let a = up.upload(&photo(), file.clone()).await.unwrap().attachment;
        assert_eq!(up.download(&a.id).await.unwrap(), file, "on file server {cdn}");
        let s = net.state();
        assert_eq!((s.forms.len(), s.bad.len()), (1, 0), "{:?}", s.asked);
        assert_eq!(s.wrong, Vec::<String>::new());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Signal's Retry-After is waited out, however many times, and isn't a try
/// that failed; a server's trouble is, and the file is given up in the end.
#[tokio::test]
async fn waits_as_signal_says_and_gives_up_in_the_end() {
    let dir = folder("waits");
    let net = SignalFiles::start(2, ME).await;
    let up = uploader(&net, &dir, quick());
    net.state().bad.extend([Bad::Form(429, Some(1)), Bad::Form(429, Some(0)), Bad::Form(429, Some(0)), Bad::Form(429, Some(0)), Bad::Form(503, None), Bad::File(500)]);
    let start = Instant::now();
    up.upload(&photo(), noise(100)).await.unwrap();
    assert!(start.elapsed() >= Duration::from_secs(1), "it asked again too soon");
    net.state().bad.extend([Bad::Form(500, None), Bad::Form(429, None), Bad::Form(502, None), Bad::Form(401, None)]);
    let asked = net.state().asked.len();
    assert_eq!(up.upload(&photo(), noise(100)).await.err(), Some(Trouble::Later("asking to upload: HTTP 401".into())));
    assert_eq!(net.state().asked.len() - asked, 4, "three waits, four tries");
    net.state().bad.extend([Bad::Form(400, None)]);
    assert!(matches!(up.upload(&photo(), noise(100)).await, Err(Trouble::Refused(_))), "not tried again");
    up.upload(&photo(), noise(100)).await.unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

/// One file at a time, and the next waits for the last one's bytes as well
/// as the gap between files.
#[tokio::test]
async fn goes_at_its_pace() {
    let dir = folder("pace");
    let net = SignalFiles::start(3, ME).await;
    let up = uploader(&net, &dir, Pace { gap: Duration::from_millis(100), bytes: 100_000, waits: vec![] });
    let (what, start) = (photo(), Instant::now());
    let (a, b, c) = tokio::join!(up.upload(&what, noise(50_000)), up.upload(&what, noise(10)), up.upload(&what, noise(10)));
    assert!(a.is_ok() && b.is_ok() && c.is_ok());
    let s = net.state();
    let at: Vec<f64> = s.forms.iter().map(|(t, _)| (*t - start).as_secs_f64()).collect();
    assert!(at[1] - at[0] > 0.45 && at[2] - at[1] > 0.08, "{at:?}");
    assert_eq!(s.most, 1, "one at a time");
    let _ = std::fs::remove_dir_all(&dir);
}

/// More than Signal takes isn't even asked for, and a smaller limit of the
/// server's is as final.
#[tokio::test]
async fn too_big_stays_here() {
    let dir = folder("big");
    let net = SignalFiles::start(2, ME).await;
    let up = uploader(&net, &dir, quick());
    assert_eq!(up.upload(&photo(), vec![0; seal::max_len() as usize + 1]).await.err(), Some(Trouble::TooBig));
    assert!(net.state().asked.is_empty());
    net.state().bad.push_back(Bad::Form(413, None));
    assert_eq!(up.upload(&photo(), noise(10)).await.err(), Some(Trouble::TooBig));
    let _ = std::fs::remove_dir_all(&dir);
}

/// What's said when it fails has no address, key, name or login in it, and
/// a file that's gone or changed says so.
#[tokio::test]
async fn troubles_say_nothing_private() {
    let dir = folder("quiet");
    let net = SignalFiles::start(2, ME).await;
    let up = uploader(&net, &dir, quick());
    let a = up.upload(&What { file_name: Some("diary.pdf".into()), ..photo() }, noise(1000)).await.unwrap().attachment;
    net.state().files.get_mut("made-up-1").unwrap()[30] ^= 1;
    let changed = up.download(&a.id).await.err().unwrap().to_string();
    net.state().files.clear();
    let gone = up.download(&a.id).await.err().unwrap().to_string();
    net.stop().await;
    let nobody = up.download(&a.id).await.err().unwrap().to_string();
    let none = up.upload(&photo(), noise(10)).await.err().unwrap().to_string();
    assert_eq!([gone, nobody, none], ["downloading: HTTP 404", "downloading: no connection", "asking to upload: no connection"]);
    assert_eq!(changed, "it isn't the file that was sent (its digest differs)");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The same file again is known to be the same, by the digest in its
/// message and the seal kept beside it; any other isn't.
#[tokio::test]
async fn the_same_file_is_known() {
    let dir = folder("again");
    let net = SignalFiles::start(3, ME).await;
    let up = uploader(&net, &dir, quick());
    let (a, b) = (up.upload(&photo(), noise(5000)).await.unwrap(), up.upload(&photo(), noise(5000)).await.unwrap());
    assert!(same_file(&a.attachment.id, &a.seal, noise(5000)));
    assert!(!same_file(&a.attachment.id, &a.seal, noise(4999)));
    assert!(!same_file(&a.attachment.id, &b.seal, noise(5000)), "each has a key and an IV of its own");
    assert!(!same_file("not a pointer", &a.seal, noise(5000)));
    let s = net.state();
    assert!(s.files["made-up-1"] != s.files["made-up-2"]);
    let _ = std::fs::remove_dir_all(&dir);
}
