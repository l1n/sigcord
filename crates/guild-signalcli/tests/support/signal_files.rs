//! Signal's servers for a test, on this computer: the chat server's upload
//! form, and both file servers, Google's resumable upload (2) and tus (3),
//! as far as an attachment goes. It checks what Signal would, and can be
//! told what goes wrong next. guild-admind's tests use it too.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use guild_signalcli::uploads::Servers;

/// What the made-up account logs in with.
pub const PASSWORD: &str = "a made-up password";

#[derive(Clone, Debug)]
pub enum Bad {
    /// The form is answered with this status, and this Retry-After.
    Form(u16, Option<u64>),
    /// The file's upload breaks off once this much has arrived.
    Break(usize),
    /// The file's upload is answered with this status, nothing kept.
    File(u16),
}

#[derive(Default)]
pub struct State {
    /// The file server the forms name.
    pub cdn: u32,
    /// Each form given: when, and for how long a file.
    pub forms: Vec<(Instant, u64)>,
    /// Whole files, by their names on the file server.
    pub files: HashMap<String, Vec<u8>>,
    /// What goes wrong, in order.
    pub bad: VecDeque<Bad>,
    /// Each request: its method and what of.
    pub asked: Vec<String>,
    /// What's wrong with what was asked: always empty, in a passing test.
    pub wrong: Vec<String>,
    /// How many requests are being answered at once, and the most so far.
    now: usize,
    pub most: usize,
    partial: HashMap<String, (u64, Vec<u8>)>,
}

pub struct SignalFiles {
    url: String,
    state: Arc<Mutex<State>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for SignalFiles {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Ask {
    method: String,
    path: String,
    headers: HashMap<String, String>,
}

impl Ask {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }

    fn len(&self) -> usize {
        self.header("content-length").and_then(|n| n.parse().ok()).unwrap_or(0)
    }
}

/// A status, headers and a body.
type Answer = (u16, Vec<(&'static str, String)>, Vec<u8>);

impl SignalFiles {
    /// A Signal with file server `cdn`, where `user` has an account.
    pub async fn start(cdn: u32, user: &str) -> SignalFiles {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(Mutex::new(State { cdn, ..Default::default() }));
        let (s, u, login) = (state.clone(), url.clone(), basic(user, PASSWORD));
        let task = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(serve(stream, s.clone(), u.clone(), login.clone()));
            }
        });
        SignalFiles { url, state, task }
    }

    /// Gone: whoever asks now gets no connection. Dropped, it still takes one
    /// until its task has run again, and breaks it off.
    #[allow(dead_code)]
    pub async fn stop(mut self) {
        self.task.abort();
        let _ = (&mut self.task).await;
    }

    pub fn servers(&self) -> Servers {
        // The file servers under folders of their own, so one asked for the
        // other's file hasn't got it.
        Servers { chat: self.url.clone(), cdn2: format!("{}/2", self.url), cdn3: format!("{}/3", self.url) }
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
}

fn basic(user: &str, password: &str) -> String {
    use base64::Engine as _;
    format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}")))
}

/// signal-cli's folder at `dir`, with `aci` its one account.
pub fn signal_cli_folder(dir: &Path, aci: &str) {
    std::fs::create_dir_all(dir.join("data")).unwrap();
    let list = serde_json::json!({"accounts": [{"path": "123456", "environment": "prod", "number": "+15550000001", "uuid": aci}], "version": 2});
    std::fs::write(dir.join("data/accounts.json"), list.to_string()).unwrap();
    let account = serde_json::json!({"version": 9, "number": "+15550000001", "deviceId": 1, "password": PASSWORD, "aciAccountData": {"serviceId": aci}});
    std::fs::write(dir.join("data/123456"), account.to_string()).unwrap();
}

async fn serve(mut stream: TcpStream, state: Arc<Mutex<State>>, url: String, login: String) {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let Ok(b) = stream.read_u8().await else { return };
        head.push(b);
    }
    let head = String::from_utf8(head).unwrap();
    let mut lines = head.lines();
    let mut first = lines.next().unwrap().split(' ');
    let (method, path) = (first.next().unwrap().to_string(), first.next().unwrap().to_string());
    let headers = lines.filter_map(|l| l.split_once(": ")).map(|(k, v)| (k.to_ascii_lowercase(), v.to_string())).collect();
    let ask = Ask { method, path, headers };
    let breaks = {
        let mut s = state.lock().unwrap();
        s.now += 1;
        s.most = s.most.max(s.now);
        match s.bad.front() {
            Some(Bad::Break(n)) if ask.len() > 0 => {
                let n = *n;
                s.bad.pop_front();
                Some(n)
            }
            _ => None,
        }
    };
    let mut body = vec![0; breaks.unwrap_or(ask.len()).min(ask.len())];
    let whole = stream.read_exact(&mut body).await.is_ok();
    let (status, headers, out) = answer(&mut state.lock().unwrap(), &url, &login, &ask, body);
    if whole && breaks.is_none() {
        let mut r = format!("HTTP/1.1 {status} x\r\nConnection: close\r\n");
        if ask.method != "HEAD" {
            r += &format!("Content-Length: {}\r\n", out.len());
        }
        for (k, v) in headers {
            r += &format!("{k}: {v}\r\n");
        }
        let _ = stream.write_all((r + "\r\n").as_bytes()).await;
        let _ = stream.write_all(&out).await;
        let _ = stream.shutdown().await;
    }
    state.lock().unwrap().now -= 1;
}

fn answer(s: &mut State, url: &str, login: &str, ask: &Ask, body: Vec<u8>) -> Answer {
    let none = |status: u16| (status, vec![], vec![]);
    let what = match ask.path.split('/').nth(1) {
        Some("v4") => "form",
        Some("open") => "open",
        _ => "file",
    };
    s.asked.push(format!("{} {what}", ask.method));
    if let Some(len) = ask.path.strip_prefix("/v4/attachments/form/upload?uploadLength=") {
        if ask.method != "GET" || ask.header("authorization") != Some(login) {
            return none(401);
        }
        let len: u64 = len.parse().unwrap();
        if let Some(Bad::Form(status, wait)) = s.bad.front().cloned() {
            s.bad.pop_front();
            return (status, wait.map(|w| ("Retry-After", w.to_string())).into_iter().collect(), vec![]);
        }
        // AttachmentControllerV4: global.attachments.maxBytes.
        if len > 100 << 20 {
            return none(413);
        }
        s.forms.push((Instant::now(), len));
        // A name Signal makes at random.
        let key = format!("made-up-{}", s.forms.len());
        s.partial.insert(key.clone(), (len, vec![]));
        let form = serde_json::json!({"cdn": s.cdn, "key": key, "headers": {"x-made-up": key}, "signedUploadLocation": format!("{url}/open/{key}?signature=made-up")});
        return (200, vec![("Content-Type", "application/json".into())], form.to_string().into_bytes());
    }
    // The file servers get no login of ours.
    if ask.header("authorization").is_some() {
        s.wrong.push(format!("a login went to the file server ({} {what})", ask.method));
    }
    let (path, query) = ask.path.split_once('?').unwrap_or((&ask.path, ""));
    let key = path.rsplit('/').next().unwrap().to_string();
    if ask.method == "GET" {
        let ours = path == format!("/{}/attachments/{key}", s.cdn);
        return match s.files.get(&key).filter(|_| ours) {
            Some(f) => (200, vec![], f.clone()),
            None => none(404),
        };
    }
    let (cdn, form_headers) = (s.cdn, ask.header("x-made-up") == Some(key.as_str()));
    if what == "open" {
        let right = match cdn {
            2 => ask.header("content-type") == Some("application/octet-stream"),
            _ => ask.header("upload-defer-length") == Some("1") && ask.header("tus-resumable") == Some("1.0.0"),
        };
        if ask.method != "POST" || !right || !form_headers || ask.header("content-length") != Some("0") {
            return none(400);
        }
        // Google names itself, not the address we know it by.
        return (201, vec![("Location", format!("https://elsewhere.example/up/{key}?upload_id=made-up"))], vec![]);
    }
    if let Some(Bad::File(status)) = s.bad.front().cloned().filter(|_| !body.is_empty()) {
        s.bad.pop_front();
        return none(status);
    }
    if path != format!("/{cdn}/up/{key}") && path != format!("/up/{key}") {
        return none(404);
    }
    let Some((len, mut got)) = s.partial.remove(&key) else { return none(404) };
    let out = match (cdn, ask.method.as_str()) {
        (2, "PUT") if query == "upload_id=made-up" => {
            let range = ask.header("content-range");
            if range == Some(&format!("bytes */{len}")) {
                // How far is it?
            } else if got.is_empty() && range.is_none() || range == Some(&format!("bytes {}-{}/{len}", got.len(), len - 1)) {
                got.extend(body);
            } else {
                s.wrong.push("a piece out of place".into());
            }
            match got.len() as u64 {
                n if n == len => none(200),
                0 => none(308),
                n => (308, vec![("Range", format!("bytes=0-{}", n - 1))], vec![]),
            }
        }
        (3, m @ ("HEAD" | "PATCH")) if form_headers && ask.header("tus-resumable") == Some("1.0.0") => {
            if m == "PATCH" {
                if ask.header("upload-offset") != Some(&got.len().to_string()) || ask.header("upload-length") != Some(&len.to_string()) || ask.header("content-type") != Some("application/offset+octet-stream") {
                    s.wrong.push("a piece out of place".into());
                }
                got.extend(body);
            }
            (if m == "HEAD" { 200 } else { 204 }, vec![("Upload-Offset", got.len().to_string())], vec![])
        }
        _ => none(400),
    };
    if got.len() as u64 > len {
        s.wrong.push("more than the form was for".into());
    }
    if got.len() as u64 == len {
        s.files.insert(key.clone(), got.clone());
    }
    s.partial.insert(key, (len, got));
    out
}
