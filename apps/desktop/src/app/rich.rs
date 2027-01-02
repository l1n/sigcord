//! Message text with Signal's formatting and mentions, Discord style, and
//! the composer's mention tokens.
//!
//! Text is laid out word by word in a wrapping row, so bold, code, spoilers,
//! mention pills and inline emoji all flow and wrap together like a
//! paragraph. One with Arabic or Hebrew in it goes another way, by
//! `both_ways` (docs/design/right-to-left.md).

use super::*;
use crate::both_ways;
use gpui_kit::component::input::{InlineToken, InputContent};
use gpui_kit::component::ActiveTheme as _;
use guild_core::bidi::{self, Bit};
use guild_core::rich::{Span, Style};

/// Discord's inline code background.
fn code_bg() -> Rgba {
    t::input_bg()
}
fn spoiler_hidden() -> Rgba {
    t::spoiler()
}
fn spoiler_shown() -> Rgba {
    t::spoiler_shown()
}
/// A mention pill, and one naming us.
fn mention_bg(me: bool) -> Rgba {
    t::mention_pill(me)
}
fn mention_text(me: bool) -> Rgba {
    if me {
        t::text_strong()
    } else {
        t::mention_text()
    }
}
/// The row tint and left bar of a message that mentions us.
pub(super) fn mention_row_bg() -> Rgba {
    t::mention_row(false)
}
pub(super) fn mention_row_hover() -> Rgba {
    t::mention_row(true)
}
pub(super) fn mention_bar() -> Rgba {
    t::mention_bar()
}

/// Split text into words, each keeping the whitespace after it, so a
/// wrapping row breaks lines between words.
fn words(text: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut start = 0;
    let mut in_space = false;
    for (i, c) in text.char_indices() {
        let space = c.is_whitespace();
        if !space && in_space && i > start {
            out.push(&text[start..i]);
            start = i;
        }
        in_space = space;
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

/// Longer than this many letters, a word or a link can be wider than the
/// row it's in: a small window's chat has some 40, a card fewer.
const LONG: usize = 20;

/// A word or a link is on one line. One that's wider than its row breaks at
/// the row's edge, and doesn't run out of it.
fn unbroken<E: Styled + InteractiveElement>(d: E, text: &SharedString) -> E {
    let name = text.clone();
    let d = d.debug_selector(move || format!("word-{name}"));
    if text.chars().nth(LONG).is_none() {
        return d.whitespace_nowrap();
    }
    d.max_w_full()
}

/// Bold, italic, underline, strikethrough and code on one run of text.
fn style_text<E: Styled>(mut e: E, st: &Style, mono: &SharedString) -> E {
    if st.bold {
        e = e.font_weight(FontWeight::BOLD);
    }
    if st.italic {
        e = e.italic();
    }
    if st.strikethrough {
        e = e.line_through();
    }
    if st.underline {
        e = e.underline();
    }
    if st.monospace {
        e = e.font_family(mono.clone()).bg(code_bg());
    }
    e
}

/// Where a piece sits in its run of styled background, for rounding.
#[derive(Clone, Copy)]
struct Edge {
    first: bool,
    last: bool,
}

fn round_edges<E: Styled>(mut e: E, edge: Edge) -> E {
    if edge.first {
        e = e.rounded_l(px(3.)).pl(px(2.));
    }
    if edge.last {
        e = e.rounded_r(px(3.)).pr(px(2.));
    }
    e
}

/// How a span is drawn, beside its own style.
pub(super) struct Look {
    /// Its spoiler's: what's been shown goes by it.
    pub key: (String, u64, usize),
    pub hidden: bool,
    /// Code and spoiler backgrounds join across neighbouring spans.
    edge: Edge,
    /// An emoji's size.
    pub emoji: Pixels,
}

impl GuildApp {
    /// The message's text as wrapping pieces: words, emoji, mention pills
    /// and spoilers.
    pub(super) fn render_text(&mut self, m: &MessageView, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.render_text_then(m, vec![], cx)
    }

    /// The text, and what stands after it on its last line.
    pub(super) fn render_text_then(&mut self, m: &MessageView, after: Vec<AnyElement>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let old: Vec<Span>;
        let spans = match m.spans.is_empty() {
            true => {
                old = m.segments.iter().cloned().map(|segment| Span { segment, style: Style::default(), mention: None, link: None, masked: false, group: None }).collect();
                &old
            }
            false => &m.spans,
        };
        let looks = self.looks(m, spans);
        if m.blocks.is_empty() {
            return self.lines_of(m, spans, &looks, &m.right_to_left, after, cx);
        }
        self.text_blocks(m, looks, after, cx)
    }

    /// Some of a message's spans as the pieces of a wrapping row. `right`:
    /// its lines that start at the right edge, as `MessageView::right_to_left`.
    pub(super) fn lines_of(&mut self, m: &MessageView, spans: &[Span], looks: &[Look], right: &[bool], after: Vec<AnyElement>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !right.is_empty() {
            return self.text_both_ways(m, spans, looks, right, after, cx);
        }
        let mono = cx.theme().mono_font_family.clone();
        let mut out: Vec<AnyElement> = vec![];
        for (span, look) in spans.iter().zip(looks) {
            if let Some(whole) = self.whole(m, span, span.text(), look, &mono, cx) {
                out.push(whole);
                continue;
            }
            let lines: Vec<&str> = span.text().split('\n').collect();
            let nlines = lines.len();
            for (li, line) in lines.into_iter().enumerate() {
                if li > 0 {
                    // A line break: a full-width item of no height.
                    out.push(div().w_full().h(px(0.)).into_any_element());
                    if line.is_empty() && li + 1 < nlines {
                        out.push(div().w_full().h(px(20.)).into_any_element());
                        continue;
                    }
                }
                let ws = words(line);
                let nw = ws.len();
                for (wi, w) in ws.into_iter().enumerate() {
                    let edge = Edge { first: look.edge.first && li == 0 && wi == 0, last: look.edge.last && li + 1 == nlines && wi + 1 == nw };
                    out.push(self.some_of(span, w, li == 0 && wi == 0, edge, look, &mono, cx));
                }
            }
        }
        out.extend(after);
        out
    }

    /// The same for a text with Arabic or Hebrew in it: a row of its own for
    /// each line, whose pieces core puts in order.
    fn text_both_ways(&mut self, m: &MessageView, spans: &[Span], looks: &[Look], right: &[bool], after: Vec<AnyElement>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mono = cx.theme().mono_font_family.clone();
        let lines = guild_core::rich::lines(spans);
        let (end, mut after) = (lines.len() - 1, after);
        let mut out: Vec<AnyElement> = vec![];
        for (li, (line, right)) in lines.into_iter().zip(right).enumerate() {
            let after = if li == end { std::mem::take(&mut after) } else { vec![] };
            if line.is_empty() && after.is_empty() {
                if li < end {
                    out.push(div().w_full().h(px(20.)).into_any_element());
                }
                continue;
            }
            let bits: Vec<Bit> = line.iter().map(|(i, at)| spans[*i].bit(at.clone())).chain(after.iter().map(|_| Bit::Whole)).collect();
            let cut = bidi::line(&bits, *right);
            let mut after = after.into_iter();
            let mut pieces = vec![];
            for p in &cut.pieces {
                let Some((i, at)) = line.get(p.bit) else {
                    // Its own margin is on its left.
                    pieces.extend(after.next().map(|a| div().flex_none().when(*right, |d| d.pr(px(4.))).child(a).into_any_element()));
                    continue;
                };
                let (span, look) = (&spans[*i], &looks[*i]);
                let at = if bits[p.bit] == Bit::Whole { at.clone() } else { at.start + p.text.start..at.start + p.text.end };
                let text = p.turned.as_deref().unwrap_or(&span.text()[at.clone()]);
                let el = self.whole(m, span, text, look, &mono, cx).unwrap_or_else(|| {
                    // The first of what reads from the right is at the right.
                    let (first, last) = (look.edge.first && at.start == 0, look.edge.last && at.end == span.text().len());
                    let edge = if p.from_right() { Edge { first: last, last: first } } else { Edge { first, last } };
                    self.some_of(span, text, at.start == 0, edge, look, &mono, cx)
                });
                // One that may be wider than the row gives way to what's with it.
                let long = text.chars().nth(LONG).is_some();
                pieces.push(div().map(|d| if long { d.min_w(px(0.)).max_w_full() } else { d.flex_none() }).child(el).into_any_element());
            }
            out.push(both_ways::rows(cut, pieces).into_any_element());
        }
        out
    }

    fn looks(&self, m: &MessageView, spans: &[Span]) -> Vec<Look> {
        // Spoilers reveal one run at a time, like Discord.
        let mut run = 0usize;
        let mut prev_spoiler = false;
        let look = |(i, span): (usize, &Span)| {
            let st = span.style;
            if st.spoiler && !prev_spoiler {
                run += 1;
            }
            prev_spoiler = st.spoiler;
            let key = (m.group.clone(), m.sent_at, run);
            let hidden = st.spoiler && !self.revealed.contains(&key);
            let joins = |other: Option<&Span>| other.map(|o| (st.monospace && o.style.monospace) || (st.spoiler && o.style.spoiler)).unwrap_or(false);
            let edge = Edge { first: !joins(i.checked_sub(1).and_then(|i| spans.get(i))), last: !joins(spans.get(i + 1)) };
            // Core says when it's just a few emoji, drawn large.
            Look { key, hidden, edge, emoji: if m.jumbo { px(48.) } else { px(22.) } }
        };
        spans.iter().enumerate().map(look).collect()
    }

    /// A span that's drawn in one piece: an emoji, a mention, a link that
    /// isn't hidden. None for words.
    fn whole(&mut self, m: &MessageView, span: &Span, text: &str, look: &Look, mono: &SharedString, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (st, hidden, key) = (span.style, look.hidden, &look.key);
        if let Some(aci) = &span.mention {
            let mine = *aci == self.client.me().0;
            self.emoji_seq += 1;
            let aci2 = aci.clone();
            let key2 = key.clone();
            let pill = div()
                .id(("mention", self.emoji_seq))
                .flex_none()
                .whitespace_nowrap()
                .px(px(2.))
                .rounded(px(3.))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer();
            let pill = style_text(pill, &Style { monospace: false, ..st }, mono);
            let pill = if hidden {
                pill.bg(spoiler_hidden()).text_color(transparent_black()).says(guild_core::spoken::words().show_spoilers.text()).on_click(cx.listener(move |this, _, _, cx| {
                    this.revealed.insert(key2.clone());
                    cx.notify();
                }))
            } else {
                pill.bg(mention_bg(mine))
                    .text_color(mention_text(mine))
                    .hover(|s| s.bg(t::accent()).text_color(t::on_accent()))
                    .tooltip_text(guild_core::chat_pages::message::WORDS.show_profile.text())
                    .on_mouse_down(MouseButton::Right, Self::person_menu_on(Some(aci.clone()), cx))
                    .says(text.to_string())
                    .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| this.show_user(aci2.clone(), ev.position(), cx)))
            };
            return Some(pill.child(SharedString::from(text.to_string())).into_any_element());
        }
        let seg = match &span.segment {
            // @everyone, @here and @Role, as core found them: coloured like
            // the role. And links, core's too. A hidden spoiler hides both.
            Segment::Text { .. } if hidden => return None,
            Segment::Text { .. } => {
                if let Some(k) = span.group {
                    return Some(self.group_pill(text, m.group_mentions.get(k as usize).and_then(|g| g.color), &st, mono));
                }
                return span.link.as_ref().filter(|_| !span.masked).map(|url| self.link(text, url, Some(url), &st, mono, cx));
            }
            seg => seg,
        };
        let el = self.emoji_el(seg, look.emoji, cx);
        if st.spoiler {
            self.emoji_seq += 1;
            let key2 = key.clone();
            let wrap = div()
                .id(("spoiler-e", self.emoji_seq))
                .flex_none()
                .rounded(px(4.))
                .bg(if hidden { spoiler_hidden() } else { spoiler_shown() })
                .when(hidden, |d| {
                    d.cursor_pointer().says(guild_core::spoken::words().show_spoilers.text()).on_click(cx.listener(move |this, _, _, cx| {
                        this.revealed.insert(key2.clone());
                        cx.notify();
                    }))
                })
                .child(div().when(hidden, |d| d.opacity(0.)).child(el));
            return Some(wrap.into_any_element());
        }
        let Segment::Custom { name, pack_id, pack_key, sticker_id, .. } = seg else { return Some(el) };
        // A click: the emoji's card, as Discord's (viewer.rs).
        self.emoji_seq += 1;
        let (name, pack, id) = (name.clone(), PackRef { pack_id: pack_id.clone(), pack_key: pack_key.clone() }, *sticker_id);
        let said = name.clone();
        let open = div().id(("emoji-open", self.emoji_seq)).flex_none().cursor_pointer().child(el).says(guild_core::spoken::does(guild_core::spoken::Does::AboutEmoji, &said)).on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.show_emoji_card(name.clone(), pack.clone(), id, ev.position(), cx)
        }));
        Some(open.into_any_element())
    }

    /// "@Night Shift" in its role's colour; @everyone and @here like a mention.
    fn group_pill(&mut self, text: &str, color: Option<u32>, st: &Style, mono: &SharedString) -> AnyElement {
        let pill = div().flex_none().whitespace_nowrap().px(px(2.)).rounded(px(3.)).font_weight(FontWeight::MEDIUM);
        let pill = style_text(pill, &Style { monospace: false, ..*st }, mono);
        let pill = match color.filter(|c| *c != 0) {
            Some(c) => pill.bg(t::role_tint(c)).text_color(t::role_color(Some(c))),
            None => pill.bg(mention_bg(false)).text_color(mention_text(false)),
        };
        pill.child(SharedString::from(text.to_string())).into_any_element()
    }

    /// A link core found, or a piece of one: `text` opens `url` in the
    /// browser, and the address shows over it. `name`: a screen reader's
    /// for it, where it's a stop.
    fn link(&mut self, text: &str, url: &str, name: Option<&str>, st: &Style, mono: &SharedString, cx: &mut Context<Self>) -> AnyElement {
        self.emoji_seq += 1;
        let (text, url) = (SharedString::from(text.to_string()), url.to_string());
        let a = unbroken(div().id(("link", self.emoji_seq)).flex_none(), &text)
            .text_color(t::link())
            .cursor_pointer()
            .hover(|s| s.underline())
            .child(text)
            .tooltip_text(url.clone())
            .when_some(name, |a, name| a.says(name.to_string()))
            .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&url)));
        let a = if st.spoiler { a.bg(spoiler_shown()) } else { a };
        style_text(a, st, mono).into_any_element()
    }

    /// A piece of a span that wraps: a word, which may be a link's, of
    /// other words than its address. The first of those says both to a
    /// screen reader, and is the one it stops at.
    #[allow(clippy::too_many_arguments)]
    fn some_of(&mut self, span: &Span, text: &str, first: bool, edge: Edge, look: &Look, mono: &SharedString, cx: &mut Context<Self>) -> AnyElement {
        let Some(url) = span.link.as_ref().filter(|_| !look.hidden) else {
            return self.word(text, &span.style, edge, look.hidden, &look.key, mono, cx);
        };
        let name = first.then(|| guild_core::lang::said([span.text().to_string(), url.clone()]));
        self.link(text, url, name.as_deref(), &span.style, mono, cx)
    }

    /// One word of styled text.
    #[allow(clippy::too_many_arguments)]
    fn word(&mut self, w: &str, st: &Style, edge: Edge, hidden: bool, key: &(String, u64, usize), mono: &SharedString, cx: &mut Context<Self>) -> AnyElement {
        let text = SharedString::from(w.to_string());
        if !st.spoiler {
            let d = style_text(unbroken(div().flex_none(), &text), st, mono);
            let d = if st.monospace { round_edges(d, edge) } else { d };
            return d.child(text).into_any_element();
        }
        self.emoji_seq += 1;
        let key = key.clone();
        let d = unbroken(div().id(("spoiler", self.emoji_seq)).flex_none(), &text);
        let d = round_edges(style_text(d, st, mono), edge);
        if hidden {
            d.bg(spoiler_hidden())
                .text_color(transparent_black())
                .cursor_pointer()
                .hover(|s| s.bg(t::faint()))
                .says_tip(guild_core::spoken::words().show_spoilers.text())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.revealed.insert(key.clone());
                    cx.notify();
                }))
                .child(text)
                .into_any_element()
        } else {
            d.bg(spoiler_shown()).child(text).into_any_element()
        }
    }

    /// The name to show for a mention of `aci` in the composer.
    pub(super) fn mention_name(&self, aci: &str) -> String {
        self.members
            .sections
            .iter()
            .flat_map(|s| s.members.iter())
            .find(|m| m.aci == aci)
            .map(|m| m.name.clone())
            .unwrap_or_else(|| self.client.display_name(&Aci(aci.to_string())))
    }

    /// Text as typed (with `<@aci>` mentions) → input content that shows
    /// each mention as an "@Name" token.
    pub(super) fn source_to_content(&self, source: &str) -> InputContent {
        let mut text = String::new();
        let mut tokens = vec![];
        let mut rest = source;
        while let Some(i) = rest.find("<@") {
            text.push_str(&rest[..i]);
            let after = &rest[i + 2..];
            if let Some(end) = after.find('>') {
                let aci = &after[..end];
                if !aci.is_empty() && aci.len() <= 64 && aci.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
                    let label = format!("@{}", self.mention_name(aci));
                    let start = text.len();
                    text.push_str(&label);
                    tokens.push((start..text.len(), InlineToken::new(aci.to_string(), label)));
                    rest = &after[end + 1..];
                    continue;
                }
            }
            text.push_str("<@");
            rest = after;
        }
        text.push_str(rest);
        let mut content = InputContent::new(text);
        for (range, token) in tokens {
            if let Ok(c) = content.clone().with_token(range, token) {
                content = c;
            }
        }
        content
    }
}

/// Input content → text to send: each mention token becomes `<@aci>`,
/// which core turns into a Signal mention. Core's encoding, as the
/// phone's (guild_core::mention::encode_mentions).
pub(super) fn content_to_source(content: &InputContent) -> String {
    let picks: Vec<_> = content.tokens().iter().map(|t| (t.range(), Aci(t.token().id().to_string()))).collect();
    guild_core::mention::encode_mentions(content.text(), &picks)
}

/// How a mention token looks inside an input: Discord's pill.
pub(super) fn token_pill(label: SharedString, selected: bool, line_height: Pixels) -> Div {
    div()
        .h(line_height)
        .flex()
        .items_center()
        .px(px(2.))
        .rounded(px(3.))
        .bg(if selected { t::accent() } else { mention_bg(false) })
        .text_color(if selected { t::on_accent() } else { mention_text(false) })
        .font_weight(FontWeight::MEDIUM)
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui's glob exports its own `test`; we want Rust's.
    use core::prelude::v1::test;

    #[test]
    fn splits_words() {
        assert_eq!(words("hello big  world"), vec!["hello ", "big  ", "world"]);
        assert_eq!(words("  lead"), vec!["  ", "lead"]);
        assert_eq!(words("one"), vec!["one"]);
        assert!(words("").is_empty());
    }

    #[test]
    fn tokens_to_source() {
        let ada = "a0000000-0000-4000-8000-000000000001";
        let c = InputContent::new("hi @Ada!").with_token(3..7, InlineToken::new(ada, "@Ada")).unwrap();
        assert_eq!(content_to_source(&c), format!("hi <@{ada}>!"));
    }
}
