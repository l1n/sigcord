//! What only official Signal sends (guild_core::special), drawn as Signal
//! Desktop draws it: a shared contact's card with Message and Copy number;
//! a payment or gift badge as a notice that it needs the phone; a story
//! reply's "Replied to your story" line above its text; a story reaction
//! and a newer Signal's message as a quiet line. guild-core works out every
//! line, so the phones say the same (see DESIGN.md, What official Signal
//! sends).

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::Sizable as _;
use guild_core::special::{ContactView, SpecialView};
use std::cell::RefCell;
use guild_core::chat_pages::message::WORDS as W;

thread_local! {
    /// The number just copied, and when: its button says "Copied" a moment.
    static COPIED: RefCell<Option<(String, Instant)>> = const { RefCell::new(None) };
}

fn just_copied(value: &str) -> bool {
    COPIED.with(|c| c.borrow().as_ref().is_some_and(|(v, at)| v == value && at.elapsed() < Duration::from_secs(2)))
}

/// A story reply's line above its text, where a quote goes: the story
/// itself while it's still here, a click away (see DESIGN.md, Stories).
pub(super) fn story_line(m: &MessageView, cx: &mut Context<GuildApp>) -> Option<AnyElement> {
    let s = m.special.as_ref().filter(|s| s.kind == "story_reply" && !m.deleted)?;
    Some(
        div()
            .flex()
            .items_center()
            .gap_1()
            .pl(px(56.))
            .pt_1()
            .text_xs()
            .text_color(t::muted())
            .child(div().w(px(28.)).h(px(8.)).border_l_2().border_t_2().border_color(t::faint()).rounded_tl(px(6.)).mt_1())
            .child(tw::icon("circle-dashed", px(14.)).text_color(t::muted()))
            .child(tw::line(&s.text, px(14.)))
            .children(s.story.as_ref().map(|l| story_link(l, ("story-link-reply", m.sent_at), cx)))
            .into_any_element(),
    )
}

/// "Ada · Story" and what it was, opening the story.
fn story_link(l: &guild_core::special::StoryLink, id: (&'static str, u64), cx: &mut Context<GuildApp>) -> AnyElement {
    let r = guild_core::stories::StoryRef { author: l.author.clone(), sent_at: l.sent_at };
    let what: String = l.what.chars().take(60).collect();
    div()
        .id(ElementId::NamedInteger(id.0.into(), id.1))
        .ml_1()
        .px_1p5()
        .rounded(px(4.))
        .border_l_2()
        .border_color(t::accent())
        .bg(t::hover())
        .flex()
        .items_center()
        .gap_1()
        .cursor_pointer()
        .hover(|s| s.bg(t::hover_strong()))
        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(SharedString::from(l.label.clone())))
        .child(div().text_color(t::muted()).child(SharedString::from(what.clone())))
        .says(guild_core::spoken::line([l.label.clone(), what]))
        .on_click(cx.listener(move |this, _, window, cx| this.open_stories(Some(r.clone()), window, cx)))
        .into_any_element()
}

/// The one line search results and the inbox show for it.
pub(super) fn summary(m: &MessageView) -> Option<(&'static str, String)> {
    let s = m.special.as_ref()?;
    Some((icon_of(s), s.summary.clone()))
}

fn icon_of(s: &SpecialView) -> &'static str {
    match s.kind.as_str() {
        "contact" => "contact-round",
        "payment" => "credit-card",
        "gift_badge" => "gift",
        "story_reply" | "story_reaction" => "circle-dashed",
        _ => "info",
    }
}

impl GuildApp {
    /// What goes under the message's text (nothing for a story reply,
    /// whose line is above it).
    pub(super) fn render_special(&mut self, ix: usize, m: &MessageView, cx: &mut Context<Self>) -> Option<AnyElement> {
        let s = m.special.clone()?;
        Some(match s.kind.as_str() {
            "story_reply" => return None,
            "contact" => div()
                .flex()
                .flex_col()
                .gap_2()
                .children(s.contacts.iter().enumerate().map(|(ci, c)| self.contact_card(ix * 10 + ci, c, cx)))
                .into_any_element(),
            "story_reaction" => {
                let link = s.story.as_ref().map(|l| story_link(l, ("story-link-reaction", m.sent_at), cx));
                div().flex().items_center().gap_1().child(quiet_line(&s)).children(link).into_any_element()
            }
            "unsupported" => quiet_line(&s),
            _ => notice(&s),
        })
    }

    fn contact_card(&mut self, id: usize, c: &ContactView, cx: &mut Context<Self>) -> AnyElement {
        let photo = c.avatar.clone().and_then(|a| match self.attachment_image(&AttSrc::Remote(a), cx) {
            Some(Loaded::Image(image, _)) => Some(img(image).size(px(48.)).rounded_full().into_any_element()),
            _ => None,
        });
        let first_number = c.numbers.first().map(|f| f.value.clone());
        let copied = first_number.as_deref().is_some_and(just_copied);
        let peer = c.aci.clone();
        card(id, c, photo)
            .max_w(px(self.in_message(340.)))
            .when(peer.is_some() || first_number.is_some(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .pt_1()
                        .when_some(peer, |d, aci| {
                            d.child(Button::new(("contact-message", id)).small().primary().label(W.message_them.text()).on_click(cx.listener(move |this, _, _, cx| this.open_dm_with(Aci(aci.clone()), cx))))
                        })
                        .when_some(first_number, |d, number| {
                            d.child(Button::new(("contact-copy", id)).small().label(if copied { W.copied } else { W.copy_number }.text()).on_click(cx.listener(move |_, _, _, cx| {
                                crate::copied::copy(number.clone(), crate::copied::What::Text, cx);
                                COPIED.with(|c| *c.borrow_mut() = Some((number.clone(), Instant::now())));
                                cx.notify();
                            })))
                        }),
                )
            })
            .into_any_element()
    }
}

/// The card itself: `photo`, or their initial, and what's on it.
fn card(id: usize, c: &ContactView, photo: Option<AnyElement>) -> Stateful<Div> {
    let face = photo.unwrap_or_else(|| {
        let initial: String = c.name.chars().find(|ch| ch.is_alphanumeric()).map(|ch| ch.to_uppercase().collect()).unwrap_or_else(|| "?".into());
        div()
            .size(px(48.))
            .rounded_full()
            .bg(t::accent())
            .flex()
            .items_center()
            .justify_center()
            .text_color(gpui::white())
            .font_weight(FontWeight::SEMIBOLD)
            .text_lg()
            .child(SharedString::from(initial))
            .into_any_element()
    });
    let field = |icon: &'static str, value: &str, label: &str| {
        div()
            .flex()
            .items_center()
            .gap_2()
            .text_sm()
            .child(tw::icon(icon, px(14.)).text_color(t::muted()))
            .child(div().debug_selector(|| format!("contact-{icon}")).min_w(px(0.)).text_color(t::text()).child(SharedString::from(value.to_string())))
            .when(!label.is_empty(), |d| d.child(div().text_xs().text_color(t::faint()).child(SharedString::from(label.to_string()))))
    };
    div()
        .id(("contact-card", id))
        .debug_selector(|| "box-contact".into())
        .w(px(340.))
        .mt_1()
        .p_3()
        .rounded(px(8.))
        .bg(t::sidebar())
        .border_1()
        .border_color(t::border())
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(face)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(tw::line(&c.name, px(16.))))
                        .when(!c.organization.is_empty(), |d| d.child(div().text_xs().text_color(t::muted()).child(SharedString::from(c.organization.clone())))),
                ),
        )
        .children(c.numbers.iter().map(|f| field("phone", &f.value, &f.label)))
        .children(c.emails.iter().map(|f| field("mail", &f.value, &f.label)))
        .children(c.addresses.iter().map(|f| field("map-pin", &f.value, &f.label)))
}

/// One about to be sent (app/share_contact.rs), as they'll see it: its
/// buttons are there and do nothing.
pub(super) fn contact_preview(c: &ContactView, face: Option<Div>) -> AnyElement {
    use gpui_kit::component::Disableable as _;
    card(usize::MAX, c, face.map(|f| f.into_any_element()))
        .when(c.aci.is_some() || !c.numbers.is_empty(), |d| {
            d.child(
                div()
                    .flex()
                    .gap_2()
                    .pt_1()
                    .when(c.aci.is_some(), |d| d.child(Button::new("preview-message").small().primary().label(W.message_them.text()).disabled(true)))
                    .when(!c.numbers.is_empty(), |d| d.child(Button::new("preview-copy").small().label(W.copy_number.text()).disabled(true))),
            )
        })
        .into_any_element()
}

/// A payment or gift badge: what happened, and that the phone has it.
fn notice(s: &SpecialView) -> AnyElement {
    div()
        .debug_selector(|| "box-notice".into())
        .w(px(340.))
        .max_w_full()
        .mt_1()
        .px_4()
        .py_3()
        .rounded(px(8.))
        .bg(t::sidebar())
        .border_1()
        .border_color(t::border())
        .flex()
        .items_center()
        .gap_3()
        .child(div().size(px(40.)).flex_none().rounded_full().bg(t::chat()).flex().items_center().justify_center().child(tw::icon(icon_of(s), px(20.)).text_color(t::muted())))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(SharedString::from(s.title.clone())))
                .child(div().text_sm().text_color(t::text()).child(tw::line(&s.text, px(14.))))
                .when(!s.note.is_empty(), |d| d.child(div().text_sm().italic().text_color(t::text()).child(tw::line(&format!("“{}”", s.note), px(14.)))))
                .when(!s.detail.is_empty(), |d| d.child(div().text_xs().text_color(t::muted()).child(SharedString::from(s.detail.clone())))),
        )
        .into_any_element()
}

/// A story reaction, or a message we can't read: a quiet line, as Signal's
/// own notices.
fn quiet_line(s: &SpecialView) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .italic()
                .text_color(t::muted())
                .child(tw::icon(icon_of(s), px(14.)).text_color(t::muted()))
                .child(tw::line(&s.text, px(16.))),
        )
        .when(!s.detail.is_empty(), |d| d.child(div().text_xs().text_color(t::faint()).child(SharedString::from(s.detail.clone()))))
        .into_any_element()
}
