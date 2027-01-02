//! A post from Discord drawn as it is there: its headings, quotes, lists
//! and boxes of code, each of the spans `rich.rs` lays out. What's a block
//! is core's (docs/design/bridges-markdown.md).

use super::rich::Look;
use super::*;
use gpui_kit::component::ActiveTheme as _;
use guild_core::discord::{Shape, TextBlock};
use guild_core::rich::Style;

/// How far in each list in a list starts, where its markers stand.
const STEP: f32 = 22.;
/// What a numbered list's markers take at least: one digit or two, its
/// lines start at the same place.
const NUMBERED: f32 = 32.;

/// Letters, the line they're on, and emoji among them. None: as in any
/// message, or as what's round it has them.
fn sizes(s: Shape) -> Option<(f32, f32, f32)> {
    match s {
        Shape::H1 => Some((22., 30., 28.)),
        Shape::H2 => Some((18., 26., 24.)),
        Shape::H3 | Shape::Text => None,
        Shape::Small => Some((12., 17., 16.)),
        Shape::Code => Some((14., 20., 18.)),
    }
}

fn sized(d: Div, s: Shape) -> Div {
    match sizes(s) {
        Some((size, line, _)) => d.text_size(px(size)).line_height(px(line)),
        None => d,
    }
}

impl GuildApp {
    /// A message's blocks, each as wide as its row, and what stands after
    /// its text on the last line.
    pub(super) fn text_blocks(&mut self, m: &MessageView, mut looks: Vec<Look>, mut after: Vec<AnyElement>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (mut out, mut quoted, mut right) = (vec![], vec![], false);
        let end = m.blocks.len() - 1;
        for (i, b) in m.blocks.iter().enumerate() {
            if let Some((.., emoji)) = sizes(b.shape) {
                looks[b.from..b.to].iter_mut().for_each(|l| l.emoji = px(emoji));
            }
            let last = if i == end && b.shape != Shape::Code { std::mem::take(&mut after) } else { vec![] };
            let el = self.text_block(m, b, &looks[b.from..b.to], i == 0, last, cx);
            if !b.quote {
                out.push(el);
                continue;
            }
            // One bar beside all that's quoted in a row, where the first of
            // it starts: at the right of one that reads from there.
            if quoted.is_empty() {
                right = b.right_to_left.first() == Some(&true);
            }
            quoted.push(el);
            if !m.blocks.get(i + 1).is_some_and(|n| n.quote) {
                let bar = div().debug_selector(|| "quote-bar".into()).flex_none().w(px(4.)).rounded(px(2.)).bg(t::faint());
                let words = div().flex_1().min_w(px(0.)).flex().flex_col().children(std::mem::take(&mut quoted));
                let row = div().w_full().my(px(2.)).flex().gap(px(10.));
                out.push(if right { row.child(words).child(bar) } else { row.child(bar).child(words) }.into_any_element());
            }
        }
        if !after.is_empty() {
            // A box of code is last.
            out.push(div().flex().flex_row().flex_wrap().items_center().children(after).into_any_element());
        }
        // In a column, so that a card is as wide as the widest of them.
        vec![div().w_full().flex().flex_col().children(out).into_any_element()]
    }

    fn text_block(&mut self, m: &MessageView, b: &TextBlock, looks: &[Look], first: bool, after: Vec<AnyElement>, cx: &mut Context<Self>) -> AnyElement {
        let heading = matches!(b.shape, Shape::H1 | Shape::H2 | Shape::H3);
        let words = match b.shape {
            Shape::Code => self.code_box(m, b, looks, cx),
            _ => {
                let pieces = self.lines_of(m, &m.spans[b.from..b.to], looks, &b.right_to_left, after, cx);
                let row = sized(div().flex().flex_row().flex_wrap().items_center().children(pieces), b.shape);
                row.when(heading, |d| d.font_weight(FontWeight::BOLD).text_color(t::text_strong())).when(b.shape == Shape::Small, |d| d.text_color(t::muted())).into_any_element()
            }
        };
        let block = div().w_full().when(heading && !first, |d| d.mt(px(8.))).when(heading, |d| d.mb(px(4.)));
        if b.depth == 0 {
            return block.child(words).into_any_element();
        }
        let words = div().flex_1().min_w(px(0.)).child(words);
        // (A number of more digits takes the room it needs.)
        let wide = if b.marker.ends_with('.') { NUMBERED } else { STEP };
        let marker = sized(div().flex_none().min_w(px(wide)).px(px(6.)).flex().whitespace_nowrap(), b.shape).child(SharedString::from(b.marker.clone()));
        let (block, in_) = (block.flex().gap_0(), px(STEP * f32::from(b.depth - 1)));
        // One that reads from the right has its marker there.
        match b.right_to_left.first() {
            Some(true) => block.pr(in_).child(words).child(marker).into_any_element(),
            _ => block.pl(in_).child(marker.justify_end()).child(words).into_any_element(),
        }
    }

    /// A box of code, its lines as they are.
    fn code_box(&mut self, m: &MessageView, b: &TextBlock, looks: &[Look], cx: &mut Context<Self>) -> AnyElement {
        let text: String = m.spans[b.from..b.to].iter().map(|s| s.text()).collect();
        let style = m.spans.get(b.from).map_or(Style::default(), |s| s.style);
        let box_ = div().w_full().my(px(4.)).px(px(8.)).py(px(7.)).rounded(px(4.)).border_1().border_color(t::line()).bg(t::input_bg());
        let words = sized(div(), Shape::Code)
            .font_family(cx.theme().mono_font_family.clone())
            .when(style.bold, |d| d.font_weight(FontWeight::BOLD))
            .when(style.italic, |d| d.italic())
            .when(style.underline, |d| d.underline())
            .when(style.strikethrough, |d| d.line_through())
            .child(SharedString::from(text));
        let Some(look) = looks.first().filter(|l| l.hidden) else { return box_.child(words).into_any_element() };
        self.emoji_seq += 1;
        let key = look.key.clone();
        box_.id(("spoiler", self.emoji_seq))
            .bg(t::spoiler())
            .text_color(transparent_black())
            .cursor_pointer()
            .says_tip(guild_core::spoken::words().show_spoilers.text())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.revealed.insert(key.clone());
                cx.notify();
            }))
            .child(words)
            .into_any_element()
    }
}
