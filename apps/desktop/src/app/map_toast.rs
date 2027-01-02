//! The friend map's moments (a buzz, "You're with Ada", an arrival) as
//! notifications: system ones from the app bundle, else toasts. Core gives
//! none under Do Not Disturb (`Client::map_moment`).

use super::*;

const TAG: &str = "friend-map";

/// The one that's up, if any.
pub(super) fn take_down(cx: &App) {
    notify::dismiss_system(TAG, cx);
}

impl GuildApp {
    pub fn map_toast(&mut self, mut title: String, mut body: String, cx: &mut Context<Self>) {
        if crate::app_lock::look(cx) {
            use guild_core::app_lock::words::OUTSIDE;
            (title, body) = (OUTSIDE.map_title.text().into(), OUTSIDE.map_body.text().into());
        }
        tracing::info!("friend map: a moment's notification shown ({})", if self.system_notify { "the system's" } else { "in the window" });
        let toast = notify::Toast { tag: String::new(), title: title.clone(), body: body.clone(), group: None, server: None, mention: false, request: false, event: None, reply: false, sender: None, quiet: false, silent: false, plain: false };
        if self.system_notify {
            notify::show_system(SystemNotification { tag: TAG.into(), title: title.into(), body: body.into(), actions: vec![] }, false, Some(toast), cx);
        } else {
            self.push_toast(toast);
        }
        cx.notify();
    }
}
