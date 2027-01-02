//! Incoming webhooks, Discord-compatible: tools post JSON to a URL and it
//! shows in a channel. A member's always-on app (guild-admind) hosts them:
//! it says where in the control group, checks each post's token against
//! the hash in the manifest, and posts it as `🪝 {name}` and the text.

use crate::tr;
use serde::Deserialize;

/// Discord's limits.
pub const MAX_CONTENT: usize = 2000;
pub const MAX_NAME: usize = 80;
pub const MAX_EMBEDS: usize = 10;
/// Posts per webhook per minute (Discord's is about 30).
pub const PER_MINUTE: usize = 30;

/// What a webhook post may carry (the part of Discord's payload we show).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct WebhookPayload {
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    /// A picture for this post's name (Discord's `avatar_url`). The host
    /// fetches it itself, warily, and sends it as the name's persona
    /// (guild-admind's avatar.rs); it's never passed on as a link.
    #[serde(default)]
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub embeds: Vec<Embed>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Embed {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub fields: Vec<EmbedField>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct EmbedField {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub value: String,
}

impl WebhookPayload {
    // Not translated: the tool that posted gets it, over HTTP.
    pub fn parse(json: &[u8]) -> Result<Self, String> {
        let p: WebhookPayload = serde_json::from_slice(json).map_err(|e| format!("bad JSON: {e}"))?;
        if p.content.as_deref().is_some_and(|c| c.chars().count() > MAX_CONTENT) {
            return Err(format!("content over {MAX_CONTENT} characters"));
        }
        if p.embeds.len() > MAX_EMBEDS {
            return Err(format!("more than {MAX_EMBEDS} embeds"));
        }
        if p.text().trim().is_empty() {
            return Err("nothing to post".into());
        }
        Ok(p)
    }

    /// The post as text: content, then each embed's title (with its link),
    /// description and fields.
    pub fn text(&self) -> String {
        let mut out = self.content.clone().unwrap_or_default().trim().to_string();
        for e in &self.embeds {
            let mut part = vec![];
            match (e.title.as_deref().map(str::trim).filter(|t| !t.is_empty()), e.url.as_deref()) {
                (Some(t), Some(u)) => part.push(format!("**{t}**\n{u}")),
                (Some(t), None) => part.push(format!("**{t}**")),
                (None, Some(u)) => part.push(u.to_string()),
                (None, None) => {}
            }
            if let Some(d) = e.description.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
                part.push(d.to_string());
            }
            for f in &e.fields {
                part.push(format!("**{}**: {}", f.name.trim(), f.value.trim()));
            }
            if !part.is_empty() {
                if !out.is_empty() {
                    out.push_str("\n\n");
                }
                out.push_str(&part.join("\n"));
            }
        }
        out
    }
}

/// The name a post shows: the payload's username, else the webhook's.
/// One line, no control characters, at most [`MAX_NAME`].
pub fn display_name(webhook: &str, username: Option<&str>) -> String {
    let n = username.map(str::trim).filter(|u| !u.is_empty()).unwrap_or(webhook);
    let n: String = n.chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
    if n.trim().is_empty() {
        // Not translated: it goes to the channel, as the post's name.
        "Webhook".into()
    } else {
        n
    }
}

/// What a webhook's or a bridge's post starts with, before its name.
pub const MARK: &str = "🪝 ";

/// The header our hosts start a webhook post with.
pub fn header(name: &str) -> String {
    format!("{MARK}{name}")
}

/// Where a webhook's or a bridged author's post came from, for their
/// card: whose app hosts the webhook, or what it was bridged from and by
/// whose account (`host` is the message's author, `bridged_from` its
/// view's). Both apps built it from the message's fields.
pub fn origin_line(host: &str, bridged_from: Option<&str>) -> String {
    match bridged_from {
        Some(from) => tr!("From {app}, bridged by {name}'s account.", in "where a post is from: from Discord, by a member's account", app = from, name = host),
        None => tr!("Posted through a webhook that {name}'s app hosts.", name = host),
    }
}

/// Constant-time comparison of two hex digests.
pub fn same_digest(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_a_post_came_from() {
        assert_eq!(origin_line("Ada", None), "Posted through a webhook that Ada's app hosts.");
        assert_eq!(origin_line("Ada", Some("Discord")), "From Discord, bridged by Ada's account.");
    }

    #[test]
    fn discord_payloads() {
        let p = WebhookPayload::parse(br#"{"content":"Build passed","username":"CI"}"#).unwrap();
        assert_eq!((p.text().as_str(), display_name("hook", p.username.as_deref())), ("Build passed", "CI".to_string()));
        let p = WebhookPayload::parse(
            br#"{"embeds":[{"title":"PR #12","url":"https://example.org/12","description":"Fix things","fields":[{"name":"Author","value":"ada"}]}]}"#,
        )
        .unwrap();
        assert_eq!(p.text(), "**PR #12**\nhttps://example.org/12\nFix things\n**Author**: ada");
        assert!(WebhookPayload::parse(br#"{"content":"  "}"#).is_err());
        assert!(WebhookPayload::parse(b"nope").is_err());
        assert!(WebhookPayload::parse(format!(r#"{{"content":"{}"}}"#, "x".repeat(2001)).as_bytes()).is_err());
        assert_eq!(display_name("hook", Some("a\nb")), "ab");
        assert!(same_digest("abcd", "abcd") && !same_digest("abcd", "abce") && !same_digest("ab", "abcd"));
    }
}
