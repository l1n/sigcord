//! Developer Mode and what each menu offers to copy (see
//! `engine/copy_ids.rs` and DESIGN.md, Developer Mode). Read from what
//! the engine holds: no network, and the text only ever goes to the
//! app's own clipboard.

use super::*;
use crate::engine::copy_ids::{CopyItem, CopyTarget};

impl Client {
    /// Settings → Developer Mode: "Copy … ID" in every menu. Off until
    /// turned on, on this device only.
    pub fn developer_mode(&self) -> bool {
        self.inner.engine.lock().unwrap().developer_mode()
    }

    pub fn set_developer_mode(&self, on: bool) {
        self.inner.engine.lock().unwrap().set_developer_mode(on);
    }

    /// What a menu about `t` offers to copy, in order: a message's text,
    /// then (with Developer Mode on) its ids, each with its label. The
    /// apps draw these and nothing else.
    pub fn copy_items(&self, t: &CopyTarget) -> Vec<CopyItem> {
        self.inner.engine.lock().unwrap().copy_items(t)
    }
}

#[cfg(test)]
mod tests {
    use crate::engine::copy_ids::CopyTarget;

    /// The demo's #general: off by default (a message's text only), then
    /// its channel's ids and a message's, and back off.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_demo_with_developer_mode() {
        let demo = crate::demo::start(None, false).await.unwrap();
        let you = &demo.you;
        assert!(!you.developer_mode());
        let tree = you.channels(&demo.server.0);
        let general = tree.categories.iter().flat_map(|c| &c.channels).find(|c| c.name == "general").unwrap().clone();
        let channel = CopyTarget::Channel { group: general.group.clone() };
        assert!(you.copy_items(&channel).is_empty());
        let g = crate::client::group_id(&general.group).unwrap();
        let start = std::time::Instant::now();
        let m = loop {
            if let Some(m) = you.messages(&g, 50, None).into_iter().rev().find(|m| !m.body.is_empty() && m.sticker.is_none() && m.poll.is_none() && !m.view_once) {
                break m;
            }
            assert!(start.elapsed() < std::time::Duration::from_secs(60), "a message with text in #general");
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        };
        let msg = CopyTarget::Message { group: m.group.clone(), author: m.author.clone(), sent_at: m.sent_at };
        let labels = |t: &CopyTarget| you.copy_items(t).into_iter().map(|i| i.label).collect::<Vec<_>>();
        assert_eq!(labels(&msg), ["Copy Text"]);
        assert_eq!(you.copy_items(&msg)[0].text, m.body);

        you.set_developer_mode(true);
        assert!(you.developer_mode());
        let ids = you.copy_items(&channel);
        assert_eq!(ids.iter().map(|i| (i.label.as_str(), i.text.as_str())).collect::<Vec<_>>(), [("Copy Channel ID", general.id.as_str()), ("Copy Signal Group ID", general.group.as_str())]);
        assert!(ids.iter().all(|i| i.id));
        assert_eq!(labels(&msg)[..3], ["Copy Text", "Copy Message Timestamp", "Copy Author ID"]);
        assert_eq!(labels(&CopyTarget::Server { server: demo.server.0.clone() }), ["Copy Server ID", "Copy Control Group ID"]);
        you.set_developer_mode(false);
        assert!(you.copy_items(&channel).is_empty());
    }
}
