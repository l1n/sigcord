//! A link code our own phone sent to Note to Self, shown at once
//! (docs/design/linking.md, A computer shows the code; drawn by
//! entry/arrived.rs). The window doesn't come to the front by itself: while
//! something else is, a notification says the code is here.

use super::*;
use crate::entry::arrived::{Arrived, Over};

const TAG: &str = "sigcord-code";

impl GuildApp {
    pub(super) fn code_came(&mut self, url: &str, until: u64, cx: &mut Context<Self>) {
        let Some(code) = Arrived::new(url, until, cx) else { return };
        cx.subscribe(&code, |app, code, _: &Over, cx| {
            // Not one that came since.
            if app.code_here.as_ref() == Some(&code) {
                app.code_here = None;
                notify::dismiss_system(TAG, cx);
                cx.notify();
            }
        })
        .detach();
        self.code_here = Some(code);
        if !self.window_active && self.system_notify {
            let a = guild_core::entry::arrived();
            let n = SystemNotification { tag: TAG.into(), title: a.title.into(), body: a.notice.into(), actions: vec![] };
            notify::show_system(n, false, None, cx);
        }
        cx.notify();
    }
}

#[cfg(feature = "screenshot")]
impl GuildApp {
    pub fn debug_code_came(&mut self, url: &str, until: u64, cx: &mut Context<Self>) {
        self.code_came(url, until, cx);
    }

    pub fn debug_code_gone(&mut self, cx: &mut Context<Self>) {
        self.code_here = None;
        cx.notify();
    }
}
