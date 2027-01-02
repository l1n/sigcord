//! What became of something a form asked core for, in words for whoever
//! pressed: core's (`ClientError::user_text`), never the log's.

use guild_core::{ClientError, lang};

/// Why not, as a sentence of its own.
pub fn why(e: &ClientError) -> String {
    lang::sentence(&e.user_text(crate::local_time::now_ms()))
}

/// A spawned call's answer, or why there's none. One that broke off is a
/// bug of ours: the log has it, and people are told no more than that.
pub fn of<T>(answer: Result<Result<T, ClientError>, tokio::task::JoinError>) -> Result<T, String> {
    match answer {
        Ok(Ok(t)) => Ok(t),
        Ok(Err(e)) => Err(why(&e)),
        Err(e) => Err(broke_off(&e)),
    }
}

/// What people are told of a task that broke off: no more than that.
pub fn broke_off(e: &tokio::task::JoinError) -> String {
    tracing::error!("a form's call broke off: {e}");
    guild_core::client_error::BROKE_OFF.text().into()
}

/// The same where a longer line says what didn't happen: "Couldn't save
/// it: you're not in this channel yet."
pub fn after<T>(what: &str, answer: Result<Result<T, ClientError>, tokio::task::JoinError>) -> Result<T, String> {
    match answer {
        Ok(Err(e)) => Err(because(what, &e)),
        answer => of(answer),
    }
}

/// What didn't happen, and why, when it's known at once.
pub fn because(what: &str, e: &ClientError) -> String {
    lang::ended(&lang::because(what, &lang::after_colon(&e.user_text(crate::local_time::now_ms()))))
}
