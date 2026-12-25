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
                    .child(SharedString::from(row.label))
                    .on_click(cx.listener(move |a, _, w, cx| match id {
                        "person-buzz" => a.buzz_person(who.clone(), cx),
                        _ => a.share_location_with(who.clone(), w, cx),
                    })),
            );
        }
        any.then_some(out)
    }
}
