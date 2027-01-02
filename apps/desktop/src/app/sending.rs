//! Our messages on their way out (see DESIGN.md, Sending files): faded
//! until sent; for files, a bar (or a spinner, where the backend can't
//! count bytes) over the foot of their files with Cancel; and "Couldn't
//! send" with Retry and Delete (and Verify first, if Signal's spam check
//! held it up: captcha.rs; Delete alone if its file is gone). A new forum
//! post on its way gets the same line in the post list, a media post the
//! strip over its tile's cover; one that went without its thread says so
//! ("Couldn't make the thread"). Core keeps them; this draws them, patches
//! a row as its upload moves on, and hands the sent copy the picture
//! already drawn.

use super::*;
use guild_core::lang::sentence;
use guild_core::outbox::SendingView;
use guild_core::send_offers::{offers, SendAct};

/// Our message sent at `sent_at` that's still on its way, a card's video
/// included.
fn going(msgs: &mut [MessageView], sent_at: u64) -> Option<&mut MessageView> {
    let ours = |m: &MessageView| m.is_me && m.sent_at == sent_at && m.sending.is_some();
    msgs.iter_mut().find_map(|m| if ours(m) { Some(m) } else { m.card_video.as_deref_mut().filter(|v| ours(v)) })
}

impl GuildApp {
    /// A step of an upload in the open channel: patch its row alone, not
    /// the whole page.
    pub(super) fn apply_upload(&mut self, sent_at: u64, sending: SendingView) {
        if let Some(m) = going(&mut self.messages, sent_at) {
            m.sending = Some(sending.clone());
        }
        // The open thread's too: a new media post's file is its root.
        if let Some(t) = self.thread.as_mut() {
            if let Some(m) = going(&mut t.messages, sent_at) {
                m.sending = Some(sending.clone());
            }
            if let Some(v) = t.view.as_mut().filter(|v| v.root_sent_at == sent_at && v.sending.is_some()) {
                v.sending = Some(sending);
            }
        }
    }

    /// The rows still sending, before a reload replaces them.
    pub(super) fn sending_rows(&self) -> Vec<MessageView> {
        self.messages.iter().filter(|m| m.sending.is_some()).cloned().collect()
    }

    /// A sent copy takes the place of its sending row under the same
    /// timestamp, with its files under their uploaded ids: give those the
    /// pictures already drawn, so the placeholder doesn't flash.
    pub(super) fn carry_previews(&mut self, before: Vec<MessageView>) {
        for old in before {
            let Some(new) = self.messages.iter().find(|m| m.is_me && m.sent_at == old.sent_at && m.sending.is_none()) else { continue };
            let pairs: Vec<(String, Attachment)> = old.attachments.iter().zip(&new.attachments).map(|(a, b)| (a.id.clone(), b.clone())).collect();
            for (from, to) in pairs {
                let Some(mut l) = self.attachments.get(&from).cloned() else { continue };
                if let Loaded::Image(p, _) = &mut l {
                    // The same picture, read from the sent copy from now on:
                    // the waiting one is done with.
                    *p = p.clone().read_from(&self.att_picture(&AttSrc::Remote(to.clone())));
                }
                self.attachments.entry(to.id).or_insert(l);
            }
        }
    }

    /// A sending message's file: faded, with a strip over its foot (a bar
    /// or spinner, the bytes and ✕; or "Couldn't send" with Retry and
    /// Delete). Over it, not under it, so the row is the same height
    /// before and after, and the chat doesn't move when it's sent.
    pub(super) fn with_sending(&mut self, id: usize, m: &MessageView, s: &SendingView, el: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let strip = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .min_h(px(30.))
            .px_2()
            .rounded_b(px(8.))
            .bg(rgba(0x000000b8))
            .overflow_hidden()
            .text_color(t::on_fill());
        div()
            .relative()
            .child(div().opacity(0.6).child(el))
            .child(self.sending_bits(id, &m.group, m.sent_at, s, strip, t::on_fill(), cx))
            .into_any_element()
    }

    /// The same as a line, for a message with no file to put it over
    /// (view-once). A text gets one only if it fails: a strip under every
    /// message as it goes would flash; its fade says it's going.
    pub(super) fn render_sending_line(&mut self, ix: usize, m: &MessageView, s: &SendingView, cx: &mut Context<Self>) -> AnyElement {
        if !m.view_once && m.attachments.is_empty() && !s.failed() {
            return div().into_any_element();
        }
        let line = div().mt_1().text_color(t::muted());
        self.sending_bits(ix * 100 + 99, &m.group, m.sent_at, s, line, t::muted(), cx)
    }

    /// A new forum post of ours on its way, in the post list: "Sending…"
    /// (with its upload, if it has a file), or "Couldn't send" with Retry
    /// and Delete (which takes its thread).
    pub(super) fn render_post_sending(&mut self, i: usize, p: &ThreadView, s: &SendingView, cx: &mut Context<Self>) -> AnyElement {
        let line = div().pt_1().text_color(t::muted());
        if !s.failed() && p.cover.is_none() {
            return line.flex().items_center().gap_2().text_xs().child(crate::invites::spinner()).child(s.label()).into_any_element();
        }
        self.sending_bits(500_000 + i, &p.group, p.root_sent_at, s, line, t::muted(), cx)
    }

    /// A media post of ours on its way, in the grid: its cover faded, with
    /// the strip a file gets over its foot.
    pub(super) fn with_post_sending(&mut self, i: usize, p: &ThreadView, s: &SendingView, cover: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let strip = div().absolute().left_0().right_0().bottom_0().min_h(px(30.)).px_2().bg(rgba(0x000000b8)).overflow_hidden().text_color(t::on_fill());
        div()
            .relative()
            .size_full()
            .child(div().size_full().opacity(0.6).child(cover))
            .child(self.sending_bits(600_000 + i, &p.group, p.root_sent_at, s, strip, t::on_fill(), cx))
            .into_any_element()
    }

    /// `fg`: the ✕'s colour (an icon has none of its own).
    #[allow(clippy::too_many_arguments)]
    fn sending_bits(&mut self, id: usize, group: &str, sent_at: u64, s: &SendingView, base: Div, fg: Rgba, cx: &mut Context<Self>) -> AnyElement {
        let target = group_id(group).ok().map(|g| (g, sent_at));
        let base = base.flex().items_center().gap_2().text_xs();
        let link = |key: &'static str, label: &'static str| {
            div().id((key, id)).flex_none().text_color(t::link()).cursor_pointer().hover(|s| s.underline()).child(label).says(label)
        };
        if s.failed() {
            let why = s.error.clone().map(|e| sentence(&e)).unwrap_or_default();
            // Core says which there are.
            let links = offers(s).into_iter().map(|o| {
                let key = match o.does {
                    SendAct::Verify => "send-verify",
                    SendAct::Retry => "send-retry",
                    SendAct::Delete => "send-delete",
                    SendAct::Cancel => "send-cancel",
                };
                let target = target.clone();
                link(key, o.label).on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    let done = match (&target, o.does) {
                        (_, SendAct::Verify) => {
                            this.open_verify(window, cx);
                            Ok(())
                        }
                        (Some((g, at)), SendAct::Retry) => this.client.retry_send(g, *at),
                        (Some((g, at)), SendAct::Delete) => this.client.discard_send(g, *at),
                        _ => Ok(()),
                    };
                    if let Err(e) = done {
                        this.notify_error(moderation::error_text(&e), cx);
                    }
                    cx.notify();
                }))
            });
            // What to do about it goes on a line below where there's no room.
            return base
                .flex_wrap()
                .gap_y_0()
                .id(("send-failed", id))
                .tooltip_text(why)
                .child(tw::icon("triangle-alert", px(14.)).text_color(t::danger_text()))
                .child(div().flex_auto().min_w(px(0.)).truncate().font_weight(FontWeight::SEMIBOLD).text_color(t::danger_text()).child(SharedString::from(s.label())))
                .children(links.collect::<Vec<_>>())
                .into_any_element();
        }
        // A real figure gets a bar; otherwise a spinner says it's going.
        let progress: AnyElement = match s.fraction() {
            Some(f) => div()
                .flex_none()
                .w(px(72.))
                .h(px(4.))
                .rounded_full()
                .bg(t::hover_strong())
                .child(div().h_full().w(relative(f)).rounded_full().bg(t::accent()))
                .into_any_element(),
            None => crate::invites::spinner().into_any_element(),
        };
        base.id(("sending", id))
            .child(progress)
            .child(div().flex_none().child(SharedString::from(s.label())))
            .child(div().flex_1().min_w(px(0.)).truncate().opacity(0.75).children(s.bytes_label().map(SharedString::from)))
            .when_some(offers(s).into_iter().find(|o| o.does == SendAct::Cancel), |d, o| {
                d.child(
                    div()
                        .id(("send-cancel", id))
                        .flex_none()
                        .size(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(t::hover_strong()))
                        .child(tw::icon("x", px(14.)).text_color(fg))
                        .says_tip(o.label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if let Some((g, at)) = &target {
                                // Too late is fine: it's on its way.
                                let _ = this.client.cancel_send(g, *at);
                            }
                            cx.notify();
                        })),
                )
            })
            .into_any_element()
    }
}

