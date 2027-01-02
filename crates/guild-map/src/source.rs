//! Where tiles come from: OpenFreeMap. Its style names the tile source; the
//! source's TileJSON names the (dated) tile URL template. Tiles are kept on
//! disk under a size cap, and styled draw lists in memory.
//!
//! Fetching is the app's: it hands in a function that does a plain HTTPS
//! GET (the backend's `http_get`, with a generic User-Agent and no account
//! anything), so tests and the demo answer from fixtures instead.

use crate::draw::DrawList;
use crate::labels::Name;
use guild_core_base::tr;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// OpenFreeMap's style, read only to find the tile source.
pub const STYLE_URL: &str = "https://tiles.openfreemap.org/styles/liberty";
/// OpenMapTiles' data stops here; nearer in, its tiles are scaled up.
pub const MAX_ZOOM: u8 = 14;
/// Shown on the map, each part a link: OpenMapTiles' and OpenStreetMap's
/// licences ask for theirs (OpenStreetMap's to the page saying the data is
/// under the ODbL), and OpenFreeMap likes to be named.
/// Not translated: names, as their licences have them.
pub const CREDITS: [(&str, &str); 3] =
    [("OpenFreeMap", "https://openfreemap.org"), ("© OpenMapTiles", "https://www.openmaptiles.org/"), ("© OpenStreetMap contributors", "https://www.openstreetmap.org/copyright")];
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

/// After a request that got no answer at all, none is made for this long:
/// off line, each one would only wait its turn to fail.
const OFFLINE: Duration = Duration::from_secs(10);

/// What a request met is told for this long: a map still missing tiles has
/// asked again by then, and one with all it needs has nothing to say.
const TROUBLED: Duration = Duration::from_secs(90);

/// Why new tiles aren't coming.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// No answer: we're offline, or something in between blocks it.
    Unreachable,
    /// It answered, with a refusal or an error of its own.
    Refused,
}

impl Trouble {
    /// `e`: a [`Fetch`]'s error. None for one that's about a single tile.
    fn of(e: &str) -> Option<Trouble> {
        match e.split_once("HTTP ") {
            Some((_, status)) if status.starts_with("404") => None,
            Some(_) => Some(Trouble::Refused),
            None => Some(Trouble::Unreachable),
        }
    }

    /// Said on the map. What's cached still shows, and it's asked again.
    pub fn words(self) -> &'static str {
        match self {
            Trouble::Unreachable => tr!("Can't reach the map service. Parts of the map may be missing until you're back online."),
            Trouble::Refused => tr!("The map service isn't sending maps right now. Parts of the map may be missing; trying again soon."),
        }
    }
}

/// A plain HTTPS GET of at most `max` bytes. One saying "HTTP 404"
/// means the server doesn't have it, "HTTP" and another status that it
/// refused, and anything else that it couldn't be reached.
pub type Fetch<'a> = &'a (dyn Fn(&str, usize) -> Result<Vec<u8>, String> + Sync);

/// The tile URL template from OpenFreeMap's style (and the TileJSON it
/// points to). Only templates on tiles.openfreemap.org are taken, so a
/// changed style can't send our requests elsewhere.
// Not translated: for the log.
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

fn gzip(b: &[u8]) -> Vec<u8> {
    use std::io::Write;
    if b.starts_with(&[0x1f, 0x8b]) {
        return b.to_vec();
    }
    let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    z.write_all(b).and_then(|_| z.finish()).unwrap_or_else(|_| b.to_vec())
}

/// A tile ready to draw, its names, and when it was last used.
struct Styled {
    draw: Arc<Vec<u8>>,
    names: Arc<Vec<Name>>,
    used: u64,
}

/// How many zooms out a tile may stand in for one that isn't here, names
/// and all.
const WIDER: u8 = 6;

/// Tiles, from memory, then disk, then the network.
pub struct Tiles {
    dir: Option<PathBuf>,
    cap: u64,
    template: Mutex<Option<(String, SystemTime)>>,
    mem: Mutex<HashMap<(u8, u32, u32), Styled>>,
    failed: Mutex<HashMap<(u8, u32, u32), SystemTime>>,
    /// What the last request met, and when.
    trouble: Mutex<Option<(Trouble, SystemTime)>>,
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
            trouble: Mutex::new(None),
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

    /// Why tiles aren't coming just now, if they aren't.
    pub fn trouble(&self) -> Option<Trouble> {
        self.trouble.lock().unwrap().filter(|(_, at)| at.elapsed().unwrap_or_default() < TROUBLED).map(|(t, _)| t)
    }

    /// A tile's raw bytes (MVT, maybe gzipped).
    // Not translated: for the log; people read `trouble`'s words.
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
        if self.trouble.lock().unwrap().is_some_and(|(t, at)| t == Trouble::Unreachable && at.elapsed().unwrap_or_default() < OFFLINE) {
            return Err("offline a moment ago".into());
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
            Ok(b) => {
                *self.trouble.lock().unwrap() = None;
                b
            }
            Err(e) => {
                let trouble = Trouble::of(&e);
                *self.trouble.lock().unwrap() = trouble.map(|t| (t, SystemTime::now()));
                // Nothing said about this tile: ask as soon as we're back.
                if trouble == Some(Trouble::Unreachable) {
                    return Err(e);
                }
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
            // Gzipped: a city's tile is half a megabyte plain.
            let kept = gzip(&bytes);
            if std::fs::write(&tmp, &kept).and_then(|_| std::fs::rename(&tmp, &p)).is_ok() {
                let w = self.written.fetch_add(kept.len() as u64, std::sync::atomic::Ordering::SeqCst) + kept.len() as u64;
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
        if let Some(s) = self.mem.lock().unwrap().get_mut(&(z, x, y)) {
            s.used = tick;
            return Ok(s.draw.clone());
        }
        let raw = self.raw(z, x, y, fetch)?;
        let tile = crate::mvt::decode(&raw)?;
        let d = Arc::new(crate::style::render(z, x, y, &tile).encode());
        let names = Arc::new(crate::style::names(z, &tile));
        let mut mem = self.mem.lock().unwrap();
        if mem.len() >= MEM_TILES {
            if let Some(old) = mem.iter().min_by_key(|(_, s)| s.used).map(|(k, _)| *k) {
                mem.remove(&old);
            }
        }
        mem.insert((z, x, y), Styled { draw: d.clone(), names, used: tick });
        Ok(d)
    }

    /// The names of a tile drawn before.
    pub fn names(&self, z: u8, x: u32, y: u32) -> Option<Arc<Vec<Name>>> {
        self.mem.lock().unwrap().get(&(z, x, y)).map(|s| s.names.clone())
    }

    /// The tiles on screen with their names; for one not drawn yet, the
    /// nearest wider one that is, as it stands in for its ground too.
    pub fn labelled(&self, on: impl IntoIterator<Item = (u8, u32, u32, f32, f32, f32)>) -> Vec<crate::labels::Tile> {
        let mut out: Vec<crate::labels::Tile> = vec![];
        for (z, x, y, left, top, size) in on {
            let Some((up, names)) = (0..=z.min(WIDER)).find_map(|up| Some((up, self.names(z - up, x >> up, y >> up)?))) else { continue };
            let (z, wx, wy, of) = (z - up, x >> up, y >> up, |v: u32, w: u32| (v - (w << up)) as f32);
            // Once, however many it stands in for (and once more past the
            // date line).
            let t = crate::labels::Tile { names, z, x: wx, y: wy, left: left - of(x, wx) * size, top: top - of(y, wy) * size, size: size * (1u32 << up) as f32 };
            if !out.iter().any(|o| (o.z, o.x, o.y) == (t.z, t.x, t.y) && (o.left - t.left).abs() < t.size / 2.0) {
                out.push(t);
            }
        }
        out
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
