//! Why something didn't work, for two readers: whoever reads the app, in
//! their language, and the log, which is English.

use super::{english, now, Word};
use std::fmt;

/// Why, in words of ours (`ClientError::Invalid`): `word!("There's no
/// such channel.").into()`, or [`Why::said`] where it has parts. To code that
/// reads it, it's what people are told.
#[derive(Clone, PartialEq, Eq)]
pub struct Why(Said);

#[derive(Clone, PartialEq, Eq)]
enum Said {
    Word(Word),
    /// The log's, where it isn't the same.
    Text(String, Option<String>),
}

impl Why {
    /// In the reader's language, and in English for the log.
    pub fn said(words: impl Fn() -> String) -> Why {
        let text = words();
        let log = now().map(|_| english(&words));
        Why(Said::Text(text, log))
    }

    /// In English, for the log.
    pub fn log(&self) -> &str {
        match &self.0 {
            Said::Word(w) => w.english(),
            Said::Text(text, log) => log.as_ref().unwrap_or(text),
        }
    }
}

impl std::ops::Deref for Why {
    type Target = str;
    fn deref(&self) -> &str {
        match &self.0 {
            Said::Word(w) => w.text(),
            Said::Text(text, _) => text,
        }
    }
}

impl fmt::Debug for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.log())
    }
}

impl From<Word> for Why {
    fn from(w: Word) -> Why {
        Why(Said::Word(w))
    }
}

/// As it came: a caller's mistake, which nobody else reads, or words made
/// where they can't be asked for twice.
impl From<String> for Why {
    fn from(text: String) -> Why {
        Why(Said::Text(text, None))
    }
}

impl From<&str> for Why {
    fn from(text: &str) -> Why {
        text.to_string().into()
    }
}

/// A [`Why`] as an error, where there's no `ClientError` (guild-presage): as
/// errors are, the log's; people are told what's in it.
#[derive(Clone, Debug)]
pub struct Reason(pub Why);

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.log())
    }
}

impl std::error::Error for Reason {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::{with, MADE_UP};
    use crate::{tr, word};

    #[test]
    fn english_for_the_log_and_theirs_for_people() {
        let n = 3;
        for why in [|| Why::from(word!("no such channel")), || Why::said(|| tr!("no {n} here", in "a test", n = 3))] {
            assert_eq!((&*why(), why().log()), (why().log(), Reason(why()).to_string().as_str()));
            let log = why().log().to_string();
            with(MADE_UP, || {
                let why = why();
                assert!(why.starts_with('['), "{}", &*why);
                assert_eq!((why.log(), Reason(why.clone()).to_string()), (log.as_str(), log.clone()));
            });
        }
        assert_eq!(&*Why::said(|| format!("{n}")), "3");
        assert_eq!((&*Why::from("as it came"), Why::from("as it came").log()), ("as it came", "as it came"));
    }
}
