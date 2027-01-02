//! The account's login for Signal's server, from signal-cli's own files:
//! the username and password it logs in with itself. Nothing else is taken
//! from them, nothing is ever written to them, and neither is ever logged
//! (so no `Debug`, and the errors name only the file).

use guild_core_signal::ids::Aci;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// signal-cli writes its account file over in place, so one read meanwhile
/// is half old: looked at again after this, this many times.
const TORN: (Duration, u32) = (Duration::from_millis(200), 10);

pub struct Login {
    pub user: String,
    pub password: String,
}

/// `data/accounts.json`: which file is whose.
#[derive(Deserialize)]
struct Accounts {
    accounts: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    path: String,
    #[serde(default)]
    environment: Option<String>,
    #[serde(default)]
    number: Option<String>,
    #[serde(default)]
    uuid: Option<String>,
}

impl Entry {
    /// On Signal itself, not its servers for testing.
    fn real(&self) -> bool {
        self.environment.as_deref() != Some("staging")
    }
}

/// An account's file, as far as we read it (it has the account's private
/// keys too, which serde passes over).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Account {
    password: String,
    #[serde(default)]
    device_id: Option<u32>,
    #[serde(default)]
    aci_account_data: Option<Ids>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Ids {
    #[serde(default)]
    service_id: Option<String>,
}

/// Where signal-cli keeps its accounts if it isn't told.
fn default_dir() -> Option<PathBuf> {
    let data = std::env::var_os("XDG_DATA_HOME").filter(|d| !d.is_empty()).map(PathBuf::from);
    Some(data.or_else(|| Some(std::env::home_dir()?.join(".local/share")))?.join("signal-cli"))
}

/// signal-cli's folder: `config`, or its default.
pub(crate) fn folder(config: Option<&Path>) -> io::Result<PathBuf> {
    config.map(Path::to_path_buf).or_else(default_dir).ok_or_else(|| io::Error::other("signal-cli's folder isn't known"))
}

/// The accounts in the signal-cli folder `config` (signal-cli's own default
/// if None), and the folder their files are in.
async fn accounts(config: Option<&Path>) -> io::Result<(Vec<Entry>, PathBuf)> {
    let dir = folder(config)?.join("data");
    let all: Accounts = json(dir.join("accounts.json")).await?;
    Ok((all.accounts.into_iter().filter(Entry::real).collect(), dir))
}

/// How many accounts the signal-cli folder `config` has, those on Signal's
/// servers for testing too.
pub(crate) async fn accounts_in(config: Option<&Path>) -> io::Result<usize> {
    let all: Accounts = json(folder(config)?.join("data/accounts.json")).await?;
    Ok(all.accounts.len())
}

fn no_account() -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, "signal-cli has no such account")
}

/// Whose the account `number` is, or the only account there.
pub async fn aci_of(config: Option<&Path>, number: Option<&str>) -> io::Result<Aci> {
    let (all, _) = accounts(config).await?;
    let mut ours = all.into_iter().filter(|a| number.is_none() || a.number.as_deref() == number);
    match (ours.next().and_then(|a| a.uuid), ours.next()) {
        (Some(aci), None) => Ok(Aci(aci)),
        _ => Err(no_account()),
    }
}

/// `me`'s login, from the signal-cli folder `config`.
pub async fn read(config: Option<&Path>, me: &Aci) -> io::Result<Login> {
    let (all, dir) = accounts(config).await?;
    let entry = all.iter().find(|a| a.uuid.as_deref().is_some_and(|u| u.eq_ignore_ascii_case(me.as_str()))).ok_or_else(no_account)?;
    let account: Account = json(dir.join(&entry.path)).await?;
    // The file's own word on whose it is.
    if account.aci_account_data.and_then(|d| d.service_id).is_some_and(|s| !s.eq_ignore_ascii_case(me.as_str())) {
        return Err(io::Error::other("signal-cli's account file is another account's"));
    }
    // As libsignal-service names a linked device (configuration.rs).
    let user = match account.device_id {
        None | Some(1) => me.as_str().to_string(),
        Some(n) => format!("{}.{n}", me.as_str()),
    };
    Ok(Login { user, password: account.password })
}

async fn json<T: DeserializeOwned + Send + 'static>(path: PathBuf) -> io::Result<T> {
    let (wait, times) = TORN;
    for left in (0..times).rev() {
        let path = path.clone();
        let read = tokio::task::spawn_blocking(move || Ok::<_, io::Error>(serde_json::from_reader(BufReader::new(std::fs::File::open(path)?)))).await;
        match read.map_err(io::Error::other)?? {
            Ok(v) => return Ok(v),
            // serde's words can quote what it read.
            Err(_) if left == 0 => break,
            Err(_) => tokio::time::sleep(wait).await,
        }
    }
    Err(io::Error::other("signal-cli's account file can't be read"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "3f6e0e2c-0000-4000-8000-00000000000a";

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sg-login-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("data")).unwrap();
        dir
    }

    fn list(dir: &Path) {
        let list = serde_json::json!({"accounts": [
            {"path": "111111", "environment": "staging", "number": "+15550000001", "uuid": ME},
            {"path": "222222", "environment": "prod", "number": "+15550000002", "uuid": "3f6e0e2c-0000-4000-8000-00000000000b"},
            {"path": "333333", "environment": "prod", "number": "+15550000001", "uuid": ME},
        ], "version": 2});
        std::fs::write(dir.join("data/accounts.json"), list.to_string()).unwrap();
    }

    fn account(device: u32, aci: &str) -> String {
        let pad = "k".repeat(20_000);
        serde_json::json!({"version": 9, "number": "+15550000001", "deviceId": device, "password": "made-up", "aciAccountData": {"serviceId": aci, "identityPrivateKey": pad}}).to_string()
    }

    #[tokio::test]
    async fn logs_in_as_signal_cli_does() {
        let dir = folder("as");
        let me = Aci(ME.into());
        assert!(read(Some(&dir), &me).await.is_err(), "nothing there");
        list(&dir);
        assert_eq!(aci_of(Some(&dir), Some("+15550000001")).await.unwrap(), me);
        assert!(aci_of(Some(&dir), Some("+15550000003")).await.is_err());
        assert!(aci_of(Some(&dir), None).await.is_err(), "which of two?");
        std::fs::write(dir.join("data/333333"), account(1, ME)).unwrap();
        let l = read(Some(&dir), &me).await.ok().unwrap();
        assert_eq!((l.user.as_str(), l.password.as_str()), (ME, "made-up"));
        std::fs::write(dir.join("data/333333"), account(3, ME)).unwrap();
        assert_eq!(read(Some(&dir), &me).await.ok().unwrap().user, format!("{ME}.3"), "a linked device");
        // Someone else's is never used.
        std::fs::write(dir.join("data/333333"), account(1, "3f6e0e2c-0000-4000-8000-00000000000b")).unwrap();
        assert!(read(Some(&dir), &me).await.is_err());
        assert!(read(Some(&dir), &Aci("3f6e0e2c-0000-4000-8000-00000000000c".into())).await.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// signal-cli writes the file in place: one caught half written is
    /// looked at again, and the error says nothing that's in it.
    #[tokio::test]
    async fn waits_out_a_file_being_written() {
        let dir = folder("torn");
        list(&dir);
        let (file, whole) = (dir.join("data/333333"), account(1, ME));
        std::fs::write(&file, &whole[..whole.len() / 2]).unwrap();
        let write = async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            std::fs::write(&file, &whole).unwrap();
        };
        let me = Aci(ME.into());
        let (l, ()) = tokio::join!(read(Some(&dir), &me), write);
        assert_eq!(l.ok().unwrap().password, "made-up");
        std::fs::write(&file, r#"{"password": 5, "deviceId": "made-up"}"#).unwrap();
        let e = read(Some(&dir), &me).await.err().unwrap().to_string();
        assert_eq!(e, "signal-cli's account file can't be read");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
