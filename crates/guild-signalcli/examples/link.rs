//! Link this computer to a Signal account through signal-cli.
//!
//!     cargo run -p guild-signalcli --example link -- [--config DIR] [--name NAME] [--url-only]
//!
//! Prints the sgnl:// URL; scan its QR code (e.g. `qrencode -t ansiutf8 URL`)
//! with Signal on your phone: Settings → Linked devices → Link new device.

use guild_signalcli::{list_accounts, LinkSession, SignalCliOptions};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let mut opts = SignalCliOptions::default();
    opts.config_dir = get("--config").map(Into::into);
    let accounts = list_accounts(&opts).await?;
    println!("existing accounts: {accounts:?}");
    let session = LinkSession::start(&opts, &get("--name").unwrap_or_else(|| "signal-guilds".into())).await?;
    println!("{}", session.url());
    if args.iter().any(|a| a == "--url-only") {
        return Ok(());
    }
    let number = session.finish().await?;
    println!("linked as {number}");
    Ok(())
}
