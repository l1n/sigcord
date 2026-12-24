//! The friend map's moments (a buzz, "You're with Ada", an arrival) as
//! notifications: system ones from the app bundle, else toasts.

use super::*;

impl GuildApp {
    pub fn map_toast(&mut self, title: String, body: String, cx: &mut Context<Self>) {
        if self.do_not_disturb() {
            return;
        }
        let toast = notify::Toast { tag: String::new(), title: title.clone(), body: body.clone(), group: None, server: None, mention: false, request: false, event: None, reply: false, sender: None, quiet: false };
        if self.system_notify {
            notify::show_system(SystemNotification { tag: "friend-map".into(), title: title.into(), body: body.into(), actions: vec![] }, false, Some(toast), cx);
        } else {
            self.push_toast(toast);
        }
        cx.notify();
    }
}
