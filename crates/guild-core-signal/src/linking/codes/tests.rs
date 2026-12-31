use super::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use tokio::sync::oneshot;
use tokio::time::Instant;

/// Signal's server as far as codes go: numbers them, closes each after 90 s.
#[derive(Default)]
struct Server {
    opened: RefCell<Vec<Option<oneshot::Sender<u32>>>>,
    down: RefCell<bool>,
    /// Gives a code, then hangs up at once.
    flaky: RefCell<bool>,
}

type Said = Rc<RefCell<Vec<(u64, Waiting)>>>;

struct Run {
    server: Rc<Server>,
    said: Said,
    fresh: Fresh,
    start: Instant,
    /// Milliseconds slept, which no timer saw.
    slept: Rc<Cell<u64>>,
}

impl Run {
    fn new() -> Self {
        Run { server: Rc::default(), said: Rc::default(), fresh: Fresh::default(), start: Instant::now(), slept: Rc::default() }
    }

    fn secs(&self) -> u64 {
        self.start.elapsed().as_secs()
    }

    /// The codes said so far, as (second, number).
    fn codes(&self) -> Vec<(u64, u32)> {
        self.said.borrow().iter().filter_map(|(at, w)| matches!(w, Waiting::Code(_)).then(|| (*at, number(w)))).collect()
    }

    fn scan(&self, n: u32) -> bool {
        self.server.opened.borrow_mut()[n as usize].take().is_some_and(|tx| tx.send(n).is_ok())
    }

    async fn link(&self) -> Result<u32, Trouble> {
        let (start, slept) = (self.start, self.slept.clone());
        let now = move || 1_000_000 + slept.get() + start.elapsed().as_millis() as u64;
        let said = self.said.clone();
        by_clock(now, &self.fresh, move |w| said.borrow_mut().push((start.elapsed().as_secs(), w)), |on_url| {
            let server = self.server.clone();
            async move {
                if *server.down.borrow() {
                    return Err("offline");
                }
                let (tx, rx) = oneshot::channel();
                let n = server.opened.borrow().len() as u32;
                server.opened.borrow_mut().push(Some(tx));
                on_url(format!("code {n}"));
                if *server.flaky.borrow() {
                    return Err("hung up");
                }
                match tokio::time::timeout(LIFETIME, rx).await {
                    Ok(Ok(n)) => Ok(n),
                    _ => Err("Timeout"),
                }
            }
        })
        .await
    }
}

fn number(w: &Waiting) -> u32 {
    match w {
        Waiting::Code(c) => c.url.strip_prefix("code ").unwrap().parse().unwrap(),
        Waiting::Offline => panic!("offline"),
    }
}

async fn secs(n: u64) {
    tokio::time::sleep(Duration::from_secs(n)).await;
}

#[tokio::test(start_paused = true)]
async fn a_photo_of_the_code_works_for_a_minute_after_it_was_replaced() {
    let r = Run::new();
    let (got, _) = tokio::join!(r.link(), async {
        // Photographed just before the next one comes, scanned 59 s later.
        secs(88).await;
        assert_eq!(r.codes(), [(0, 0), (30, 1), (60, 2)]);
        assert!(r.scan(0), "the first code was let go of too soon");
    });
    assert_eq!(got, Ok(0));
}

#[tokio::test(start_paused = true)]
async fn there_is_always_a_code_with_a_minute_left() {
    let r = Run::new();
    let (got, _) = tokio::join!(r.link(), async {
        for _ in 0..50 {
            secs(7).await;
            let last = r.said.borrow().last().unwrap().1.clone();
            let Waiting::Code(c) = last else { panic!("no code") };
            let left = c.until - (1_000_000 + r.start.elapsed().as_millis() as u64);
            assert!(left >= 60_000 - 5_000, "{left} ms left at {} s", r.secs());
        }
        let last = r.codes().last().unwrap().1;
        assert!(r.scan(last));
    });
    assert!(got.is_ok());
}

#[tokio::test(start_paused = true)]
async fn asking_gives_a_new_code_at_once() {
    let r = Run::new();
    let (got, _) = tokio::join!(r.link(), async {
        secs(20).await;
        r.fresh.ask();
        secs(1).await;
        assert_eq!(r.codes(), [(0, 0), (20, 1)]);
        // That one's new: shown again, not another.
        r.fresh.ask();
        secs(1).await;
        assert_eq!(r.codes(), [(0, 0), (20, 1), (21, 1)]);
        assert!(r.scan(1));
    });
    assert_eq!(got, Ok(1));
}

#[tokio::test(start_paused = true)]
async fn it_stops_after_an_hour_and_says_so() {
    let r = Run::new();
    assert_eq!(r.link().await, Err(Trouble::RanOut));
    assert_eq!(r.codes().len() as u32, CODES);
    let minutes = r.secs() / 60;
    assert!((58..=65).contains(&minutes), "{minutes} minutes");
}

#[tokio::test(start_paused = true)]
async fn no_connection_is_said_once_and_goes_on_by_itself() {
    let r = Run::new();
    *r.server.down.borrow_mut() = true;
    let (got, _) = tokio::join!(r.link(), async {
        secs(40).await;
        assert_eq!(r.said.borrow().iter().map(|(_, w)| w.clone()).collect::<Vec<_>>(), [Waiting::Offline]);
        *r.server.down.borrow_mut() = false;
        secs(16).await;
        assert_eq!(r.codes().len(), 1, "no code once there's a connection again");
        assert!(r.scan(0));
    });
    assert_eq!(got, Ok(0));
}

#[tokio::test(start_paused = true)]
async fn trying_now_doesnt_wait() {
    let r = Run::new();
    *r.server.down.borrow_mut() = true;
    let (got, _) = tokio::join!(r.link(), async {
        secs(60).await;
        *r.server.down.borrow_mut() = false;
        r.fresh.ask();
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert_eq!(r.codes().len(), 1);
        assert!(r.scan(0));
    });
    assert_eq!(got, Ok(0));
}

#[tokio::test(start_paused = true)]
async fn a_connection_lost_while_a_code_works_isnt_a_fright() {
    let r = Run::new();
    let (got, _) = tokio::join!(r.link(), async {
        secs(10).await;
        *r.server.down.borrow_mut() = true;
        secs(60).await;
        assert!(!r.said.borrow().iter().any(|(_, w)| *w == Waiting::Offline), "the first code works until 90 s");
        secs(30).await;
        assert_eq!(r.said.borrow().last().unwrap().1, Waiting::Offline);
        *r.server.down.borrow_mut() = false;
        secs(16).await;
        assert!(r.scan(1));
    });
    assert_eq!(got, Ok(1));
}

#[tokio::test(start_paused = true)]
async fn a_server_that_hangs_up_isnt_hammered() {
    let r = Run::new();
    *r.server.flaky.borrow_mut() = true;
    let (_, got) = tokio::join!(async { tokio::time::timeout(Duration::from_secs(120), r.link()).await }, async { 0 });
    assert_eq!(got, 0);
    let n = r.server.opened.borrow().len();
    assert!((5..=20).contains(&n), "{n} codes in two minutes");
}

#[tokio::test(start_paused = true)]
async fn dropping_it_closes_every_code() {
    let r = Run::new();
    assert!(tokio::time::timeout(Duration::from_secs(70), r.link()).await.is_err());
    assert_eq!(r.codes().len(), 3);
    assert!((0..3).all(|n| !r.scan(n)), "someone could still link with a code nobody waits on");
}

/// A phone sleeps while Signal is in front, and an `Instant` with it: back
/// after ten minutes, the code on the screen is long dead, though the timers
/// say it's new and its connection hasn't noticed.
#[tokio::test(start_paused = true)]
async fn a_code_that_ran_out_asleep_is_replaced() {
    let r = Run::new();
    tokio::select! {
        _ = r.link() => panic!("nobody scanned anything"),
        _ = async {
            secs(3).await;
            assert_eq!(r.codes(), [(0, 0)]);
            r.slept.set(600_000);
            secs(6).await;
        } => {}
    }
    let codes = r.codes();
    assert_eq!((codes.len(), codes[1].1), (2, 1), "{codes:?}");
    assert!(codes[1].0 <= 8, "{codes:?}");
    let Waiting::Code(c) = &r.said.borrow()[1].1 else { panic!("offline") };
    assert!(c.until > 1_000_000 + 600_000 + 60_000, "it's good from now on: {c:?}");
}
