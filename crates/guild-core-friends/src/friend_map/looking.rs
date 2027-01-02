//! Who's looking at our pin, in words, and what the map's introduction says
//! about it: friends see it when we look, as we see it when they do.

use super::shape::IntroLine;
use super::Person;
use crate::{lang, tr, tr_n, word};

/// "Ada is looking", "Ada and Bea are looking", "Ada, Bea and 2 others are
/// looking"; None: nobody is.
pub fn line(who: &[Person]) -> Option<String> {
    let names: Vec<&str> = who.iter().map(|p| p.name.as_str()).collect();
    Some(match &names[..] {
        [] => return None,
        [name] => tr!("{name} is looking", in "at your pin on the friend map"),
        [_, _] | [_, _, _] => tr!("{names} are looking", in "at your pin on the friend map: Ada and Bea are looking", names = lang::list(&names)),
        all => tr_n!(n = all.len() - 2, "{names} and {n} others are looking", in "at your pin on the friend map: Ada, Bea and 2 others are looking", names = lang::commas(&all[..2])),
    })
}

pub const INTRO: [IntroLine; 4] = [
    IntroLine { icon: "pick", title: word!("You pick who, one by one", in "what the friend map is, before it's turned on"), text: word!("Turning the map on shares nothing. Each friend sees only what you choose for them: exactly, roughly, a frozen spot, or no place at all.") },
    IntroLine { icon: "looking", title: word!("Looking shows", in "what the friend map is, before it's turned on: a friend sees when you look at their pin"), text: word!("Open a friend's pin and they see that you're looking. When someone looks at yours, you see that too.") },
    IntroLine { icon: "story", title: word!("A day, then gone", in "what the friend map is, before it's turned on: what friends shared is kept for a day"), text: word!("What friends share makes a story of their last 24 hours, on this device only. Yours looks the same to them.") },
    IntroLine { icon: "stop", title: word!("Stop any time", in "what the friend map is, before it's turned on"), text: word!("Stop sharing with someone and you leave their map at once.") },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_looking() {
        let p = |n: &str| Person { aci: crate::Aci(n.to_lowercase()), name: n.into() };
        let all = [p("Ada"), p("Bea"), p("Cy"), p("Dot")];
        let said: Vec<_> = (0..=4).map(|n| line(&all[..n])).collect();
        assert_eq!(said, [None, Some("Ada is looking"), Some("Ada and Bea are looking"), Some("Ada, Bea and Cy are looking"), Some("Ada, Bea and 2 others are looking")].map(|s| s.map(String::from)));
        assert!(INTRO.iter().any(|l| l.icon == "looking" && l.text.text().contains("they see that you're looking")));
    }
}
