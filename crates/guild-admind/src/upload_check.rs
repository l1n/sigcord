//! `--upload-check`: whether copied messages' files go up and come back, on
//! the account the bridge has (main.rs, docs/design/bridges.md).

use guild_core::png::{draw_emoji, Face};
use guild_signalcli::uploads::{account, Pace, Servers, Uploader, What};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long `file` (or a picture made up here) took up and down again, if
/// what came back is what went. It's fetched as an app would: all that's
/// taken from the upload is the handle, read by the function the apps read
/// theirs with (`Attachment::pointer`). That the apps take the rest of it
/// is guild-presage's test, `opens_what_the_bridge_uploads`.
pub async fn check(servers: Servers, config: Option<PathBuf>, number: Option<&str>, file: Option<&Path>) -> Result<Duration, String> {
    let me = account(config.as_deref(), number).await?;
    // No second try: it's to say what happens.
    let up = Uploader::new(servers, config, me, Pace { waits: vec![], ..Pace::default() })?;
    let (bytes, content_type) = match file {
        Some(f) => (std::fs::read(f).map_err(|e| e.to_string())?, guild_core::file_types::sent_type(&f.to_string_lossy())),
        None => (draw_emoji(256, 0x3D5AFE, Face::Smile), "image/png"),
    };
    let start = Instant::now();
    let sent = up.upload(&What { content_type: content_type.into(), ..Default::default() }, bytes.clone()).await.map_err(|e| e.to_string())?;
    let back = up.download(&sent.attachment.id).await.map_err(|e| e.to_string())?;
    if back != bytes {
        return Err("another file came back".into());
    }
    Ok(start.elapsed())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::tests::signal_files::{signal_cli_folder, Bad, SignalFiles};

    #[tokio::test]
    async fn says_whether_it_came_back() {
        let dir = std::env::temp_dir().join(format!("sg-upload-check-{}", uuid::Uuid::new_v4().simple()));
        let me = "3f6e0e2c-0000-4000-8000-00000000000a";
        signal_cli_folder(&dir, me);
        let net = SignalFiles::start(3, me).await;
        let run = |number: Option<&'static str>| check(net.servers(), Some(dir.clone()), number, None);
        run(Some("+15550000001")).await.unwrap();
        assert_eq!(run(Some("+15550000009")).await.err().as_deref(), Some("signal-cli has no such account"));
        net.state().bad.push_back(Bad::Form(503, None));
        assert_eq!(run(None).await.err().as_deref(), Some("asking to upload: HTTP 503"));
        // A file of one's own.
        let own = dir.join("owl.txt");
        std::fs::write(&own, "hoo").unwrap();
        check(net.servers(), Some(dir.clone()), None, Some(&own)).await.unwrap();
        assert_eq!(net.state().wrong, Vec::<String>::new());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
