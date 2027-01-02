//! Rows waiting behind the one the map shows (asks, bursts, moments).

use crate::tr_n;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Waiting {
    /// Beside the row that shows: "2 more".
    pub more: Option<String>,
    /// For a screen reader: "3 waiting".
    pub say: Option<String>,
}

/// `n`: all of them, the one shown included.
pub fn waiting(n: u64) -> Waiting {
    let some = n > 1;
    Waiting { more: some.then(|| tr_n!(n = n - 1, "{n} more", in "beside something a friend wants of you: how many more there are")), say: some.then(|| tr_n!(n, "{n} waiting", in "how many things friends want of you there are")) }
}
