//! Discord's markdown: what a post from there says.
//!
//! A bridge (`crate::bridge`) brings posts as they were written there,
//! markers and all: a live one as a Signal message, a channel's past as
//! history. [`read`] gives the [`Doc`] that both apps draw and every list,
//! search and notification takes its words from
//! (docs/design/bridges-markdown.md).
//!
//! Only for a bridge called Discord: what people write in Signal is never
//! read like this.

mod address;
mod doc;
mod parse;
mod signal;
#[cfg(test)]
mod tests;
mod view;
mod write;

pub use address::{elsewhere, host, link_words, LinkWords};
pub use doc::{Block, Doc, Kind, Link, Marker, Piece, Run};
pub use view::{look, Shape, TextBlock, TextLook};

use crate::ids::Aci;
use crate::rich::{self, BodyRange};

fn parse(source: &str) -> Doc {
    parse::parse(source)
}

/// Whether a bridge's name (`manifest::Bridge::name`) is Discord's.
pub fn is_discord(service: &str) -> bool {
    service.trim().eq_ignore_ascii_case("discord")
}

/// A post's text and its styles. Discord's markdown has none: a text that
/// has is one we've said in Signal's ([`shown`]), as a quote does.
pub fn read(text: &str, ranges: &[BodyRange]) -> Doc {
    match ranges.is_empty() {
        true => parse(text),
        false => signal::as_it_is(text, ranges),
    }
}

/// A bridged message's text, after the line that says whose it is, and the
/// styles on it.
pub fn after_head(body: &str, ranges: &[BodyRange]) -> (String, Vec<BodyRange>) {
    let Some((head, text)) = body.split_once('\n') else { return Default::default() };
    let head = head.encode_utf16().count() as u32 + 1;
    // One that starts in the line goes on after it: a hidden post stays so.
    let on = ranges.iter().filter_map(|r| {
        let (from, to) = (r.start.max(head), r.start.saturating_add(r.length));
        (from < to).then(|| BodyRange { start: from - head, length: to - from, kind: r.kind.clone() })
    });
    (text.to_string(), on.collect())
}

/// What a search looks for words in, of a message a bridge from here sent:
/// who wrote it, its words as they're shown, and where its links go.
pub fn searched(body: &str, ranges: &[BodyRange]) -> String {
    // Most posts have no marker, and a search goes through all of them.
    if !body.contains(['*', '_', '~', '|', '`', '<', '>', '[', '#', '-', '\\']) {
        return body.to_string();
    }
    let (text, on) = after_head(body, ranges);
    let Some(head) = body.strip_suffix(text.as_str()).filter(|h| h.starts_with(crate::webhook::MARK)) else { return body.to_string() };
    let doc = read(&text, &on);
    let mut out = format!("{head}{}", words(&doc));
    for l in doc.blocks.iter().flat_map(|b| &b.pieces).filter_map(|p| if let Piece::Link(l) = p { Some(l) } else { None }).filter(|l| l.masked()) {
        out.push('\n');
        out.push_str(&l.url);
    }
    out
}

/// A text and its styles after the line `head`, as a message has them.
pub fn headed(head: &str, text: &str, ranges: Vec<BodyRange>) -> (String, Vec<BodyRange>) {
    let on = head.encode_utf16().count() as u32 + 1;
    (format!("{head}\n{text}"), ranges.into_iter().map(|r| BodyRange { start: r.start + on, ..r }).collect())
}

/// A message from here as Discord's markdown, to post there: the same words
/// in the same styles, and nothing that was typed plainly turns into a
/// style, a list, a mention or an emoji of theirs. `theirs`: what one of our
/// emoji is there (":owl:" is "<:owl:12>"), if it is. In as many posts as it
/// takes, of at most `most` characters.
pub fn written(body: &str, ranges: &[BodyRange], name_of: &dyn Fn(&Aci) -> String, theirs: &dyn Fn(&str) -> Option<String>, most: usize) -> Vec<String> {
    write::posts(&rich::styled(body, ranges, name_of), theirs, most)
}

/// A post in Signal's styles and without a marker, to quote or pass on: to
/// where nothing says it's from Discord, or to Signal's own apps.
pub fn shown(doc: &Doc) -> (String, Vec<BodyRange>) {
    signal::show(doc)
}

/// A post's words, without a marker: for whatever shows or reads only
/// those.
pub fn words(doc: &Doc) -> String {
    view::words(doc)
}

/// The same with what's behind a spoiler covered ([`crate::rich::covered`]).
pub fn covered(doc: &Doc) -> String {
    view::covered(doc)
}
