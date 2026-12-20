//! The friend map's moments (a buzz, "You're with Ada", an arrival) as
//! notifications: system ones from the app bundle, else toasts.

use super::*;

impl GuildApp {
    pub fn map_toast(&mut self, title: String, body: String, cx: &mut Context<Self>) {
        if self.do_not_disturb() {
            return;
        }
        if self.system_notify {
            cx.show_system_notification(SystemNotification { tag: "friend-map".into(), title: title.into(), body: body.into(), actions: vec![] });
        } else {
            self.toasts.push((notify::Toast { title, body, group: None, server: None, mention: false, request: false, event: None, reply: false, sender: None }, Instant::now()));
            if self.toasts.len() > 3 {
                let extra = self.toasts.len() - 3;
                self.toasts.drain(..extra);
            }
        }
        cx.notify();
    }
}
