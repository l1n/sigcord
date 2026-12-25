//! web-tokio's tasks and timers do as tokio's do, where core counts on it.
#![cfg(target_arch = "wasm32")]

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;
use wasm_bindgen_test::wasm_bindgen_test;
use web_tokio as tokio;

const SOON: Duration = Duration::from_millis(20);
const LATER: Duration = Duration::from_millis(400);

#[wasm_bindgen_test]
async fn sleeps_as_long_as_asked() {
    let t = tokio::time::Instant::now();
    tokio::time::sleep(SOON).await;
    let took = t.elapsed();
    assert!(took >= SOON && took < LATER, "{took:?}");
}

#[wasm_bindgen_test]
async fn a_timeout_ends_what_is_late_and_not_what_is_done() {
    assert!(tokio::time::timeout(SOON, tokio::time::sleep(LATER)).await.is_err());
    assert_eq!(tokio::time::timeout(LATER, async { 5 }).await, Ok(5));
    // No time at all: asked once (the client's event loop drains this way).
    assert_eq!(tokio::time::timeout(Duration::ZERO, async { 5 }).await, Ok(5));
    assert!(tokio::time::timeout(Duration::ZERO, std::future::pending::<()>()).await.is_err());
}

#[wasm_bindgen_test]
async fn a_task_answers_its_handle() {
    let h = tokio::spawn(async {
        tokio::time::sleep(SOON).await;
        7
    });
    assert!(!h.is_finished());
    assert_eq!(h.await.unwrap(), 7);
    assert_eq!(tokio::task::spawn_blocking(|| 8).await.unwrap(), 8);
}

#[wasm_bindgen_test]
async fn an_aborted_task_stops_and_drops_what_it_held() {
    struct Held(Rc<Cell<bool>>);
    impl Drop for Held {
        fn drop(&mut self) {
            self.0.set(true);
        }
    }
    let (ran, dropped) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
    let (r, held) = (ran.clone(), Held(dropped.clone()));
    let h = tokio::spawn(async move {
        let _held = held;
        tokio::time::sleep(SOON).await;
        r.set(true);
    });
    tokio::task::yield_now().await;
    h.abort_handle().abort();
    assert!(h.await.unwrap_err().is_cancelled());
    assert!(dropped.get());
    tokio::time::sleep(SOON * 3).await;
    assert!(!ran.get());
}

/// A handle let go doesn't end its task (core spawns and forgets).
#[wasm_bindgen_test]
async fn a_forgotten_task_goes_on() {
    let ran = Rc::new(Cell::new(false));
    let r = ran.clone();
    drop(tokio::spawn(async move { r.set(true) }));
    tokio::time::sleep(SOON).await;
    assert!(ran.get());
}

#[wasm_bindgen_test]
async fn select_takes_the_first() {
    let first = tokio::select! {
        _ = tokio::time::sleep(LATER) => "late",
        _ = tokio::time::sleep(SOON) => "soon",
    };
    assert_eq!(first, "soon");
}
