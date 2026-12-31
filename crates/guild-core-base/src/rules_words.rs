//! A server's rules gate, once for both apps (see
//! docs/design/shared-logic.md): the bar in place of the composer until
//! we agree, and the rules' sheet with its Agree. The apps wrote their own
//! and differed: the computer's bar said "Read and agree to the rules"
//! with Read Rules, the phone's "This server asks you to agree…" with
//! "Agree to the rules"; the sheet was "Night Owls Rules" with "I've Read
//! and Agree" and Not Now on one, "Night Owls rules" with "I agree to the
//! rules" on the other, and only the computer said it was empty, or that
//! we'd agreed. The computer's words, Discord's casing.

use serde::Serialize;

/// The bar's button, and the thread composer's (`thread_words::gate`).
pub const READ_RULES: &str = "Read Rules";

/// The bar's heading.
pub const BAR_TITLE: &str = "Read and agree to the rules";

/// The bar's line, for the server named `server`.
pub fn bar_text(server: &str) -> String {
    format!("{server} asks members to agree to its rules before they post.")
}

/// The sheet's title.
pub fn sheet_title(server: &str) -> String {
    format!("{server} Rules")
}

/// The words around the rules, for the phone (`sg_pure`'s `rules_words`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub read_rules: &'static str,
    pub bar_title: &'static str,
    /// Over the rules while we haven't agreed.
    pub must: &'static str,
    /// Over them once we have.
    pub agreed: &'static str,
    /// A server with none.
    pub empty: &'static str,
    pub agree: &'static str,
    pub not_now: &'static str,
    pub close: &'static str,
}

pub fn words() -> Words {
    Words {
        read_rules: READ_RULES,
        bar_title: BAR_TITLE,
        must: "Read these before you post. Agreeing is shared with the server's admins.",
        agreed: "You've agreed to these.",
        empty: "This server has no rules.",
        agree: "I've Read and Agree",
        not_now: "Not Now",
        close: "Close",
    }
}

/// The words for the server named `server`, for the phone (`sg_pure`'s
/// `rules_words`): `words()`, and the bar's line and the sheet's title.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ServerWords {
    #[serde(flatten)]
    pub words: Words,
    pub bar_text: String,
    pub sheet_title: String,
}

pub fn for_server(server: &str) -> ServerWords {
    ServerWords { words: words(), bar_text: bar_text(server), sheet_title: sheet_title(server) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gates_words() {
        assert_eq!(bar_text("Night Owls"), "Night Owls asks members to agree to its rules before they post.");
        assert_eq!(sheet_title("Night Owls"), "Night Owls Rules");
        let w = words();
        assert_eq!((w.read_rules, w.agree, w.not_now), ("Read Rules", "I've Read and Agree", "Not Now"));
    }
}
