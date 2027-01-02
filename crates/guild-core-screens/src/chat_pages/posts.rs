//! Threads, a forum's posts, events and polls (`thread_words`,
//! `forum_words`, `event_rules` and `poll_words` have most of what they
//! say).

use super::Heading;
use crate::lang::{self, Word};
use crate::{tr, word};

words! {
    threads: Word = crate::thread_words::THREADS,
    archived: Word = crate::forum_words::ARCHIVED,
    all: Word = word!("All", in "a button: a forum's posts with any tag"),
    add_tag: Word = word!("Add a tag", in "a box: a tag for a forum's posts"),
    add_tag_button: Word = word!("Add tag", in "a button: a tag for a forum's posts"),
    not_media: Word = crate::forum_words::NOT_MEDIA,

    // An event's boxes, typed on the computer.
    date: Word = word!("YYYY-MM-DD", in "in an empty box: how a day is typed, as 2026-12-20: year, month, day"),
    date_optional: Word = word!("YYYY-MM-DD (optional)", in "in an empty box: how a day is typed, as 2026-12-20: year, month, day"),

    // A poll's.
    question: Heading = Heading(word!("Question", in "a heading, and the box for what a poll asks")),
    question_box: Word = word!("Question", in "a heading, and the box for what a poll asks"),
    answers: Heading = Heading(word!("Answers", in "a heading over a poll's")),
    remove_answer: Word = word!("Remove answer", in "a button: one of a poll's"),
    ask: Word = word!("Ask a question.", in "a poll has none yet"),
    two_answers: Word = word!("A poll needs at least two answers."),
}

/// Under a thread's name: its channel, and whether it's closed.
pub fn under_thread(channel: &str, archived: bool) -> String {
    lang::facts([format!("#{channel}"), if archived { tr!("archived", in "after a channel's name, under a thread's: nobody writes in it for now").into() } else { String::new() }])
}

/// A poll's nth answer's box.
pub fn answer(n: usize) -> String {
    tr!("Answer {number}", in "a box: one of a poll's answers, which are numbered", number = n)
}

/// A time's box where it may be left out; `like` shows how one is typed.
pub fn time_optional(like: &str) -> String {
    tr!("{time} (optional)", in "in an empty box; {time} is an example, 11:00 PM", time = like)
}

/// The two boxes of an event's start or end (`whose`, from
/// `event_rules`), for a screen reader.
pub fn date_box(whose: &str) -> String {
    lang::said([whose.to_string(), tr!("date", in "a box: the day when an event begins or ends, after: Start Date and Time").into()])
}

pub fn time_box(whose: &str) -> String {
    lang::said([whose.to_string(), tr!("time", in "a box: the time when an event begins or ends, after: Start Date and Time").into()])
}

/// What was typed for an event isn't a time; `like` is how one is typed.
pub fn start_typed(like: &str) -> String {
    tr!("Start: use a date like 2026-12-20 and a time like {time}.", in "when an event begins", time = like)
}

pub fn end_typed(date_too: bool, like: &str) -> String {
    if date_too {
        tr!("End: use a date like 2026-12-20 and a time like {time}.", in "when an event ends", time = like)
    } else {
        tr!("End: use a time like {time}.", in "when an event ends", time = like)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_lines() {
        assert_eq!((under_thread("builds", false), under_thread("builds", true)), ("#builds".into(), "#builds · archived".into()));
        assert_eq!(answer(2), "Answer 2");
        assert_eq!(end_typed(false, "11:00 PM"), "End: use a time like 11:00 PM.");
    }
}
