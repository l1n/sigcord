//! What stands after a name, as core says (`guild_core::name_tag`): APP
//! for a webhook's post, and for one a bridge brought, where its author is;
//! and, quiet, on a channel that's bridged. See DESIGN.md, Bridges.

use super::*;
use guild_core::name_tag::{Mark, NameTag};

/// As tall as the APP tag.
const SIZE: f32 = 14.;

/// The service's picture, with its name for a tooltip: none for APP.
/// What a screen reader says of it is in the row's own words. `id` is one
/// of its own in the row it's in.
fn mark(tag: &NameTag, id: &'static str, ink: Hsla) -> Option<AnyElement> {
    let icon = match tag.mark {
        Mark::App => return None,
        Mark::Discord => "discord",
        Mark::Link => "link",
    };
    // In the middle where the row's words are on one baseline too.
    let it = div().id(id).debug_selector(move || id.into()).flex_none().self_center().child(tw::icon(icon, px(SIZE)).text_color(ink));
    Some(it.when_some(tag.tip.clone(), |d, tip| d.tooltip_text(tip)).into_any_element())
}

/// In the service's colour, or one that can be read here.
fn in_color(tag: &NameTag, id: &'static str) -> Option<AnyElement> {
    mark(tag, id, tag.ink.map_or(t::muted().into(), |c| t::brand(c, chat_style::more_contrast()).into()))
}

/// After an author's name.
pub(super) fn of(tag: Option<&NameTag>) -> Option<AnyElement> {
    let tag = tag?;
    in_color(tag, "name-tag").or_else(|| Some(crate::webhooks::app_tag().into_any_element()))
}

/// After the name of someone replied to, where APP isn't said.
pub(super) fn of_replied(tag: Option<&NameTag>) -> Option<AnyElement> {
    in_color(tag?, "replied-tag")
}

/// After a channel's name: in the list, and (`open`) over the chat.
pub(super) fn of_channel(tag: Option<&NameTag>, open: bool) -> Option<AnyElement> {
    mark(tag?, if open { "open-bridged" } else { "bridged" }, t::faint().into())
}

/// Of the message a reply is to, while `messages` has it.
pub(super) fn of_target<'a>(messages: &'a [MessageView], to: &MessageRef) -> Option<&'a NameTag> {
    messages.iter().find(|m| m.sent_at == to.sent_at && m.author == to.author.0)?.tag.as_ref()
}
