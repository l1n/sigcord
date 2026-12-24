//! View-once media on the desktop (see DESIGN.md, View-once media). Someone's
//! view-once photo shows as "View photo", with no preview; a click opens it
//! once, in the image viewer with nothing to copy, save or open elsewhere
//! with, and the window hidden from screenshots and screen sharing while it
//! shows; closing it ends the view, and the bubble says "Viewed". A
//! view-once video plays the same way, once, in the locked viewer, by our
//! own player (playback.rs) from the private file the core writes; never
//! the system's, which could keep a copy. It has no controls and its end
//! ends the view. Ours say "Photo" or "Video" and never open.

use super::*;
use guild_core::views::OnceState;

/// How a view-once bubble reads: (icon, label, a line under it, opens).
/// The label is core's, as the phone's is (DESIGN.md, The message view);
/// every view-once message has a `once` from core.
pub(super) fn look(once: Option<&guild_core::views::OnceView>) -> (&'static str, String, Option<&'static str>, bool) {
    let once = once.cloned().unwrap_or_else(|| guild_core::views::OnceView::new(false, OnceState::Viewed));
    let label = once.label.clone();
    match once.state {
        OnceState::Unopened => (if once.video { "film" } else { "image" }, label, Some("Opens once"), true),
        OnceState::Sent => (if once.video { "film" } else { "image" }, label, Some("View once"), false),
        OnceState::Viewed => ("eye-off", label, None, false),
    }
}

impl GuildApp {
    /// A view-once message's bubble, with its pin and timer beside it.
    pub(super) fn view_once_bubble(&mut self, m: &MessageView, marks: Vec<AnyElement>, cx: &mut Context<Self>) -> Stateful<Div> {
        let r = self.message_ref(m);
        let opening = r.as_ref().is_some_and(|r| self.viewing.once_opening.as_ref() == Some(r));
        let (icon, label, sub, opens) = look(m.once.as_ref());
        let opens = opens && r.is_some();
        let id = SharedString::from(format!("view-once-{}-{}", m.author, m.sent_at));
        div()
            .id(id)
            .w(px(260.))
            .mt_1()
            .px_3()
            .py_2()
            .rounded(px(8.))
            .bg(if opens { t::hover() } else { t::sidebar() })
            .border_1()
            .border_color(t::border())
            .flex()
            .items_center()
            .gap_3()
            .when(opens && !opening, |d| d.cursor_pointer().hover(|s| s.bg(t::sidebar())))
            .child(
                div()
                    .size(px(36.))
                    .flex_none()
                    .rounded_full()
                    .bg(t::chat())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(tw::icon(if opening { "loader" } else { icon }, px(18.)).text_color(if opens { t::text_strong() } else { t::muted() })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .font_weight(if opens { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                            .text_color(if opens { t::text_strong() } else { t::muted() })
                            .when(!opens, |d| d.italic())
                            .child(label),
                    )
                    .children(sub.map(|s| div().text_xs().text_color(t::muted()).child(s))),
            )
            .when(!marks.is_empty(), |d| d.child(div().flex_none().flex().items_center().children(marks)))
            .when_some(r.filter(|_| opens && !opening), |d, r| {
                d.on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.open_view_once(r.clone(), window, cx);
                }))
            })
    }

    /// Open it, once: the core downloads it and marks it viewed (here and on
    /// our other devices); the picture is kept in memory only, in the viewer.
    pub(super) fn open_view_once(&mut self, r: MessageRef, window: &mut Window, cx: &mut Context<Self>) {
        if self.viewing.once_opening.is_some() {
            return;
        }
        self.viewing.once_opening = Some(r.clone());
        cx.notify();
        let c = self.client.clone();
        let h = self.rt.spawn(async move { c.open_view_once(&r).await });
        let window = window.window_handle();
        cx.spawn(async move |this, cx| {
            // Core's words for a failure, the phone's too.
            let res = h.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| guild_core::engine::view_once::open_failed(e.code(), &e.to_string())));
            let _ = cx.update_window(window, |_, window, cx| {
                let _ = this.update(cx, |app, cx| {
                    app.viewing.once_opening = None;
                    match res {
                        // A video plays from its private file, deleted at close.
                        Ok(o) if o.video => match o.path {
                            Some(p) => app.view_once_video(PathBuf::from(p), window, cx),
                            None => {
                                app.client.close_view_once();
                                app.notify_error(guild_core::engine::view_once::CANT_SHOW, cx);
                            }
                        },
                        Ok(o) => match media::image_format(&o.bytes) {
                            Some(f) => {
                                let dims = media::image_dims(&o.bytes);
                                let image = Arc::new(Image::from_bytes(f, o.bytes));
                                app.view_once_picture(image, dims, window, cx);
                            }
                            None => {
                                app.client.close_view_once();
                                app.notify_error(guild_core::engine::view_once::CANT_SHOW, cx);
                            }
                        },
                        Err(e) => app.notify_error(e, cx),
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }

    /// The viewer, locked: one picture, no Copy, Save or Open elsewhere.
    fn view_once_picture(&mut self, image: Arc<Image>, dims: Option<(u32, u32)>, window: &mut Window, cx: &mut Context<Self>) {
        let item = viewer::Item::once(image, dims);
        self.open_viewer(vec![item], 0, window, cx);
        private_window(true);
    }

    /// The viewer, locked, playing a view-once video once.
    fn view_once_video(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.open_viewer(vec![viewer::Item::once_video(path)], 0, window, cx);
        private_window(true);
    }

    /// Screenshots: open the chat's newest unopened view-once photo (or
    /// video).
    #[allow(dead_code)]
    pub fn debug_open_view_once(&mut self, video: bool, window: &mut Window, cx: &mut Context<Self>) {
        let unopened = |m: &&MessageView| m.once.as_ref().is_some_and(|o| o.state == OnceState::Unopened && o.video == video);
        if let Some(r) = self.messages.iter().rev().find(unopened).and_then(|m| self.message_ref(m)) {
            self.open_view_once(r, window, cx);
        }
    }

    /// The view closed: nothing of it stays (the core sweeps any file).
    pub(super) fn view_once_closed(&mut self) {
        private_window(false);
        self.client.close_view_once();
    }
}

/// Keep the app's windows out of screenshots and screen sharing (macOS:
/// NSWindow.sharingType = none), or let them back in.
fn private_window(on: bool) {
    #[cfg(all(target_os = "macos", feature = "presage"))]
    // SAFETY: called from the app's own updates, which GPUI runs on the main
    // thread; NSApp and its windows exist while it runs (checked for nil).
    unsafe {
        use objc2::runtime::AnyObject;
        let app: *mut AnyObject = objc2::msg_send![objc2::class!(NSApplication), sharedApplication];
        if app.is_null() {
            return;
        }
        let windows: *mut AnyObject = objc2::msg_send![app, windows];
        if windows.is_null() {
            return;
        }
        let n: usize = objc2::msg_send![windows, count];
        // NSWindowSharingNone = 0, NSWindowSharingReadOnly = 1.
        let kind: usize = if on { 0 } else { 1 };
        for i in 0..n {
            let w: *mut AnyObject = objc2::msg_send![windows, objectAtIndex: i];
            if !w.is_null() {
                let _: () = objc2::msg_send![w, setSharingType: kind];
            }
        }
    }
    #[cfg(not(all(target_os = "macos", feature = "presage")))]
    let _ = on;
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui's glob exports its own `test`; we want Rust's.
    use core::prelude::v1::test;
    use guild_core::views::OnceView;

    #[test]
    fn bubbles_read_as_signals() {
        let o = |video, state| Some(OnceView::new(video, state));
        assert_eq!(look(o(false, OnceState::Unopened).as_ref()).1, "View photo");
        assert!(look(o(false, OnceState::Unopened).as_ref()).3);
        // A video opens here too, once, in our own player.
        assert_eq!(look(o(true, OnceState::Unopened).as_ref()).1, "View video");
        assert!(look(o(true, OnceState::Unopened).as_ref()).3);
        assert!(!look(o(true, OnceState::Sent).as_ref()).3);
        assert_eq!(look(o(false, OnceState::Viewed).as_ref()).1, "Viewed");
        assert_eq!(look(o(false, OnceState::Sent).as_ref()).1, "Photo");
        assert_eq!(look(o(true, OnceState::Sent).as_ref()).1, "Video");
        assert_eq!(look(None).1, "Viewed");
        for s in [OnceState::Viewed, OnceState::Sent] {
            assert!(!look(o(false, s).as_ref()).3);
        }
    }
}
