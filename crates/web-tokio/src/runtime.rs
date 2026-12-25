//! The page's event loop as a runtime: always there, and never ours to end.

use crate::task::{self, JoinHandle};
use std::future::Future;

#[derive(Clone, Debug)]
pub struct Handle(());

#[derive(Debug)]
pub struct TryCurrentError(());

impl std::fmt::Display for TryCurrentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("no runtime")
    }
}

impl std::error::Error for TryCurrentError {}

/// What `enter` gives: nothing to leave, the page is always entered.
#[derive(Debug)]
pub struct EnterGuard<'a>(std::marker::PhantomData<&'a Handle>);

impl Drop for EnterGuard<'_> {
    fn drop(&mut self) {}
}

impl Handle {
    pub fn enter(&self) -> EnterGuard<'_> {
        EnterGuard(std::marker::PhantomData)
    }
    pub fn current() -> Handle {
        Handle(())
    }
    pub fn try_current() -> Result<Handle, TryCurrentError> {
        Ok(Handle(()))
    }
    pub fn spawn<F>(&self, f: F) -> JoinHandle<F::Output>
    where
        F: Future + 'static,
        F::Output: 'static,
    {
        task::spawn(f)
    }
    pub fn spawn_blocking<F, R>(&self, f: F) -> JoinHandle<R>
    where
        F: FnOnce() -> R + 'static,
        R: 'static,
    {
        task::spawn_blocking(f)
    }
}
