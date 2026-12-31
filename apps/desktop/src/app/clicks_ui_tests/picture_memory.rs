//! A chat full of photos, scrolled from end to end, keeps to a set amount of
//! memory (docs/design/picture-memory.md). The window is GPUI's test one: it
//! has no graphics card, so this is the pictures and all they hang from.

use super::*;

/// Over what the demo takes with the photos posted and none shown yet. Two
/// being decoded are 72 MB of it, 64 MB are kept, and the rest is what's on
/// the screen and the files read.
const MOST_MB: u64 = 260;
const PHOTOS: usize = 300;

#[gpui_kit::test]
fn three_hundred_photos_are_scrolled_through_in_little_memory(cx: &mut TestAppContext) {
    let Some(_) = crate::memory::footprint() else { return eprintln!("not measured on this system") };
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let app = s.app();
    s.update(|a, _, cx| a.debug_select_channel("memes", cx));
    s.until("#memes", |a| a.current_channel().is_some_and(|c| c.name == "memes"));
    let memes = s.cx.read(|cx| app.read(cx).selected_gid()).unwrap();
    s.update(|a, _, cx| a.debug_select_channel("general", cx));
    let dir = std::env::temp_dir().join(format!("sigcord-photos-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (i, jpeg) in guild_core::demo::photos::jpegs(PHOTOS).iter().enumerate() {
        let file = dir.join(format!("{i}.jpg"));
        std::fs::write(&file, jpeg).unwrap();
        s.runtime.block_on(s.demo.bots[0].send_attachment(&memes, file.to_str().unwrap(), &format!("photo {i}"))).unwrap();
    }
    std::fs::remove_dir_all(&dir).unwrap();
    s.draw();
    let before = crate::memory::footprint().unwrap();
    let peak = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let watch = std::thread::spawn({
        let (peak, done) = (peak.clone(), done.clone());
        move || {
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                let over = crate::memory::footprint().unwrap().saturating_sub(before) >> 20;
                peak.fetch_max(over, std::sync::atomic::Ordering::Relaxed);
                // Before it takes the computer with it, as keeping them all
                // whole would: 14 GB.
                if over > 1500 {
                    eprintln!("{over} MB for {PHOTOS} photos and counting; {MOST_MB} is the most it may be");
                    std::process::exit(101);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    });

    s.update(|a, _, cx| a.debug_select_channel("memes", cx));
    let shows = |s: &Sweep, i: usize| s.cx.read(|cx| app.read(cx).messages.iter().any(|m| m.body == format!("photo {i}")));
    s.until("the newest photos", |a| a.messages.iter().any(|m| m.body == format!("photo {}", PHOTOS - 1)));
    let scroll = |s: &Sweep, dy: f32| {
        let mut cx = s.vcx();
        cx.simulate_event(ScrollEvent { position: point(px(700.), px(400.)), delta: ScrollDelta::Pixels(point(px(0.), px(dy))), ..Default::default() });
        s.cx.executor().advance_clock(Duration::from_millis(16));
        s.draw();
    };
    let place = |s: &Sweep| s.cx.read(|cx| app.read(cx).debug_chat_place());
    // Up to the first photo and down to the last, a third of a screen a frame.
    for (dir, last) in [(1., 0), (-1., PHOTOS - 1)] {
        let (mut still, mut was) = (0, place(&s));
        while still < 10 {
            scroll(&s, dir * 270.);
            let now = place(&s);
            still = if now == was { still + 1 } else { 0 };
            was = now;
        }
        assert!(shows(&s, last), "scrolled to photo {last}");
    }
    let drawn = s.cx.update(|cx| crate::pictures::held(cx));
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    watch.join().unwrap();
    let peak = peak.load(std::sync::atomic::Ordering::Relaxed);
    let after = crate::memory::footprint().unwrap().saturating_sub(before) >> 20;
    eprintln!("{PHOTOS} photos: {peak} MB at most, {after} MB at the end; {} MB of pictures decoded", drawn.0 >> 20);
    assert!(drawn.0 > 0, "photos were drawn");
    assert!(peak < MOST_MB, "{peak} MB");
}
