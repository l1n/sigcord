//! Not a test: one start of the desktop app as far as its account being
//! open and ten seconds or more past it, with no window: everything
//! `at_rest::start` does, on the Mac's own key store and presage's real
//! database (docs/design/encryption-at-rest.md, Trying it by hand).
//! Started again and again over one folder of guild-presage's
//! `a_made_up_account`, it's what an account goes through. The account's
//! keys are made up, so it refuses to run with a network:
//!
//!   PRESAGE=1 apps/desktop/build.sh test --no-run --features screenshot
//!   sandbox-exec -p '(version 1)(allow default)(deny network-outbound (remote ip))
//!     (deny network-outbound (literal "/private/var/run/mDNSResponder"))' \
//!     env SG_MADE_UP=<folder> SG_STAY=70 <the test binary> --ignored --nocapture a_start_by_hand

use super::{Said, Show};
use crate::Start;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[test]
#[ignore = "over a made-up account's folder, by hand"]
fn a_start_by_hand() {
    let out = std::net::TcpStream::connect_timeout(&"1.1.1.1:443".parse().unwrap(), Duration::from_secs(3));
    assert!(out.is_err(), "there's a network: this account must never reach Signal");
    let _ = tracing_subscriber::fmt().with_env_filter("info").try_init();
    let dir = PathBuf::from(std::env::var_os("SG_MADE_UP").expect("SG_MADE_UP names the account's folder"));
    let stay = Duration::from_secs(std::env::var("SG_STAY").ok().and_then(|s| s.parse().ok()).unwrap_or(10));
    let tokio = tokio::runtime::Runtime::new().unwrap();
    let rt = crate::Rt::new(tokio.handle().clone());
    let t = Instant::now();
    let d = dir.clone();
    let started = super::start(&dir, move |vault| crate::open_account(&rt, "by hand".into(), d, vault));
    println!("BY HAND: start() came back after {} ms", t.elapsed().as_millis());
    let started = match started {
        Start::Opening(mut o) => {
            println!("BY HAND: a window says: {:?}", o.first);
            loop {
                match o.said.blocking_recv().expect("it goes on") {
                    Said::Show(Show::Busy(b)) if std::env::var_os("SG_LINES").is_none() => drop(b),
                    Said::Show(s) => {
                        println!("BY HAND: a window says: {s:?}");
                        if let Show::Stopped(_) = s {
                            return;
                        }
                    }
                    Said::Unlocked => println!("BY HAND: unlocked after {} ms", t.elapsed().as_millis()),
                    Said::Started(s) => break *s,
                }
            }
        }
        s => s,
    };
    println!("BY HAND: files {:?}", super::STATE.lock().unwrap());
    match started {
        Start::Ready(c) => {
            let note = guild_core::ids::dm_group(&c.me()).unwrap();
            let words: Vec<String> = c.messages(&note, 10, None).into_iter().map(|m| m.body).collect();
            println!("BY HAND: open after {} ms; Note to Self: {words:?}", t.elapsed().as_millis());
            std::thread::sleep(stay);
            c.shutdown();
            println!("BY HAND: closed");
        }
        Start::Link(_) => println!("BY HAND: nothing linked here: a code to scan"),
        Start::Opening(_) => unreachable!("opened once"),
    }
}
