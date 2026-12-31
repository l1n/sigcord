//! Message text with Signal's formatting and mentions, Discord style, and
//! the composer's mention tokens.
//!
//! Text is laid out word by word in a wrapping row, so bold, code, spoilers,
//! mention pills and inline emoji all flow and wrap together like a
//! paragraph.

use super::*;
use gpui_kit::component::input::{InlineToken, InputContent};
use gpui_kit::component::ActiveTheme as _;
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

/// Bold, italic, strikethrough and code on one run of text.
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
    if st.monospace {
        e = e.font_family(mono.clone()).text_size(px(14.)).bg(code_bg());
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

impl GuildApp {
    /// The message's text as wrapping pieces: words, emoji, mention pills
    /// and spoilers.
    pub(super) fn render_text(&mut self, m: &MessageView, cx: &mut Context<Self>) -> Vec<AnyElement> {
        // Core says when it's just a few emoji, drawn large.
        let size = if m.jumbo { px(48.) } else { px(22.) };
        let spans: Vec<Span> = if m.spans.is_empty() {
            m.segments.iter().cloned().map(|segment| Span { segment, style: Style::default(), mention: None, link: None, group: None }).collect()
        } else {
            m.spans.clone()
        };
        let mono = cx.theme().mono_font_family.clone();
        let me = self.client.me().0;
        let mut out: Vec<AnyElement> = vec![];
        // Spoilers reveal one run at a time, like Discord.
        let mut run = 0usize;
        let mut prev_spoiler = false;
        for (si, span) in spans.iter().enumerate() {
            let st = span.style;
            if st.spoiler && !prev_spoiler {
                run += 1;
            }
            prev_spoiler = st.spoiler;
            let key = (m.group.clone(), m.sent_at, run);
            let hidden = st.spoiler && !self.revealed.contains(&key);
            // Code and spoiler backgrounds join across neighbouring spans.
            let joins = |other: Option<&Span>| other.map(|o| (st.monospace && o.style.monospace) || (st.spoiler && o.style.spoiler)).unwrap_or(false);
            let span_first = !joins(si.checked_sub(1).and_then(|i| spans.get(i)));
            let span_last = !joins(spans.get(si + 1));

            if let Some(aci) = &span.mention {
                let Segment::Text { text } = &span.segment else { continue };
                let mine = *aci == me;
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
                let pill = style_text(pill, &Style { monospace: false, ..st }, &mono);
                let pill = if hidden {
                    pill.bg(spoiler_hidden()).text_color(transparent_black()).says(guild_core::spoken::words().show_spoilers).on_click(cx.listener(move |this, _, _, cx| {
                        this.revealed.insert(key2.clone());
                        cx.notify();
                    }))
                } else {
                    pill.bg(mention_bg(mine))
                        .text_color(mention_text(mine))
                        .hover(|s| s.bg(t::accent()).text_color(t::on_accent()))
                        .tooltip_text("Show profile")
                        .on_mouse_down(MouseButton::Right, Self::person_menu_on(Some(aci.clone()), cx))
                        .says(text.clone())
                        .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| this.show_user(aci2.clone(), ev.position(), cx)))
                };
                out.push(pill.child(SharedString::from(text.clone())).into_any_element());
                continue;
            }

            // @everyone, @here and @Role, as core found them: coloured like
            // the role. And links, core's too. A hidden spoiler hides both.
            if let (Some(k), Segment::Text { text }, false) = (span.group, &span.segment, hidden) {
                out.push(self.group_pill(text, m.group_mentions.get(k as usize).and_then(|g| g.color), &st, &mono));
                continue;
            }
            if let (Some(url), Segment::Text { text }, false) = (&span.link, &span.segment, hidden) {
                out.push(self.link(text, url, &st, &mono, cx));
                continue;
            }

            match &span.segment {
                Segment::Text { text } => {
                    let lines: Vec<&str> = text.split('\n').collect();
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
                            let edge = Edge { first: span_first && li == 0 && wi == 0, last: span_last && li + 1 == nlines && wi + 1 == nw };
                            out.push(self.word(w, &st, edge, hidden, &key, &mono, cx));
                        }
                    }
                }
                seg => {
                    let el = self.emoji_el(seg, size, cx);
                    if st.spoiler {
                        self.emoji_seq += 1;
                        let key2 = key.clone();
                        let wrap = div()
                            .id(("spoiler-e", self.emoji_seq))
                            .flex_none()
                            .rounded(px(4.))
                            .bg(if hidden { spoiler_hidden() } else { spoiler_shown() })
                            .when(hidden, |d| {
                                d.cursor_pointer().says(guild_core::spoken::words().show_spoilers).on_click(cx.listener(move |this, _, _, cx| {
                                    this.revealed.insert(key2.clone());
                                    cx.notify();
                                }))
                            })
                            .child(div().when(hidden, |d| d.opacity(0.)).child(el));
                        out.push(wrap.into_any_element());
                    } else if let Segment::Custom { name, pack_id, pack_key, sticker_id, .. } = seg {
                        // A click: the emoji's card, as Discord's (viewer.rs).
                        self.emoji_seq += 1;
                        let (name, pack, id) = (name.clone(), PackRef { pack_id: pack_id.clone(), pack_key: pack_key.clone() }, *sticker_id);
                        let said = name.clone();
                        let open = div().id(("emoji-open", self.emoji_seq)).flex_none().cursor_pointer().child(el).says(guild_core::spoken::words().about_emoji.replace("{}", &guild_core::spoken::emoji_name(&said))).on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.show_emoji_card(name.clone(), pack.clone(), id, ev.position(), cx)
                        }));
                        out.push(open.into_any_element());
                    } else {
                        out.push(el);
                    }
                }
            }
        }
        out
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

    /// A link core found in the text: opens in the browser.
    fn link(&mut self, text: &str, url: &str, st: &Style, mono: &SharedString, cx: &mut Context<Self>) -> AnyElement {
        self.emoji_seq += 1;
        let (text, url) = (SharedString::from(text.to_string()), url.to_string());
        let a = unbroken(div().id(("link", self.emoji_seq)).flex_none(), &text)
            .text_color(t::link())
            .cursor_pointer()
            .hover(|s| s.underline())
            .child(text)
            .says_tip(url.clone())
            .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&url)));
        let a = if st.spoiler { a.bg(spoiler_shown()) } else { a };
        style_text(a, st, mono).into_any_element()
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
                .says_tip(guild_core::spoken::words().show_spoilers)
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
