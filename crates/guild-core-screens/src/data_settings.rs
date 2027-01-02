//! Settings, Data and storage (docs/design/storage-and-downloads.md): what
//! downloads by itself, how big the photos we send are, and how long
//! messages stay. On this device only, as Signal's are. Both apps draw
//! [`Page`], so its rows and words are the same on each.

use crate::auto_download::{self, Connection, Kind, Rules};
use crate::keep_messages::{self, Keep, Limits, LENGTHS};
use crate::lang::Word;
use crate::photo_quality::{self, Quality};
use crate::{files_again, tr, word};
use serde::{Deserialize, Serialize};

/// What's kept of them, with the state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataSettings {
    #[serde(default)]
    pub auto_download: Rules,
    #[serde(default)]
    pub photos: Quality,
    #[serde(default)]
    pub limits: Limits,
    /// A computer fetches new files as they arrive, looked at or not
    /// (docs/design/files-again.md).
    #[serde(default = "on")]
    pub fetch_new: bool,
    /// Uploads a file that Signal has deleted again when a server's member
    /// asks for it.
    #[serde(default = "on")]
    pub share_files: bool,
}

fn on() -> bool {
    true
}

impl Default for DataSettings {
    fn default() -> Self {
        DataSettings { auto_download: Default::default(), photos: Default::default(), limits: Default::default(), fetch_new: on(), share_files: on() }
    }
}

/// What the page is drawn on: which connections it tells apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Device {
    /// One set of choices, as Signal Desktop has: a computer's connection
    /// is taken for Wi-Fi.
    Computer,
    Android,
    /// Doesn't tell apps when it's roaming.
    Iphone,
}

impl Device {
    pub fn connections(self) -> &'static [Connection] {
        match self {
            Device::Computer => &[Connection::Wifi],
            Device::Android => &[Connection::Mobile, Connection::Wifi, Connection::Roaming],
            Device::Iphone => &[Connection::Mobile, Connection::Wifi],
        }
    }
}

pub const TITLE: Word = word!("Data and storage");

/// One choice of several, or a switch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Choice {
    /// What setting it takes.
    pub id: serde_json::Value,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<&'static str>,
    pub on: bool,
}

/// What downloads by itself on one connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Downloads {
    pub connection: Connection,
    /// "When using Wi-Fi"; the only one's is the section's title alone.
    pub label: &'static str,
    /// "Photos, Audio", or "None".
    pub value: String,
    pub kinds: Vec<Choice>,
}

/// A setting with one choice of several.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Pick {
    pub title: &'static str,
    pub note: &'static str,
    pub value: String,
    pub choices: Vec<Choice>,
}

/// What's turned on and off by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Switch {
    /// [`DataSettings::fetch_new`]: a computer's alone.
    FetchNew,
    /// [`DataSettings::share_files`].
    ShareFiles,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Toggle {
    pub id: Switch,
    pub label: &'static str,
    pub note: String,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Page {
    pub title: &'static str,
    /// Opens the storage page.
    pub storage: &'static str,
    pub downloads_title: &'static str,
    pub downloads: Vec<Downloads>,
    pub downloads_note: String,
    /// Under the downloads, each with its note.
    pub switches: Vec<Toggle>,
    pub photos: Pick,
    pub limits_title: &'static str,
    pub keep: Pick,
    pub length: Pick,
}

pub fn page(s: &DataSettings, device: Device) -> Page {
    let downloads = device
        .connections()
        .iter()
        .map(|c| Downloads {
            connection: *c,
            label: c.label(),
            value: s.auto_download.line(*c),
            kinds: Kind::ALL.into_iter().map(|k| Choice { id: serde_json::json!(k), label: k.label().into(), note: None, on: s.auto_download.on(*c).contains(&k) }).collect(),
        })
        .collect();
    Page {
        title: TITLE.text(),
        storage: crate::storage_use::TITLE.text(),
        downloads_title: auto_download::TITLE.text(),
        downloads,
        downloads_note: auto_download::note(device),
        switches: switches(s, device),
        photos: Pick { title: photo_quality::TITLE.text(), note: photo_quality::NOTE.text(), value: s.photos.name().into(), choices: qualities(s.photos) },
        limits_title: keep_messages::TITLE.text(),
        keep: Pick {
            title: keep_messages::KEEP.text(),
            note: keep_messages::KEEP_NOTE.text(),
            value: s.limits.keep.label().into(),
            choices: Keep::ALL.into_iter().map(|k| Choice { id: serde_json::json!(k), label: k.label().into(), note: None, on: k == s.limits.keep }).collect(),
        },
        length: Pick {
            title: keep_messages::LENGTH.text(),
            note: keep_messages::LENGTH_NOTE.text(),
            value: keep_messages::length_label(s.limits.length),
            choices: LENGTHS.into_iter().map(|n| Choice { id: serde_json::json!(n), label: keep_messages::length_label(n), note: None, on: n == s.limits.length }).collect(),
        },
    }
}

/// The two about files that Signal deletes (docs/design/files-again.md).
fn switches(s: &DataSettings, device: Device) -> Vec<Toggle> {
    let computer = device == Device::Computer;
    let most = crate::fmt::size_text(auto_download::MOST_BYTES);
    let free = crate::fmt::size_text(files_again::FLOOR);
    let a_day = crate::fmt::size_text(files_again::SHARE_A_DAY);
    let fetch = computer.then(|| Toggle {
        id: Switch::FetchNew,
        label: tr!("Keep new files on this computer"),
        note: tr!("Otherwise a file is only fetched when you look at it, and Signal deletes it after about 45 days. Files of up to {most} are kept, of the kinds ticked above, while {free} of the disk is free."),
        on: s.fetch_new,
    });
    let share = Toggle {
        id: Switch::ShareFiles,
        label: tr!("Share files when a member asks"),
        note: if computer {
            tr!("Signal deletes files after about 45 days. If someone in one of your servers asks for one that's still on this computer, it's uploaded for them again. That uses your connection: up to {a_day} a day, on Wi-Fi or a cable only.")
        } else {
            tr!("Signal deletes files after about 45 days. If someone in one of your servers asks for one that's still on this phone, it's uploaded for them again. That uses your connection: up to {a_day} a day, on Wi-Fi only.")
        },
        on: s.share_files,
    };
    fetch.into_iter().chain([share]).collect()
}

/// Standard and High, the one picked marked: the setting's, and the choice
/// above a composer.
pub fn qualities(picked: Quality) -> Vec<Choice> {
    Quality::ALL.into_iter().map(|q| Choice { id: serde_json::json!(q), label: q.name().into(), note: Some(q.note()), on: q == picked }).collect()
}

/// Above a composer with photos waiting: how big they go, `picked` or the
/// setting's. None: nothing among `files` it could change.
pub fn quality_choice(files: &[crate::staging::File], picked: Quality) -> Option<Pick> {
    files.iter().any(crate::staging::applies_to).then(|| Pick {
        title: photo_quality::CHOICE.text(),
        note: photo_quality::NOTE.text(),
        value: picked.name().into(),
        choices: qualities(picked),
    })
}

/// The words here and on the storage page that take nothing, for the phone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub title: Word,
    pub storage: crate::storage_use::Words,
}

pub fn words() -> Words {
    Words { title: TITLE, storage: crate::storage_use::words() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_shows_for_photos() {
        let f = |name: &str| crate::staging::File { path: format!("/c/{name}"), ..Default::default() };
        let c = quality_choice(&[f("a.pdf"), f("b.jpg")], Quality::High).unwrap();
        assert_eq!((c.title, c.value.as_str(), c.choices.iter().map(|c| c.on).collect::<Vec<_>>()), ("Media quality", "High", vec![false, true]));
        assert_eq!(quality_choice(&[f("a.pdf"), f("b.gif"), f("c.mp4")], Quality::High), None);
    }

    #[test]
    fn each_device_has_the_connections_it_can_tell() {
        let s = DataSettings::default();
        let rows = |d| page(&s, d).downloads.into_iter().map(|c| (c.label, c.value)).collect::<Vec<_>>();
        let all = "Photos, Audio, Videos, Files".to_string();
        assert_eq!(rows(Device::Computer), [("When using Wi-Fi", all.clone())]);
        assert_eq!(rows(Device::Android), [("When using mobile data", "Photos, Audio".into()), ("When using Wi-Fi", all.clone()), ("When roaming", "None".into())]);
        assert_eq!(rows(Device::Iphone), [("When using mobile data", "Photos, Audio".into()), ("When using Wi-Fi", all)]);
        assert!(page(&s, Device::Iphone).downloads_note.contains("roaming") && !page(&s, Device::Android).downloads_note.contains("iPhone"));
    }

    /// A phone never fetches ahead, and is told what sharing costs it.
    #[test]
    fn each_device_has_the_switches_that_are_its_own() {
        let s = DataSettings { share_files: false, ..Default::default() };
        let of = |d| page(&s, d).switches.into_iter().map(|t| (t.id, t.on)).collect::<Vec<_>>();
        assert_eq!(of(Device::Computer), [(Switch::FetchNew, true), (Switch::ShareFiles, false)]);
        assert_eq!((of(Device::Android), of(Device::Iphone)), (vec![(Switch::ShareFiles, false)], vec![(Switch::ShareFiles, false)]));
        let notes = page(&s, Device::Computer).switches.into_iter().map(|t| t.note).collect::<String>();
        // 25 MiB, as the page writes every size.
        assert!(notes.starts_with("Otherwise a file is only fetched when you look at it") && notes.contains("up to 26 MB are kept") && notes.contains("while 10 GB of") && notes.contains("up to 250 MB a day"), "{notes}");
        assert!(page(&s, Device::Android).switches[0].note.ends_with("up to 250 MB a day, on Wi-Fi only."));
    }

    #[test]
    fn whats_chosen_is_marked() {
        let mut s = DataSettings { photos: Quality::High, limits: Limits { keep: Keep::Year, length: Some(500) }, ..Default::default() };
        s.auto_download.set(Connection::Wifi, Kind::Videos, false);
        let p = page(&s, Device::Computer);
        let on = |c: &[Choice]| c.iter().filter(|c| c.on).map(|c| c.label.clone()).collect::<Vec<_>>();
        assert_eq!(on(&p.downloads[0].kinds), ["Photos", "Audio", "Files"]);
        assert_eq!((on(&p.photos.choices), p.photos.value.as_str()), (vec!["High".to_string()], "High"));
        assert_eq!((on(&p.keep.choices), on(&p.length.choices)), (vec!["1 year".to_string()], vec!["500 messages".to_string()]));
        assert_eq!(p.length.choices[0].id, serde_json::Value::Null);
    }

    #[test]
    fn an_older_state_has_signals_defaults() {
        assert_eq!(serde_json::from_str::<DataSettings>("{}").unwrap(), DataSettings::default());
    }
}
