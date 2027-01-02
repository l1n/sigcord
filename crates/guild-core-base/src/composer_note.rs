//! What the composer's place says while something holds our messages back:
//! a timeout's gate, in place of the box, and slowmode's note beside it
//! (see DESIGN.md, Shared logic). Each app wrote its own: only the
//! computer's gate named the server, only the computer said slowmode
//! didn't hold someone who manages channels, and the phone's box said
//! "Slowmode: wait 9s", which wrapped onto two lines on a phone.

use crate::fmt::{long_duration, short_duration};
use crate::when::{self, Local};
use crate::tr;
use serde::{Deserialize, Serialize};

/// In place of the composer: a line in bold and one under it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gate {
    pub title: String,
    pub body: String,
}

/// We're timed out in `server` until `until`: what shows instead of the
/// box. Its end as Discord says it ("until 3:45 PM" today, "until
/// Tomorrow at 1:00 AM"), and who did it, naming the server, so it's
/// clear which server's timeout this is.
pub fn timeout_gate(until: Local, now: Local, clock24: bool, server: &str) -> Gate {
    Gate {
        title: tr!("You're timed out until {when}", when = when::when_short(until, now, clock24)),
        body: match server.trim() {
            "" => tr!("A moderator of this server timed you out. You can read, but not send messages or react.").into(),
            server => tr!("A moderator of {server} timed you out. You can read, but not send messages or react."),
        },
    }
}

/// Slowmode's note beside the composer, as Discord draws it under the box.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlowmodeNote {
    /// Beside the timer: how long until we may send ("9s"), else that
    /// it's on, and whether it holds us.
    pub text: String,
    /// What slowmode is here: on hover, or a long press on the phone.
    pub tip: String,
    /// The wait is on: drawn brighter, and the box can't send.
    pub waiting: bool,
    /// The box's hint while we wait ("Wait 9s"): short, so it stays on
    /// one line beside a phone's buttons. None when we may send.
    pub hint: Option<String>,
}

/// The note for a channel with `slowmode` seconds between messages, when
/// we may send again in `left` seconds (0: now), and `exempt` when it
/// doesn't hold us (we manage channels: `ChannelView::slowmode_exempt`).
/// None when slowmode is off.
pub fn slowmode_note(slowmode: u32, left: u32, exempt: bool) -> Option<SlowmodeNote> {
    if slowmode == 0 {
        return None;
    }
    let every = long_duration(u64::from(slowmode));
    let tip = if exempt {
        tr!("Members can send one message every {every}. You manage channels, so it doesn't hold you.", in "slowmode: every 30 seconds")
    } else {
        tr!("Members can send one message every {every}.", in "slowmode: every 30 seconds")
    };
    // An exempt member never waits, whatever an old count says.
    let left = if exempt { 0 } else { left };
    let wait = short_duration(u64::from(left));
    Some(SlowmodeNote {
        text: if left > 0 {
            wait.clone()
        } else if exempt {
            tr!("Slowmode is enabled, but you're exempt").into()
        } else {
            tr!("Slowmode is enabled").into()
        },
        tip,
        waiting: left > 0,
        hint: (left > 0).then(|| tr!("Wait {time}", in "in the box to write in, while slowmode holds you: Wait 9s", time = wait)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: u64 = 3_600_000;

    #[test]
    fn the_gate_names_the_server_and_the_end() {
        // 15:00 UTC, read in UTC.
        let now = Local::new(1_765_810_800_000, 0);
        let g = timeout_gate(Local::new(1_765_810_800_000 + HOUR, 0), now, false, "Night Owls");
        assert_eq!(g.title, "You're timed out until 4:00 PM");
        assert_eq!(g.body, "A moderator of Night Owls timed you out. You can read, but not send messages or react.");
        let g = timeout_gate(Local::new(1_765_810_800_000 + 12 * HOUR, 0), now, true, " ");
        assert_eq!(g.title, "You're timed out until Tomorrow at 03:00");
        assert!(g.body.starts_with("A moderator of this server "), "{}", g.body);
    }

    #[test]
    fn slowmode_counts_down_unless_exempt() {
        assert_eq!(slowmode_note(0, 5, false), None, "off");
        let n = slowmode_note(30, 9, false).unwrap();
        assert_eq!((n.text.as_str(), n.waiting, n.hint.as_deref()), ("9s", true, Some("Wait 9s")));
        assert_eq!(n.tip, "Members can send one message every 30 seconds.");
        let n = slowmode_note(120, 0, false).unwrap();
        assert_eq!((n.text.as_str(), n.waiting, n.hint), ("Slowmode is enabled", false, None));
        let n = slowmode_note(120, 90, true).unwrap();
        assert_eq!((n.text.as_str(), n.waiting, n.hint), ("Slowmode is enabled, but you're exempt", false, None));
        assert_eq!(n.tip, "Members can send one message every 2 minutes. You manage channels, so it doesn't hold you.");
        assert_eq!(slowmode_note(600, 90, false).unwrap().hint.as_deref(), Some("Wait 1m 30s"));
    }
}
