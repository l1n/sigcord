//! What a Signal backup holds in the demo (mock/backup.rs): an older chat
//! with Grace. The folder must look like one, with anything in its files.

use crate::backend::{Attachment, BackendEvent};
use crate::backup_import::BackupFile;
use crate::history::HistoryItem;
use crate::ids::*;
use crate::mock::{MadeUpBackup, MockBackend, MockNetwork};
use std::time::Duration;

/// Its recovery key: "demo", sixteen times.
pub fn key() -> String {
    "demo".repeat(16)
}

const DAY: u64 = 86_400_000;
const SAID: [&str; 6] = [
    "Are you still up?",
    "Always. What is it?",
    "The owls are back on the roof.",
    "How many this time?",
    "Four. One is asleep, I think.",
    "Leave the window open, I want to hear them.",
];

pub(super) fn put(net: &MockNetwork, you: &MockBackend, me: &Aci, grace: &Aci, picture: Vec<u8>) {
    let Some(group) = dm_group(grace) else { return };
    let start = now_ms() - 90 * DAY;
    let mut events = vec![];
    for day in 0..60u64 {
        let items = SAID.iter().enumerate().map(|(n, body)| HistoryItem {
            author: if n % 2 == 0 { grace } else { me }.clone(),
            sent_at: start + day * DAY + n as u64 * 60_000,
            body: (*body).into(),
            ..Default::default()
        });
        events.push(BackendEvent::History { group, items: items.collect() });
    }
    let target = MessageRef { group, author: grace.clone(), sent_at: start + 60 * DAY };
    let (id, size) = ("backup-file:demo".to_string(), picture.len() as u64);
    let photo = Attachment { id: id.clone(), content_type: "image/png".into(), size, width: 256, height: 256, ..Default::default() };
    events.push(BackendEvent::History {
        group,
        items: vec![HistoryItem { author: grace.clone(), sent_at: target.sent_at, body: "Look who came in.".into(), attachments: vec![photo], ..Default::default() }],
    });
    net.set_signal_backup(you, MadeUpBackup { key: key(), key_known: false, events, files: vec![(BackupFile { n: 0, target, place: 0, id, size }, Some(picture))], pace: Duration::from_millis(60) });
}
