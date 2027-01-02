//! A poll in a chat says all of its question and of each answer, on as many
//! rows as that takes, as the phone's does. They were cut at the card's edge
//! with "…", and nothing showed the rest.

use super::*;

/// A poll Ada sends to #memes, drawn: how high its question and its first
/// answer are, and the card's width.
fn heights(s: &Sweep, question: &str, answer: &str) -> (Pixels, Pixels) {
    let (g, ada) = (s.gid("memes"), s.demo.bots[0].clone());
    s.runtime.block_on(ada.send_poll(&g, question, &[answer.to_string(), "No".into()], false)).unwrap();
    s.until("the poll", |a| a.messages.iter().any(|m| m.poll.as_ref().is_some_and(|p| p.question == question)));
    s.draw();
    let mut cx = s.vcx();
    (cx.debug_bounds("poll-question").expect("its question").size.height, cx.debug_bounds("poll-option-0").expect("its first answer").size.height)
}

#[gpui_kit::test]
fn a_polls_words_are_all_there(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.update(|a, _, cx| a.debug_select_channel("memes", cx));
    let short = heights(&s, "Dinner?", "Yes");
    // Emoji, and words from the right, are laid out by other code each.
    for (question, answer) in [
        ("Which nights after the new moon works for everyone to come to the observatory on the hill?", "Friday, if the clouds hold off and somebody brings the big thermos and the blankets"),
        ("Which nights after the new moon 🌑 works for everyone to come to the observatory on the hill 🔭?", "Friday 🎉, if the clouds hold off and somebody brings the big thermos ☕ and the blankets"),
        ("איזה יום מתאים לכולם לביקור במצפה הכוכבים הישן שעל הגבעה, לפני שמכבים את האורות (בערב)?", "יום שישי, אם העננים יתפזרו ומישהו יביא את התרמוס הגדול ואת השמיכות לכולם"),
        ("איזה יום מתאים לכולם לביקור במצפה הכוכבים 🔭 הישן שעל הגבעה, לפני שמכבים את האורות (בערב)?", "יום שישי 🎉, אם העננים יתפזרו ומישהו יביא את התרמוס הגדול ואת השמיכות לכולם"),
    ] {
        let long = heights(&s, question, answer);
        assert!(long.0 > short.0 * 1.6 && long.1 > short.1 * 1.6, "on one row: {long:?}, a short one {short:?}: {question}");
    }
}
