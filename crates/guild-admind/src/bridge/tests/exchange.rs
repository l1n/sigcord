//! What Fletcher's `sigcordbridge.py` and this say to each other, recorded in
//! `exchange.json`: one evening of a server being bridged. This checks that
//! the answers are ours; `test_sigcordbridge.py`, in Fletcher's repository
//! and with a copy of the same file, that the requests are its own. So a
//! change to either that the other doesn't know of fails on one side.
//!
//! To record: `WRITE_EXCHANGE=1` with either test writes its own half into
//! its copy, then the file goes to the other side, until neither changes it.

use super::roles::{hall, RIGHTS};
use super::*;

/// Ids and times, which are others each time.
fn steady(v: &mut Value) {
    match v {
        Value::Object(o) => {
            for (k, v) in o.iter_mut() {
                match (k.as_str(), &v) {
                    ("server" | "channel" | "group" | "aci" | "account", Value::String(_)) => *v = json!("x"),
                    ("since" | "sent_at", Value::Number(_)) => *v = json!(1_767_225_600_000u64),
                    _ => steady(v),
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(steady),
        _ => {}
    }
}

#[tokio::test]
async fn what_fletcher_asks_is_answered_as_it_expects() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/bridge/tests/exchange.json");
    let was: Vec<Value> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let h = hall(RIGHTS).await;
    let mut now = was.clone();
    for (i, e) in now.iter_mut().enumerate() {
        if i == 0 {
            e["data"] = h.s.bridge.hello().await;
            steady(&mut e["data"]);
            continue;
        }
        let op = e["op"].as_str().unwrap().to_string();
        e["ok"] = loop {
            let r = h.s.call(&op, e["data"].clone()).await;
            // Until its Signal group is right: Fletcher asks again.
            if r.get("later").is_none() {
                break r;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        steady(&mut e["ok"]);
    }
    if std::env::var_os("WRITE_EXCHANGE").is_some() {
        std::fs::write(path, serde_json::to_string_pretty(&now).unwrap().replace("  ", " ") + "\n").unwrap();
    }
    for (now, was) in now.iter().zip(&was) {
        assert_eq!(now, was);
    }
    h.end().await;
}
