//! The mark after a name that isn't a Signal account's, and after a
//! channel that's bridged: which one, and its words. A webhook's post has
//! APP, as an app's has on Discord. Who wrote a bridged one is a person, on
//! another service, and the mark is that service's: Discord's logo, or a
//! link for one we have no picture of. Each app draws it (assets/icons/,
//! mobile/app/lib/name_tag.dart). See DESIGN.md, Bridges.

use crate::tr;
use crate::views::MessageView;
use serde::{Deserialize, Serialize};

/// What's drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    App,
    Discord,
    Link,
}

/// A mark and its words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameTag {
    pub mark: Mark,
    /// What a screen reader says after the name: "app", "from Discord",
    /// "bridged with Discord".
    pub said: String,
    /// Its tooltip: "From Discord". None for APP, which says it already.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip: Option<String>,
    /// The service's own colour, for where its mark isn't quiet: as it is
    /// where it stands out, else as `chat_style::ink::mark_ink` makes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ink: Option<u32>,
}

/// Discord's blurple.
const BLURPLE: u32 = 0x5865F2;

fn mark_of(service: &str) -> Mark {
    if service.trim().eq_ignore_ascii_case("discord") {
        Mark::Discord
    } else {
        Mark::Link
    }
}

fn bridged(service: &str, said: String) -> NameTag {
    let mark = mark_of(service);
    NameTag { mark, tip: Some(crate::lang::begun(&said)), said, ink: (mark == Mark::Discord).then_some(BLURPLE) }
}

/// Whoever wrote a post: none for a Signal account, APP for a webhook's,
/// and the service's for one a bridge carried (`from`, the bridge's name).
pub fn of_post(webhook: bool, from: Option<&str>) -> Option<NameTag> {
    if !webhook {
        return None;
    }
    Some(match from {
        Some(service) => bridged(service, tr!("from {service}", in "what a screen reader says of who wrote a message, after the name, and a tooltip: a person on Discord, whose messages a bridge brings")),
        None => NameTag { mark: Mark::App, said: tr!("app", in "what a screen reader says of who wrote a message, after the name: it isn't a person").into(), tip: None, ink: None },
    })
}

/// [`of_post`], of a message's author.
pub fn of(m: &MessageView) -> Option<NameTag> {
    of_post(m.webhook.is_some(), m.bridged_from.as_deref())
}

/// A channel a bridge to `service` carries.
pub fn of_channel(service: &str) -> NameTag {
    bridged(service, tr!("bridged with {service}", in "what a screen reader says of a channel, after its name, and a tooltip: its messages are on Discord too"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_apps_and_channels() {
        assert_eq!(of_post(false, None), None, "someone on Signal");
        let app = of_post(true, None).unwrap();
        assert_eq!((app.mark, app.said.as_str(), app.tip), (Mark::App, "app", None));
        let dee = of_post(true, Some("Discord")).unwrap();
        assert_eq!((dee.mark, dee.said.as_str(), dee.tip.as_deref()), (Mark::Discord, "from Discord", Some("From Discord")));
        let general = of_channel("Discord");
        assert_eq!((general.mark, general.said.as_str(), general.tip.as_deref()), (Mark::Discord, "bridged with Discord", Some("Bridged with Discord")));
    }

    /// Discord's logo is Discord's alone: anywhere else has a link, and its
    /// own name.
    #[test]
    fn other_services() {
        for (name, mark) in [("discord", Mark::Discord), (" DISCORD ", Mark::Discord), ("Matrix", Mark::Link), ("Discordant", Mark::Link), ("", Mark::Link)] {
            assert_eq!(of_post(true, Some(name)).unwrap().mark, mark, "{name:?}");
            assert_eq!(of_channel(name).mark, mark, "{name:?}");
        }
        let matrix = of_channel("Matrix");
        assert_eq!((matrix.tip.as_deref(), matrix.ink), (Some("Bridged with Matrix"), None));
    }

    #[test]
    fn in_another_language() {
        crate::lang::with(crate::lang::MADE_UP, || {
            for t in [of_post(true, None), of_post(true, Some("Discord")), Some(of_channel("Discord"))].into_iter().flatten() {
                assert!(t.said.starts_with('[') && t.said.ends_with(']'), "{t:?}");
            }
        });
    }
}
