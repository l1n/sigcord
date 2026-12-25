//! The demo's world, whole, in a browser: servers, channels, sending,
//! reactions, threads and files, on core as every app has it.
#![cfg(target_arch = "wasm32")]

use guild_core::{Client, GroupId, MessageRef, ReactionEmoji};
use std::time::Duration;
use wasm_bindgen_test::wasm_bindgen_test;
use web_tokio as tokio;

async fn until(what: &str, f: impl Fn() -> bool) {
    for _ in 0..200 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("never: {what}");
}

fn group(c: &Client, d: &guild_core::demo::Demo, name: &str) -> GroupId {
    c.manifest(&d.server).unwrap().channels.iter().find(|x| x.name == name).unwrap_or_else(|| panic!("no #{name}")).group.id
}

#[wasm_bindgen_test]
async fn the_demo_runs() {
    let d = guild_core::demo::start(Some("/data".into()), false).await.expect("the demo starts");
    let you = &d.you;
    let general = group(you, &d, "general");
    let names: Vec<String> = you.manifest(&d.server).unwrap().channels.iter().map(|c| c.name.clone()).collect();
    assert!(["general", "announcements", "night-shift", "mod-chat"].iter().all(|n| names.iter().any(|x| x == n)), "{names:?}");
    assert!(!you.messages(&general, 50, None).is_empty());

    // What we send reaches Ada, through the mock network and her own client.
    let ada = &d.bots[0];
    you.send_text(&general, "hello from a browser", None).await.unwrap();
    until("Ada has it", || ada.messages(&general, 20, None).iter().any(|m| m.body == "hello from a browser")).await;

    // Her reaction reaches us.
    let sent = ada.messages(&general, 20, None).into_iter().find(|m| m.body == "hello from a browser").unwrap();
    let target = MessageRef { group: general, author: you.me(), sent_at: sent.sent_at };
    ada.react(&target, ReactionEmoji::Custom("owl_eyes".into()), true).await.unwrap();
    until("we have her reaction", || {
        you.messages(&general, 20, None).iter().any(|m| m.sent_at == sent.sent_at && !m.reactions.is_empty())
    })
    .await;

    // What's kept is in the page's files, and redb opened them.
    until("saved", || web_std::fs::metadata("/data/messages.redb").is_ok_and(|m| m.len() > 0)).await;
    you.shutdown();
}
