//! Linux: the Secret Service (GNOME Keyring, KWallet, KeePassXC), or in a
//! sandbox the portal's own, both through oo7. Always the default keyring:
//! the session one is forgotten at logout.
//!
//! Not translated: for the log: people get guild-core-files' at_rest/words.rs.

use guild_core::at_rest::{KeyStore, Trouble};
use oo7::{dbus, Keyring};

pub struct SecretService;

fn trouble(e: oo7::Error) -> Trouble {
    use zbus::Error as Z;
    let nobody = |e: &Z| match e {
        // No session bus, or nothing on it by that name.
        Z::Address(_) | Z::Connection(..) | Z::InputOutput(_) | Z::Handshake(_) => true,
        Z::FDO(e) => matches!(**e, zbus::fdo::Error::ServiceUnknown(_) | zbus::fdo::Error::NameHasNoOwner(_) | zbus::fdo::Error::SpawnFailed(_) | zbus::fdo::Error::SpawnServiceNotFound(_)),
        Z::MethodError(n, ..) => ["org.freedesktop.DBus.Error.ServiceUnknown", "org.freedesktop.DBus.Error.NameHasNoOwner"].contains(&n.as_str()) || n.as_str().starts_with("org.freedesktop.DBus.Error.Spawn"),
        _ => false,
    };
    match &e {
        oo7::Error::DBus(d) => match d {
            dbus::Error::Dismissed => Trouble::Refused,
            dbus::Error::Service(dbus::ServiceError::IsLocked(_)) => Trouble::Locked,
            dbus::Error::ZBus(z) | dbus::Error::Service(dbus::ServiceError::ZBus(z)) if nobody(z) => Trouble::NoKeyStore,
            _ => Trouble::Failed(format!("Secret Service: {e}")),
        },
        oo7::Error::File(_) => Trouble::Failed(format!("the portal's keyring: {e}")),
    }
}

/// Unlocked, which may ask the person (its own question, not ours).
async fn keyring() -> oo7::Result<Keyring> {
    let k = Keyring::new().await?;
    if k.is_locked().await? {
        k.unlock().await?;
    }
    Ok(k)
}

fn named(name: &str) -> [(&'static str, String); 2] {
    [("application", "sigcord".into()), ("name", name.into())]
}

impl KeyStore for SecretService {
    fn load(&self, name: &str) -> Result<Option<Vec<u8>>, Trouble> {
        zbus::block_on(async {
            match keyring().await?.search_items(&named(name)).await?.first() {
                Some(i) => {
                    if i.is_locked().await? {
                        i.unlock().await?;
                    }
                    Ok(Some(i.secret().await?.as_bytes().to_vec()))
                }
                None => Ok(None),
            }
        })
        .map_err(trouble)
    }
    fn store(&self, name: &str, secret: &[u8]) -> Result<(), Trouble> {
        zbus::block_on(async { keyring().await?.create_item("sigcord: the key to your messages", &named(name), secret, true).await }).map_err(trouble)
    }
    fn remove(&self, name: &str) -> Result<(), Trouble> {
        zbus::block_on(async { keyring().await?.delete(&named(name)).await }).map_err(trouble)
    }
}

#[cfg(test)]
#[path = "secret_service_tests.rs"]
mod tests;
