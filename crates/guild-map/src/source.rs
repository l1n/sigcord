//! Where tiles come from: OpenFreeMap. Its style names the tile source; the
//! source's TileJSON names the (dated) tile URL template. Tiles are kept on
//! disk under a size cap, and styled draw lists in memory.
//!
//! Fetching is the app's: it hands in a function that does a plain HTTPS
//! GET (the backend's `http_get`, with a generic User-Agent and no account
//! anything), so tests and the demo answer from fixtures instead.

use crate::draw::DrawList;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// OpenFreeMap's style, read only to find the tile source.
pub const STYLE_URL: &str = "https://tiles.openfreemap.org/styles/liberty";
/// OpenMapTiles' data stops here; nearer in, its tiles are scaled up.
pub const MAX_ZOOM: u8 = 14;
/// Shown on the map, as OpenFreeMap and OpenStreetMap ask.
pub const ATTRIBUTION: &str = "© OpenFreeMap · © OpenMapTiles · © OpenStreetMap contributors";
/// The template is looked up again after this long (OpenFreeMap moves to a
/// new dated set of tiles now and then).
const TEMPLATE_TTL: Duration = Duration::from_secs(24 * 3600);
/// Biggest tile taken.
pub const MAX_TILE: usize = 4 << 20;
const MAX_JSON: usize = 512 << 10;
/// Draw lists kept in memory.
const MEM_TILES: usize = 160;
/// A 404 sends us back to the style only if the template is older than this.
const REDISCOVER: Duration = Duration::from_secs(600);
/// A tile that failed isn't asked for again this soon.
const RETRY: Duration = Duration::from_secs(60);

/// A plain HTTPS GET of at most `max` bytes. An error saying "404" means
/// the server doesn't have it.
pub type Fetch<'a> = &'a (dyn Fn(&str, usize) -> Result<Vec<u8>, String> + Sync);

/// The tile URL template from OpenFreeMap's style (and the TileJSON it
/// points to). Only templates on tiles.openfreemap.org are taken, so a
/// changed style can't send our requests elsewhere.
pub fn discover(fetch: Fetch) -> Result<String, String> {
    let style: serde_json::Value = serde_json::from_slice(&fetch(STYLE_URL, MAX_JSON)?).map_err(|e| format!("style: {e}"))?;
    let sources = style.get("sources").and_then(|s| s.as_object()).ok_or("style has no sources")?;
    let vector = sources.values().find(|s| s.get("type").and_then(|t| t.as_str()) == Some("vector")).ok_or("style has no vector source")?;
    let tiles = match vector.get("tiles") {
        Some(t) => t.clone(),
        None => {
            let url = vector.get("url").and_then(|u| u.as_str()).ok_or("vector source has no url")?;
            if !trusted(url) {
                return Err(format!("unexpected tile source {url}"));
            }
            let tj: serde_json::Value = serde_json::from_slice(&fetch(url, MAX_JSON)?).map_err(|e| format!("tilejson: {e}"))?;
            tj.get("tiles").cloned().ok_or("tilejson has no tiles")?
        }
    };
    let t = tiles.as_array().and_then(|a| a.first()).and_then(|t| t.as_str()).ok_or("no tile template")?;
    if !trusted(t) || !["{z}", "{x}", "{y}"].iter().all(|k| t.contains(k)) {
        return Err(format!("unexpected tile template {t}"));
    }
    Ok(t.to_string())
}

fn trusted(url: &str) -> bool {
    url.strip_prefix("https://tiles.openfreemap.org/").is_some_and(|rest| !rest.contains("..") && !rest.contains('@'))
}

pub fn tile_url(template: &str, z: u8, x: u32, y: u32) -> String {
    template.replace("{z}", &z.to_string()).replace("{x}", &x.to_string()).replace("{y}", &y.to_string())
}

/// Tiles, from memory, then disk, then the network.
pub struct Tiles {
    dir: Option<PathBuf>,
    cap: u64,
    template: Mutex<Option<(String, SystemTime)>>,
    mem: Mutex<HashMap<(u8, u32, u32), (Arc<Vec<u8>>, u64)>>,
    failed: Mutex<HashMap<(u8, u32, u32), SystemTime>>,
    clock: std::sync::atomic::AtomicU64,
    /// Bytes written since the cache was last trimmed.
    written: std::sync::atomic::AtomicU64,
}

impl Tiles {
    /// `dir`: where to keep tiles (None: memory only), up to `cap` bytes.
    pub fn new(dir: Option<PathBuf>, cap: u64) -> Tiles {
        Tiles {
            dir,
            cap,
            template: Mutex::new(None),
            mem: Mutex::new(HashMap::new()),
            failed: Mutex::new(HashMap::new()),
            clock: Default::default(),
            written: Default::default(),
        }
    }

    fn template(&self, fetch: Fetch, refresh: bool) -> Result<String, String> {
        if !refresh {
            if let Some((t, at)) = self.template.lock().unwrap().clone() {
                if at.elapsed().unwrap_or_default() < TEMPLATE_TTL {
                    return Ok(t);
                }
            }
            // From an earlier run.
            if let Some(dir) = &self.dir {
                let path = dir.join("template.txt");
                let written = std::fs::metadata(&path).and_then(|m| m.modified()).ok().filter(|m| m.elapsed().unwrap_or_default() < TEMPLATE_TTL);
                if let (Some(at), Ok(t)) = (written, std::fs::read_to_string(&path)) {
                    if trusted(t.trim()) {
                        let t = t.trim().to_string();
                        *self.template.lock().unwrap() = Some((t.clone(), at));
                        return Ok(t);
                    }
                }
            }
        }
        let t = discover(fetch)?;
        *self.template.lock().unwrap() = Some((t.clone(), SystemTime::now()));
        if let Some(dir) = &self.dir {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(dir.join("template.txt"), &t);
        }
        Ok(t)
    }

    fn template_age(&self) -> Duration {
        self.template.lock().unwrap().as_ref().map_or(Duration::MAX, |(_, at)| at.elapsed().unwrap_or_default())
    }

    fn path(&self, z: u8, x: u32, y: u32) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.join(z.to_string()).join(x.to_string()).join(format!("{y}.mvt")))
    }

    /// A tile's raw bytes (MVT, maybe gzipped).
    pub fn raw(&self, z: u8, x: u32, y: u32, fetch: Fetch) -> Result<Vec<u8>, String> {
        if z > MAX_ZOOM || x >= 1 << z || y >= 1 << z {
            return Err("no such tile".into());
        }
        if let Some(p) = self.path(z, x, y) {
            if let Ok(b) = std::fs::read(&p) {
                return Ok(b);
            }
        }
        if self.failed.lock().unwrap().get(&(z, x, y)).is_some_and(|t| t.elapsed().unwrap_or_default() < RETRY) {
            return Err("failed a moment ago".into());
        }
        let got = self.template(fetch, false).and_then(|t| match fetch(&tile_url(&t, z, x, y), MAX_TILE) {
            // A new dated set may have replaced ours: look again (not
            // more than every few minutes, whatever keeps failing).
            Err(e) if e.contains("404") && self.template_age() > REDISCOVER => {
                self.template(fetch, true).and_then(|t| fetch(&tile_url(&t, z, x, y), MAX_TILE))
            }
            r => r,
        });
        let bytes = match got {
            Ok(b) => b,
            Err(e) => {
                let mut f = self.failed.lock().unwrap();
                if f.len() > 1000 {
                    f.clear();
                }
                f.insert((z, x, y), SystemTime::now());
                return Err(e);
            }
        };
        if let Some(p) = self.path(z, x, y) {
            if let Some(parent) = p.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let tmp = p.with_extension("tmp");
            if std::fs::write(&tmp, &bytes).and_then(|_| std::fs::rename(&tmp, &p)).is_ok() {
                let w = self.written.fetch_add(bytes.len() as u64, std::sync::atomic::Ordering::SeqCst) + bytes.len() as u64;
                if w >= self.cap / 10 {
                    self.written.store(0, std::sync::atomic::Ordering::SeqCst);
                    self.trim();
                }
            }
        }
        Ok(bytes)
    }

    /// A tile styled into a draw list (encoded, see [`crate::draw`]).
    pub fn draw(&self, z: u8, x: u32, y: u32, fetch: Fetch) -> Result<Arc<Vec<u8>>, String> {
        let tick = self.clock.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if let Some((d, used)) = self.mem.lock().unwrap().get_mut(&(z, x, y)) {
            *used = tick;
            return Ok(d.clone());
        }
        let raw = self.raw(z, x, y, fetch)?;
        let tile = crate::mvt::decode(&raw)?;
        let d = Arc::new(crate::style::render(z, x, y, &tile).encode());
        let mut mem = self.mem.lock().unwrap();
        if mem.len() >= MEM_TILES {
            if let Some(old) = mem.iter().min_by_key(|(_, (_, u))| *u).map(|(k, _)| *k) {
                mem.remove(&old);
            }
        }
        mem.insert((z, x, y), (d.clone(), tick));
        Ok(d)
    }

    /// The same, decoded (for painting in Rust).
    pub fn draw_list(&self, z: u8, x: u32, y: u32, fetch: Fetch) -> Result<DrawList, String> {
        DrawList::decode(&self.draw(z, x, y, fetch)?)
    }

    /// Keep the disk cache under its cap: the least recently written
    /// tiles go first, down to 90%.
    pub fn trim(&self) {
        let Some(dir) = &self.dir else { return };
        let mut files = vec![];
        let mut total = 0u64;
        let mut stack = vec![dir.clone()];
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                let Ok(m) = e.metadata() else { continue };
                if m.is_dir() {
                    stack.push(e.path());
                } else if e.path().extension().is_some_and(|x| x == "mvt") {
                    total += m.len();
                    files.push((m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len(), e.path()));
                }
            }
        }
        if total <= self.cap {
            return;
        }
        files.sort();
        for (_, len, path) in files {
            if total <= self.cap / 10 * 9 {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total -= len;
            }
        }
    }
}
