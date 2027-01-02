//! A channel's past from Discord, copied under what has been said since: for
//! tests and pictures of reading up into it
//! (docs/design/history-for-new-members.md, What's above).

use crate::client::{CResult, Client, ClientError};
use crate::history::HistoryItem;
use crate::ids::{now_ms, GroupId, ServerId};

/// `bridge` carries `group`, where `since` posts have gone to everyone. Now
/// it has copied `old` of a year ago, and says so to the server.
pub async fn copied(bridge: &Client, server: &ServerId, group: &GroupId, old: usize, since: usize) -> CResult<()> {
    for i in 1..=since {
        bridge.bridge_post(group, super::DEMO_BRIDGED, &format!("since {i}"), vec![], None).await?;
    }
    let from = now_ms() - 365 * 86_400_000;
    let item = |i: usize| HistoryItem {
        author: bridge.me(),
        sent_at: from + i as u64 * 60_000,
        body: crate::bridge::body(super::DEMO_BRIDGED, &format!("old {i}")),
        ..Default::default()
    };
    if bridge.bridge_import(group, (1..=old).map(item).collect())? != old {
        return Err(ClientError::Invalid("they're there already".into()));
    }
    bridge.announce_history(server, vec![*group]).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::above::Above;
    use std::time::Duration;

    async fn until(what: &str, mut f: impl FnMut() -> bool) {
        for _ in 0..1000 {
            if f() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("never: {what}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn reading_up_in_the_demo_brings_it() {
        let d = crate::demo::start(None, false).await.unwrap();
        let general = d.you.manifest(&d.server).unwrap().channels.iter().find(|c| c.name == "general").unwrap().group.id;
        let has = |body: &str| d.you.messages(&general, 5000, None).iter().any(|m| m.body == body);
        copied(&d.bots[0], &d.server, &general, 150, 210).await.unwrap();
        until("the posts since", || has("since 210")).await;
        assert!(!has("old 150"), "a page of the latest has none of it");
        assert_eq!(d.you.above(&general), Above::More);
        d.you.open_chat(&general);
        until("the page before", || d.you.reached_top(&general) == Above::Start).await;
        assert!(has("old 1") && has("old 150"));
    }
}
