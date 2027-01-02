//! What a screen reader says by itself, as it happens: a message in the open
//! chat, one of ours that didn't go, a notice, a toast, a call. Which of a
//! chat's messages is core's (`guild_core::spoken::news`), the phone's too.
//! See docs/design/screen-readers.md, The desktop.
//!
//! GPUI can't mark what's drawn as live, so the words are put again in a
//! place of their own that draws nothing. Only while a screen reader is on:
//! nothing is looked at without one.

use super::*;
use gpui_kit::component::live_region::LiveRegion;
use guild_core::calls::words::{ring_words, Ring};
use guild_core::calls::Card;
use guild_core::spoken;

/// How long the words stay in the tree: read as they come, and gone before
/// anyone reading the window by hand meets them there.
const STAYS: Duration = Duration::from_secs(4);

#[derive(Default)]
pub(super) struct News {
    /// What's being said, and which time it is: each has a place of its own,
    /// so the same words twice are said twice.
    saying: Vec<(usize, String, bool)>,
    count: usize,
    /// How things were when last looked at.
    was: Was,
}

#[derive(Default, PartialEq)]
struct Was {
    looked: bool,
    chat: Seen,
    thread: Seen,
    notice: Option<Instant>,
    toast: Option<Instant>,
    ringing: Option<String>,
}

/// An open chat (or thread): its newest message, and ours that didn't go.
#[derive(Clone, Default, PartialEq)]
struct Seen {
    chat: Option<String>,
    newest: Option<String>,
    failed: Vec<u64>,
}

fn key(m: &MessageView) -> String {
    format!("{}:{}", m.author, m.sent_at)
}

/// `short`: they end before the chat's newest (held.rs), so what comes into
/// them isn't new.
fn seen(chat: Option<String>, messages: &[MessageView], short: bool) -> Seen {
    let failed = messages.iter().filter(|m| m.sending.as_ref().is_some_and(|s| s.failed())).map(|m| m.sent_at).collect();
    Seen { chat, newest: messages.last().filter(|_| !short).map(key), failed }
}

/// What's new in `messages` since `was`, oldest first.
fn new_in(was: &Seen, now: &Seen, messages: &[MessageView]) -> Vec<String> {
    let mut out = vec![];
    if was.chat != now.chat {
        return out;
    }
    if let Some(before) = was.newest.as_ref().filter(|_| now.newest.is_some() && was.newest != now.newest) {
        let shown: Vec<_> = messages.iter().rev().map(|m| spoken::Shown { key: key(m), ours: m.is_me || m.deleted }).collect();
        let came = spoken::news(before, &shown);
        out.extend(messages.iter().filter(|m| came.contains(&key(m))).map(says::message));
    }
    for m in messages.iter().filter(|m| now.failed.contains(&m.sent_at) && !was.failed.contains(&m.sent_at)) {
        if let Some(s) = &m.sending {
            let why = s.error.clone().map(|e| guild_core::lang::sentence(&e)).unwrap_or_default();
            out.push(spoken::line([s.label(), why]));
        }
    }
    out
}

impl GuildApp {
    /// The place for them, with what has happened since the last draw.
    pub(super) fn render_news(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !window.is_a11y_active() {
            self.news.was = Was::default();
            return None;
        }
        let ringing = self.ringing_words();
        let now = Was {
            looked: true,
            chat: seen(self.selected_group.clone(), &self.messages, self.more_below()),
            thread: self.thread.as_ref().map(|t| seen(Some(t.id.clone()), &t.messages, false)).unwrap_or_default(),
            notice: self.notice.as_ref().map(|(_, at)| *at),
            toast: self.toasts.last().map(|(_, at)| *at),
            ringing: ringing.clone(),
        };
        let was = std::mem::replace(&mut self.news.was, now);
        if was.looked && was != self.news.was {
            let now = &self.news.was;
            let mut new: Vec<(String, bool)> = vec![];
            // A call can't wait for the end of a sentence.
            new.extend(ringing.filter(|_| was.ringing != now.ringing).map(|w| (w, true)));
            new.extend(self.notice.iter().filter(|_| was.notice != now.notice).map(|(text, _)| (text.clone(), false)));
            new.extend(self.toasts.last().filter(|_| now.toast > was.toast).map(|(t, _)| (spoken::line([t.title.to_string(), t.body.to_string()]), false)));
            if self.window_active {
                new.extend(new_in(&was.chat, &now.chat, &self.messages).into_iter().map(|w| (w, false)));
                if let Some(t) = &self.thread {
                    new.extend(new_in(&was.thread, &now.thread, &t.messages).into_iter().map(|w| (w, false)));
                }
            }
            for (words, now) in new {
                self.say(words, now, cx);
            }
        }
        let places = self.news.saying.iter().map(|(n, words, now)| {
            let place = LiveRegion::new(("news", *n), words.clone()).absolute().size_0().overflow_hidden();
            if *now { place.assertive() } else { place }
        });
        Some(div().absolute().size_0().children(places).into_any_element())
    }

    /// The call ringing here, in the words its notification has.
    fn ringing_words(&self) -> Option<String> {
        let ring = match self.call.state.card()? {
            Card::Incoming => {
                let l = self.call.state.direct.live.as_ref()?;
                Ring::Direct { name: self.client.display_name(&l.peer), video: l.video }
            }
            Card::Ring => {
                let r = self.call.state.ring_card()?;
                let (place, server, _) = self.call_place(&r.group);
                Ring::Group { from: self.client.display_name(&r.from), place, server }
            }
        };
        let words = ring_words(&ring);
        Some(spoken::line([words.title.to_string(), words.body.to_string()]))
    }

    /// Have it said, at once if `now`.
    fn say(&mut self, words: String, now: bool, cx: &mut Context<Self>) {
        self.news.count += 1;
        let n = self.news.count;
        self.news.saying.push((n, words, now));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STAYS).await;
            let _ = this.update(cx, |this, cx| {
                this.news.saying.retain(|(k, ..)| *k != n);
                cx.notify();
            });
        })
        .detach();
    }
}
