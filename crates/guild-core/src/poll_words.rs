//! A poll's words and its vote button, once for both apps (see DESIGN.md,
//! Shared logic). Each app wrote its own: the card's line under the
//! question ("Select one answer" on the computer, "Select one" on the
//! phone), the count under it ("· Poll closed", "· Final results"), what a
//! tap on an option makes our vote, and the Create Poll form's words and
//! lengths (the phone allowed a 200-character question, the computer any).
//! The card's words are on the poll's view ([`crate::views::PollView`]'s
//! `words`, each option's `vote` and `tip`); the form's come from [`form`].
//! The words are the computer's, Discord's; the lengths Signal's, whose
//! polls these are.

use serde::{Deserialize, Serialize};

/// Signal's longest question and answer (Signal-Android's
/// CreatePollFragment: 100 characters each).
pub const QUESTION_MAX: usize = 100;
pub const OPTION_MAX: usize = 100;

/// What a poll's card says around its options.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PollWords {
    /// Under the question: "Select one answer", "Select one or more
    /// answers", "Voting has ended".
    pub hint: String,
    /// Under the options: "1 vote", "12 votes".
    pub tally: String,
    /// Beside the tally once it's over: "Poll closed".
    #[serde(default)]
    pub closed: Option<String>,
}

pub fn words(allow_multiple: bool, ended: bool, voters: u32) -> PollWords {
    let hint = if ended {
        "Voting has ended"
    } else if allow_multiple {
        "Select one or more answers"
    } else {
        "Select one answer"
    };
    PollWords {
        hint: hint.into(),
        tally: match voters {
            1 => "1 vote".into(),
            n => format!("{n} votes"),
        },
        closed: ended.then(|| "Poll closed".into()),
    }
}

/// What a tap on option `i` makes our vote, from which options are ours
/// now (`mine`): one choice replaces it, and tapping it again withdraws
/// it; several choices toggle. In order, as core's vote takes them.
pub fn next_vote(mine: &[bool], allow_multiple: bool, i: usize) -> Vec<u32> {
    let mut picked: Vec<u32> = mine.iter().enumerate().filter(|(_, on)| **on).map(|(k, _)| k as u32).collect();
    let i = i as u32;
    if allow_multiple {
        if picked.contains(&i) {
            picked.retain(|k| *k != i);
        } else {
            picked.push(i);
            picked.sort_unstable();
        }
        picked
    } else if picked == [i] {
        vec![]
    } else {
        vec![i]
    }
}

/// An option's tooltip: who voted for it, or "No votes yet".
pub fn option_tip(voters: &[String]) -> String {
    if voters.is_empty() {
        "No votes yet".into()
    } else {
        voters.join(", ")
    }
}

/// Create Poll's words and limits, with `answers` boxes showing, in the
/// chat of `kind` named `name` (none if it's empty).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PollForm {
    pub title: String,
    /// Under the title: what a poll here is.
    pub note: String,
    pub question_hint: String,
    pub answer_hint: String,
    /// The button that adds a box, while there's room for one.
    pub add: Option<String>,
    /// "2 of 10 answers".
    pub count: String,
    pub multiple: String,
    pub send: String,
    pub question_max: usize,
    pub option_max: usize,
    pub min_options: usize,
    pub max_options: usize,
}

pub fn form(answers: usize, kind: &str, name: &str) -> PollForm {
    let max = crate::limits::POLL_MAX_OPTIONS;
    PollForm {
        title: match name.trim() {
            "" => "Create a Poll".into(),
            n => format!("Create a Poll in {}", crate::place::chat_name(kind, n)),
        },
        note: "A Signal poll: everyone here can vote, in any Signal app.".into(),
        question_hint: "What question do you want to ask?".into(),
        answer_hint: "Type your answer".into(),
        add: (answers < max).then(|| "Add another answer".into()),
        count: format!("{answers} of {max} answers"),
        multiple: "Allow multiple answers".into(),
        send: "Post".into(),
        question_max: QUESTION_MAX,
        option_max: OPTION_MAX,
        min_options: crate::limits::POLL_MIN_OPTIONS,
        max_options: max,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cards_words() {
        let w = words(false, false, 1);
        assert_eq!((w.hint.as_str(), w.tally.as_str(), w.closed), ("Select one answer", "1 vote", None));
        assert_eq!(words(true, false, 0).hint, "Select one or more answers");
        let over = words(true, true, 12);
        assert_eq!((over.hint.as_str(), over.tally.as_str(), over.closed.as_deref()), ("Voting has ended", "12 votes", Some("Poll closed")));
    }

    #[test]
    fn one_choice_replaces_and_withdraws() {
        assert_eq!(next_vote(&[false, false, false], false, 1), vec![1]);
        assert_eq!(next_vote(&[true, false, false], false, 1), vec![1]);
        assert_eq!(next_vote(&[false, true, false], false, 1), Vec::<u32>::new(), "tapping your choice again withdraws it");
    }

    #[test]
    fn several_choices_toggle_in_order() {
        assert_eq!(next_vote(&[true, false, false], true, 2), vec![0, 2]);
        assert_eq!(next_vote(&[false, false, true], true, 0), vec![0, 2]);
        assert_eq!(next_vote(&[true, false, true], true, 0), vec![2]);
        assert_eq!(next_vote(&[false, false, true], true, 2), Vec::<u32>::new());
    }

    #[test]
    fn tips_and_the_form() {
        assert_eq!(option_tip(&[]), "No votes yet");
        assert_eq!(option_tip(&["Ada".into(), "Bo".into()]), "Ada, Bo");
        let f = form(2, "text", "general");
        assert_eq!((f.title.as_str(), f.count.as_str(), f.add.as_deref()), ("Create a Poll in #general", "2 of 10 answers", Some("Add another answer")));
        assert_eq!(form(10, "", "").add, None, "no room for another");
        assert_eq!(form(3, "text", " ").title, "Create a Poll");
        assert_eq!(form(3, "group", "Book club").title, "Create a Poll in Book club");
        assert_eq!((f.question_max, f.option_max, f.min_options, f.max_options), (100, 100, 2, 10));
    }
}
