//! Rows waiting behind the one the map shows (asks, bursts, moments).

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
    Waiting { more: some.then(|| format!("{} more", n - 1)), say: some.then(|| format!("{n} waiting")) }
}
