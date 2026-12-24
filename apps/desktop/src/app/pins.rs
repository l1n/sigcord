//! Pinned messages: pin and unpin, the header's pins popover, and jumping
//! to a message.

use super::*;

/// How long a message jumped to stays highlighted.
pub(super) const FLASH: Duration = Duration::from_millis(2500);

impl GuildApp {
    pub(super) fn set_pinned(&mut self, target: MessageRef, pinned: bool, cx: &mut Context<Self>) {
        self.run(cx, move |c| async move { c.pin(&target, pinned).await });
    }

    /// Scroll to a message and flash it, showing more of the channel when
    /// it's further back than what's shown (see `unread::reveal`).
    pub(super) fn jump_to(&mut self, target: &MessageRef, cx: &mut Context<Self>) {
        if self.reveal(target) {
            self.pins_open = false;
        } else {
            self.notify_error("That message is too far back to show here.", cx);
        }
        cx.notify();
    }

    pub(super) fn is_flashing(&self, m: &MessageView) -> bool {
        self.flash.as_ref().map(|(r, at)| r.sent_at == m.sent_at && r.author.0 == m.author && at.elapsed() < FLASH).unwrap_or(false)
    }

    /// Discord's pinned-messages popover, under the channel header.
    pub(super) fn render_pins(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.pins_open {
            return None;
        }
        let g = self.selected_gid()?;
        let pinned = self.client.pinned(&g);
        let mut list = div().id("pins-list").max_h(px(520.)).overflow_y_scroll().p_2().flex().flex_col().gap_2();
        if pinned.is_empty() {
            list = list.child(
                div()
                    .py_8()
                    .px_6()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .child(div().size(px(64.)).rounded_full().bg(t::chat()).flex().items_center().justify_center().child(tw::icon("pin", px(32.)).text_color(t::faint())))
                    .child(div().text_center().text_color(t::muted()).child("This channel doesn't have any pinned messages... yet.")),
            );
        }
        for (pi, m) in pinned.iter().enumerate() {
            let Some(mref) = self.message_ref(m) else { continue };
            let group: SharedString = format!("pin-{pi}").into();
            let text = self.render_text(m, cx);
            let extra = if let Some(p) = &m.poll {
                Some(format!("Poll: {}", p.question))
            } else if m.view_once {
                Some("View-once media".to_string())
            } else if m.sticker.is_some() {
                Some("Sticker".to_string())
            } else if !m.attachments.is_empty() {
                Some(match m.attachments.len() {
                    1 => m.attachments[0].file_name.clone().unwrap_or_else(|| "1 attachment".into()),
                    n => format!("{n} attachments"),
                })
            } else {
                None
            };
            let (jump, unpin) = (mref.clone(), mref.clone());
            list = list.child(
                div()
                    .id(("pin", pi))
                    .group(group.clone())
                    .relative()
                    .p_3()
                    .rounded(px(8.))
                    .bg(t::chat())
                    .border_1()
                    .border_color(t::border())
                    .flex()
                    .gap_3()
                    .child(self.row_face(
                        m,
                        32.,
                        div()
                            .size(px(32.))
                            .flex_none()
                            .rounded_full()
                            .bg(avatar_color(&m.author))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(t::on_fill())
                            .child(SharedString::from(initials(&m.author_name))),
                        cx,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .items_baseline()
                                    .gap_2()
                                    .child(webhook_face::row_name(m))
                                    .child(div().text_xs().text_color(t::faint()).child(SharedString::from(crate::local_time::when_label(m.sent_at)))),
                            )
                            .child(div().flex().flex_row().flex_wrap().items_center().text_color(t::text()).children(text))
                            .children(extra.map(|e| {
                                div().mt_1().flex().items_center().gap_1().text_sm().text_color(t::muted()).child(tw::icon("paperclip", px(14.)).text_color(t::faint())).child(tw::line(&e, px(14.)))
                            })),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(8.))
                            .right(px(8.))
                            .flex()
                            .gap_1()
                            .invisible()
                            .group_hover(group, |s| s.visible())
                            .child(
                                div()
                                    .id(("pin-jump", pi))
                                    .px_2()
                                    .py_0p5()
                                    .rounded(px(4.))
                                    .bg(t::hover_strong())
                                    .text_xs()
                                    .text_color(t::text())
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t::accent()))
                                    .child("Jump")
                                    .on_click(cx.listener(move |this, _, _, cx| this.jump_to(&jump, cx))),
                            )
                            // Only where core's can_pin says, as the
                            // phone's pins have it: a timeout, or a chat
                            // we can't post in, holds pins.
                            .when(m.actions.can_pin, |d| {
                                d.child(
                                    div()
                                        .id(("pin-unpin", pi))
                                        .size(px(22.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(4.))
                                        .bg(t::hover_strong())
                                        .cursor_pointer()
                                        .hover(|s| s.bg(t::danger()))
                                        .tooltip_text("Unpin")
                                        .child(tw::icon("x", px(14.)).text_color(t::text()))
                                        .on_click(cx.listener(move |this, _, _, cx| this.set_pinned(unpin.clone(), false, cx))),
                                )
                            }),
                    ),
            );
        }
        Some(
            div()
                .id("pins")
                .absolute()
                .top(px(52.))
                .right(px(16.))
                .w(px(440.))
                .rounded(px(8.))
                .bg(t::sidebar())
                .border_1()
                .border_color(t::border())
                .shadow_lg()
                .flex()
                .flex_col()
                .occlude()
                .child(
                    div()
                        .h(px(48.))
                        .px_4()
                        .flex()
                        .items_center()
                        .gap_2()
                        .bg(t::rail())
                        .rounded_t(px(8.))
                        .child(tw::icon("pin", px(20.)).text_color(t::muted()))
                        .child(div().flex_1().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(guild_core::app_words::PINNED_MESSAGES))
                        .child(div().text_xs().text_color(t::muted()).child(SharedString::from(match pinned.len() {
                            0 => String::new(),
                            1 => "1 pinned".into(),
                            n => format!("{n} pinned"),
                        }))),
                )
                .child(list)
                .into_any_element(),
        )
    }
}
