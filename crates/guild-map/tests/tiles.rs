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
            let parts: Vec<u32> = u.trim_end_matches(".pbf").rsplit('/').take(3).map(|s| s.parse().unwrap()).collect();
            style::render(parts[2] as u8, parts[1], parts[0], &mvt::decode(&raw).unwrap()).labels
        })
        .map(|l| l.text)
        .collect();
    assert!(!labels.is_empty());
}

/// The demo's friends stand on a drawn map, near and far.
#[test]
fn the_demo_has_its_ground() {
    let tiles = Tiles::new(None, 0);
    let all = guild_map::fixtures();
    for (u, _) in all.iter().filter(|(u, _)| u.ends_with(".pbf")) {
        let p: Vec<u32> = u.trim_end_matches(".pbf").rsplit('/').take(3).map(|s| s.parse().unwrap()).collect();
        let d = tiles.draw_list(p[2] as u8, p[1], p[0], &fixture_fetch).unwrap();
        assert!(d.items.len() > 2, "{u}: {} items", d.items.len());
    }
    let (x, y) = guild_map::tile_xy(37.7596, -122.4269, 14);
    let park = tiles.draw_list(14, x as u32, y as u32, &fixture_fetch).unwrap();
    assert!(park.items.iter().map(|i| i.paths.len()).sum::<usize>() > 200);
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
    let tiles = Tiles::new(Some(small.clone()), 400_000);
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
    assert!(total <= 400_000 && total > 0, "{total}");
    // The oldest went first.
    assert!(small.join("14/2619/6331.mvt").exists() && !small.join("14/2618/6330.mvt").exists());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&small);
}

/// A tile recorded for a test only (tests/fixtures/README.md).
fn recorded(name: &str) -> mvt::Tile {
    mvt::decode(&std::fs::read(format!("{}/tests/fixtures/{name}.pbf.gz", std::env::var("CARGO_MANIFEST_DIR").unwrap())).unwrap()).unwrap()
}

const BORDER: u32 = 0xA99C92FF;
const WATER: u32 = 0x9DD0EEFF;

/// Its places come with some thousand states, which outnumbered the
/// countries among the forty labels a tile gets.
#[test]
fn a_world_map_names_countries_and_draws_their_borders() {
    let d = style::render(2, 1, 1, &recorded("2-1-1"));
    let names: Vec<&str> = d.labels.iter().map(|l| l.text.as_str()).collect();
    for want in ["España", "Colombia", "Morocco"] {
        assert!(names.contains(&want), "{want} in {names:?}");
    }
    assert!(!names.contains(&"Alabama") && !names.contains(&"Connecticut"), "{names:?}");
    let borders = d.items.iter().find(|i| i.color == BORDER).expect("borders");
    assert!(!borders.fill && borders.paths.len() > 10 && borders.width == 1.2);
}

#[test]
fn sea_and_the_far_north_and_both_sides_of_the_180th_meridian() {
    // Nothing but water: one square of it.
    let sea = style::render(14, 200, 8000, &recorded("14-200-8000"));
    assert_eq!((sea.items.len(), sea.items[0].color, sea.labels.len()), (1, WATER, 0));
    let cape = style::render(9, 292, 109, &recorded("9-292-109"));
    assert!(cape.items.iter().any(|i| i.color == WATER) && cape.labels.iter().any(|l| l.text == "Skarsvåg"), "{:?}", cape.labels);
    // The two tiles meet: water reaches the shared edge of each.
    let reaches = |d: &DrawList, x: i16| d.items.iter().filter(|i| i.color == WATER).flat_map(|i| &i.paths).flatten().any(|p| if x == 0 { p.0 <= 0 } else { p.0 >= x });
    assert!(reaches(&style::render(9, 511, 279, &recorded("9-511-279")), 4096));
    let east = style::render(9, 0, 279, &recorded("9-0-279"));
    assert!(reaches(&east, 0));
    // A border far out at sea isn't drawn.
    assert!(east.items.iter().all(|i| i.color != BORDER));
}

#[test]
fn says_why_the_map_is_missing_and_carries_on() {
    use guild_map::Trouble;
    let tiles = Tiles::new(None, 1 << 20);
    let answer = std::sync::Mutex::new(Some("signal backend: error sending request"));
    let fetches = AtomicUsize::new(0);
    let fetch = |url: &str, max: usize| match *answer.lock().unwrap() {
        Some(e) => {
            fetches.fetch_add(1, Ordering::SeqCst);
            Err(e.to_string())
        }
        None => fixture_fetch(url, max),
    };
    assert_eq!(tiles.trouble(), None);
    assert!(tiles.draw(14, 2618, 6330, &fetch).is_err());
    assert_eq!(tiles.trouble(), Some(Trouble::Unreachable));
    // Off line, the rest of the view doesn't wait its turn to fail.
    assert!(tiles.draw(14, 2619, 6330, &fetch).is_err());
    assert_eq!(fetches.load(Ordering::SeqCst), 1);

    // A refusal is another matter, and a tile it doesn't have is none.
    let refused = Tiles::new(None, 1 << 20);
    *answer.lock().unwrap() = Some("signal backend: HTTP 429 Too Many Requests");
    assert!(refused.draw(14, 2618, 6330, &fetch).is_err());
    assert_eq!(refused.trouble(), Some(Trouble::Refused));
    *answer.lock().unwrap() = None;
    refused.draw(14, 2619, 6330, &fetch).unwrap();
    assert_eq!(refused.trouble(), None, "it answers again");
    assert!(refused.draw(14, 1, 1, &fetch).is_err());
    assert_eq!(refused.trouble(), None, "one missing tile");
    assert_ne!(Trouble::Unreachable.words(), Trouble::Refused.words());
}

/// What's cached shows with no network at all, and is kept gzipped.
#[test]
fn the_cache_works_offline() {
    let dir = scratch("offline");
    Tiles::new(Some(dir.clone()), 10 << 20).raw(14, 2619, 6331, &fixture_fetch).unwrap();
    let plain = fixture_fetch("https://tiles.openfreemap.org/planet/20261122_124456_pt/14/2619/6331.pbf", usize::MAX).unwrap().len() as u64;
    assert!(std::fs::metadata(dir.join("14/2619/6331.mvt")).unwrap().len() < plain * 2 / 3);
    let tiles = Tiles::new(Some(dir.clone()), 10 << 20);
    let none = |_: &str, _: usize| -> Result<Vec<u8>, String> { Err("offline".into()) };
    assert!(tiles.draw(14, 2618, 6330, &none).is_err());
    assert!(!tiles.draw_list(14, 2619, 6331, &none).unwrap().items.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Zoomed to where no tile has come yet, the wider one's names stay.
#[test]
fn a_wider_tile_lends_its_names() {
    let tiles = guild_map::Tiles::new(None, 0);
    tiles.draw(12, 654, 1582, &guild_map::fixture_fetch).unwrap();
    let near = [(13, 1308, 3164, 0.0, 0.0, 512.0), (13, 1309, 3165, 512.0, 512.0, 512.0), (13, 40, 40, 0.0, 0.0, 512.0)];
    let got = tiles.labelled(near);
    assert_eq!(got.len(), 1);
    assert_eq!((got[0].z, got[0].left, got[0].top, got[0].size), (12, 0.0, 0.0, 1024.0));
    assert!(!guild_map::labels::place(&got, 1024.0, 1024.0, 13.2, 0.0, &[], &[]).is_empty());
}
