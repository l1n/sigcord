//! A file Signal has deleted, had again from our own phone, a server's
//! members or its bridge (docs/design/files-again.md): what's said of a
//! file, the answer's encryption, how long everyone waits, and the words.

use crate::tr;
use serde::{Deserialize, Serialize};
use verified_garbage::hashes::sha256::Sha256;

/// Files in one request: a screenful of a chat's photos, in one control
/// message.
pub const MOST_FILES: usize = 50;
/// A place as its backend writes it: Signal's are under 100 characters.
pub const LONGEST_PLACE: usize = 512;
/// The places in an answer, as JSON, stay under this.
const LONGEST_ANSWER: usize = MOST_FILES * (LONGEST_PLACE + 64);
/// Characters of a file's name in a request.
const NAME: usize = 16;
/// Signal's servers keep a file some 45 days (signal.org: the time a
/// message waits for a device that's away); a pointer twice as old is taken
/// for dead without asking them, where Signal Desktop draws the line.
pub const SURELY_GONE: u64 = 90 * DAY;
/// A place this young is still good to give.
pub const PLACE_GOOD: u64 = 30 * DAY;
/// And what a file's first bytes may still be had of.
pub const STILL_THERE: u64 = 45 * DAY;

pub const DAY: u64 = 86_400_000;

/// What a file was encrypted with besides its key: the same file under the
/// same key and this is the same bytes again, which the digest in its
/// message proves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seal {
    pub iv: [u8; 16],
    /// The length it was padded to, with zeros.
    pub padded: u32,
}

impl Seal {
    pub fn to_bytes(self) -> [u8; 20] {
        let mut b = [0; 20];
        b[..16].copy_from_slice(&self.iv);
        b[16..].copy_from_slice(&self.padded.to_le_bytes());
        b
    }

    pub fn from_bytes(b: &[u8]) -> Option<Seal> {
        let b: &[u8; 20] = b.try_into().ok()?;
        Some(Seal { iv: b[..16].try_into().ok()?, padded: u32::from_le_bytes(b[16..].try_into().ok()?) })
    }
}

/// Where a file is on Signal's file servers, as others are told: nothing
/// that's secret, and nothing of what opens it. guild-presage and the
/// bridge's uploader (guild-signalcli) both write and read them through
/// here, so that neither can have another form than the other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// Its file server.
    pub cdn: u32,
    /// Its name there.
    pub key: String,
    /// When it went up (ms).
    pub uploaded: u64,
}

/// A file's name on the file servers: 20 characters now.
const LONGEST_KEY: usize = 128;

impl std::fmt::Display for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Not translated: the apps read it.
        write!(f, "{}/{}/{}", self.cdn, self.key, self.uploaded)
    }
}

impl Place {
    /// What anyone may have written: only a file on one of Signal's file
    /// servers, whose name goes into a URL's path.
    pub fn read(s: &str) -> Option<Place> {
        let mut parts = s.split('/');
        let (cdn, key, up) = (parts.next()?, parts.next()?, parts.next()?);
        let named = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '=');
        if parts.next().is_some() || key.is_empty() || key.len() > LONGEST_KEY || !key.chars().all(named) {
            return None;
        }
        Some(Place { cdn: cdn.parse().ok().filter(|c| matches!(c, 2 | 3))?, key: key.into(), uploaded: up.parse().ok()? })
    }
}

/// A file as request `id` names it, from its digest (`mark`): who has its
/// message knows which it is, and nobody else.
// Not translated: part of what's hashed.
pub fn name(id: &str, mark: &[u8; 32]) -> String {
    use base64::Engine as _;
    let mut b = format!("sigcord file again v1 {id} ").into_bytes();
    b.extend_from_slice(mark);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&Sha256::digest(&b).as_ref()[..NAME / 4 * 3])
}

/// Where one of a request's files is now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    /// Which of the request's files.
    pub n: u32,
    /// The backend's own word for it ([`crate::backend::Backend::file_at`]).
    pub place: String,
}

/// An answer's places, for the asker alone: (our public key, the rest in
/// base64).
pub fn seal(asker_key: &str, id: &str, found: &[Found]) -> Result<(String, String), String> {
    use base64::Engine as _;
    let json = serde_json::to_vec(found).map_err(|e| e.to_string())?;
    let (key, data) = crate::history::seal_to(LABEL, asker_key, id, json)?;
    Ok((key, base64::engine::general_purpose::STANDARD_NO_PAD.encode(data)))
}

/// An answer to our request, opened. Whoever wrote it may be anyone in the
/// group: each file at most once, and nothing longer than it should be.
pub fn open(secret: &[u8; 32], answer_key: &str, id: &str, data: &str) -> Result<Vec<Found>, String> {
    use base64::Engine as _;
    // Not translated: for the log.
    if data.len() > LONGEST_ANSWER * 4 / 3 {
        return Err("too long".into());
    }
    let data = base64::engine::general_purpose::STANDARD_NO_PAD.decode(data).map_err(|e| e.to_string())?;
    read(&crate::history::open_from(LABEL, secret, answer_key, id, &data)?)
}

/// What an answer says, from its JSON (fuzz_targets/files_again.rs).
pub fn read(json: &[u8]) -> Result<Vec<Found>, String> {
    let all: Vec<Found> = serde_json::from_slice(json).map_err(|e| e.to_string())?;
    let mut had = std::collections::BTreeSet::new();
    Ok(all.into_iter().filter(|f| (f.n as usize) < MOST_FILES && !f.place.is_empty() && f.place.len() <= LONGEST_PLACE && had.insert(f.n)).collect())
}

/// Binds an answer's key to what it's for, apart from history's.
// Not translated: part of what's hashed.
const LABEL: &str = "sigcord files again v1";

/// 32 bytes as hex, for what's kept with the state.
pub mod hex32 {
    use serde::{de::Error, Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(b: &[u8; 32], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&hex::encode(b))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 32], D::Error> {
        // Not translated: of our own state file, for the log.
        hex::decode(String::deserialize(d)?).ok().and_then(|v| v.try_into().ok()).ok_or_else(|| D::Error::custom("32 bytes in hex"))
    }
}

/// How long to wait and how much to do. Real ones by default; tests have
/// quick ones.
#[derive(Clone, Debug, PartialEq)]
pub struct Limits {
    /// Files wanted are gathered this long, so that a screenful is one
    /// request.
    pub gather: u64,
    /// Between two requests in a server.
    pub between: u64,
    /// Files waiting to be asked for; the one wanted longest ago goes.
    pub waiting: usize,
    /// Requests a day in a server, but for those someone pressed for.
    pub a_day: u32,
    /// How long after nobody had it we ask again by ourselves.
    pub again: u64,
    /// No answer in this long: nobody has it,
    pub nobody: u64,
    /// or in this long after someone said it was coming.
    pub coming: u64,
    /// An answer that comes later still counts, and a request is answered,
    /// for this long.
    pub kept: u64,
    /// A request younger than this is answered by the owner and our own
    /// devices at once.
    pub young: u64,
    /// The others leave them this head start,
    pub head: u64,
    /// and then wait a random time of up to this ([`wait`]).
    pub spread: u64,
    /// Those whose file is said to be coming hold back this long.
    pub hold: u64,
    /// More than this to upload is announced first,
    pub announce: u64,
    /// and so are more files than this: Signal may take only one each 10 s
    /// (docs/design/bridges.md, No room on Signal's servers), and nobody
    /// has those we hear nothing of for `nobody`.
    pub announce_files: usize,
    /// Between two uploads for others,
    pub rest: u64,
    /// and between two messages with what's up.
    pub tell: u64,
    /// The part of a day's allowance that one member may have: 100 MB of
    /// the 250 ([`SHARE_A_DAY`]).
    pub for_one: f64,
    /// Our phone: a first word, and the word that it's under way.
    pub phone: u64,
    pub phone_busy: u64,
    /// No word from it in this long: the members too.
    pub phone_first: u64,
    /// Between the first bytes fetched of two files from before this.
    pub look: u64,
    /// Between two new files fetched ahead of being looked at,
    pub ahead: u64,
    /// and after which it goes on when the disk was full or the file
    /// servers out of reach.
    pub ahead_rest: u64,
    /// How much of the disk they leave free ([`FLOOR`]).
    pub floor: u64,
}

impl Default for Limits {
    fn default() -> Self {
        const S: u64 = 1000;
        const MIN: u64 = 60 * S;
        Limits {
            gather: 3 * S,
            between: 30 * S,
            waiting: 200,
            a_day: 20,
            again: DAY,
            nobody: 3 * MIN,
            coming: 10 * MIN,
            kept: 7 * DAY,
            young: MIN,
            head: 3 * S,
            spread: 30 * S,
            hold: 3 * MIN,
            announce: 1 << 20,
            announce_files: 5,
            rest: 3 * S,
            tell: 10 * S,
            for_one: 0.4,
            phone: 30 * S,
            phone_busy: 2 * MIN,
            phone_first: 10 * S,
            look: 5 * S,
            ahead: S / 2,
            ahead_rest: 10 * MIN,
            floor: FLOOR,
        }
    }
}

/// New files stop coming by themselves where less of a computer's disk than
/// this would be left: what an update of the system or a day's work needs.
pub const FLOOR: u64 = 10_000_000_000;

/// A day's uploads for others, unless whoever runs this says otherwise.
pub const SHARE_A_DAY: u64 = 250_000_000;

/// How long one of `n` members waits before answering, at most `spread`;
/// `u` is its own random number in 0..1. Exponential, cut off: most draw a
/// wait near the end and a few an early one, so that whoever's first is
/// heard before the next has started, however many have the file (RFC
/// 5740's backoff, 5.1, with λ = ln n + 1).
pub fn wait(n: usize, spread: u64, u: f64) -> u64 {
    let l = (n.max(1) as f64).ln() + 1.0;
    let t = (1.0 + (l.exp() - 1.0) * u.clamp(0.0, 1.0)).ln() / l;
    (spread as f64 * t) as u64
}

/// How a file that Signal no longer has stands here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Nobody was asked: too many were today, or only the phone can be.
    NotAsked { phone_only: bool },
    AskingMembers,
    AskingPhone,
    /// Someone's place for it is being fetched from.
    Coming,
    /// Asked, and nobody had it: the members, or the phone alone.
    Nobody { phone_only: bool },
}

/// What the box of such a file says, the same in every app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgainView {
    pub text: String,
    /// The button that asks (`Client::ask_for_file`); None while it's
    /// being asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub button: Option<String>,
    /// Draw it as under way.
    pub asking: bool,
}

pub fn words(s: Standing) -> AgainView {
    let (text, button) = match s {
        Standing::AskingMembers => (tr!("Signal no longer has this. Asking members for it…", in "where a photo or file would be"), None),
        Standing::AskingPhone => (tr!("Signal no longer has this. Asking your phone for it…", in "where a photo or file would be"), None),
        Standing::Coming => (tr!("Signal no longer has this. Someone has sent it again…", in "where a photo or file would be: it's being downloaded"), None),
        Standing::NotAsked { phone_only: true } => (tr!("Signal no longer has this.", in "where a photo or file would be"), Some(tr!("Ask My Phone", in "a button: have your own phone send the photo or file again"))),
        Standing::NotAsked { phone_only: false } => (tr!("Signal no longer has this.", in "where a photo or file would be"), Some(tr!("Ask for It", in "a button: ask others for a photo or file"))),
        Standing::Nobody { phone_only: true } => (tr!("Signal no longer has this, and your phone didn't send it.", in "where a photo or file would be"), Some(tr!("Ask Again", in "a button: ask for a photo or file again"))),
        Standing::Nobody { phone_only: false } => (tr!("Nobody we asked still has this.", in "where a photo or file would be"), Some(tr!("Ask Again", in "a button: ask for a photo or file again"))),
    };
    AgainView { text: text.into(), button: button.map(Into::into), asking: matches!(s, Standing::AskingMembers | Standing::AskingPhone | Standing::Coming) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_stays_on_the_file_servers() {
        let good = "2/second_-9=/1767225600000";
        assert_eq!(Place::read(good), Some(Place { cdn: 2, key: "second_-9=".into(), uploaded: 1_767_225_600_000 }));
        assert_eq!(Place::read(good).unwrap().to_string(), good);
        for bad in ["", "3", "3/a", "3/a/1/2", "3//1", "3/../profiles/x/1", "3/a%2Fb/1", "3/a?b/1", "3/a b/1", "1/a/1", "9/a/1", "3/a/soon", "3/a/-1"] {
            assert_eq!(Place::read(bad), None, "{bad}");
        }
        assert_eq!(Place::read(&format!("3/{}/1", "a".repeat(LONGEST_KEY + 1))), None);
    }

    #[test]
    fn a_name_says_nothing_and_changes_with_each_request() {
        let (a, b) = ([7; 32], [8; 32]);
        assert_eq!(name("r1", &a), name("r1", &a));
        assert_ne!(name("r1", &a), name("r2", &a));
        assert_ne!(name("r1", &a), name("r1", &b));
        assert_eq!(name("r1", &a).len(), NAME);
    }

    #[test]
    fn only_the_asker_reads_the_places() {
        let found = vec![Found { n: 3, place: "here".into() }];
        let (secret, public) = crate::history::new_key().unwrap();
        let (key, data) = seal(&public, "r1", &found).unwrap();
        assert_eq!(open(&secret, &key, "r1", &data).unwrap(), found);
        assert!(open(&secret, &key, "r2", &data).is_err());
        assert!(open(&crate::history::new_key().unwrap().0, &key, "r1", &data).is_err());
        // Nor is it a history answer's key.
        assert!(crate::history::open(&secret, &key, "r1", data.as_bytes()).is_err());
    }

    /// Anyone in the group may have written it.
    #[test]
    fn an_answer_is_cut_to_what_it_may_say() {
        let f = |n, place: &str| Found { n, place: place.into() };
        let long = "x".repeat(LONGEST_PLACE + 1);
        let json = serde_json::to_vec(&[f(1, "a"), f(1, "b"), f(50, "c"), f(2, ""), f(3, &long), f(4, "d")]).unwrap();
        assert_eq!(read(&json).unwrap(), vec![f(1, "a"), f(4, "d")]);
        assert!(read(b"{}").is_err());
    }

    #[test]
    fn a_seal_survives_being_written() {
        let s = Seal { iv: [9; 16], padded: 70_000 };
        assert_eq!(Seal::from_bytes(&s.to_bytes()), Some(s));
        assert_eq!(Seal::from_bytes(&[1; 19]), None);
    }

    /// Of however many have it, the first comes early and next to nobody
    /// else before they've been heard (half a second).
    #[test]
    fn whoever_is_first_is_nearly_alone() {
        let mut x = 1u64;
        let mut random = || {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (x >> 11) as f64 / (1u64 << 53) as f64
        };
        for n in [1, 2, 10, 100, 1000] {
            let (mut first, mut too) = (0, 0);
            for _ in 0..200 {
                let mut all: Vec<u64> = (0..n).map(|_| wait(n, 30_000, random())).collect();
                all.sort();
                assert!(*all.last().unwrap() <= 30_000);
                first += all[0];
                too += all[1..].iter().filter(|w| **w < all[0] + 500).count();
            }
            assert!(first / 200 < 20_000, "{n}: the first after {} ms", first / 200);
            assert!(too as f64 / 200.0 < 1.0, "{n}: {} more each time", too as f64 / 200.0);
        }
    }
}
