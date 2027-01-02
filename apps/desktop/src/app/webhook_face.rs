//! Webhook and bridged authors (a Discord member's post carried over by a
//! bridge, a CI bot's through a webhook): the picture their host sent for
//! them (`MessageView::webhook_avatar`), fetched and cached like any
//! attachment, else their initial; and their card, which Discord shows for
//! an app's post instead of a member's profile. What's after the name is
//! name_tag.rs's. See DESIGN.md, Bridges.

use super::*;

/// A webhook or bridged author: the name they posted as, their picture,
/// and whose app posted them.
#[derive(Clone)]
pub(super) struct WebhookWho {
    name: String,
    avatar: Option<Attachment>,
    host: String,
    host_name: String,
    /// What it was bridged from ("Discord"); none for a webhook's post.
    bridged_from: Option<String>,
    tag: Option<guild_core::name_tag::NameTag>,
}

/// Who posted `m`, if it came through a webhook or a bridge.
pub(super) fn who(m: &MessageView) -> Option<WebhookWho> {
    let name = m.webhook.clone()?;
    Some(WebhookWho { name, avatar: m.webhook_avatar.clone(), host: m.author.clone(), host_name: m.author_name.clone(), bridged_from: m.bridged_from.clone(), tag: m.tag.clone() })
}

/// A row's name in search, the inbox or pins: a webhook or bridged
/// author's, with its tag, as in the chat; else the author's, in their
/// role's colour.
pub(super) fn row_name(m: &MessageView) -> Div {
    match &m.webhook {
        Some(w) => div()
            .min_w(px(0.))
            .flex()
            .items_center()
            .gap_1p5()
            .child(div().min_w(px(0.)).font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(tw::line(w, px(16.))))
            .children(name_tag::of(m.tag.as_ref())),
        None => div().font_weight(FontWeight::SEMIBOLD).text_color(t::role_color(m.author_color)).child(tw::line(&m.author_name, px(16.))),
    }
}

/// Their card: who they are, and whose app posted them (the host's own
/// profile is a click away, but isn't theirs).
pub(super) struct WebhookCard {
    who: WebhookWho,
    at: Point<Pixels>,
}

impl GuildApp {
    /// Their picture, round, or their initial until (or unless) it loads.
    pub(super) fn webhook_face(&mut self, name: &str, avatar: Option<&Attachment>, size: f32, cx: &mut Context<Self>) -> Div {
        match avatar.and_then(|a| self.attachment_image(&AttSrc::Remote(a.clone()), cx)) {
            Some(Loaded::Image(image, _)) => div().size(px(size)).flex_none().rounded_full().child(img(image).size(px(size)).rounded_full().object_fit(ObjectFit::Cover)),
            _ => crate::webhooks::face(name, size),
        }
    }

    /// A row's picture in search, the inbox or pins: a webhook or bridged
    /// author's own (or their initial), else whoever wrote it.
    pub(super) fn row_face(&mut self, m: &MessageView, size: f32, cx: &mut Context<Self>) -> Div {
        match &m.webhook {
            Some(w) => self.webhook_face(w, m.webhook_avatar.as_ref(), size, cx),
            None => self.face(&m.author, &m.author_name, size, cx),
        }
    }

    /// A click on a webhook post's picture or name: its card, or closed
    /// again.
    pub(super) fn show_webhook(&mut self, who: WebhookWho, at: Point<Pixels>, cx: &mut Context<Self>) {
        let open = self.webhook_card.as_ref().is_some_and(|c| c.who.name == who.name && c.who.host == who.host);
        self.user_card = None;
        self.webhook_card = (!open).then_some(WebhookCard { who, at });
        cx.notify();
    }

    pub(super) fn render_webhook_card(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = self.webhook_card.as_ref()?;
        let WebhookWho { name, avatar, host, host_name, bridged_from, tag } = c.who.clone();
        let at = c.at;
        // Core's words, the phone's too.
        let how = guild_core::webhook::origin_line(&host_name, bridged_from.as_deref());
        let ring = t::menu();
        let face = self.webhook_face(&name, avatar.as_ref(), 80., cx);
        // Their picture, full size, on a click (viewer.rs).
        let face = match avatar.clone() {
            Some(a) => {
                let n = name.clone();
                div().id("webhook-card-photo").rounded_full().cursor_pointer().child(face).says(guild_core::spoken::words().show_picture.text()).on_click(cx.listener(move |this, _, window, cx| this.view_webhook_face(a.clone(), n.clone(), window, cx))).into_any_element()
            }
            None => face.into_any_element(),
        };
        let photo = div().mt(px(-44.)).size(px(88.)).p(px(4.)).rounded_full().bg(ring).child(face);
        let title = div()
            .pt_1()
            .flex()
            .items_center()
            .gap_1p5()
            .child(div().text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words_line(&name, px(20.)))
            .children(name_tag::of(tag.as_ref()));
        let view = guild_core::chat_pages::message::view_host(&host_name);
        let host_link = div()
            .id("webhook-card-host")
            .pt_1()
            .text_xs()
            .text_color(t::link())
            .cursor_pointer()
            .hover(|s| s.underline())
            .child(SharedString::from(view.clone()))
            .says(view)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.webhook_card = None;
                this.show_user(host.clone(), at, cx);
            }));
        let body = div()
            .px_4()
            .pb_4()
            .flex()
            .flex_col()
            .gap_1()
            .child(photo)
            .child(title)
            .child(div().mt_2().h(px(1.)).bg(t::border()))
            .child(div().pt_2().text_sm().text_color(t::muted()).child(SharedString::from(how)))
            .child(host_link);
        let card = div()
            .id("webhook-card")
            .occlude()
            .w(px(300.))
            .rounded(px(8.))
            .bg(t::menu())
            .border_1()
            .border_color(t::border())
            .shadow_lg()
            .overflow_hidden()
            .flex()
            .flex_col()
            .closes(cx.listener(|this, _, _, cx| {
                this.webhook_card = None;
                cx.notify();
            }))
            .aria_label(guild_core::spoken::does(guild_core::spoken::Does::ProfileOf, &name))
            .child(div().h(px(64.)).bg(t::accent()).opacity(0.85))
            .child(body);
        Some(deferred(anchored().position(at).snap_to_window_with_margin(px(8.)).child(card)).with_priority(2).into_any_element())
    }

    /// Open the card on the first webhook post in the channel shown (the
    /// screenshots).
    #[allow(dead_code)]
    pub fn debug_open_webhook_card(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(w) = self.messages.iter().filter(|m| m.webhook.as_deref() == Some(name)).find_map(who) {
            self.webhook_card = None;
            self.show_webhook(w, point(px(600.), px(180.)), cx);
        }
    }

    #[allow(dead_code)]
    pub fn debug_close_webhook_card(&mut self, cx: &mut Context<Self>) {
        self.webhook_card = None;
        cx.notify();
    }
}
