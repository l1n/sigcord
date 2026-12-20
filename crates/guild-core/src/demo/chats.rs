//! The same chat in the next demo world.
//!
//! The demo's world is made anew at each start, under new ids (see
//! `carry_sends`). A notification the last world posted names its chat by
//! that world's id, and Android or iOS may start the app afresh for its Mark
//! read or Reply. On a real account the id still names the chat; in the demo
//! it names nothing, so each world keeps its chats' places
//! ([`Client::place_of`]: the server and channel's names, the 1:1's or the
//! group's) in its folder, and the next one finds the chat of the same name
//! (see docs/design/android-notifications.md, Presses after a restart).

use crate::client::Client;
use crate::ids::GroupId;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;

const FILE: &str = "places.json";

/// Keep this world's places in `dir`, now and whenever they change (a 1:1
/// starts when someone first writes).
pub(crate) fn keep(you: Client, dir: PathBuf) {
    tokio::spawn(async move {
        let mut kept = BTreeMap::new();
        loop {
            let now = places(&you);
            if now != kept && write(&dir, &now).is_ok() {
                kept = now;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });
}

fn places(you: &Client) -> BTreeMap<String, String> {
    you.places().into_iter().map(|(g, place)| (g.to_base64(), place)).collect()
}

fn write(dir: &Path, places: &BTreeMap<String, String>) -> std::io::Result<()> {
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, serde_json::to_vec(places)?)?;
    std::fs::rename(tmp, dir.join(FILE))
}

/// The places the last world kept in `old_dir`, by its ids.
pub fn last_places(old_dir: &Path) -> HashMap<GroupId, String> {
    let Ok(bytes) = std::fs::read(old_dir.join(FILE)) else { return HashMap::new() };
    let kept: BTreeMap<String, String> = serde_json::from_slice(&bytes).unwrap_or_default();
    kept.into_iter().filter_map(|(id, place)| Some((GroupId::from_base64(&id).ok()?, place))).collect()
}

/// `group` here: itself if it's one of ours, else the chat with the name it
/// had in the last world (`last`, from [`last_places`]), if there's one now.
pub fn same_chat(you: &Client, last: &HashMap<GroupId, String>, group: &GroupId) -> Option<GroupId> {
    if you.places().iter().any(|(g, _)| g == group) {
        return Some(*group);
    }
    you.find_place(last.get(group)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("signal-guilds-demo-chats-{name}-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_next_world_finds_the_same_chats() {
        let a = folder("a");
        let first = crate::demo::start(Some(a.clone()), false).await.unwrap();
        let general = first.you.manifest(&first.server).unwrap().channels[0].group.id;
        // Kept as soon as the world is made.
        let mut kept = HashMap::new();
        for _ in 0..100 {
            kept = last_places(&a);
            if kept.contains_key(&general) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(kept.get(&general).map(String::as_str), Some("Night Owls/general"));

        let b = folder("b");
        let next = crate::demo::start(Some(b.clone()), false).await.unwrap();
        let here = next.you.manifest(&next.server).unwrap().channels[0].group.id;
        assert_ne!(here, general, "a new world, under new ids");
        assert_eq!(same_chat(&next.you, &kept, &general), Some(here));
        // Every channel of the server, not just the first.
        let channels: Vec<_> = kept.iter().filter(|(_, p)| p.starts_with("Night Owls/")).collect();
        assert!(channels.len() > 3, "{kept:?}");
        for (id, place) in channels {
            let there = same_chat(&next.you, &kept, id).unwrap_or_else(|| panic!("{place} isn't in the next world"));
            assert_eq!(&next.you.place_of(&there), place);
        }
        // Its own chats are themselves; an id from nowhere is nothing.
        assert_eq!(same_chat(&next.you, &kept, &here), Some(here));
        assert_eq!(same_chat(&next.you, &kept, &GroupId([7; 32])), None);
        // No folder kept: nothing to find.
        assert!(last_places(&a.join("missing")).is_empty());
        let _ = std::fs::remove_dir_all(a);
        let _ = std::fs::remove_dir_all(b);
    }
}
