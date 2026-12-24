//! The window that stands in for the app while its files can't be opened.

use super::{OpeningView, Show};
use gpui_kit::{AppContext as _, TestAppContext};
use guild_core::at_rest::words::{self, Do, Os};
use guild_core::at_rest::{Stopped, Trouble};

#[gpui_kit::test]
fn starting_over_is_asked_first(cx: &mut TestAppContext) {
    let (act, mut acts) = tokio::sync::mpsc::unbounded_channel();
    let gone = Show::Stopped(words::stopped(&Stopped { trouble: Trouble::Missing, fresh: false }, Os::Linux));
    let v = cx.new(|_| OpeningView::new(gone.clone(), act));
    v.update(cx, |v, cx| v.press(Do::StartOver, cx));
    assert!(acts.try_recv().is_err() && v.read_with(cx, |v, _| v.asking), "asked, not done");
    v.update(cx, |v, cx| v.press(Do::StartOver, cx));
    assert_eq!(acts.try_recv(), Ok(Do::StartOver));
    assert!(v.read_with(cx, |v, _| !v.asking && matches!(v.show, Show::Busy(_))), "busy until core answers");
    // Core stopped again: from the beginning, and a plain Retry needs no
    // second press.
    v.update(cx, |v, cx| v.show(gone, cx));
    v.update(cx, |v, cx| v.press(Do::Retry, cx));
    assert_eq!(acts.try_recv(), Ok(Do::Retry));
}
