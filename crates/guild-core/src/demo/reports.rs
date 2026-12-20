//! Reporting in the demo (see DESIGN.md, Reporting): two reports from Grace
//! waiting for Night Owls' moderators (You and Ada). Linus's message
//! request is the one to try Report Spam on. Nothing new is posted, so
//! the channels read as before.

use super::*;

pub async fn populate(you: &Client, grace: &Client, linus: &MockBackend, general: &GroupId, sid: &ServerId) {
    let theirs = grace.messages(general, 50, None).into_iter().rev().find(|m| m.author == linus.me().0);
    if let Some(m) = theirs {
        let target = MessageRef { group: *general, author: linus.me(), sent_at: m.sent_at };
        if let Err(e) = grace.report_message(&target, crate::report::Reason::Spam, "Every night, and never helps with the build 🙄").await {
            tracing::warn!("demo report: {e}");
        }
    }
    if let Err(e) = grace.report_member(sid, &linus.me(), crate::report::Reason::Harassment, "Keeps sending me memes at 3am after I asked him to stop.").await {
        tracing::warn!("demo report: {e}");
    }
    let _ = wait_until(|| you.open_reports(sid) == 2, Duration::from_secs(2)).await;
}
