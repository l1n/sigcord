//! A custom emoji that moves does, in a message on the screen (an img of
//! GPUI's without an id of its own shows its first frame for good).

use super::*;
use guild_core::client::NewEmoji;
use guild_core::png::{bouncing_emoji, Face};

#[gpui_kit::test]
fn a_custom_emoji_that_moves_does_in_a_message(cx: &mut TestAppContext) {
    std::env::set_var("SIGNAL_GUILDS_REDUCE_MOTION", "0");
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let app = s.app();
    let (ada, sid) = (s.demo.bots[0].clone(), s.demo.server.clone());
    let spin = NewEmoji { name: "spin".into(), image: bouncing_emoji(64, 0x8E6E53, Face::Eyes, 5), fallback: "🌀".into() };
    s.runtime.block_on(ada.upload_emoji(&sid, vec![spin])).unwrap();
    s.until("the emoji", |a| a.client.manifest(&sid).is_some_and(|m| m.version == ada.manifest(&sid).unwrap().version));
    let g = s.cx.read(|cx| app.read(cx).selected_gid()).unwrap();
    let had = s.cx.read(|cx| app.read(cx).images.len());
    s.runtime.block_on(ada.send_text(&g, "it goes round :spin:", None)).unwrap();
    s.until("the message, its emoji here", |a| a.messages.last().is_some_and(|m| m.body.contains("goes round")) && a.images.len() > had);
    s.vcx().update(|window, _| window.activate_window());
    s.draw();
    assert!(s.vcx().update(|window, _| window.is_window_active()));
    // Its frames are 80 ms each: the window has reason to draw again.
    let mut again = 0;
    for _ in 0..20 {
        let before = s.notes.get();
        // GPUI's own goes by the real clock.
        std::thread::sleep(Duration::from_millis(30));
        s.cx.executor().advance_clock(Duration::from_millis(81));
        s.vcx().update(|window, cx| window.simulate_next_frame(cx));
        s.cx.run_until_parked();
        again += usize::from(s.notes.get() > before);
        s.draw();
    }
    assert!(again >= 15, "it moved {again} times in 20 of its frames");
}
