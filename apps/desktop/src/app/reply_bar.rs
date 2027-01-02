//! Over a box while we reply, the chat's or a thread's: to whom and what,
//! in core's words (`chat_pages::composer::replying`), and the way out of
//! it. The thread's said only to whom.

use super::*;
use crate::one_line::{self, Piece};
use guild_core::bidi;
use guild_core::chat_pages::composer;
use guild_core::emoji::{segment, Segment};
use guild_core::lang::Line;

impl Reply {
    /// To `m`, whose name is the one it was posted under ("Dee", not her
    /// host).
    pub(super) fn to(target: MessageRef, m: &MessageView) -> Reply {
        Reply { target, author_name: m.webhook.clone().unwrap_or_else(|| m.author_name.clone()), text: m.in_a_line().into() }
    }

    pub(super) fn line(&self) -> Line {
        composer::replying(&self.author_name, &self.text)
    }
}

impl GuildApp {
    /// The box answering somebody who said something, or nobody (the shots).
    #[allow(dead_code)]
    pub fn debug_replying(&mut self, to: Option<(&str, &str)>, cx: &mut Context<Self>) {
        let target = self.messages.last().and_then(|m| self.message_ref(m));
        self.reply = to.zip(target).map(|((who, text), target)| Reply { target, author_name: who.into(), text: text.into() });
        cx.notify();
    }
}

/// `tag`: what's after the name. `key` is its button's.
pub(super) fn bar(line: &Line, tag: Option<&guild_core::name_tag::NameTag>, key: &'static str, cancel: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .px_3()
        .py_1p5()
        .rounded_t(px(8.))
        .bg(t::sidebar())
        .text_xs()
        .text_color(t::muted())
        .gap_1()
        .child(div().flex_1().min_w(px(0.)).debug_selector(|| "reply-line".into()).words_as(&guild_core::spoken::aloud(&line.plain()), drawn(line, name_tag::of_replied(tag))))
        .child(
            div()
                .id(key)
                .px_1()
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|s| s.bg(t::hover_strong()))
                .child(tw::icon("x", px(14.)).text_color(t::muted()))
                .says(guild_core::spoken::words().cancel_reply.text())
                .on_click(cancel),
        )
}

/// On one row, cut with "…", the name bold and its tag after it.
fn drawn(line: &Line, tag: Option<AnyElement>) -> Div {
    let plain = line.plain();
    let row = || div().flex().flex_row().items_center().min_w(px(0.)).overflow_hidden();
    if bidi::any(&plain) {
        // Its order is the text's own business: the tag stands before it,
        // and with an emoji in it the name isn't bold.
        let pictures = segment(&plain, None).iter().any(|s| !matches!(s, Segment::Text { .. }));
        let words = if pictures { tw::line(&plain, px(14.)) } else { crate::settings::bold_names(line).truncate() };
        return row().gap_1().children(tag).child(div().flex_1().min_w(px(0.)).child(words));
    }
    let mut tag = tag.map(|t| Piece::Whole(div().flex_none().mx(px(4.)).child(t).into_any_element()));
    let mut pieces = vec![];
    for part in &line.0 {
        pieces.extend(segment(&part.text, None).into_iter().map(|s| match s {
            Segment::Text { text } if part.bold => Piece::Bold(text.into()),
            Segment::Text { text } => Piece::Text(text.into()),
            Segment::Emoji { text, files } => Piece::Whole(div().flex_none().mx(px(1.)).child(tw::emoji_files(&text, &files, px(14.))).into_any_element()),
            Segment::Custom { fallback, .. } => Piece::Text(fallback.into()),
        }));
        if part.bold {
            pieces.extend(tag.take());
        }
    }
    row().child(one_line::row(pieces))
}
