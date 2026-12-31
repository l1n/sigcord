//! A 1:1 call's line in its chat once it's over, from the phases the call
//! engine reports: who, when it began, ours or theirs, answered. The
//! desktop's engine (guild-calls) and the phone's (Kotlin and Swift, through
//! guild-ffi's `call_log_track`) both keep one, so the line says the same.

use serde::{Deserialize, Serialize};

use super::CallPhase;
use crate::ids::Aci;

/// A call being tracked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tracked {
    pub peer: Aci,
    /// As text in JSON, as `direct::id_text` writes ids: half of all call
    /// ids are past 2^63, and Dart's JSON turns those into doubles, which
    /// don't read back (the phone keeps this log as JSON between phases).
    #[serde(with = "super::direct::id_text")]
    pub call: u64,
    /// When it began (ms).
    pub at: u64,
    pub outgoing: bool,
    pub accepted: bool,
}

/// The line to write (`calls::log_call`), with the engine's reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogLine {
    #[serde(flatten)]
    pub call: Tracked,
    pub reason: String,
}

/// The calls under way, by id (one ringing us while we're in another is
/// its own entry, so neither's line is lost).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallLog {
    #[serde(default)]
    pub calls: Vec<Tracked>,
}

impl CallLog {
    /// A call's phase: the line to write once it's over. `call` 0 is a
    /// call whose id the engine didn't give (the phone's, ended early):
    /// then it's `peer`'s.
    pub fn on_phase(&mut self, peer: &Aci, call: u64, phase: &CallPhase, now: u64) -> Option<LogLine> {
        match phase {
            CallPhase::Incoming { .. } | CallPhase::Outgoing { .. } => {
                self.calls.retain(|c| c.call != call);
                let outgoing = matches!(phase, CallPhase::Outgoing { .. });
                self.calls.push(Tracked { peer: peer.clone(), call, at: now, outgoing, accepted: false });
                None
            }
            CallPhase::Connected => {
                if let Some(c) = self.calls.iter_mut().find(|c| c.call == call) {
                    c.accepted = true;
                }
                None
            }
            CallPhase::Ended(reason) => {
                let i = self.calls.iter().position(|c| c.call == call).or_else(|| (call == 0).then(|| self.calls.iter().rposition(|c| c.peer == *peer)).flatten())?;
                let call = self.calls.remove(i);
                Some(LogLine { call, reason: reason.clone() })
            }
            // Turned away before it began: nothing here. One turned away
            // busy got its line as the busy went out (`calls::log_busy`).
            // One naming a call under way is an old copy of its offer: the
            // call goes on, and its line comes when it ends.
            CallPhase::Rejected(_) => None,
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aci(s: &str) -> Aci {
        Aci(s.into())
    }

    #[test]
    fn a_line_once_its_over() {
        let mut log = CallLog::default();
        assert_eq!(log.on_phase(&aci("ada"), 1, &CallPhase::Outgoing { video: false }, 100), None);
        assert_eq!(log.on_phase(&aci("ada"), 1, &CallPhase::Ringing, 200), None);
        assert_eq!(log.on_phase(&aci("ada"), 1, &CallPhase::Connected, 300), None);
        let line = log.on_phase(&aci("ada"), 1, &CallPhase::Ended("LocalHangup".into()), 400).unwrap();
        assert_eq!(line, LogLine { call: Tracked { peer: aci("ada"), call: 1, at: 100, outgoing: true, accepted: true }, reason: "LocalHangup".into() });
        assert_eq!(log.on_phase(&aci("ada"), 1, &CallPhase::Concluded, 500), None);
        assert!(log.calls.is_empty());
    }

    #[test]
    fn a_ring_during_a_call_keeps_both() {
        let mut log = CallLog::default();
        log.on_phase(&aci("ada"), 1, &CallPhase::Outgoing { video: false }, 100);
        log.on_phase(&aci("ada"), 1, &CallPhase::Connected, 150);
        log.on_phase(&aci("bo"), 2, &CallPhase::Incoming { video: false }, 200);
        let bo = log.on_phase(&aci("bo"), 2, &CallPhase::Ended("RemoteHangup".into()), 210).unwrap();
        assert!(!bo.call.outgoing && !bo.call.accepted);
        log.on_phase(&aci("cy"), 3, &CallPhase::Incoming { video: false }, 220);
        assert_eq!(log.on_phase(&aci("cy"), 3, &CallPhase::Rejected("Busy".into()), 230), None);
        let ada = log.on_phase(&aci("ada"), 1, &CallPhase::Ended("RemoteHangup".into()), 300).unwrap();
        assert!(ada.call.accepted && ada.call.at == 100);
    }

    /// An expired copy of a ringing call's offer, turned away, said with
    /// that call's id: the call's line still comes when it ends.
    #[test]
    fn an_offer_turned_away_keeps_the_calls_line() {
        let mut log = CallLog::default();
        log.on_phase(&aci("ada"), 9, &CallPhase::Incoming { video: false }, 100);
        assert_eq!(log.on_phase(&aci("ada"), 9, &CallPhase::Rejected("ReceivedOfferExpired".into()), 150), None);
        assert_eq!(log.on_phase(&aci("ada"), 8, &CallPhase::Rejected("ReceivedOfferExpired".into()), 160), None);
        let line = log.on_phase(&aci("ada"), 9, &CallPhase::Ended("RemoteHangup".into()), 200).unwrap();
        assert_eq!((line.call.call, line.call.at), (9, 100));
    }

    #[test]
    fn an_end_without_an_id_is_the_peers() {
        let mut log = CallLog::default();
        log.on_phase(&aci("ada"), 9, &CallPhase::Incoming { video: false }, 100);
        assert!(log.on_phase(&aci("bo"), 0, &CallPhase::Ended("Timeout".into()), 200).is_none());
        assert_eq!(log.on_phase(&aci("ada"), 0, &CallPhase::Ended("Timeout".into()), 200).map(|l| l.call.call), Some(9));
    }
}
