//! A member's app on the far side of signal-cli: what the bridge has the
//! fake send reaches it, and what it sends reaches the bridge in envelopes, as
//! signal-cli receives them.

use super::support::WAIT;
use super::*;
use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use guild_core::backend::*;
use guild_signalcli::SignalCliBackend;

pub(super) struct Member {
    me: Aci,
    cli: Arc<SignalCliBackend>,
    events: tokio::sync::Mutex<mpsc::UnboundedReceiver<BackendEvent>>,
}

impl Member {
    pub async fn start(cli: Arc<SignalCliBackend>, me: Aci) -> Arc<Member> {
        let (tx, rx) = mpsc::unbounded_channel();
        let m = Arc::new(Member { me, cli, events: tokio::sync::Mutex::new(rx) });
        let (who, mut seen) = (Arc::downgrade(&m), m.sent().await.len());
        tokio::spawn(async move {
            let mut known: Vec<GroupInfo> = vec![];
            while let Some(m) = who.upgrade() {
                // Messages first: its groups are as of then at the earliest.
                let sent = m.sent().await;
                let groups = m.groups().await.unwrap();
                for info in groups.iter().filter(|g| !known.contains(g)) {
                    let _ = tx.send(BackendEvent::GroupUpdated { info: info.clone() });
                }
                for (i, s) in sent.iter().enumerate().skip(seen) {
                    let Some(group) = GroupId::from_base64(s["to"].as_str().unwrap()).ok().filter(|g| groups.iter().any(|i| i.group.id == *g)) else { continue };
                    let files = s["files"].as_array().map_or(0, Vec::len);
                    let _ = tx.send(BackendEvent::Message {
                        group,
                        author: m.cli.me(),
                        sent_at: s["at"].as_u64().unwrap(),
                        body: s["message"].as_str().unwrap().into(),
                        quote: None,
                        sticker: None,
                        attachments: (0..files).map(|f| Attachment { id: format!("sent-{i}-{f}"), ..Default::default() }).collect(),
                        edit_of: None,
                        meta: Default::default(),
                    });
                }
                (known, seen) = (groups, sent.len());
                drop(m);
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        });
        m
    }

    async fn sent(&self) -> Vec<Value> {
        self.cli.call("fakeSent", Value::Null, WAIT).await.unwrap().as_array().unwrap().clone()
    }
}

const NO: BackendError = BackendError::Unsupported("not in this test");

#[async_trait]
impl Backend for Member {
    fn me(&self) -> Aci {
        self.me.clone()
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }
    async fn next_event(&self) -> Option<BackendEvent> {
        self.events.lock().await.recv().await
    }
    async fn groups(&self) -> BResult<Vec<GroupInfo>> {
        let mut all = self.cli.groups().await?;
        all.retain(|g| g.members.contains(&self.me));
        Ok(all)
    }
    async fn contacts(&self) -> BResult<Vec<Contact>> {
        Ok(vec![])
    }
    async fn send(&self, group: &GroupId, msg: OutgoingMessage) -> BResult<u64> {
        let at = now_ms();
        let env = json!({"sourceUuid": self.me.0, "sourceDevice": 1, "timestamp": at, "dataMessage": {
            "timestamp": at, "message": msg.body, "expiresInSeconds": 0, "viewOnce": false,
            "groupInfo": {"groupId": group.to_base64(), "groupName": "", "revision": 2, "type": "DELIVER"}}});
        self.cli.call("fakeReceive", json!({"envelopes": [env]}), WAIT).await?;
        Ok(at)
    }
    async fn attachment(&self, id: &str) -> BResult<Vec<u8>> {
        let at: Vec<usize> = id.strip_prefix("sent-").ok_or(NO)?.split('-').filter_map(|n| n.parse().ok()).collect();
        Ok(STANDARD.decode(self.sent().await[at[0]]["files"][at[1]].as_str().unwrap()).unwrap())
    }
    async fn react(&self, _: &GroupId, _: &MessageRef, _: &str, _: bool) -> BResult<u64> {
        Err(NO)
    }
    async fn delete(&self, _: &GroupId, _: u64) -> BResult<()> {
        Err(NO)
    }
    async fn create_group(&self, _: &str, _: &str, _: &[Aci]) -> BResult<GroupRef> {
        Err(NO)
    }
    async fn update_group(&self, _: &GroupId, _: GroupChange) -> BResult<()> {
        Err(NO)
    }
    async fn leave_group(&self, _: &GroupId) -> BResult<()> {
        Err(NO)
    }
    async fn upload_sticker_pack(&self, _: StickerUpload) -> BResult<PackRef> {
        Err(NO)
    }
    async fn sticker_image(&self, _: &PackRef, _: u32) -> BResult<Vec<u8>> {
        Err(NO)
    }
}
