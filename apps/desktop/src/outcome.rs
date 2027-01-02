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
        Err(e) => {
            tracing::error!("a form's call broke off: {e}");
            Err(guild_core::client_error::BROKE_OFF.text().into())
        }
    }
}
