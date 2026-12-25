//! Who's looking at our pin, in words, and what the map's introduction says
//! about it: friends see it when we look, as we see it when they do.

use super::shape::IntroLine;
use super::Person;

/// "Ada is looking", "Ada and Bea are looking", "Ada, Bea and 2 others are
/// looking"; None: nobody is.
pub fn line(who: &[Person]) -> Option<String> {
    Some(match who {
        [] => return None,
        [a] => format!("{} is looking", a.name),
        [a, b] => format!("{} and {} are looking", a.name, b.name),
        [a, b, c] => format!("{}, {} and {} are looking", a.name, b.name, c.name),
        [a, b, rest @ ..] => format!("{}, {} and {} others are looking", a.name, b.name, rest.len()),
    })
}

pub const INTRO: [IntroLine; 4] = [
    IntroLine { icon: "pick", title: "You pick who, one by one", text: "Turning the map on shares nothing. Each friend sees only what you choose for them: exactly, roughly, a frozen spot, or no place at all." },
    IntroLine { icon: "looking", title: "Looking shows", text: "Open a friend's pin and they see that you're looking. When someone looks at yours, you see that too." },
    IntroLine { icon: "story", title: "A day, then gone", text: "What friends share makes a story of their last 24 hours, on this device only. Yours looks the same to them." },
    IntroLine { icon: "stop", title: "Stop any time", text: "Stop sharing with someone and you leave their map at once." },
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
        assert!(INTRO.iter().any(|l| l.icon == "looking" && l.text.contains("they see that you're looking")));
    }
}
