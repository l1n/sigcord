//! guild-admind: a headless admin for signal-guilds servers.
//!
//! Signal groups can only be changed by their admins, so role changes,
//! invites and kicks made from phones (which can't change groups) wait for an
//! admin's client to come online. Run this on an always-on machine with an
//! admin account linked through signal-cli and it carries them out at once.
//!
//!     guild-admind [--account +15551234567] [--config DIR] [--data DIR] [--interval SECS] [--bridge]
//!                  [--webhooks 127.0.0.1:8787 --public-url https://hooks.example.org]
//!
//! With `--webhooks` it also hosts incoming webhooks (Discord-style
//! `POST {public-url}/api/webhooks/{id}/{token}`), for webhooks a server's
//! managers create with this account as host. Serve it behind a TLS proxy.
//!
//! With `--command NAME=PROGRAM` (and optionally `--describe NAME=TEXT`,
//! `--usage NAME=TEXT`), repeated, it's a bot: it registers `/NAME` in every
//! server where this account has manage_webhooks, and answers each use with
//! what PROGRAM prints, given the use as JSON on stdin. `--kind NAME=message`
//! or `--kind NAME=user` puts it in messages' or members' Apps menus instead
//! of the box's autocomplete. PROGRAM can print JSON instead of text, for
//! buttons, select menus, or `"ephemeral": true` to answer only the person
//! who asked (see bot.rs).
//!
//! For Discord's App Directory, `--listing TEXT` keeps a listing of the bot
//! (its name, TEXT and its commands) posted in the directory channels it can
//! see. `--accept-apps` joins the servers that people add it to (they send
//! it their invite link from the listing), at most one every 30 seconds.
//! Their app gives it the Apps role, so it can register its commands there.
//! With `--anywhere` it also answers its chat commands in 1:1 chats, and its
//! listing says so: people can then install it for themselves (Discord's
//! user-installed apps) and use it in any chat. Their app sends it the use
//! 1:1 and posts its answer where they typed it. Buttons and forms need a
//! server, so there it answers with text.
//!
//! `--activity NAME=URL` (any number, up to 10) lists an activity:
//! Discord's apps that run inside a call. Here it's a web page of the
//! app's own. Someone in a call picks it, and their app posts a line with
//! a fresh session link (`?instance=…`). Everyone who opens that link is in
//! the same session; the page gets only that id.
//!
//! `--bridge` (with `--data DIR`) makes this the sigcord half of Fletcher's
//! Discord bridge: Fletcher runs it as a child and speaks JSON lines on its
//! stdin and stdout (see bridge/mod.rs); logs go to stderr. It stops when
//! stdin closes, or (as in every mode) on SIGINT or SIGTERM: it saves,
//! stops signal-cli and exits, whether or not stdin is still open. Use an
//! account of the bridge's own, never a person's.
//!
//! `--upload-check [FILE]` (with `--account` and `--config`) tries on the real
//! account what the bridge does with copied messages' files: it uploads FILE
//! (or a picture it makes up) to Signal's servers, downloads it through its
//! pointer as an app does, and says "same" and how long it took. Nobody gets
//! it. It reads only the account's login, so the bridge can be running.
//!
//! `--devbot` (with `--data DIR`) also lets `./dev bot` on the developer's
//! Mac use this account, which it shares: a control socket in DIR for its
//! few actions (`guild-admind ctl --data DIR REQUEST` asks it), and the
//! debug logs testers send kept in DIR/debug-logs (see devbot/mod.rs).
//! With `DIR/ios-signup.json` it also takes iPhone sign-ups for Ad Hoc
//! builds (devbot/signup/).
//!
//! `guild-admind ios-sync` runs on the developer's Mac, not the server:
//! `./dev ios-adhoc sync` (see iossync/mod.rs).

mod avatar;
mod bot;
mod bridge;
mod devbot;
mod http;
mod iossync;
mod notice;
mod upload_check;

use guild_core::client::{Client, ClientOptions};
use guild_core::{Backend, Change, ServerId};
use guild_signalcli::uploads::{Pace, Servers, Uploader};
use guild_signalcli::{SignalCliBackend, SignalCliOptions};
use std::sync::Arc;
use std::time::Duration;

/// How long, once stopped, the runtime waits for blocking work still going
/// (a write to a stdout pipe nobody reads, say) before we exit anyway.
const STOP_GRACE: Duration = Duration::from_secs(5);

/// How long, once stopped, the bridge has to finish what Fletcher asked for.
const FINISH: Duration = Duration::from_secs(10);

fn main() -> anyhow::Result<()> {
    let rt = tokio::runtime::Runtime::new()?;
    let r = rt.block_on(run());
    // Dropping the runtime instead would wait for that work for ever, and
    // whoever runs us (Fletcher) only sees us gone when the process ends.
    rt.shutdown_timeout(STOP_GRACE);
    r
}

async fn run() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("ctl") {
        std::process::exit(devbot::ctl(&args[2..]));
    }
    if args.get(1).map(String::as_str) == Some("ios-sync") {
        std::process::exit(iossync::cli(&args[2..]).await);
    }
    let bridging = args.iter().any(|a| a == "--bridge");
    // With --bridge, stdout carries the JSON lines.
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with_writer(std::io::stderr)
        .init();
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let mut opts = SignalCliOptions::default();
    opts.account = get("--account");
    opts.config_dir = get("--config").map(Into::into);
    opts.unpack = get("--data").map(|d| std::path::Path::new(&d).join("signal-cli-tmp"));
    anyhow::ensure!(!bridging || get("--data").is_some(), "--bridge needs --data DIR: what it bridged where has to outlive it");
    // The codes that let a guild into a server come 1:1 (bridge/attach.rs).
    opts.direct = bridging;
    let devbot = args.iter().any(|a| a == "--devbot");
    anyhow::ensure!(!devbot || get("--data").is_some(), "--devbot needs --data DIR: its socket and the debug logs live there");
    let data: std::path::PathBuf = get("--data").map(Into::into).unwrap_or_else(|| std::env::temp_dir().join("guild-admind"));
    if let Some(i) = args.iter().position(|a| a == "--upload-check") {
        let file = args.get(i + 1).filter(|a| !a.starts_with("--")).map(std::path::PathBuf::from);
        let took = upload_check::check(Servers::signal(), opts.config_dir, opts.account.as_deref(), file.as_deref()).await;
        println!("same, in {:.1} s", took.map_err(|e| anyhow::anyhow!(e))?.as_secs_f64());
        return Ok(());
    }
    let interval = Duration::from_secs(get("--interval").and_then(|s| s.parse().ok()).unwrap_or(300));
    let webhooks = match (get("--webhooks"), get("--public-url")) {
        (Some(addr), Some(url)) => Some((addr, url)),
        (None, None) => None,
        _ => anyhow::bail!("--webhooks and --public-url go together"),
    };

    let bot = bot::Bot::from_args(&args)?;
    let listing = get("--listing");
    anyhow::ensure!(listing.is_none() || !bot.commands.is_empty() || !bot.activities.is_empty(), "--listing is for a bot: give it --command or --activity too");
    let accept_apps = args.iter().any(|a| a == "--accept-apps");

    // Opened first: a second copy (Fletcher handing over to a new
    // process) waits here rather than fighting over the account.
    let store = if bridging {
        std::fs::create_dir_all(&data)?;
        let path = data.join("bridge.redb");
        let mut tries = 0;
        loop {
            match bridge::store::Store::open(&path) {
                Ok(s) => break Some(s),
                Err(e) if tries < 60 => {
                    tries += 1;
                    tracing::info!("waiting for the bridge's data ({e})");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                Err(e) => anyhow::bail!("{e}"),
            }
        }
    } else {
        None
    };

    let config = opts.config_dir.clone();
    // Of a person's own signal-cli we delete nothing.
    if let Some(store) = &store {
        opts.received = bridge::later::received(config.as_deref(), store).await;
        opts.also_read = devbot.then_some(|env| devbot::logs::debug_log(env).is_some());
    }
    let received = opts.received.clone();
    let backend = Arc::new(SignalCliBackend::start(opts).await?);
    tracing::info!("running as {} ({})", backend.number(), backend.me());
    // Up once signal-cli is: a socket that answers means we hold the account.
    // The bridge answers the socket's ops on its own servers once it's up.
    let own = devbot::Late::default();
    let _devbot = if devbot {
        std::fs::create_dir_all(&data)?;
        Some(devbot::start(backend.clone(), &data, own.clone())?)
    } else {
        None
    };
    let room = backend.room();
    // For copied messages' files, and for those that members ask for again:
    // old files both, so they leave room for the live messages'.
    let uploads = bridging.then(|| Uploader::new(Servers::signal(), config, backend.me(), Pace::default()));
    let uploads = uploads.and_then(|u| u.map_err(|e| tracing::warn!("copied messages' files go as links: {e}")).ok()).map(|u| Arc::new(u.beside(room.clone())));
    if let Some(up) = &uploads {
        backend.upload_with(up.clone());
    }
    let (tap_tx, tap_rx) = tokio::sync::mpsc::unbounded_channel();
    let backend: Arc<dyn Backend> = if bridging { Arc::new(bridge::tap::Tap::new(backend, tap_tx)) } else { backend };
    let client = Client::start(
        backend,
        ClientOptions { data_dir: Some(data.clone()), admin_reconcile_delay: Duration::from_secs(2), share_a_day: if bridging { bridge::SHARE_A_DAY } else { guild_core::files_again::SHARE_A_DAY }, ..Default::default() },
    )
    .await;
    // Nobody reads through a daemon, so no age gate holds what it posts
    // (webhooks, bots) in age-restricted channels, Discord's NSFW ones
    // bridged among them: core refuses posts behind the gate.
    client.confirm_age();
    // From here on SIGINT and SIGTERM stop us through `client.shutdown()`,
    // which saves. Until now they end us at once: what's wanted while we
    // wait for the bridge's data or signal-cli, and nothing is lost (the
    // client's loops only start at the end of `Client::start`).
    let stop = stop_signal()?;
    tokio::pin!(stop);

    let mut bridge_up = None;
    let mut bridging_done = match store {
        Some(store) => {
            let (out_tx, out_rx) = tokio::sync::mpsc::unbounded_channel();
            let b = Arc::new(bridge::Bridge::new(client.clone(), store, out_tx, data.join("outbox"), uploads, received).map_err(|e| anyhow::anyhow!(e))?);
            let _ = own.set(b.clone());
            bridge_up = Some(b.clone());
            Some(tokio::spawn(bridge::run(b, out_rx, tap_rx)))
        }
        None => None,
    };

    if let Some((addr, url)) = webhooks {
        let listener = tokio::net::TcpListener::bind(&addr).await?;
        client.host_webhooks(&url).await.map_err(|e| anyhow::anyhow!("{e}"))?;
        tracing::info!("hosting webhooks on {addr} as {url}");
        tokio::spawn(http::serve(listener, client.clone(), std::sync::Arc::new(avatar::Pictures::default())));
    }

    if !bot.commands.is_empty() || !bot.activities.is_empty() {
        bot.register(&client).await;
    }
    if !bot.commands.is_empty() {
        tokio::spawn(bot.clone().run(client.clone()));
    }
    if accept_apps {
        tokio::spawn(bot::accept_apps(client.clone()));
    }
    if let Some(text) = &listing {
        bot.list(&client, text).await;
    }

    let mut changes = client.subscribe();
    let mut tick = tokio::time::interval(interval);
    tracing::info!("up; SIGINT or SIGTERM stops it");
    loop {
        tokio::select! {
            c = changes.recv() => match c {
                Ok(Change::Notice { text }) => tracing::warn!("a notice: {}", notice::kind(&text)),
                Ok(Change::Connection { connected }) => tracing::info!("connected: {connected}"),
                Ok(_) => {}
                Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => tracing::debug!("skipped {n} changes"),
                Err(_) => break,
            },
            _ = tick.tick() => {
                let sweep = async {
                    if !bot.commands.is_empty() {
                        bot.register(&client).await;
                    }
                    if let Some(text) = &listing {
                        bot.list(&client, text).await;
                    }
                    // Periodic sweep in case an event was missed.
                    for s in client.servers().into_iter().filter(|s| s.id != guild_core::HOME) {
                        let sid = ServerId(s.id.clone());
                        match client.reconcile(&sid).await {
                            Ok(plan) if !plan.blocked.is_empty() => tracing::warn!("server {}: blocked: {:?}", s.id, plan.blocked),
                            Ok(_) => {}
                            Err(e) => tracing::warn!("server {}: reconcile failed: {e}", s.id),
                        }
                    }
                };
                // A stop doesn't wait out a sweep: each reconcile can wait
                // on signal-cli, and the next run's sweep finishes what
                // this one left.
                tokio::select! {
                    _ = sweep => {}
                    why = &mut stop => {
                        tracing::info!("{why}: stopping");
                        break;
                    }
                }
            }
            _ = async { bridging_done.as_mut().unwrap().await }, if bridging_done.is_some() => break,
            why = &mut stop => {
                tracing::info!("{why}: stopping");
                break;
            }
        }
    }
    // What waits for Signal to have room goes without its files, or not.
    room.close();
    if let Some(b) = bridge_up {
        b.finish(FINISH).await;
    }
    client.shutdown();
    tracing::info!("saved; exiting");
    Ok(())
}

/// SIGINT or SIGTERM, whichever comes first: Ctrl-C, or Fletcher, systemd
/// or kill stopping us. Made once and polled from then on, since tokio
/// drops a signal that comes while nothing listens for it: a fresh
/// `ctrl_c()` each time round the loop lost one sent during a sweep.
fn stop_signal() -> std::io::Result<impl std::future::Future<Output = &'static str>> {
    use tokio::signal::unix::{signal, SignalKind};
    let mut int = signal(SignalKind::interrupt())?;
    let mut term = signal(SignalKind::terminate())?;
    Ok(async move {
        tokio::select! {
            _ = int.recv() => "SIGINT",
            _ = term.recv() => "SIGTERM",
        }
    })
}
