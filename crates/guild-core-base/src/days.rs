//! The days we had to do with someone: the engine counts them from our
//! chats, and the friend map's closest friends go by them.

use std::collections::BTreeSet;

const DAY_MS: u64 = 86_400_000;

/// The days (since 1970) we had to do with someone, however much on each:
/// a hundred messages in a night aren't a hundred nights.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Days {
    pub they_wrote: BTreeSet<u64>,
    pub we_wrote: BTreeSet<u64>,
    pub called: BTreeSet<u64>,
}

pub fn day(ms: u64) -> u64 {
    ms / DAY_MS
}
