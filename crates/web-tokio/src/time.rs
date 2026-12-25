//! Timers, as the page's `setTimeout`.

use std::cell::RefCell;
use std::future::Future;
use std::ops::{Add, AddAssign, Sub};
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};
pub use std::time::Duration;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    // The global ones: a page, a worker, an extension's service worker and
    // node all have them. Node's answers with an object, so no number here.
    #[wasm_bindgen(js_name = setTimeout)]
    fn set_timeout(f: &JsValue, ms: f64) -> JsValue;
    #[wasm_bindgen(js_name = clearTimeout)]
    fn clear_timeout(id: &JsValue);
}

/// `setTimeout` takes 32 bits of milliseconds and fires at once past them;
/// a longer sleep looks at the clock again on the way.
const LONGEST_MS: f64 = 86_400_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Instant(web_time::Instant);

impl Instant {
    pub fn now() -> Instant {
        Instant(web_time::Instant::now())
    }
    pub fn elapsed(&self) -> Duration {
        self.0.elapsed()
    }
    pub fn duration_since(&self, o: Instant) -> Duration {
        self.0.duration_since(o.0)
    }
    pub fn saturating_duration_since(&self, o: Instant) -> Duration {
        self.0.saturating_duration_since(o.0)
    }
    pub fn checked_add(&self, d: Duration) -> Option<Instant> {
        self.0.checked_add(d).map(Instant)
    }
    pub fn into_std(self) -> web_time::Instant {
        self.0
    }
    pub fn from_std(i: web_time::Instant) -> Instant {
        Instant(i)
    }
}

impl Add<Duration> for Instant {
    type Output = Instant;
    fn add(self, d: Duration) -> Instant {
        Instant(self.0 + d)
    }
}

impl AddAssign<Duration> for Instant {
    fn add_assign(&mut self, d: Duration) {
        self.0 += d;
    }
}

impl Sub<Duration> for Instant {
    type Output = Instant;
    fn sub(self, d: Duration) -> Instant {
        Instant(self.0 - d)
    }
}

impl Sub for Instant {
    type Output = Duration;
    fn sub(self, o: Instant) -> Duration {
        self.0 - o.0
    }
}

/// A timer under way, with the callback the page holds.
struct Timer {
    id: JsValue,
    _call: Closure<dyn FnMut()>,
}

impl Drop for Timer {
    fn drop(&mut self) {
        clear_timeout(&self.id);
    }
}

#[derive(Default)]
struct Ring {
    waker: Option<Waker>,
}

pub struct Sleep {
    /// None: longer than the clock counts, so never.
    until: Option<Instant>,
    timer: Option<Timer>,
    ring: Rc<RefCell<Ring>>,
}

// SAFETY: one thread (task.rs refuses to build with more). Core's futures
// are spawned where tokio asks for Send.
unsafe impl Send for Sleep {}
unsafe impl Sync for Sleep {}

impl Sleep {
    pub fn deadline(&self) -> Option<Instant> {
        self.until
    }
    pub fn is_elapsed(&self) -> bool {
        self.until.is_some_and(|t| Instant::now() >= t)
    }
    pub fn reset(mut self: Pin<&mut Self>, until: Instant) {
        self.until = Some(until);
        self.timer = None;
    }
}

impl Future for Sleep {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        self.ring.borrow_mut().waker = Some(cx.waker().clone());
        let Some(until) = self.until else { return Poll::Pending };
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() && self.timer.is_some() {
            self.timer = None;
            return Poll::Ready(());
        }
        // Even a sleep of nothing goes through the page's event loop once,
        // so a loop of them can't hold it up.
        let ring = self.ring.clone();
        let call = Closure::<dyn FnMut()>::new(move || {
            let w = ring.borrow_mut().waker.take();
            if let Some(w) = w {
                w.wake();
            }
        });
        let ms = (left.as_secs_f64() * 1000.0).ceil().min(LONGEST_MS);
        let id = set_timeout(call.as_ref(), ms);
        self.timer = Some(Timer { id, _call: call });
        Poll::Pending
    }
}

pub fn sleep(d: Duration) -> Sleep {
    Sleep { until: Instant::now().checked_add(d), timer: None, ring: Rc::default() }
}

pub fn sleep_until(at: Instant) -> Sleep {
    Sleep { until: Some(at), timer: None, ring: Rc::default() }
}

pub mod error {
    #[derive(Debug, PartialEq, Eq)]
    pub struct Elapsed(pub(super) ());

    impl std::fmt::Display for Elapsed {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("deadline has elapsed")
        }
    }

    impl std::error::Error for Elapsed {}
}

/// `f`, asked first, until `d` is over. With no time at all it's asked just
/// once, as tokio does.
pub async fn timeout<F: Future>(d: Duration, f: F) -> Result<F::Output, error::Elapsed> {
    let mut f = std::pin::pin!(f);
    let mut late = std::pin::pin!(sleep(d));
    std::future::poll_fn(|cx| {
        if let Poll::Ready(v) = f.as_mut().poll(cx) {
            return Poll::Ready(Ok(v));
        }
        if d.is_zero() {
            return Poll::Ready(Err(error::Elapsed(())));
        }
        late.as_mut().poll(cx).map(|()| Err(error::Elapsed(())))
    })
    .await
}
