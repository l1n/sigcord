//! Onboarding: the questions new members answer (Discord's Channels &
//! Roles), as their managers write them and as members answer. The
//! computer's words, Discord's casing; the phone's for what it alone has
//! (a page with every answer, to change them).

use super::Heading;
use crate::lang::{self, Word};
use crate::{tr, tr_n, word};
use crate::manifest::ONBOARDING_MAX_OPTIONS;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    // The settings' page.
    pub intro: Word,
    pub none_qualify: Word,
    pub none: Word,
    pub add: Word,
    pub edit: Word,
    pub new: Word,
    pub remove: Word,
    pub move_up: Word,
    pub move_down: Word,
    pub saved: Word,
    pub discard_title: Word,
    pub discard_body: Word,
    pub discard: Word,

    // A question's form.
    pub question: Word,
    pub question_heading: Heading,
    pub question_hint: Word,
    pub multiple: Word,
    pub required: Word,
    pub answer: Word,
    pub answer_hint: Word,
    pub answer_description: Word,
    pub answer_emoji: Word,
    pub add_answer: Word,
    pub remove_answer: Word,
    pub gives_roles: Heading,
    pub no_roles: Word,
    pub follows_channels: Heading,
    pub no_channels: Word,
    pub needs_title: Word,
    pub needs_answer: Word,

    // Answering.
    pub no_questions: Word,
    pub later: Word,
    pub skip: Word,
    pub skip_and_finish: Word,
    pub next: Word,
    pub finish: Word,
    pub bar_title: Word,
    pub get_started: Word,
    pub title: Word,
    pub yours: Word,
    pub answers_saved: Word,
    pub answer_required: Word,
}

pub const WORDS: Words = Words {
    // The settings' page.
    intro: word!("Questions new members answer when they join. Each answer can give roles and follow opt-in channels, so people land in the right places. Members can change their answers from the server menu: Channels & Roles."),
    none_qualify: word!("Answers can only give roles with no permissions beyond @everyone's (sending and reacting aside). None qualify yet.", in "a server's roles"),
    none: word!("No questions, so new members go straight in."),
    add: word!("Add Question", in "a button: for new members"),
    edit: word!("Edit Question", in "a button, and the title of its form"),
    new: word!("New Question", in "a heading: for new members"),
    remove: word!("Remove Question", in "a button"),
    move_up: crate::server_folders::MOVE_UP,
    move_down: crate::server_folders::MOVE_DOWN,
    saved: word!("Onboarding saved."),
    discard_title: word!("Discard changes?", in "a heading"),
    discard_body: word!("Your changes to the questions haven't been saved."),
    discard: word!("Discard", in "a button: changes to the questions for new members"),

    // A question's form.
    question: word!("Question", in "a box: for new members"),
    question_heading: Heading(word!("Question", in "a box: for new members")),
    question_hint: word!("e.g. What brings you here?", in "an empty box: a question for new members"),
    multiple: word!("Allow more than one answer", in "a switch"),
    required: word!("Required before posting", in "a switch: a question"),
    answer: word!("Answer", in "a box: one to choose"),
    answer_hint: word!("Answer, e.g. Astrophotography", in "an empty box: one to choose"),
    answer_description: word!("Description (optional)", in "a box: an answer's"),
    answer_emoji: word!("Emoji (optional)", in "a box: an answer's"),
    add_answer: word!("Add Answer", in "a button"),
    remove_answer: word!("Remove Answer", in "a button"),
    gives_roles: Heading(word!("Gives roles", in "a heading: what picking an answer does")),
    no_roles: word!("No roles can be given: only roles without permissions beyond @everyone's (but sending and reacting) can."),
    follows_channels: Heading(word!("Follows channels", in "a heading: what picking an answer does")),
    no_channels: word!("No opt-in channels yet. Make one opt-in in its channel settings."),
    needs_title: word!("Give the question a title."),
    needs_answer: word!("Add at least one answer.", in "a question for new members"),

    // Answering.
    no_questions: word!("This server hasn't set any questions."),
    later: word!("Later", in "a button: leaves a server's questions for another time"),
    skip: word!("Skip", in "a button: a question"),
    skip_and_finish: word!("Skip and Finish", in "a button: the last question"),
    next: word!("Next", in "a button: to the next question"),
    finish: word!("Finish", in "a button: after the last question"),
    bar_title: word!("Pick your channels and roles"),
    get_started: word!("Get Started", in "a button: to a server's questions"),
    title: super::overview::WORDS.channels_and_roles,
    yours: word!("Your answers pick the roles you have and the opt-in channels you follow here."),
    answers_saved: word!("Answers saved."),
    answer_required: word!("Answer the required questions", in "on a button that waits for them"),
};

/// Over the questions in the settings: what the required ones hold up.
pub fn required_note(required: usize) -> String {
    if required == 0 {
        return tr!("None required: members are offered the questions once, and can skip them.").into();
    }
    tr_n!(
        n = required,
        "1 required: members answer it before they can post. People who manage the server aren't asked.",
        "{n} required: members answer those before they can post. People who manage the server aren't asked."
    )
}

/// How many questions there are, and may be.
pub fn questions_of(have: usize, most: usize) -> String {
    tr_n!(n = most, "{have} of 1 question", "{have} of {n} questions", have = have)
}

/// "ANSWERS · 2 OF 50".
pub fn answers_heading(n: usize) -> String {
    let count = tr!("{n} of {max}", in "how many there are, and how many there may be", max = ONBOARDING_MAX_OPTIONS);
    lang::capitals(&lang::facts([tr!("Answers", in "a heading: those to choose from").to_string(), count])).into_owned()
}

/// One answer's box, or a part of it, by its number.
pub fn nth_answer(n: usize, part: &str) -> String {
    match part {
        "emoji" => tr!("Answer {n}, emoji", in "a box, as a screen reader says it"),
        "description" => tr!("Answer {n}, description", in "a box, as a screen reader says it"),
        _ => tr!("Answer {n}", in "a box, as a screen reader says it"),
    }
}

pub fn too_many_answers() -> String {
    tr_n!(n = ONBOARDING_MAX_OPTIONS, "At most 1 answer to a question.", "At most {n} answers to a question.")
}

/// How a question is answered, in a list of them: "Pick one · Required".
pub fn pick(multiple: bool, required: bool) -> String {
    let how = if multiple { tr!("Any number", in "how many of a question's answers can be picked") } else { tr!("Pick one", in "how many of a question's answers can be picked") };
    lang::facts([how, if required { tr!("Required", in "a question: answered before you can post") } else { "" }])
}

/// The same under a question being asked.
pub fn pick_now(multiple: bool, required: bool) -> String {
    let how = if multiple { tr!("Pick as many as you like.", in "a question's answers") } else { tr!("Pick one.", in "a question's answers") };
    lang::sentences([how, if required { tr!("An answer is needed before you can post.") } else { "" }])
}

/// What an answer gives, where there's only room for how many.
pub fn gives(roles: usize, channels: usize) -> String {
    lang::facts([tr_n!(n = roles, "1 role", "{n} roles"), tr_n!(n = channels, "1 channel", "{n} channels")])
}

pub fn step(n: usize, total: usize) -> String {
    tr!("Question {n} of {total}")
}

/// What answers do, under them.
pub fn what_for(server: &str) -> String {
    tr!("Answers give you roles and channels in {server}. Change them any time from the server menu: {menu}.", menu = WORDS.title)
}

pub fn welcome(server: &str) -> String {
    tr!("Welcome to {server}", in "a heading: before a server's questions")
}

/// In place of the composer while a required one waits.
pub fn bar_text(server: &str) -> String {
    tr!("{server} asks a few questions before you post.", in "a server")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_to_answer() {
        assert_eq!(pick(false, true), "Pick one · Required");
        assert_eq!(pick(true, false), "Any number");
        assert_eq!(pick_now(true, true), "Pick as many as you like. An answer is needed before you can post.");
        assert_eq!(pick_now(false, false), "Pick one.");
    }

    #[test]
    fn counts() {
        assert_eq!(gives(1, 2), "1 role · 2 channels");
        assert_eq!(questions_of(2, 15), "2 of 15 questions");
        assert_eq!(answers_heading(2), format!("ANSWERS · 2 OF {ONBOARDING_MAX_OPTIONS}"));
        assert!(required_note(0).starts_with("None required"));
        assert!(required_note(1).starts_with("1 required: members answer it"));
    }

    #[test]
    fn where_to_change_them() {
        assert!(what_for("Night Owls").ends_with("from the server menu: Channels & Roles."));
    }
}
