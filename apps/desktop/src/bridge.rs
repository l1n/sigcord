//! Running guild-core's tokio futures from GPUI.
//!
//! The client spawns tokio tasks internally, so its futures must run on the
//! tokio runtime. GPUI views hand them to [`Rt::spawn`] and await the
//! `JoinHandle` on GPUI's own executor, which works across runtimes.

use std::future::Future;
use tokio::runtime::Handle;
use tokio::task::JoinHandle;

#[derive(Clone)]
pub struct Rt(Handle);

impl Rt {
    pub fn new(h: Handle) -> Self {
        Rt(h)
    }
    pub fn handle(&self) -> &Handle {
        &self.0
    }
    pub fn spawn<T: Send + 'static>(&self, fut: impl Future<Output = T> + Send + 'static) -> JoinHandle<T> {
        self.0.spawn(fut)
    }
}
