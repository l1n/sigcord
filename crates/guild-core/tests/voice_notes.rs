//! Voice messages recorded in the app (see DESIGN.md, Recording voice
//! messages), on the mock network: they go marked as voice, as
//! `voice-message.m4a` in Signal's type, in reply and in threads; once
//! queued the recording is the outbox's (moved into the data folder, gone
//! once sent); refused, it stays the app's to offer again.

use guild_core::client::{Client, ClientOptions};
use guild_core::ids::*;
use guild_core::mock::MockNetwork;
use guild_core::voice_note;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

mod support;
use support::*;

fn opts(dir: Option<&Path>) -> ClientOptions {
    ClientOptions { data_dir: dir.map(Path::to_path_buf), admin_reconcile_delay: Duration::from_millis(50), ..Default::default() }
}

/// A folder of its own, gone after the test.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("sg-voice-notes-{name}-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What the "recordings" hold: nothing here plays them.
const BYTES: &[u8] = b"\0\0\0\x20ftypM4A \0\0\0\0not really audio\0\0\0\x08moov";

/// A "recording" where the app puts one.
fn recording(dir: &Path) -> PathBuf {
    let p = voice_note::new_path(dir, voice_note::FILE_NAME);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, BYTES).unwrap();
    p
}

/// The owner's server with Ada in it, a message in its first channel, and
/// a thread on that message.
struct World {
    owner: Client,
    ada: Client,
    sid: ServerId,
    g: GroupId,
    thread: String,
}

async fn world(owner_dir: &Path) -> World {
    let net = MockNetwork::new();
    let owner = Client::start(Arc::new(net.account("Owner")), opts(Some(owner_dir))).await;
    let ada = Client::start(Arc::new(net.account("Ada")), opts(None)).await;
    let sid = owner.create_server("Night Owls", None).await.unwrap();
    owner.invite(&sid, &ada.me(), true).await.unwrap();
    let g = owner.manifest(&sid).unwrap().channels[0].group.id;
    let root = owner.send_text(&g, "picnic saturday?", None).await.unwrap();
    let thread = owner.create_thread(&MessageRef { group: g, author: owner.me(), sent_at: root }, "Picnic").await.unwrap();
    until("Ada sees the thread", || ada.threads(&g).iter().any(|t| t.id == thread)).await;
    World { owner, ada, sid, g, thread }
}

#[tokio::test]
async fn a_recording_goes_as_the_phones_voice_message_and_is_the_outboxs() {
    let (data, rec) = (Dir::new("data"), Dir::new("rec"));
    let w = world(&data.0).await;
    let (owner, ada, g) = (&w.owner, &w.ada, w.g);
    let file = recording(&rec.0);
    // In reply to Ada (not to the thread's root: that would be in its thread).
    let hers = ada.send_text(&g, "who's bringing the map?", None).await.unwrap();
    until("we have hers", || owner.messages(&g, 50, None).iter().any(|m| m.sent_at == hers)).await;
    let to = MessageRef { group: g, author: ada.me(), sent_at: hers };
    let at = owner.start_recorded_voice(&g, file.to_str().unwrap(), Some(&to)).await.unwrap();

    until("Ada has it, a voice message in reply", || {
        ada.messages(&g, 50, None).iter().any(|m| {
            m.sent_at == at
                && m.quote.as_ref().is_some_and(|q| q.sent_at == hers)
                && m.attachments.len() == 1
                && m.attachments[0].voice
                && m.attachments[0].content_type == voice_note::CONTENT_TYPE
                && m.attachments[0].file_name.as_deref() == Some(voice_note::FILE_NAME)
                && m.body.is_empty()
        })
    })
    .await;
    let theirs = ada.messages(&g, 50, None).into_iter().find(|m| m.sent_at == at).unwrap();
    assert_eq!(ada.attachment(&theirs.attachments[0].id).await.unwrap(), BYTES);
    until("ours is sent", || owner.messages(&g, 50, None).iter().any(|m| m.sent_at == at && m.sending.is_none() && m.attachments[0].voice)).await;
    // The recording moved into the outbox, which let it go once sent; what
    // the app made it is left empty for its sweep.
    until("the outbox let it go", || !file.exists() && std::fs::read_dir(data.0.join("outbox")).map(|d| d.flatten().all(|e| std::fs::read_dir(e.path()).map(|f| f.count() == 0).unwrap_or(true))).unwrap_or(true)).await;
    voice_note::sweep_older(&rec.0, std::time::Duration::ZERO);
    assert_eq!(std::fs::read_dir(&rec.0).unwrap().count(), 0);
}

#[tokio::test]
async fn in_a_thread_it_stays_in_the_thread() {
    let (data, rec) = (Dir::new("data-thread"), Dir::new("rec-thread"));
    let w = world(&data.0).await;
    let (owner, ada, sid, g, id) = (&w.owner, &w.ada, &w.sid, w.g, w.thread.as_str());
    let file = recording(&rec.0);
    let at = owner.start_recorded_voice_in_thread(sid, id, file.to_str().unwrap(), None).await.unwrap();
    let mine = owner.thread_messages(sid, id).into_iter().find(|m| m.sent_at == at).expect("in the thread at once");
    assert!(mine.sending.is_some() && mine.attachments[0].voice);
    until("Ada has it in the thread", || ada.thread_messages(sid, id).iter().any(|m| m.sent_at == at && m.attachments.first().is_some_and(|a| a.voice))).await;
    assert!(ada.messages(&g, 50, None).iter().all(|m| m.sent_at != at), "never in the channel");
}

#[tokio::test]
async fn refused_it_stays_the_apps() {
    let (data, rec) = (Dir::new("data-refused"), Dir::new("rec-refused"));
    let w = world(&data.0).await;
    let (owner, ada, sid, g) = (&w.owner, &w.ada, &w.sid, w.g);
    owner.timeout_with_reason(sid, &ada.me(), Some(now_ms() + 3_600_000), "").await.unwrap();
    until("Ada is timed out", || ada.channels(&sid.0).categories.iter().flat_map(|c| &c.channels).any(|c| c.group == g.to_base64() && !c.can_send)).await;
    let file = recording(&rec.0);
    let e = ada.start_recorded_voice(&g, file.to_str().unwrap(), None).await.unwrap_err();
    assert!(matches!(e, guild_core::client::ClientError::TimedOut { .. }), "{e}");
    assert!(file.exists(), "still the app's, to send once it may");
    assert!(ada.messages(&g, 50, None).iter().all(|m| m.attachments.is_empty()));
}
