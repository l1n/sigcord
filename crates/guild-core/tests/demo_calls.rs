//! The demo's call engine keeps the real one's rules (guild-calls), so what
//! the apps' tests and screenshots see is what a real call does.

use guild_core::backend::Backend;
use guild_core::calls::{log_call, CallControl, CallEvent, CallPhase, DemoCalls};
use guild_core::client::{Client, ClientOptions};
use guild_core::ids::*;
use guild_core::mock::MockNetwork;
use std::sync::Arc;

mod support;
use support::*;

/// A 1:1 call only ringing us doesn't keep us out of a group's call or a
/// link's: one that rang just as we joined made the join fail, and rang on
/// instead of being turned away as missed. One that's ours does.
#[tokio::test]
async fn a_call_only_ringing_us_doesnt_stop_a_join() {
    let net = MockNetwork::new();
    let you = Client::start(Arc::new(net.account("You")), ClientOptions::default()).await;
    for link in [false, true] {
        // Someone else each time: two calls by one person in the same
        // millisecond would be one line.
        let grace = net.account("Grace").me();
        let dm = dm_group(&grace).unwrap();
        let missed = || you.messages(&dm, 50, None).iter().filter(|m| m.call.as_ref().is_some_and(|c| !c.outgoing && c.state == "missed")).count();
        let calls = DemoCalls::new(you.clone());
        let at = calls.create_call_link("Moths").await.unwrap().link;
        let join = || async {
            if link { calls.join_call_link(&at).await.map(|_| ()) } else { calls.join_group(&GroupId([7; 32])).await }
        };
        let mut said = calls.events();
        let id = calls.ring(&grace);
        assert_eq!(join().await, Ok(()), "link: {link}");
        // What the app does then, in core's words (CallAction::Busy).
        calls.busy(&grace, id);
        until("it's missed", || missed() == 1).await;
        // The engine's word that it dropped the call says the same line.
        log_call(&you, &grace, id, now_ms(), false, false, "AppDroppedCall").await;
        assert_eq!(missed(), 1);
        let mut over = false;
        while let Ok(ev) = said.try_recv() {
            over |= matches!(ev, CallEvent::Phase { call, phase: CallPhase::Concluded, .. } if call == id);
        }
        assert!(over, "it stopped ringing");
        calls.leave_group();

        let id = calls.ring(&grace);
        calls.accept(id);
        assert!(join().await.is_err(), "answered: it has us");
        calls.hangup();
        calls.place(&grace).await.unwrap();
        assert!(join().await.is_err(), "ours: it has us");
        calls.hangup();
    }
}

/// However far behind the app is, it hears that a call rang and that it
/// ended: the channel once held 64 events and dropped the oldest.
#[tokio::test]
async fn a_ring_and_an_end_outlast_a_flood() {
    let net = MockNetwork::new();
    let you = Client::start(Arc::new(net.account("You")), ClientOptions::default()).await;
    let grace = net.account("Grace").me();
    let calls = DemoCalls::new(you.clone());
    let mut said = calls.events();
    let id = calls.ring(&grace);
    calls.accept(id);
    for i in 0..300 {
        calls.remote_video(i % 2 == 0, false);
    }
    calls.remote_end("RemoteHangup");
    for _ in 0..300 {
        calls.ring_from(&GroupId([7; 32]), &grace);
    }
    let mut phases = vec![];
    while let Ok(ev) = said.try_recv() {
        if let CallEvent::Phase { phase, .. } = ev {
            phases.push(phase);
        }
    }
    assert!(matches!(phases[0], CallPhase::Incoming { .. }), "{phases:?}");
    assert!(phases.contains(&CallPhase::Ended("RemoteHangup".into())), "{phases:?}");
}
