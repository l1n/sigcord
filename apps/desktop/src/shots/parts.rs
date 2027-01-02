//! The main flow in parts, so one picture doesn't wait for the three
//! hundred before it (docs/design/edit-loop.md, One desktop picture).
//!
//! `shots.rs` plays top to bottom, each part where the last left off:
//! `if at("polls", "memes", …).await { … }`. A full run plays them all. A
//! run of a few states plays only the parts those are in and the parts
//! they can't do without (`NEEDS`), on a demo that just opened, and each
//! starts in the channel it names with nothing over it.
//!
//! So a state drawn alone shows what a full run's does, on a demo with less
//! in it: fewer messages above, channels that were never made.
//! `SIGNAL_GUILDS_SHOTS_WALK=1` (`./dev shots --walk`) plays everything
//! before it too.

use super::{all_names, apart, clock, frames, only, settle};
use crate::app::GuildApp;
use gpui_kit::*;
use guild_core::HOME;
use std::sync::OnceLock;

/// What each part can't do without: the parts that make the messages,
/// channels or settings its own states show. One that isn't here starts
/// from the demo as it opens.
const NEEDS: &[(&str, &[&str])] = &[
    ("pins", &["formatting"]),
    ("admin-delete", &["formatting"]),
    ("requests", &["dms"]),
    ("media-settings", &["media"]),
    ("following", &["joining"]),
    ("bots", &["slash"]),
    ("discovery", &["invites", "slash", "following"]),
    ("discovery-settings", &["invites"]),
    ("audit", &["server-settings", "timeout"]),
    ("transfer", &["after-edits"]),
    ("plain-member", &["slowmode", "automod", "transfer"]),
    ("leaving", &["transfer"]),
    ("from-template", &["template"]),
    ("avatar-viewer", &["requests"]),
    ("older-history", &["joining"]),
    ("group-call", &["ringing"]),
    ("one-to-one-calls", &["dms"]),
];

/// The parts in the order they play, with the states in each: read from
/// the source, as `all_names` reads the states.
fn parts() -> Vec<(&'static str, Vec<&'static str>)> {
    const SRC: &str = include_str!("../shots.rs");
    // In two, or this line would be the first part.
    const MARK: &str = concat!("if ", "at(\"");
    let flow = &SRC[..SRC.find("async fn run_apart").unwrap_or(SRC.len())];
    let starts: Vec<usize> = flow.match_indices(MARK).map(|(i, _)| i + MARK.len()).collect();
    let (names, ends) = (all_names(), starts.iter().skip(1).copied().chain([flow.len()]));
    starts
        .iter()
        .zip(ends)
        .map(|(&i, end)| {
            let body = &flow[i..end];
            let part = &body[..body.find('"').unwrap_or(0)];
            (part, names.iter().copied().filter(|n| !apart(n) && body.contains(&format!("\"{n}\""))).collect())
        })
        .collect()
}

/// The parts that draw these states, and every part those need.
fn playing(states: &[&str]) -> Vec<&'static str> {
    let all = parts();
    let mut play: Vec<&'static str> = all.iter().filter(|(_, s)| s.iter().any(|n| states.contains(n))).map(|(p, _)| *p).collect();
    let mut i = 0;
    while let Some(&p) = play.get(i) {
        for &need in NEEDS.iter().filter(|(n, _)| *n == p).flat_map(|(_, needs)| needs.iter()) {
            if !play.contains(&need) {
                play.push(need);
            }
        }
        i += 1;
    }
    all.iter().map(|(p, _)| *p).filter(|p| play.contains(p)).collect()
}

/// Whether this run plays `part`. If it skips others, the part starts in
/// `channel` ("" for Home), read before, with nothing open over it: what
/// the part before it leaves in a full run.
pub(super) async fn at(part: &'static str, channel: &'static str, handle: AnyWindowHandle, app: &Entity<GuildApp>, cx: &mut AsyncApp) -> bool {
    static PLAY: OnceLock<Option<Vec<&'static str>>> = OnceLock::new();
    static SERVER: OnceLock<String> = OnceLock::new();
    let Some(play) = PLAY.get_or_init(|| only().filter(|_| std::env::var_os("SIGNAL_GUILDS_SHOTS_WALK").is_none()).map(|o| playing(&o.hits))) else {
        clock::between_parts();
        return true;
    };
    // The demo opens on its server; later parts leave it for good.
    let open = cx.update_window(handle, |_, _, cx| app.read(cx).server_id()).ok().flatten();
    let server = SERVER.get_or_init(|| open.map_or(HOME.to_string(), |s| s.0));
    if !play.contains(&part) {
        return false;
    }
    tracing::info!("shots part: {part}");
    let _ = cx.update_window(handle, |_, window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.close_all_dialogs(cx);
        app.update(cx, |a, cx| {
            a.debug_close_viewer(cx);
            a.debug_close_search(window, cx);
            a.debug_clear_toasts(cx);
            a.select_server(if channel.is_empty() { HOME.to_string() } else { server.clone() }, cx);
            // Twice, so it opens as a chat read before (no NEW line).
            for ch in [channel, "general", channel].into_iter().filter(|_| !channel.is_empty()) {
                a.debug_select_channel(ch, cx);
            }
        })
    });
    settle(cx, 100).await;
    clock::between_parts();
    frames(handle, cx).await;
    true
}

#[cfg(test)]
mod tests {
    use super::{all_names, apart, parts, playing, NEEDS};

    #[test]
    fn every_state_is_in_one_part() {
        let parts = parts();
        for n in all_names().into_iter().filter(|n| !apart(n)) {
            let of: Vec<_> = parts.iter().filter(|(_, s)| s.contains(&n)).map(|(p, _)| *p).collect();
            assert_eq!(of.len(), 1, "{n} is in {of:?}");
        }
    }

    #[test]
    fn needs_come_before() {
        let order: Vec<_> = parts().into_iter().map(|(p, _)| p).collect();
        let place = |p: &str| order.iter().position(|o| *o == p).unwrap_or_else(|| panic!("no part {p}"));
        for (p, needs) in NEEDS {
            for n in *needs {
                assert!(place(n) < place(p), "{p} needs {n}, which plays after it");
            }
        }
        let mut once = order.clone();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), order.len(), "two parts of one name");
    }

    #[test]
    fn one_state_plays_its_part_and_what_that_needs() {
        assert_eq!(playing(&["29-polls"]), ["polls"]);
        assert_eq!(playing(&["63-follow-button"]), ["joining", "following"]);
        assert_eq!(playing(&["14-settings-overview"]), ["server-settings"], "this 14 isn't the zoom's");
        assert_eq!(playing(&["83-friend-map"]), [""; 0], "a part kept apart plays none of these");
    }
}
