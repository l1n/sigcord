//! Where a message's buttons are: at its top right, half over what's above
//! it, as on Discord. Of one whose top is scrolled out of the chat they come
//! down to its edge, where the bar of what's new lay over them, or the
//! channel's header.

use super::*;

/// How far over the message they stand, and how far under the chat's edge
/// at the least.
const OVER: f32 = 14.;
const UNDER: f32 = 2.;
/// Of theirs, on the message: the pointer gets to them without leaving it.
const ON: f32 = 12.;

/// From the message's top, `out` of which is over the chat's, of `high` in
/// all.
fn top(out: f32, high: f32) -> f32 {
    (out + UNDER).min(high - ON).max(-OVER)
}

impl GuildApp {
    /// For message `ix` of the chat, or of the thread while that's drawn.
    pub(super) fn buttons_top(&self, ix: usize) -> Pixels {
        let (scroll, row) = match &self.thread {
            Some(t) if self.in_thread.is_some() => (&t.scroll, unread::thread_item(ix)),
            _ => (&self.scroll, self.item_of(ix)),
        };
        let Some(at) = scroll.bounds_for_item(row) else { return px(-OVER) };
        px(top(f32::from(scroll.bounds().top() - at.top() - scroll.offset().y), f32::from(at.size.height)))
    }
}

#[cfg(test)]
mod tests {
    use super::top;

    #[test]
    fn they_stay_in_the_chat_and_on_their_message() {
        // All of it in view, and as far under the edge as they're high.
        assert_eq!(top(-300., 40.), -14.);
        assert_eq!(top(-16., 40.), -14.);
        // At the edge, and its top out of view.
        assert_eq!(top(0., 40.), 2.);
        assert_eq!(top(100., 400.), 102.);
        // Hardly any of it left.
        assert_eq!(top(30., 40.), 28.);
        assert_eq!(top(0., 6.), -6.);
    }
}
