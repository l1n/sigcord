//! Tasks, as the page's own.

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

struct Shared<T> {
    done: RefCell<Option<Result<T, JoinError>>>,
    waiting: RefCell<Option<Waker>>,
    state: Rc<State>,
}

#[derive(Default)]
struct State {
    aborted: Cell<bool>,
    finished: Cell<bool>,
    task: RefCell<Option<Waker>>,
}

/// Why a task gave nothing: it was aborted (a panic ends the whole module
/// here, so it's never that).
#[derive(Debug)]
pub struct JoinError(());

impl JoinError {
    pub fn is_cancelled(&self) -> bool {
        true
    }
    pub fn is_panic(&self) -> bool {
        false
    }
}

impl std::fmt::Display for JoinError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("task was cancelled")
    }
}

impl std::error::Error for JoinError {}

pub struct JoinHandle<T>(Rc<Shared<T>>);

// SAFETY: one thread. tokio's handles are Send, and structs that hold them
// are asked to be; this module isn't built with threads (below).
unsafe impl<T: Send> Send for JoinHandle<T> {}
unsafe impl<T: Send> Sync for JoinHandle<T> {}

#[derive(Clone)]
pub struct AbortHandle(Rc<State>);

// SAFETY: as JoinHandle.
unsafe impl Send for AbortHandle {}
unsafe impl Sync for AbortHandle {}

#[cfg(target_feature = "atomics")]
compile_error!("web-tokio's tasks are for one thread");

impl State {
    fn abort(&self) {
        self.aborted.set(true);
        let w = self.task.borrow_mut().take();
        if let Some(w) = w {
            w.wake();
        }
    }
}

impl AbortHandle {
    pub fn abort(&self) {
        self.0.abort();
    }
    pub fn is_finished(&self) -> bool {
        self.0.finished.get()
    }
}

impl<T> JoinHandle<T> {
    pub fn abort(&self) {
        self.0.state.abort();
    }
    pub fn abort_handle(&self) -> AbortHandle {
        AbortHandle(self.0.state.clone())
    }
    pub fn is_finished(&self) -> bool {
        self.0.state.finished.get()
    }
}

impl<T> Future for JoinHandle<T> {
    type Output = Result<T, JoinError>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        if let Some(r) = self.0.done.borrow_mut().take() {
            return Poll::Ready(r);
        }
        *self.0.waiting.borrow_mut() = Some(cx.waker().clone());
        Poll::Pending
    }
}

/// A task's future until it's done or aborted.
struct Running<F: Future> {
    /// None once it's over: dropped at once, as tokio drops an aborted one.
    f: Option<Pin<Box<F>>>,
    shared: Rc<Shared<F::Output>>,
}

impl<F: Future> Future for Running<F> {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let state = self.shared.state.clone();
        let r = if state.aborted.get() {
            Err(JoinError(()))
        } else {
            *state.task.borrow_mut() = Some(cx.waker().clone());
            let Some(f) = self.f.as_mut() else { return Poll::Ready(()) };
            match f.as_mut().poll(cx) {
                Poll::Ready(v) => Ok(v),
                // It may have aborted itself.
                Poll::Pending if state.aborted.get() => Err(JoinError(())),
                Poll::Pending => return Poll::Pending,
            }
        };
        self.f = None;
        state.finished.set(true);
        *self.shared.done.borrow_mut() = Some(r);
        let w = self.shared.waiting.borrow_mut().take();
        if let Some(w) = w {
            w.wake();
        }
        Poll::Ready(())
    }
}

/// Runs from the next microtask on, whoever holds the handle.
pub fn spawn<F>(f: F) -> JoinHandle<F::Output>
where
    F: Future + 'static,
    F::Output: 'static,
{
    let shared = Rc::new(Shared { done: RefCell::new(None), waiting: RefCell::new(None), state: Rc::default() });
    wasm_bindgen_futures::spawn_local(Running { f: Some(Box::pin(f)), shared: shared.clone() });
    JoinHandle(shared)
}

/// On the page's own thread, from its next turn: there's no other.
pub fn spawn_blocking<F, R>(f: F) -> JoinHandle<R>
where
    F: FnOnce() -> R + 'static,
    R: 'static,
{
    spawn(async move { f() })
}

/// Lets the page's other work go first (its clicks and frames too, which
/// microtasks alone would starve).
pub async fn yield_now() {
    crate::time::sleep(std::time::Duration::ZERO).await;
}
