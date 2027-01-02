//! The friend map's services: what our requests tell them (offline, in the
//! suite), and the real ones answering (by hand, `#[ignore]`d). Only public
//! landmarks are asked about, never anyone's whereabouts:
//!
//! ```text
//! SG_LIVE_MAP=/some/dir cargo test -p guild-presage --lib live_map -- --ignored --nocapture
//! ```
//!
//! `SG_LIVE_MAP` keeps the tiles, as the apps' cache does.
//!
//! Not translated: a test.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Nothing in a request says who, or which app, is asking.
#[tokio::test]
async fn requests_carry_nothing_identifying() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let served = std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let n = s.read(&mut buf).unwrap();
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        String::from_utf8_lossy(&buf[..n]).to_string()
    });
    super::http_get(&format!("{base}/planet/14/8296/5636.pbf"), 100).await.unwrap();
    let req = served.join().unwrap();
    let mut lines = req.trim_end().lines();
    assert_eq!(lines.next(), Some("GET /planet/14/8296/5636.pbf HTTP/1.1"));
    let mut headers: Vec<String> = lines.map(|l| l.to_lowercase()).filter(|l| !l.starts_with("host: ")).collect();
    headers.sort();
    assert_eq!(headers, ["accept-encoding: gzip", "accept: */*", "user-agent: mozilla/5.0"]);
}

/// (name, latitude, longitude, zoom): the tile there and the eight round it.
const VIEWS: [(&str, f64, f64, u8); 7] = [
    ("Eiffel Tower", 48.8584, 2.2945, 14),
    ("Paris", 48.8584, 2.2945, 11),
    ("Europe", 48.8584, 2.2945, 5),
    ("the world", 20.0, 0.0, 2),
    ("Sydney Opera House", -33.8568, 151.2153, 13),
    ("North Cape", 71.1710, 25.7837, 9),
    ("Taveuni, on the 180th meridian", -16.80, 180.0, 9),
];

#[tokio::test(flavor = "multi_thread")]
#[ignore = "asks OpenFreeMap for about 65 tiles"]
async fn openfreemap_answers() {
    let dir = std::env::var_os("SG_LIVE_MAP").map(std::path::PathBuf::from);
    let h = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let asked = AtomicUsize::new(0);
        let fetch = |url: &str, max: usize| {
            asked.fetch_add(1, Ordering::SeqCst);
            let start = std::time::Instant::now();
            let r = h.block_on(super::http_get(url, max)).map_err(|e| e.to_string());
            println!("{url}: {:?} in {:?}", r.as_ref().map(Vec::len), start.elapsed());
            r
        };
        let tiles = guild_map::Tiles::new(dir, 200 << 20);
        for (name, lat, lon, z) in VIEWS {
            let n = 1i64 << z;
            let (x, y) = guild_map::tile_xy(lat, lon, z);
            for (dx, dy) in (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))) {
                let (tx, ty) = ((x as i64 + dx).rem_euclid(n) as u32, y as i64 + dy);
                if !(0..n).contains(&ty) {
                    continue;
                }
                let raw = tiles.raw(z, tx, ty as u32, &fetch).unwrap_or_else(|e| panic!("{name}: {e}"));
                let tile = guild_map::mvt::decode(&raw).unwrap();
                let d = tiles.draw_list(z, tx, ty as u32, &fetch).unwrap();
                let layers: Vec<String> = tile.layers.iter().map(|l| format!("{} {}", l.name, l.features.len())).collect();
                println!("  {name} {z}/{tx}/{ty}: {} items, {} labels; {layers:?}", d.items.len(), d.labels.len());
            }
        }
        println!("{} requests", asked.load(Ordering::SeqCst));
        // Any date gets the latest planet's tiles, so a kept template never
        // goes stale enough to fail.
        println!("another date: {:?}", fetch("https://tiles.openfreemap.org/planet/nothing/1/0/0.pbf", 1 << 20).map(|b| b.len()));
    })
    .await
    .unwrap();
}

#[tokio::test]
#[ignore = "asks Open-Meteo for the weather at three landmarks"]
async fn open_meteo_answers() {
    use guild_core_all::friend_map::weather;
    for (name, lat, lon) in [("Eiffel Tower", 48.9, 2.3), ("Sydney Opera House", -33.9, 151.2), ("Taveuni", -16.8, 180.0)] {
        let body = super::http_get(&weather::url(lat, lon), weather::MAX).await.unwrap();
        println!("{name}: {}", String::from_utf8_lossy(&body));
        let w = weather::parse(&body).unwrap();
        println!("  {}°C, {}", w.t, w.sky());
        assert!((-60.0..60.0).contains(&w.t) && !w.sky().is_empty());
    }
}
