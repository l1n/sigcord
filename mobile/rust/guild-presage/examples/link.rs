//! Link this machine as a secondary Signal device (or reuse an earlier link),
//! then list groups and print every backend event.
//!
//!   cargo run -p guild-presage --example link -- [store.db] [device name]
//!
//! Scan the QR code with Signal on your phone: Settings > Linked devices.
//! `RUST_LOG=guild_presage=debug,presage=debug` for more detail.

use guild_core::backend::Backend;
use guild_presage::PresageBackend;
use std::path::PathBuf;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "guild_presage=info".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    let mut args = std::env::args().skip(1);
    let db = PathBuf::from(args.next().unwrap_or_else(|| "guild-presage-example.db".into()));
    let name = args.next().unwrap_or_else(|| "signal-guilds".into());

    let backend = match PresageBackend::open(&db).await? {
        Some(b) => {
            eprintln!("using the device linked in {}", db.display());
            b
        }
        None => {
            PresageBackend::link(&db, &name, |url| {
                match qrcode::QrCode::new(url.as_bytes()) {
                    Ok(code) => println!(
                        "{}",
                        code.render::<qrcode::render::unicode::Dense1x2>()
                            .dark_color(qrcode::render::unicode::Dense1x2::Light)
                            .light_color(qrcode::render::unicode::Dense1x2::Dark)
                            .quiet_zone(true)
                            .build()
                    ),
                    Err(e) => eprintln!("cannot draw a QR code ({e}); use the URL"),
                }
                println!("Scan with Signal > Settings > Linked devices, or open:\n{url}");
            })
            .await?
        }
    };

    println!("linked as {}", backend.me().0);
    let caps = backend.capabilities();
    println!(
        "capabilities: group_admin={} sticker_upload={} member_labels={}",
        caps.group_admin, caps.sticker_upload, caps.member_labels
    );
    for g in backend.groups().await? {
        println!(
            "group {:?}: {} members, {} admins, {} pending{}",
            g.title,
            g.members.len(),
            g.admins.len(),
            g.pending.len(),
            if g.description.is_empty() { String::new() } else { format!(" — {:?}", g.description) }
        );
    }
    println!("{} contacts; waiting for events (Ctrl-C to stop)", backend.contacts().await?.len());
    while let Some(ev) = backend.next_event().await {
        println!("{ev:?}");
    }
    Ok(())
}
