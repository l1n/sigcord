//! The tile pipeline on real (recorded) OpenFreeMap tiles.

use guild_map::draw::DrawList;
use guild_map::source::{discover, tile_url, Tiles};
use guild_map::{fixture_fetch, mvt, style};
use std::sync::atomic::{AtomicUsize, Ordering};

const TEMPLATE: &str = "https://tiles.openfreemap.org/planet/20261122_124456_pt/{z}/{x}/{y}.pbf";

fn scratch(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("guild-map-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

#[test]
fn finds_the_template_through_style_and_tilejson() {
    assert_eq!(discover(&fixture_fetch).unwrap(), TEMPLATE);
    assert_eq!(tile_url(TEMPLATE, 14, 2618, 6330), "https://tiles.openfreemap.org/planet/20261122_124456_pt/14/2618/6330.pbf");
    // A style pointing anywhere else is refused.
    let evil = |url: &str, _max: usize| -> Result<Vec<u8>, String> {
        if url == guild_map::source::STYLE_URL {
            Ok(br#"{"sources":{"o":{"type":"vector","tiles":["https://example.com/{z}/{x}/{y}"]}}}"#.to_vec())
        } else {
            Err("HTTP 404".into())
        }
    };
    assert!(discover(&evil).is_err());
    let sneaky = |_: &str, _max: usize| -> Result<Vec<u8>, String> {
        Ok(br#"{"sources":{"o":{"type":"vector","url":"https://tiles.openfreemap.org.example.com/planet"}}}"#.to_vec())
    };
    assert!(discover(&sneaky).is_err());
}

#[test]
fn styles_a_real_tile() {
    let (_, raw) = guild_map::fixtures().into_iter().find(|(u, _)| u.ends_with("/14/2619/6331.pbf")).unwrap();
    let tile = mvt::decode(&raw).unwrap();
    let names: Vec<&str> = tile.layers.iter().map(|l| l.name.as_str()).collect();
    for want in ["water", "transportation", "building"] {
        assert!(names.contains(&want), "{want} in {names:?}");
    }
    let d = style::render(14, 2619, 6331, &tile);
    let fills = d.items.iter().filter(|i| i.fill).count();
    let lines = d.items.iter().filter(|i| !i.fill).count();
    assert!(fills >= 3 && lines >= 3, "{fills} fills, {lines} lines");
    // Water and buildings come under the roads.
    let first_line = d.items.iter().position(|i| !i.fill).unwrap();
    assert!(d.items[..first_line].iter().any(|i| i.color == 0x9DD0EEFF));
    assert!(d.items.iter().all(|i| i.paths.iter().all(|p| p.iter().all(|(x, y)| (-8192..12288).contains(&(*x as i32)) && (-8192..12288).contains(&(*y as i32))))));
    let bytes = d.encode();
    assert_eq!(DrawList::decode(&bytes).unwrap(), d);
    // Compact: no bigger than the tile it came from.
    assert!(bytes.len() < raw.len(), "{} vs {}", bytes.len(), raw.len());
    // Zoomed out, fewer details (no buildings below 14).
    let z13 = style::render(13, 2619, 6331, &tile);
    assert!(z13.items.len() < d.items.len());
}

#[test]
fn labels_somewhere_in_the_block() {
    let labels: Vec<String> = guild_map::fixtures()
        .into_iter()
        .filter(|(u, _)| u.ends_with(".pbf"))
        .flat_map(|(u, raw)| {
            let parts: Vec<u32> = u.trim_end_matches(".pbf").rsplit('/').take(2).map(|s| s.parse().unwrap()).collect();
            style::render(14, parts[1], parts[0], &mvt::decode(&raw).unwrap()).labels
        })
        .map(|l| l.text)
        .collect();
    assert!(!labels.is_empty());
}

#[test]
fn caches_on_disk_under_a_cap() {
    let dir = scratch("cache");
    let fetches = AtomicUsize::new(0);
    let counting = |url: &str, max: usize| {
        fetches.fetch_add(1, Ordering::SeqCst);
        fixture_fetch(url, max)
    };
    let tiles = Tiles::new(Some(dir.clone()), 10 << 20);
    let d = tiles.draw_list(14, 2618, 6330, &counting).unwrap();
    assert!(!d.items.is_empty());
    // Style, TileJSON, tile.
    assert_eq!(fetches.load(Ordering::SeqCst), 3);
    tiles.draw(14, 2618, 6330, &counting).unwrap();
    assert_eq!(fetches.load(Ordering::SeqCst), 3, "from memory");
    // A new run finds the template and tile on disk.
    let again = Tiles::new(Some(dir.clone()), 10 << 20);
    again.draw(14, 2618, 6330, &counting).unwrap();
    assert_eq!(fetches.load(Ordering::SeqCst), 3, "from disk");
    again.draw(14, 2619, 6330, &counting).unwrap();
    assert_eq!(fetches.load(Ordering::SeqCst), 4);
    // Out of range and missing tiles fail, and aren't retried at once.
    assert!(again.draw(15, 0, 0, &counting).is_err());
    assert!(again.draw(14, 1 << 14, 0, &counting).is_err());
    assert!(again.draw(14, 1, 1, &counting).is_err());
    let n = fetches.load(Ordering::SeqCst);
    assert!(again.draw(14, 1, 1, &counting).is_err());
    assert_eq!(fetches.load(Ordering::SeqCst), n);

    // A small cap: trimmed back as tiles come in.
    let small = scratch("small");
    let tiles = Tiles::new(Some(small.clone()), 500_000);
    for (x, y) in [(2618, 6330), (2619, 6330), (2618, 6331), (2619, 6331)] {
        tiles.raw(14, x, y, &fixture_fetch).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    tiles.trim();
    let mut total = 0;
    let mut stack = vec![small.clone()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            if e.metadata().unwrap().is_dir() {
                stack.push(e.path());
            } else if e.path().extension().is_some_and(|x| x == "mvt") {
                total += e.metadata().unwrap().len();
            }
        }
    }
    assert!(total <= 500_000 && total > 0, "{total}");
    // The oldest went first.
    assert!(small.join("14/2619/6331.mvt").exists() && !small.join("14/2618/6330.mvt").exists());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&small);
}
