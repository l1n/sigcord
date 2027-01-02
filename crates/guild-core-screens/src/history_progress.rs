//! How bringing older messages in is going: one state, its percentages and
//! its words, for every app to draw as a card that stays until it's over
//! (docs/design/scale-and-storage.md, History transfer when linking).
//!
//! The stages fit any source; what's particular to one (that we wait for a
//! phone, and what to do if it fails) comes with [`Stage::Waiting`] and
//! [`Stage::Failed`] as text, which only `TransferStatus` writes.

use crate::backend::TransferStatus;
use crate::backup_import::Refusal;
use crate::fmt::size_text;
use crate::lang::{self, Grouped, Word};
use crate::{tr, tr_n, word};
use serde::{Deserialize, Serialize};

/// Redrawn at most this often (ms), but for a new stage.
const EVERY: u64 = 250;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "stage")]
pub enum Stage {
    /// Nothing to measure yet, only something to wait for, since `since`
    /// (ms): no made-up percentage.
    Waiting { title: String, detail: String, since: u64 },
    /// Bytes had, of how many (`None`: whoever sends it didn't say).
    Downloading { done: u64, total: Option<u64> },
    /// Bytes read of the file.
    Adding { done: u64, total: u64 },
    Done { messages: u64 },
    /// Over, without the messages: why, and what to do.
    Failed { title: String, detail: String },
    /// Signal's own backup (backup_import.rs): bytes read of its messages.
    Importing { done: u64, total: u64 },
    /// Its messages are in; bytes of their files.
    CopyingFiles { done: u64, total: u64 },
    /// `missing`: files it should have had.
    Imported { messages: u64, files: u64, missing: u64 },
    /// It stopped before the end, perhaps because it was asked to.
    ImportStopped(Why),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Why {
    pub title: String,
    pub detail: String,
}

impl From<Refusal> for Why {
    fn from(r: Refusal) -> Why {
        Why { title: r.title().into(), detail: r.detail() }
    }
}

impl Stage {
    pub fn ended(&self) -> bool {
        matches!(self, Stage::Done { .. } | Stage::Failed { .. } | Stage::Imported { .. } | Stage::ImportStopped(_))
    }
}

impl From<&TransferStatus> for Stage {
    fn from(s: &TransferStatus) -> Stage {
        let again = |first: String| lang::sentences([first, tr!("New messages still arrive here.").into(), tr!("To try again, link again and choose Transfer when your phone asks.").into()]);
        let failed = |title: &str, detail: String| Stage::Failed { title: title.into(), detail };
        match s {
            TransferStatus::Waiting { since } => Stage::Waiting {
                title: tr!("Waiting for your phone").into(),
                detail: tr!("It’s packing up your older messages. Keep Signal open on it; this can take a few minutes.", in "your phone, which sends this device your older messages").into(),
                since: *since,
            },
            TransferStatus::Downloading { done, total } => Stage::Downloading { done: *done, total: *total },
            TransferStatus::Adding { done, total } => Stage::Adding { done: *done, total: *total },
            TransferStatus::Done { messages } => Stage::Done { messages: *messages },
            TransferStatus::Declined => failed(tr!("Your phone didn’t send your older messages"), again(String::new())),
            TransferStatus::Relink => failed(tr!("Your phone couldn’t send your older messages"), again(String::new())),
            TransferStatus::Failed { reason } => failed(tr!("Couldn’t get your older messages"), again(tr!("What went wrong: {reason}."))),
        }
    }
}

/// What the card's buttons do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Do {
    Dismiss,
    /// Unlink, and show a code to link with; asked about first
    /// (`asks::link_again_confirm`).
    LinkAgain,
    /// Open the import screen (`backup_import::WORDS`).
    ImportBackup,
    /// Stop the import under way.
    StopImport,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Button {
    #[serde(rename = "do")]
    pub what: Do,
    pub label: Word,
}

/// The card.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Card {
    pub title: String,
    pub detail: String,
    /// How full the bar is (0 to 1); `None` with `busy`: moving, with no
    /// amount to show.
    pub fraction: Option<f32>,
    pub busy: bool,
    /// Beside the bar ("42%").
    pub percent: Option<String>,
    /// For a screen reader, read out when it changes: seldom.
    pub spoken: String,
    /// It went wrong.
    pub failed: bool,
    pub buttons: Vec<Button>,
}

const DISMISS: Button = Button { what: Do::Dismiss, label: word!("Dismiss", in "a button: takes a notice away") };
const RELINK: Button = Button { what: Do::LinkAgain, label: word!("Link Again", in "a button: links sigcord to Signal anew") };
const IMPORT: Button = Button { what: Do::ImportBackup, label: word!("Import Backup", in "a button: to bring in a backup that Signal made") };
const IMPORT_AGAIN: Button = Button { what: Do::ImportBackup, label: word!("Import Again", in "a button: to bring in a backup that Signal made") };
const STOP: Button = Button { what: Do::StopImport, label: word!("Stop", in "a button: stops bringing in a backup") };

/// Kept by the engine.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Progress {
    /// Saved once it has ended, until it's dismissed; one under way is told
    /// again by whoever carries on with it.
    #[serde(default)]
    pub stage: Option<Stage>,
    /// Just linked: contacts and groups are still coming.
    #[serde(skip)]
    pub setting_up: bool,
    /// Signal no longer has this device linked.
    #[serde(skip)]
    pub unlinked: bool,
    /// What the apps were last told, and when.
    #[serde(skip)]
    told: Option<(Option<Card>, u64)>,
}

impl Progress {
    /// One made up, for the demos and pictures of it.
    #[doc(hidden)]
    pub fn made_up(stage: Option<Stage>, setting_up: bool, unlinked: bool) -> Progress {
        Progress { stage, setting_up, unlinked, told: None }
    }

    /// What to save of it.
    pub fn saved(&self) -> Progress {
        Progress { stage: self.stage.clone().filter(Stage::ended), ..Default::default() }
    }

    pub fn is_empty(&self) -> bool {
        self.stage.is_none()
    }

    /// Whether the apps should draw it again now (ms): on a new stage at
    /// once, else a few times a second at most. What's held back is told
    /// by the next call, so call it now and then.
    pub fn news(&mut self, now: u64) -> bool {
        let card = self.card(now);
        if let Some((last, at)) = &self.told {
            let same_stage = last.as_ref().map(|c| (&c.title, c.failed)) == card.as_ref().map(|c| (&c.title, c.failed));
            if *last == card || (same_stage && now.saturating_sub(*at) < EVERY) {
                return false;
            }
        } else if card.is_none() {
            return false;
        }
        self.told = Some((card, now));
        true
    }

    pub fn dismiss(&mut self) {
        if self.unlinked {
            self.unlinked = false;
        } else if self.stage.as_ref().is_some_and(Stage::ended) {
            self.stage = None;
        }
    }

    pub fn card(&self, now: u64) -> Option<Card> {
        if self.unlinked {
            return Some(over(
                tr!("sigcord isn’t linked to Signal any more"),
                tr!("It was unlinked, on your phone or by Signal, so no messages come or go. Everything here stays. Link again to carry on."),
                true,
            ));
        }
        let busy = |title: &str, detail: String| Card { title: title.into(), detail, fraction: None, busy: true, percent: None, spoken: title.into(), failed: false, buttons: vec![] };
        Some(match self.stage.as_ref() {
            None | Some(Stage::Waiting { .. }) if self.setting_up => {
                busy(tr!("Setting up sigcord"), tr!("Getting your contacts and groups from Signal. You can use sigcord meanwhile.").into())
            }
            None => return None,
            Some(Stage::Waiting { title, detail, since }) => {
                let waited = match now.saturating_sub(*since) / 60_000 {
                    0 => String::new(),
                    n => tr_n!(n, "Waiting for 1 minute so far.", "Waiting for {n} minutes so far."),
                };
                busy(title, lang::sentences([detail.clone(), waited]))
            }
            Some(Stage::Downloading { done, total: None }) => busy(tr!("Downloading your older messages"), tr!("{size} so far.", in "how much of your older messages came down", size = size_text(*done))),
            Some(Stage::Downloading { done, total: Some(total) }) => {
                part(tr!("Downloading your older messages"), tr!("{done} of {all}.", in "how much of your older messages came down: 3 MB of 12 MB.", done = size_text(*done.min(total)), all = size_text(*total)), *done, *total)
            }
            Some(Stage::Adding { done, total }) => part(tr!("Adding your older messages"), tr!("They appear in your chats as they come. You can use sigcord meanwhile.").into(), *done, *total),
            Some(Stage::Done { messages }) => over(
                tr!("Your older messages are here"),
                &added(*messages),
                false,
            ),
            // A backup is the other way to them.
            Some(Stage::Failed { title, detail }) => Card { buttons: vec![RELINK, IMPORT, DISMISS], ..over(title, detail, true) },
            Some(Stage::Importing { done, total }) => {
                Card { buttons: vec![STOP], ..part(tr!("Adding your older messages"), tr!("From your Signal backup. They appear in your chats as they come, and you can use sigcord meanwhile.").into(), *done, *total) }
            }
            Some(Stage::CopyingFiles { done, total }) => Card {
                buttons: vec![STOP],
                ..part(tr!("Copying photos and files"), tr!("Your older messages are here. {done} of {all} copied from your Signal backup.", in "how much of the photos and files: 3 MB of 12 MB", done = size_text(*done.min(total)), all = size_text(*total)), *done, *total)
            },
            Some(Stage::Imported { messages, files, missing }) => {
                let came = match (*messages, *files) {
                    (0, 0) => tr!("Everything in the backup was here already.").into(),
                    (m, 0) => added(m),
                    (0, f) => tr_n!(n = Grouped(f), "1 photo or file was added.", "{n} photos and files were added."),
                    (m, f) => tr!(
                        "{messages} and {files} were added.",
                        in "from a backup: 12 messages and 1 photo or file were added.",
                        messages = tr_n!(n = Grouped(m), "1 message", "{n} messages"),
                        files = tr_n!(n = Grouped(f), "1 photo or file", "{n} photos and files")
                    ),
                };
                let lost = match *missing {
                    0 => String::new(),
                    n => tr_n!(n = Grouped(n), "1 file wasn’t in the backup folder, or couldn’t be read.", "{n} files weren’t in the backup folder, or couldn’t be read."),
                };
                over(tr!("Your Signal backup is imported"), &lang::sentences([came, lost]), false)
            }
            Some(Stage::ImportStopped(w)) => Card { buttons: vec![IMPORT_AGAIN, DISMISS], ..over(&w.title, &w.detail, true) },
        })
    }
}

fn added(messages: u64) -> String {
    tr_n!(n = Grouped(messages), "1 message was added.", "{n} messages were added.")
}

fn over(title: &str, detail: &str, failed: bool) -> Card {
    Card {
        title: title.into(),
        detail: detail.into(),
        fraction: None,
        busy: false,
        percent: None,
        spoken: lang::sentences([lang::ended(title), detail.into()]),
        failed,
        buttons: if failed { vec![RELINK, DISMISS] } else { vec![DISMISS] },
    }
}

fn part(title: &str, detail: String, done: u64, total: u64) -> Card {
    // Whole percents, rounded down: 100% only when it's all there.
    let pct = (u128::from(done.min(total)) * 100 / u128::from(total.max(1))) as u32;
    Card {
        title: title.into(),
        detail,
        fraction: Some(pct as f32 / 100.0),
        busy: false,
        percent: Some(format!("{pct}%")),
        // Each quarter, not each percent.
        spoken: if pct < 25 { title.into() } else { lang::said([title.into(), format!("{}%", pct / 25 * 25)]) },
        failed: false,
        buttons: vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: TransferStatus) -> Progress {
        Progress { stage: Some((&s).into()), ..Default::default() }
    }

    fn card(p: &Progress) -> Card {
        p.card(1_000_000).expect("a card")
    }

    #[test]
    fn setting_up_then_waiting_with_no_percentage() {
        let mut p = Progress::default();
        assert!(p.card(0).is_none() && !p.news(0));
        p.setting_up = true;
        let c = card(&p);
        assert_eq!((c.title.as_str(), c.fraction, c.busy, &c.percent), ("Setting up sigcord", None, true, &None));
        assert!(c.buttons.is_empty(), "nothing to press while it runs");
        // The phone may be asked meanwhile; one thing at a time.
        p.stage = Some((&TransferStatus::Waiting { since: 940_000 - 60_000 }).into());
        assert_eq!(card(&p).title, "Setting up sigcord");
        p.setting_up = false;
        let c = card(&p);
        assert_eq!((c.title.as_str(), c.fraction, c.busy), ("Waiting for your phone", None, true));
        assert!(c.detail.ends_with("Waiting for 2 minutes so far."), "{}", c.detail);
        // Setting up with nothing on its way ends with nothing to say.
        p.stage = None;
        assert!(p.card(0).is_none());
    }

    #[test]
    fn downloading_says_how_much_of_what() {
        let c = card(&at(TransferStatus::Downloading { done: 41_900_000, total: Some(100_000_000) }));
        assert_eq!((c.percent.as_deref(), c.fraction, c.busy), (Some("41%"), Some(0.41), false));
        assert!(c.detail.contains(" of "), "{}", c.detail);
        assert_eq!(c.spoken, "Downloading your older messages, 25%");
        // No Content-Length: what there is, and no percentage.
        let c = card(&at(TransferStatus::Downloading { done: 5_000_000, total: None }));
        assert_eq!((&c.percent, c.fraction, c.busy), (&None, None, true));
        assert!(c.detail.ends_with(" so far."), "{}", c.detail);
        // More than was said, or nothing at all.
        for (done, total, want) in [(12, 10, "100%"), (0, 0, "0%"), (999, 1000, "99%")] {
            assert_eq!(card(&at(TransferStatus::Downloading { done, total: Some(total) })).percent.as_deref(), Some(want));
        }
    }

    #[test]
    fn it_ends_done_or_failed_and_stays_until_dismissed() {
        let mut p = at(TransferStatus::Done { messages: 12_345 });
        assert_eq!(card(&p).detail, "12,345 messages were added.");
        assert_eq!(card(&p).buttons.iter().map(|b| b.what).collect::<Vec<_>>(), [Do::Dismiss]);
        p.dismiss();
        assert!(p.card(0).is_none());
        for s in [TransferStatus::Declined, TransferStatus::Relink, TransferStatus::Failed { reason: "why".into() }] {
            let mut p = at(s);
            let c = card(&p);
            assert!(c.failed && c.detail.contains("link again"), "{c:?}");
            assert_eq!(c.buttons.iter().map(|b| b.label.text()).collect::<Vec<_>>(), ["Link Again", "Import Backup", "Dismiss"]);
            // Still there when opened again.
            p = serde_json::from_str(&serde_json::to_string(&p.saved()).unwrap()).unwrap();
            assert_eq!(card(&p), c);
            p.dismiss();
            assert!(p.card(0).is_none());
        }
        // One under way isn't saved, nor dismissed.
        let mut p = at(TransferStatus::Adding { done: 1, total: 2 });
        assert!(p.saved().is_empty());
        p.dismiss();
        assert_eq!(card(&p).percent.as_deref(), Some("50%"));
    }

    #[test]
    fn a_few_updates_a_second_and_a_new_stage_at_once() {
        let mut p = Progress::default();
        let mut told = 0;
        for ms in 0..1000u64 {
            p.stage = Some(Stage::Downloading { done: ms, total: Some(1000) });
            told += u32::from(p.news(ms));
        }
        assert!((3..=5).contains(&told), "{told}");
        p.stage = Some(Stage::Adding { done: 0, total: 5 });
        assert!(p.news(1000), "a new stage");
        p.stage = Some(Stage::Adding { done: 5, total: 5 });
        assert!(!p.news(1001));
        assert!(p.news(1300), "what was held back comes with the next look");
        assert!(!p.news(9000), "nothing new");
    }

    #[test]
    fn an_import_can_be_stopped_and_done_again() {
        let at = |s: Stage| card(&Progress { stage: Some(s), ..Default::default() });
        let labels = |c: &Card| c.buttons.iter().map(|b| b.label.text()).collect::<Vec<_>>();
        for s in [Stage::Importing { done: 1, total: 2 }, Stage::CopyingFiles { done: 1, total: 2 }] {
            let c = at(s);
            assert_eq!((c.percent.as_deref(), labels(&c)), (Some("50%"), vec!["Stop"]));
        }
        let c = at(Stage::ImportStopped(Refusal::Interrupted.into()));
        assert_eq!((c.failed, labels(&c)), (true, vec!["Import Again", "Dismiss"]));
        for (messages, files, missing, want) in [
            (0, 0, 0, "Everything in the backup was here already."),
            (1, 0, 0, "1 message was added."),
            (1234, 1, 0, "1,234 messages and 1 photo or file were added."),
            (0, 3, 1, "3 photos and files were added. 1 file wasn’t in the backup folder, or couldn’t be read."),
        ] {
            assert_eq!(at(Stage::Imported { messages, files, missing }).detail, want);
        }
    }

    #[test]
    fn unlinked_comes_first() {
        let mut p = at(TransferStatus::Waiting { since: 0 });
        p.unlinked = true;
        assert!(card(&p).failed && card(&p).buttons[0].what == Do::LinkAgain);
        p.dismiss();
        assert_eq!(card(&p).title, "Waiting for your phone");
    }
}
