//! What a bridge brought from Discord, wherever its text is read: it's in
//! Discord's markdown (`crate::discord`; see
//! docs/design/bridges-markdown.md). Only from the account a server's
//! manifest calls a bridge named Discord: anyone else's text is what they
//! typed.

use super::*;
use crate::discord::{self, Doc};

impl Engine {
    /// The accounts that bring Discord's posts to a server.
    pub(super) fn discord_hosts(m: &Manifest) -> BTreeSet<Aci> {
        m.bridges.iter().filter(|b| b.is_discord()).map(|b| b.host.clone()).collect()
    }

    /// A message's text, if it's a post from Discord: `body` with its first
    /// line, which says whose it is.
    pub(super) fn discord_post(m: &Manifest, g: &GroupId, author: &Aci, body: &str, ranges: &[rich::BodyRange]) -> Option<Doc> {
        Self::bridge_of(m, author).filter(|b| b.is_discord())?;
        Self::webhook_name(m, g, author, body)?;
        let (text, ranges) = discord::after_head(body, ranges);
        Some(discord::read(&text, &ranges))
    }

    /// A quoted post's words, its spoilers covered: as the post itself shows
    /// them, for a quote of ours has an address after each link's.
    pub(super) fn discord_quoted(&self, m: Option<&Manifest>, g: &GroupId, q: &Quote) -> Option<String> {
        let quoted = Self::discord_post(m?, g, &q.author, &q.text, &q.ranges)?;
        let post = self.lookup(&MessageRef { group: *g, author: q.author.clone(), sent_at: q.sent_at }).filter(|p| !p.deleted && !p.edited);
        let post = post.and_then(|p| Self::discord_post(m?, g, &p.author, &p.body, &p.ranges));
        Some(discord::covered(&post.unwrap_or(quoted)))
    }

    /// A message's text as it's quoted or given to someone else, who may
    /// have Signal's own app: in its styles, with no marker.
    pub fn passed(&self, g: &GroupId, msg: &StoredMessage) -> (String, Vec<rich::BodyRange>) {
        let post = self.server_of_group(g).and_then(|m| Self::discord_post(m, g, &msg.author, &msg.body, &msg.ranges));
        match (post, msg.body.split_once('\n')) {
            (Some(d), Some((head, _))) => {
                let (text, ranges) = discord::shown(&d);
                discord::headed(head, &text, ranges)
            }
            _ => (msg.body.clone(), msg.ranges.clone()),
        }
    }

    /// The text of a post that goes into a channel that follows its own, in
    /// its styles. Who's mentioned in it is said as in a forwarded message:
    /// people there may not know them, nor are they told.
    pub fn passed_on_text(&self, g: &GroupId, author: &Aci, body: &str, ranges: &[rich::BodyRange]) -> Styled {
        let post = self.server_of_group(g).and_then(|m| Self::discord_post(m, g, author, body, ranges));
        match (post, body.split_once('\n')) {
            (Some(d), Some((head, _))) => {
                let (text, ranges) = discord::shown(&d);
                discord::headed(head, &text, ranges)
            }
            _ => crate::forward::named(body, ranges, &|a| self.forwarded_name(a)),
        }
    }

    /// What Copy Text takes of a post from Discord: its markdown, as there.
    pub(super) fn discord_source(&self, g: &GroupId, msg: &StoredMessage) -> Option<String> {
        Self::discord_post(self.server_of_group(g)?, g, &msg.author, &msg.body, &msg.ranges)?;
        Some(discord::after_head(&msg.body, &[]).0)
    }
}
