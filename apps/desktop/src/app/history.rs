//! Back and forward through the chats visited, as a browser's (Discord's
//! ⌘[ and ⌘], Ctrl+[ and Ctrl+] elsewhere, and the mouse's back and
//! forward buttons): channels, threads, 1:1 chats and Home's groups. A new
//! visit clears what's forward; places since left or deleted are skipped.
//!
//! Going somewhere records one visit however many steps it takes (a server,
//! then its channel, then a thread): see [`GuildApp::go_to`].

use super::*;

/// Places kept behind the open one.
const KEPT: usize = 50;

/// A chat as visited: its server (or Home), its group, and the thread open
/// in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub server: String,
    pub group: String,
    pub thread: Option<String>,
}

#[derive(Default)]
pub struct History {
    back: Vec<Place>,
    here: Option<Place>,
    forward: Vec<Place>,
}

impl History {
    /// Went somewhere new (going where we are already changes nothing).
    pub fn visit(&mut self, p: Place) {
        if self.here.as_ref() == Some(&p) {
            return;
        }
        if let Some(h) = self.here.replace(p) {
            self.back.push(h);
            if self.back.len() > KEPT {
                self.back.remove(0);
            }
        }
        self.forward.clear();
    }

    /// Where we are changed without going anywhere new (a thread closed):
    /// this place is that one now, and the same place just behind folds in.
    pub fn replace(&mut self, p: Place) {
        if self.back.last() == Some(&p) {
            self.back.pop();
        }
        self.here = Some(p);
    }

    /// Back to the newest place behind us that `ok` still allows (others
    /// are dropped), or None.
    pub fn back(&mut self, ok: impl Fn(&Place) -> bool) -> Option<Place> {
        let p = pop_ok(&mut self.back, &ok)?;
        if let Some(h) = self.here.replace(p.clone()) {
            self.forward.push(h);
        }
        Some(p)
    }

    pub fn forward(&mut self, ok: impl Fn(&Place) -> bool) -> Option<Place> {
        let p = pop_ok(&mut self.forward, &ok)?;
        if let Some(h) = self.here.replace(p.clone()) {
            self.back.push(h);
        }
        Some(p)
    }

    /// The place just behind this one.
    pub fn previous(&self) -> Option<&Place> {
        self.back.last()
    }
}

fn pop_ok(list: &mut Vec<Place>, ok: &impl Fn(&Place) -> bool) -> Option<Place> {
    while let Some(p) = list.pop() {
        if ok(&p) {
            return Some(p);
        }
    }
    None
}

impl GuildApp {
    /// Note where we are as a visit, unless a [`Self::go_to`] is on its way
    /// somewhere (it notes once, at the end).
    pub(super) fn note_visit(&mut self) {
        if self.nav.going > 0 {
            return;
        }
        if let Some(p) = self.place() {
            self.nav.history.visit(p);
        }
    }

    /// Where we are: the open chat, and its open thread.
    pub(super) fn place(&self) -> Option<Place> {
        let group = self.selected_group.clone()?;
        let thread = self.thread.as_ref().filter(|t| t.group == group).map(|t| t.id.clone());
        Some(Place { server: self.selected_server.clone(), group, thread })
    }

    /// Go to a chat (switching servers if need be), and a thread in it, as
    /// one visit.
    pub(super) fn go_to(&mut self, server: Option<String>, group: String, thread: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.nav.going += 1;
        self.navigate(server, group, cx);
        if let Some(id) = thread {
            self.open_thread(id, window, cx);
        }
        self.nav.going -= 1;
        self.note_visit();
    }

    /// ⌘[ / ⌘] and the mouse's buttons.
    pub(super) fn go_history(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        // Back from the map is to the chat it was opened over.
        if back && self.map.is_some() {
            return self.leave_map(cx);
        }
        let (servers, client) = (&self.servers, &self.client);
        let ok = |p: &Place| place_open(servers, client, p);
        let next = if back { self.nav.history.back(ok) } else { self.nav.history.forward(ok) };
        let Some(p) = next else { return };
        self.nav.going += 1;
        self.navigate(Some(p.server.clone()), p.group.clone(), cx);
        match p.thread.clone() {
            Some(id) => self.open_thread(id, window, cx),
            None => self.leave_thread(),
        }
        self.nav.going -= 1;
        // A thread since deleted doesn't open: we're in its channel.
        if let Some(here) = self.place() {
            self.nav.history.replace(here);
        }
        cx.notify();
    }
}

/// The place's chat is still one we're in.
fn place_open(servers: &[ServerView], client: &Client, p: &Place) -> bool {
    servers.iter().any(|s| s.id == p.server) && client.channels(&p.server).categories.iter().flat_map(|c| &c.channels).any(|c| c.group == p.group && c.joined)
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui's glob exports its own `test`; we want Rust's.
    use core::prelude::v1::test;

    fn at(g: &str) -> Place {
        Place { server: "s".into(), group: g.into(), thread: None }
    }
    fn all(_: &Place) -> bool {
        true
    }

    #[test]
    fn back_and_forward_like_a_browser() {
        let mut h = History::default();
        assert_eq!(h.back(all), None, "nowhere yet");
        for g in ["a", "b", "c"] {
            h.visit(at(g));
        }
        h.visit(at("c"));
        assert_eq!(h.back(all), Some(at("b")), "c again isn't another visit");
        assert_eq!(h.back(all), Some(at("a")));
        assert_eq!(h.back(all), None);
        assert_eq!(h.forward(all), Some(at("b")));
        // A new visit drops what was forward.
        h.visit(at("d"));
        assert_eq!(h.forward(all), None);
        assert_eq!(h.back(all), Some(at("b")));
        assert_eq!(h.forward(all), Some(at("d")));
        assert_eq!(h.previous(), Some(&at("b")));
    }

    #[test]
    fn places_gone_are_skipped_and_dropped() {
        let mut h = History::default();
        for g in ["a", "gone", "b"] {
            h.visit(at(g));
        }
        let open = |p: &Place| p.group != "gone";
        assert_eq!(h.back(open), Some(at("a")));
        assert_eq!(h.forward(open), Some(at("b")), "gone from forward too");
        assert_eq!(h.back(all), Some(at("a")), "and not kept");
    }

    #[test]
    fn it_keeps_fifty_behind() {
        let mut h = History::default();
        for i in 0..80 {
            h.visit(at(&i.to_string()));
        }
        let mut n = 0;
        while h.back(all).is_some() {
            n += 1;
        }
        assert_eq!(n, KEPT);
        assert_eq!(h.here, Some(at("29")), "the oldest kept");
    }

    #[test]
    fn closing_a_thread_isnt_a_visit() {
        let mut h = History::default();
        h.visit(at("a"));
        h.visit(at("b"));
        let thread = Place { thread: Some("t".into()), ..at("b") };
        h.visit(thread.clone());
        h.replace(at("b"));
        assert_eq!(h.back(all), Some(at("a")), "b once, not twice");
        assert_eq!(h.forward(all), Some(at("b")));
        // A thread from the channel it's in: back to the channel.
        h.visit(thread);
        assert_eq!(h.back(all), Some(at("b")));
    }
}
