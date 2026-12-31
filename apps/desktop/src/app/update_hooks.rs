//! What a desktop update asks of the app (crate::updates): what it's doing,
//! for whether a restart by itself may happen now, and where it is, for
//! the new build to come back to.

use super::*;
use crate::updates::auto::{self, Activity};
use crate::updates::guard::{Frame, FrameState, Resume, Shown};
use gpui_kit::component::WindowExt as _;

impl GuildApp {
    /// What the app is doing (see `updates/auto.rs` for what counts), and
    /// the window and chat to put back.
    pub(crate) fn update_snapshot(&self, window: &mut Window, cx: &mut Context<Self>) -> (Activity, Resume) {
        let c = &self.call;
        let call = c.state.direct.live.is_some() || c.state.live.is_some() || !c.state.rings.is_empty() || c.state.switch_to.is_some();
        let typed = |s: &Entity<MessageBox>, cx: &App| !s.read(cx).value().trim().is_empty();
        let thread = self.thread.as_ref().is_some_and(|t| typed(&t.composer, cx) || !t.files.is_empty());
        let unsent = typed(&self.composer, cx) || self.editing.is_some() || !self.pending_files.is_empty() || self.drafts.any() || thread || window.has_active_dialog(cx);
        let key = super::in_front(window);
        // Unknown counts as busy.
        let idle = auto::system_idle().unwrap_or_default();
        // The update demo's "nobody's there" (updates/demo.rs).
        #[cfg(feature = "screenshot")]
        let idle = if crate::updates::demo::away() { guild_core::updates::desktop::AWAY_AFTER } else { idle };
        let activity = Activity {
            call,
            window_key: key,
            idle,
            transfers: self.client.sends_going() + auto::saving(),
            unsent,
        };
        let shown = if app_hidden() {
            Shown::Hidden
        } else if key {
            Shown::Front
        } else {
            Shown::Back
        };
        // Where it is on the screen, whatever the zoom.
        let (state, b) = match window.window_bounds_on_screen() {
            WindowBounds::Windowed(b) => (FrameState::Windowed, b),
            WindowBounds::Maximized(b) => (FrameState::Maximized, b),
            WindowBounds::Fullscreen(b) => (FrameState::Fullscreen, b),
        };
        let frame = Frame { state, bounds: [f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height)] };
        let place = self.place();
        let resume = Resume {
            shown,
            frame: Some(frame),
            server: place.as_ref().map(|p| p.server.clone()),
            group: place.as_ref().map(|p| p.group.clone()),
            thread: place.and_then(|p| p.thread),
        };
        (activity, resume)
    }

    /// After a restart into an update: back to the chat (and thread) that
    /// was open, if it's still there.
    pub(crate) fn resume_place(&mut self, r: &Resume, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(server), Some(group)) = (r.server.clone(), r.group.clone()) else { return };
        if server != HOME && !self.servers.iter().any(|s| s.id == server) {
            return;
        }
        self.go_to(Some(server), group, r.thread.clone(), window, cx);
        cx.notify();
    }
}

/// The app is hidden (its window closed, or ⌘H): it runs on without it.
fn app_hidden() -> bool {
    #[cfg(target_os = "macos")]
    // SAFETY: on the main thread (GPUI's callbacks run there); NSApp
    // exists once the application runs.
    unsafe {
        use objc2::runtime::{AnyObject, Bool};
        let app: *mut AnyObject = objc2::msg_send![objc2::class!(NSApplication), sharedApplication];
        if !app.is_null() {
            let hidden: Bool = objc2::msg_send![app, isHidden];
            return hidden.as_bool();
        }
    }
    false
}
