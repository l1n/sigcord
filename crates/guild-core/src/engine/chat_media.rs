//! Pages of a chat's photos, files and links (docs/design/chat-media.md),
//! newest first: what the store's index has, with what's in memory and not
//! written yet laid over it. A chat's list is what the chat shows: not its
//! threads' messages, which are in their threads', and nothing from people
//! we've blocked.

use super::*;
use crate::chat_media::{tab_of, tabs_of, Cursor, Item, Link, Page, Tab};
use crate::store::media_index::Key;

/// How many messages are looked for at once, and how often in one call: a
/// thread's few files in a long chat, or a store still being indexed, take
/// several calls rather than one long one, as everything else waits for
/// the engine meanwhile.
const BATCH: usize = 64;
const ROUNDS: usize = 16;

impl Engine {
    /// Up to about `limit` items for `tab` from before `before`, in `group`
    /// or in its `thread`.
    pub fn chat_media(&self, group: &GroupId, thread: Option<&str>, tab: Tab, before: Option<&Cursor>, limit: usize) -> Page {
        let manifest = self.server_of_group(group);
        let roots = manifest.map(|m| self.thread_roots(m, group)).unwrap_or_default();
        // A thread's messages are its root's and later ones.
        let root: Option<Key> = match thread {
            Some(id) => match roots.iter().find(|(_, t)| t.id == id) {
                Some(((who, at), _)) => Some((*at, who.clone())),
                None => return Page::default(),
            },
            None => None,
        };
        // A forum shows its posts, not messages: each opens its post.
        let forum = thread.is_none() && self.is_forum(group);
        let mut memo = HashMap::new();
        let mut held: Vec<Key> = self
            .messages
            .get(group)
            .into_iter()
            .chain(self.pending.get(group))
            .flatten()
            .filter(|m| tabs_of(m)[tab as usize])
            .map(|m| (m.sent_at, m.author.clone()))
            .collect();
        held.sort_unstable();

        let mut at: Option<Key> = before.map(|c| (c.sent_at, c.author.clone()));
        let mut items = vec![];
        for _ in 0..ROUNDS {
            let (found, next) = match &self.store {
                Some(s) => s.media(group, tab, at.as_ref(), BATCH),
                None => (vec![], None),
            };
            // It has read what it may at once, finding little.
            let slow = found.len() < BATCH;
            // With those in memory from as far back as the store has got.
            let mut keys: BTreeSet<Key> = found.into_iter().collect();
            let within = |k: &&Key| at.as_ref().is_none_or(|a| *k < a) && next.as_ref().is_none_or(|n| *k >= n);
            keys.extend(held.iter().filter(within).cloned());
            for k in keys.into_iter().rev() {
                if root.as_ref().is_some_and(|r| k.0 < r.0) {
                    return Page { items, next: None };
                }
                if items.len() >= limit {
                    return Page { items, next: at.map(|(sent_at, author)| Cursor { sent_at, author }) };
                }
                at = Some(k.clone());
                if self.blocked.contains(&k.1) {
                    continue;
                }
                let Some(msg) = self.lookup(&MessageRef { group: *group, author: k.1.clone(), sent_at: k.0 }) else { continue };
                let within = match &root {
                    Some(r) if *r == k => true,
                    // No threads: no replies to follow back.
                    None if roots.is_empty() => true,
                    _ => self.thread_of(group, &roots, &msg, &mut memo).as_deref() == thread,
                };
                if within {
                    let post = if forum { roots.get(&(k.1.clone(), k.0)).map(|t| t.id.as_str()) } else { None };
                    self.media_items(group, thread.or(post), &msg, tab, manifest, &mut items);
                }
            }
            match next {
                Some(n) => at = Some(n),
                None => return Page { items, next: None },
            }
            if slow {
                break;
            }
        }
        Page { items, next: at.map(|(sent_at, author)| Cursor { sent_at, author }) }
    }

    /// What `msg` has for `tab`, as its row in the chat shows it.
    fn media_items(&self, group: &GroupId, thread: Option<&str>, msg: &StoredMessage, tab: Tab, manifest: Option<&Manifest>, out: &mut Vec<Item>) {
        if !tabs_of(msg)[tab as usize] {
            return;
        }
        let v = self.message_view(group, msg, manifest);
        let item = |place, attachment, link| Item {
            group: v.group.clone(),
            author: v.author.clone(),
            author_name: v.webhook.clone().unwrap_or_else(|| v.author_name.clone()),
            is_me: v.is_me,
            sent_at: v.sent_at,
            place,
            thread: thread.map(String::from),
            attachment,
            link,
            can_forward: v.actions.can_forward,
        };
        if tab == Tab::Links {
            let mut seen = BTreeSet::new();
            // Not one under a spoiler: the list would give it away.
            let links = v.spans.iter().filter(|s| !s.style.spoiler).filter_map(|s| s.link.as_ref()).filter(|l| seen.insert(l.as_str()));
            for (i, url) in links.enumerate() {
                let card = v.previews.iter().find(|p| &p.url == url);
                let title = card.map_or_else(|| url.clone(), |p| p.display_title());
                let link = Link { host: crate::views::message::host_of(url), title, image: card.and_then(|p| p.image.clone()), url: url.clone() };
                out.push(item(i, None, Some(link)));
            }
            return;
        }
        for (i, a) in v.attachments.iter().enumerate().filter(|(_, a)| tab_of(a) == tab) {
            out.push(item(i, Some(a.clone()), None));
        }
    }
}
