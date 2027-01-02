//! What a person would be told, as a line in the daemon's log: which kind it
//! was. The words go on with names of channels and servers, which aren't for
//! the log of a bridge: those of private ones among them. Core logs beside it
//! which group it was, by its id, and why.

/// Its words up to the first name: names stand after `#` or in “ ”.
pub fn kind(text: &str) -> &str {
    text.split(['#', '“', '\n']).next().unwrap_or_default().trim_end()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_names_go_in_the_log() {
        assert_eq!(kind("Couldn't update the Signal group for #hush-hush: Signal didn't take the change."), "Couldn't update the Signal group for");
        assert_eq!(kind("Couldn't send your change to “Lantern Hall”: no network"), "Couldn't send your change to");
        assert_eq!(kind("Couldn't save messages: the disk is full"), "Couldn't save messages: the disk is full");
    }
}
