//! The way in (link.rs) on every screen it has, with codes that link
//! nothing, and a code from the phone over the main window.

use super::*;
use crate::appearance::{choose, Choice};
use crate::link::LinkView;
use guild_core::entry::At;
use guild_core::linking::{Code, Trouble, Waiting};

/// As long as a real one, so its squares are as small.
const CODE: &str = "sgnl://linkdevice?uuid=shots-demo-only-not-a-real-code&pub_key=BnotARealKeyBnotARealKeyBnotARealKeyBnotARe&capabilities=backup5";

#[derive(Clone, Copy)]
pub(super) enum Seen {
    /// Before the code has come.
    Coming,
    /// As we hand it out.
    Code,
    /// A store's, which offers the demo.
    Store,
    /// The same, too narrow for two columns.
    Narrow,
    At(At),
    Hello,
}

pub(super) async fn shoot(states: &[(&str, bool, Seen)], shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    for (name, dark, seen) in states {
        let (w, h) = if matches!(seen, Seen::Narrow) { (500., 860.) } else { crate::link::SIZE };
        let opened = cx.update(|cx| gpui_kit::open_window(crate::window_options("sigcord", size(px(w), px(h)), cx), cx, |_, cx| cx.new(|_| LinkView::new(None))));
        let Ok((window, view)) = super::beside(opened.await, cx) else { continue };
        let _ = cx.update_window(window, |_, _, cx| {
            view.update(cx, |v, cx| {
                v.dark = Some(*dark);
                // The same shot each time.
                v.still = true;
                if !matches!(seen, Seen::Coming) {
                    v.waiting(Waiting::Code(Code { url: CODE.into(), until: guild_core::ids::now_ms() + 90_000 }), cx);
                }
                match seen {
                    Seen::Coming | Seen::Code => {}
                    Seen::Store | Seen::Narrow => v.offer_demo(std::rc::Rc::new(|_, _| {})),
                    Seen::At(At::Failed) => v.stopped(Trouble::Other, cx),
                    Seen::At(at) => v.show(*at, cx),
                    Seen::Hello => {
                        v.linked(true, cx);
                        v.name("Robin".into(), cx);
                        v.ready(Box::new(|_| {}), cx);
                    }
                }
                cx.notify();
            })
        });
        frames(window, cx).await;
        let _ = capture(window, shot(name), cx);
        let _ = cx.update_window(window, |_, w, _| w.remove_window());
    }
}

pub(super) async fn code_here(states: &[(&str, bool)], handle: AnyWindowHandle, app: &Entity<GuildApp>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    for (name, dark) in states {
        let theme = if *dark { crate::theme::DEFAULT } else { crate::theme::ThemeId::Light };
        cx.update(|cx| choose(Choice::Theme(theme), cx));
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_code_came(CODE, guild_core::ids::now_ms() + 74_500, cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot(name), cx);
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_code_gone(cx)));
    }
    cx.update(|cx| choose(Choice::Theme(crate::theme::DEFAULT), cx));
}
