//! On a private D-Bus: first with nobody there, then a stand-in Secret
//! Service that can be locked and whose question can be refused. A real
//! one is tried with SG_REAL_SECRET_SERVICE (a_real_secret_service).

use super::*;
use std::collections::HashMap;
use std::io::BufRead;
use std::sync::{Arc, Mutex};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Type, Value};
use zbus::{interface, object_server::SignalEmitter, ObjectServer};

#[derive(Default)]
struct World {
    locked: bool,
    refuses: bool,
    items: HashMap<u32, (HashMap<String, String>, Vec<u8>)>,
    next: u32,
}
type W = Arc<Mutex<World>>;

const DEFAULT: &str = "/org/freedesktop/secrets/collection/login";
fn path(s: &str) -> OwnedObjectPath {
    ObjectPath::try_from(s.to_string()).unwrap().into()
}

#[derive(serde::Serialize, serde::Deserialize, Type)]
struct Secret(OwnedObjectPath, Vec<u8>, Vec<u8>, String);

struct Service(W);
#[interface(name = "org.freedesktop.Secret.Service")]
impl Service {
    async fn open_session(&self, algorithm: &str, _input: Value<'_>) -> zbus::fdo::Result<(OwnedValue, OwnedObjectPath)> {
        if algorithm != "plain" {
            return Err(zbus::fdo::Error::NotSupported("only plain".into()));
        }
        Ok((Value::from("").try_to_owned().unwrap(), path("/org/freedesktop/secrets/session/1")))
    }
    async fn read_alias(&self, name: &str) -> OwnedObjectPath {
        assert_eq!(name, "default", "never the session's keyring");
        path(DEFAULT)
    }
    async fn unlock(&self, _what: Vec<OwnedObjectPath>) -> (Vec<OwnedObjectPath>, OwnedObjectPath) {
        (vec![], path("/org/freedesktop/secrets/prompt/1"))
    }
}

struct Prompt(W);
#[interface(name = "org.freedesktop.Secret.Prompt")]
impl Prompt {
    async fn prompt(&self, _window: &str, #[zbus(signal_emitter)] e: SignalEmitter<'_>) -> zbus::fdo::Result<()> {
        let refuses = {
            let mut w = self.0.lock().unwrap();
            w.locked = w.refuses;
            w.refuses
        };
        Self::completed(&e, refuses, Value::from(Vec::<ObjectPath>::new())).await?;
        Ok(())
    }
    #[zbus(signal)]
    async fn completed(e: &SignalEmitter<'_>, dismissed: bool, result: Value<'_>) -> zbus::Result<()>;
}

struct Collection(W);
#[interface(name = "org.freedesktop.Secret.Collection")]
impl Collection {
    #[zbus(property)]
    async fn locked(&self) -> bool {
        self.0.lock().unwrap().locked
    }
    async fn search_items(&self, attributes: HashMap<String, String>) -> Vec<OwnedObjectPath> {
        let w = self.0.lock().unwrap();
        w.items.iter().filter(|(_, (a, _))| attributes.iter().all(|(k, v)| a.get(k) == Some(v))).map(|(n, _)| path(&format!("{DEFAULT}/{n}"))).collect()
    }
    async fn create_item(&self, properties: HashMap<String, OwnedValue>, secret: Secret, replace: bool, #[zbus(object_server)] server: &ObjectServer) -> zbus::fdo::Result<(OwnedObjectPath, OwnedObjectPath)> {
        let attrs: HashMap<String, String> = properties["org.freedesktop.Secret.Item.Attributes"].try_clone().unwrap().try_into().unwrap();
        let n = {
            let mut w = self.0.lock().unwrap();
            assert!(replace);
            w.items.retain(|_, (a, _)| {
                // Ours alone are replaced; what oo7 adds is the schema.
                a.get("name") != attrs.get("name")
            });
            w.next += 1;
            let n = w.next;
            w.items.insert(n, (attrs, secret.2));
            n
        };
        server.at(format!("{DEFAULT}/{n}"), Item(self.0.clone(), n)).await?;
        Ok((path(&format!("{DEFAULT}/{n}")), path("/")))
    }
}

struct Item(W, u32);
#[interface(name = "org.freedesktop.Secret.Item")]
impl Item {
    #[zbus(property)]
    async fn locked(&self) -> bool {
        self.0.lock().unwrap().locked
    }
    async fn get_secret(&self, session: OwnedObjectPath) -> Secret {
        Secret(session, vec![], self.0.lock().unwrap().items[&self.1].1.clone(), "text/plain".into())
    }
    async fn delete(&self) -> OwnedObjectPath {
        self.0.lock().unwrap().items.remove(&self.1);
        path("/")
    }
}

/// A bus of our own, gone with it.
struct Bus(std::process::Child);
impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_keyring_keeps_a_secret() {
    // No bus at all.
    std::env::set_var("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nowhere/bus");
    assert_eq!(SecretService.load("a"), Err(Trouble::NoKeyStore));
    // One with no Secret Service (nor any it could start).
    let conf = std::env::temp_dir().join(format!("sg-secrets-{}.conf", std::process::id()));
    std::fs::write(&conf, "<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen><policy context=\"default\"><allow send_destination=\"*\" eavesdrop=\"true\"/><allow eavesdrop=\"true\"/><allow own=\"*\"/></policy></busconfig>").unwrap();
    let mut bus = std::process::Command::new("dbus-daemon").arg("--config-file").arg(&conf).args(["--nofork", "--print-address"]).stdout(std::process::Stdio::piped()).spawn().unwrap();
    let mut address = String::new();
    std::io::BufReader::new(bus.stdout.take().unwrap()).read_line(&mut address).unwrap();
    let _bus = Bus(bus);
    std::env::set_var("DBUS_SESSION_BUS_ADDRESS", address.trim());
    assert_eq!(SecretService.store("a", b"x"), Err(Trouble::NoKeyStore));

    let w = W::default();
    let _service = zbus::blocking::connection::Builder::session()
        .unwrap()
        .serve_at("/org/freedesktop/secrets", Service(w.clone()))
        .unwrap()
        .serve_at(DEFAULT, Collection(w.clone()))
        .unwrap()
        .serve_at("/org/freedesktop/secrets/prompt/1", Prompt(w.clone()))
        .unwrap()
        .name("org.freedesktop.secrets")
        .unwrap()
        .build()
        .unwrap();
    crate::try_out(&SecretService).unwrap();
    SecretService.store("a", b"made up").unwrap();
    // Locked, and the person closes the question; then they answer it.
    {
        let mut w = w.lock().unwrap();
        (w.locked, w.refuses) = (true, true);
    }
    assert_eq!(SecretService.load("a"), Err(Trouble::Refused));
    w.lock().unwrap().refuses = false;
    assert_eq!(SecretService.load("a"), Ok(Some(b"made up".to_vec())));
    let _ = std::fs::remove_file(&conf);
}

/// Against whatever serves the session bus it's started on.
#[test]
#[ignore = "by hand: needs a Secret Service on a bus of its own"]
fn a_real_secret_service() {
    assert_eq!(std::env::var("SG_REAL_SECRET_SERVICE").as_deref(), Ok("private"), "never the person's own keyring");
    crate::try_out(&SecretService).unwrap();
}
