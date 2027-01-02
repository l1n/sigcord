//! The friend map on a person: Buzz and Share Location, in their menu and
//! on their cards. Whether they're offered, and their words, are core's
//! (`guild_core::person_menu`).

use super::*;

impl GuildApp {
    /// Buzz them, and say how it went, in core's words.
    pub(super) fn buzz_person(&mut self, who: Aci, cx: &mut Context<Self>) {
        let c = self.client.clone();
        let h = self.rt.spawn(async move { c.map_buzz(&who).await });
        cx.spawn(async move |this, cx| {
            let r = h.await;
            let _ = this.update(cx, |a, cx| match r {
                Ok(Ok(said)) => a.notify_done(said, cx),
                Ok(Err(e)) => a.notify_error(moderation::error_text(&e), cx),
                Err(e) => a.notify_error(e.to_string(), cx),
            });
        })
        .detach();
    }

    /// The friend map, at what we share with them. Nothing is shared until
    /// a mode is chosen there, and a map that's off asks to be turned on.
    pub(super) fn share_location_with(&mut self, who: Aci, window: &mut Window, cx: &mut Context<Self>) {
        (self.member_menu, self.user_card) = (None, None);
        cx.notify();
        // After this click lets go of the app, which the map reads.
        let app = cx.entity();
        window.defer(cx, move |window, cx| {
            crate::friend_map::open_share(app, who, window, cx);
        });
    }

    /// The map isn't covered by the switcher or the inbox, which have the
    /// keyboard.
    pub(super) fn nothing_over_map(&self) -> bool {
        self.nav.switcher.is_none() && self.nav.inbox.is_none()
    }

    /// The open chat is on screen, in front: what comes in it is read.
    pub(super) fn chat_in_sight(&self) -> bool {
        self.window_active && self.map.is_none() && !self.nav.narrow.covered
    }

    /// The chat that needs no notification, as on the phone: the one on
    /// screen, in front, or the one whose thread is there in its place (a
    /// small window). What came in that one isn't read yet.
    pub(super) fn chat_before_us(&self) -> Option<&String> {
        let thread = self.window_active && self.map.is_none() && self.thread.is_some() && !self.channels_up();
        self.selected_group.as_ref().filter(|_| thread || self.chat_in_sight())
    }

    /// The friend map is on screen, in front.
    pub fn looking_at_map(&self) -> bool {
        self.window_active && self.map.is_some()
    }

    /// Back to the chat the map was opened over, which is seen again.
    pub fn leave_map(&mut self, cx: &mut Context<Self>) {
        if self.map.take().is_none() {
            return;
        }
        if self.chat_in_sight() {
            self.back_in_sight(false, cx);
        }
        cx.notify();
    }

    #[cfg(test)]
    pub fn debug_selected_group(&self) -> Option<String> {
        self.selected_group.clone()
    }

    /// This build and account can call.
    pub fn can_call(&self) -> bool {
        self.call.engine.is_some()
    }

    /// Call them, staying on the map: the call's panel shows over it.
    pub fn call_from_map(&mut self, who: Aci, cx: &mut Context<Self>) {
        self.place_call(who, cx);
        cx.notify();
    }

    /// The map in the chat's place, and the sidebar's: a call's panel, which
    /// is there, comes along.
    pub(super) fn render_map_place(&mut self, map: Entity<crate::friend_map::MapScreen>, cx: &mut Context<Self>) -> AnyElement {
        let call = self.render_call_panel(cx).map(|p| div().absolute().top_3().right_3().w(px(240.)).rounded(px(10.)).overflow_hidden().shadow_lg().occlude().child(p));
        div().relative().flex_1().min_w_0().h_full().key_context(by_keyboard::Part::Stage.context()).child(self.part(by_keyboard::Part::Stage, cx)).child(map).children(call).into_any_element()
    }

    /// The same two on their profile card and member panel.
    pub fn render_map_buttons(&self, who: &Aci, cx: &mut Context<Self>) -> Option<Div> {
        let rows = self.client.member_actions(&ServerId(self.selected_server.clone()), who).rows;
        let mut out = div().pt_2().flex().flex_wrap().gap_1();
        let mut any = false;
        for row in rows {
            let (id, icon) = match row.key.as_str() {
                "buzz" => ("person-buzz", "bell-ring"),
                "share_location" => ("person-share-location", "map-pinned"),
                _ => continue,
            };
            any = true;
            let who = who.clone();
            out = out.child(
                div()
                    .id(id)
                    .debug_selector(move || id.into())
                    .max_w_full()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded(px(4.))
                    .bg(t::hover_strong())
                    .text_xs()
                    .text_color(t::text())
                    .cursor_pointer()
                    .hover(|s| s.bg(t::selected()).text_color(t::text_strong()))
                    .child(tw::icon(icon, px(12.)).text_color(t::muted()))
                    .child(div().debug_selector(move || format!("{id}-words")).min_w(px(0.)).child(SharedString::from(row.label.clone())))
                    .says(row.label)
                    .on_click(cx.listener(move |a, _, w, cx| match id {
                        "person-buzz" => a.buzz_person(who.clone(), cx),
                        _ => a.share_location_with(who.clone(), w, cx),
                    })),
            );
        }
        any.then_some(out)
    }
}
