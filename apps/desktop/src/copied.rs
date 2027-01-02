//! Copying, as core says each copy goes (`guild_core::copied`; see
//! docs/design/navigation.md, Secrets on the clipboard). Every Copy says
//! what it copies, as the phone's do. A secret (the backup's recovery key, a
//! webhook's address) goes on with each system's marks, so clipboard
//! history, clipboard managers and other devices leave it alone, and comes
//! off after core's minute, or as the app quits, if the clipboard still
//! holds it (Signal-Desktop clears its backup key after 45 s and at quit).
//!
//! - Mac: our own write beside GPUI's (`copied/mac.rs`): the text with
//!   nspasteboard.org's ConcealedType and TransientType markers, on a
//!   pasteboard prepared for this computer only (no Universal Clipboard).
//!   Still ours: the pasteboard's change count hasn't moved.
//! - Windows and Linux: GPUI's write, with [`SECRET_METADATA`], which our
//!   vendored platforms take as a secret (third_party/gpui-pre-windows and
//!   gpui-pre-linux, SIGCORD-PATCH.md): Windows' clipboard-history and
//!   cloud-clipboard formats, X11's and Wayland's x-kde-passwordManagerHint.
//!   Still ours: the clipboard's text is the secret.

use gpui_kit::component::input::{Copy, Cut, InputState};
use gpui_kit::{div, App, ClipboardItem, Div, Entity, Global, InteractiveElement as _};
pub use guild_core::copied::What;
use std::time::Duration;

#[cfg(target_os = "macos")]
mod mac;

/// The metadata our vendored GPUI platforms take as "this copy is a
/// secret" (the same string in third_party/gpui-pre-windows/src/clipboard.rs
/// and gpui-pre-linux's x11 and wayland clients). Not the Mac's: it writes
/// its own.
#[cfg_attr(all(target_os = "macos", not(test)), allow(dead_code))]
pub const SECRET_METADATA: &str = "sigcord:secret";

/// On a Copy button, for as long as what it's on stays.
pub const COPIED: guild_core::lang::Word = guild_core::word!("Copied", in "on a button that was pressed: it's on the clipboard");

/// Puts `text`, a `what`, on the clipboard as core says it goes.
pub fn copy(text: String, what: What, cx: &mut App) {
    let h = guild_core::copied::handling(what);
    copy_with(text, h.secret, h.clear_after_secs.map(|s| Duration::from_secs(s.into())), cx)
}

/// [`copy`] with core's answer given: the shots' tries clear after a
/// second, not a minute.
pub fn copy_with(text: String, secret: bool, clear_after: Option<Duration>, cx: &mut App) {
    if !secret {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        return;
    }
    let mark = write_secret(text, cx);
    let pending = cx.default_global::<Pending>();
    // A newer secret replaces an older one's clearing.
    pending.gen += 1;
    pending.mark = clear_after.is_some().then_some(mark);
    let gen = pending.gen;
    if !std::mem::replace(&mut pending.quit_hooked, true) {
        cx.on_app_quit(|cx| {
            clear_pending(cx);
            async {}
        })
        .detach();
    }
    let Some(after) = clear_after else { return };
    cx.spawn(async move |cx| {
        cx.background_executor().timer(after).await;
        let _ = cx.update(|cx| {
            if cx.default_global::<Pending>().gen == gen {
                clear_pending(cx);
            }
        });
    })
    .detach();
}

/// Round a field that holds a `what`: what's copied or cut out of it goes as
/// [`copy`] has it. The field's own would put a key there unmarked, to stay.
pub fn field(input: &Entity<InputState>, what: What) -> Div {
    let (copied, cut) = (input.clone(), input.clone());
    div()
        .capture_action(move |_: &Copy, _, cx| {
            take(&copied, what, cx);
        })
        .capture_action(move |_: &Cut, window, cx| {
            if cut.read(cx).is_editable() && take(&cut, what, cx) {
                cut.update(cx, |s, cx| s.replace("", window, cx));
            }
        })
}

/// Copies what's selected in `input`, in the field's place. Not if nothing
/// is, or it's hidden: the field knows what to do then.
fn take(input: &Entity<InputState>, what: What, cx: &mut App) -> bool {
    let s = input.read(cx);
    if !s.is_copyable() {
        return false;
    }
    let text = s.selected_value().to_string();
    copy(text, what, cx);
    cx.stop_propagation();
    true
}

/// How we tell the secret is still on the clipboard.
enum Mark {
    /// The Mac pasteboard's change count after our write.
    #[cfg(all(target_os = "macos", not(test)))]
    Count(isize),
    /// The secret's text (Windows, Linux, and the tests' clipboard).
    #[cfg_attr(all(target_os = "macos", not(test)), allow(dead_code))]
    Text(String),
}

/// The secret waiting to come off the clipboard, if any.
#[derive(Default)]
struct Pending {
    /// Which copy it is: a timer clears only its own.
    gen: u64,
    mark: Option<Mark>,
    quit_hooked: bool,
}

impl Global for Pending {}

fn write_secret(text: String, cx: &mut App) -> Mark {
    // The person's pasteboard, written by us; the tests' stays GPUI's own.
    #[cfg(all(target_os = "macos", not(test)))]
    {
        let _ = cx;
        Mark::Count(mac::write_secret_general(&text))
    }
    #[cfg(not(all(target_os = "macos", not(test))))]
    {
        cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(text.clone(), SECRET_METADATA.into()));
        Mark::Text(text)
    }
}

/// Takes the pending secret off the clipboard if it's still there; leaves
/// anything copied since.
fn clear_pending(cx: &mut App) {
    let Some(mark) = cx.default_global::<Pending>().mark.take() else { return };
    match mark {
        #[cfg(all(target_os = "macos", not(test)))]
        Mark::Count(n) => {
            mac::clear_general_if(n);
        }
        Mark::Text(secret) => {
            if cx.read_from_clipboard().and_then(|i| i.text()).is_some_and(|t| t == secret) {
                // An empty item: Windows empties its clipboard, X11 and
                // Wayland hold no text.
                cx.write_to_clipboard(ClipboardItem { entries: vec![] });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;

    fn now(cx: &mut TestAppContext) -> (Option<String>, Option<String>) {
        cx.update(|cx| cx.read_from_clipboard()).map_or((None, None), |i| (i.text(), i.metadata().cloned()))
    }

    fn wait(cx: &mut TestAppContext, secs: u64) {
        cx.executor().advance_clock(Duration::from_secs(secs));
        cx.run_until_parked();
    }

    /// A link goes on plainly and stays; the recovery key goes on marked
    /// as a secret (the metadata our Windows and Linux platforms read) and
    /// is gone after core's minute.
    #[gpui_kit::test]
    fn a_secret_is_marked_and_cleared_a_link_isnt(cx: &mut TestAppContext) {
        cx.update(|cx| copy("https://signal.group/#owls".into(), What::Link, cx));
        assert_eq!(now(cx), (Some("https://signal.group/#owls".into()), None));
        wait(cx, 120);
        assert_eq!(now(cx).0.as_deref(), Some("https://signal.group/#owls"), "a link stays");

        cx.update(|cx| copy("ABCD EFGH 1234".into(), What::RecoveryKey, cx));
        assert_eq!(now(cx), (Some("ABCD EFGH 1234".into()), Some(SECRET_METADATA.into())));
        wait(cx, 59);
        assert_eq!(now(cx).0.as_deref(), Some("ABCD EFGH 1234"), "there for the minute");
        wait(cx, 2);
        assert_eq!(now(cx).0, None, "and off after it");
    }

    /// Something copied since is left alone.
    #[gpui_kit::test]
    fn what_was_copied_since_stays(cx: &mut TestAppContext) {
        cx.update(|cx| copy("https://example.org/hook/1/tok".into(), What::WebhookUrl, cx));
        assert_eq!(now(cx).1.as_deref(), Some(SECRET_METADATA));
        cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string("another app's".into())));
        wait(cx, 61);
        assert_eq!(now(cx).0.as_deref(), Some("another app's"));
    }

    /// A second secret gets its own minute: the first's timer doesn't take
    /// it early.
    #[gpui_kit::test]
    fn a_newer_secret_gets_its_own_minute(cx: &mut TestAppContext) {
        cx.update(|cx| copy("first key".into(), What::RecoveryKey, cx));
        wait(cx, 30);
        cx.update(|cx| copy("second key".into(), What::RecoveryKey, cx));
        wait(cx, 31);
        assert_eq!(now(cx).0.as_deref(), Some("second key"));
        wait(cx, 30);
        assert_eq!(now(cx).0, None);
    }

    /// Quitting takes a pending secret off too, if it's still ours (as the
    /// quit hook does).
    #[gpui_kit::test]
    fn quitting_clears_a_pending_secret(cx: &mut TestAppContext) {
        cx.update(|cx| copy("ABCD EFGH 1234".into(), What::RecoveryKey, cx));
        cx.update(clear_pending);
        assert_eq!(now(cx).0, None);
        cx.update(|cx| copy("ABCD EFGH 1234".into(), What::RecoveryKey, cx));
        cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string("mine".into())));
        cx.update(clear_pending);
        assert_eq!(now(cx).0.as_deref(), Some("mine"));
    }
}
