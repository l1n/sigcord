//! The words of a server's own screens, once for both apps (see
//! docs/design/shared-logic.md): its settings' pages, its forms, its
//! invites, and where servers find each other. The apps wrote their own and
//! said the same things in two ways; each page's file says which won.
//!
//! A page's words with nothing to fill in are a `Words` of its own, and one
//! `WORDS`. The phone asks for them by the page's key ([`page`]), and for a
//! line with a name or a number in it by the line's ([`Line`]), through
//! `sg_pure`'s `server_words` and `server_line`.

use crate::lang::{self, Word};
use serde::{Serialize, Serializer};
use std::borrow::Cow;

pub mod automod;
pub mod channel;
pub mod commands;
pub mod discovery;
pub mod emoji;
pub mod follows;
pub mod gates;
pub mod invites;
mod line;
pub mod onboarding;
pub mod overrides;
pub mod overview;
pub mod people;
pub mod reports;
pub mod roles;
pub mod rules;
pub mod template;
pub mod webhooks;

pub use line::Line;

/// A small heading over a part of a page, in capitals where the language
/// has them (`lang::capitals`). Written as any other phrase is: the same
/// word often names the box under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heading(pub Word);

impl Heading {
    pub fn text(self) -> Cow<'static, str> {
        lang::capitals(self.0.text())
    }
}

impl Serialize for Heading {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.text())
    }
}

/// A page's words, by its key; none for a page there isn't.
pub fn page(key: &str) -> Option<serde_json::Value> {
    Some(match key {
        "automod" => serde_json::json!(automod::WORDS),
        "channel" => serde_json::json!(channel::WORDS),
        "commands" => serde_json::json!(commands::WORDS),
        "discovery" => serde_json::json!(discovery::WORDS),
        "emoji" => serde_json::json!(emoji::WORDS),
        "follows" => serde_json::json!(follows::WORDS),
        "gates" => serde_json::json!(gates::WORDS),
        "invites" => serde_json::json!(invites::WORDS),
        "onboarding" => serde_json::json!(onboarding::WORDS),
        "overrides" => serde_json::json!(overrides::WORDS),
        "overview" => serde_json::json!(overview::WORDS),
        "people" => serde_json::json!(people::WORDS),
        "reports" => serde_json::json!(reports::WORDS),
        "roles" => serde_json::json!(roles::WORDS),
        "rules" => serde_json::json!(rules::WORDS),
        "template" => serde_json::json!(template::WORDS),
        "webhooks" => serde_json::json!(webhooks::WORDS),
        _ => return None,
    })
}
