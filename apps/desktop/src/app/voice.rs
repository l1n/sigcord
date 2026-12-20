//! Voice messages and GIFs. GPUI has no audio or video, so a voice message
//! plays through macOS's own `afplay` (AAC, M4A, MP3, WAV, …) and its
//! length comes from `afinfo`; files they can't read (Ogg/Opus) open in the
//! system player instead. Signal's GIFs are silent looping videos: one that
//! is a real GIF image is drawn (GPUI animates it), a video gets a tile
//! that opens it in the system player.

use super::*;
use std::process::{Child, Command, Stdio};

pub(super) enum VoiceFile {
    Loading,
    /// A local copy, and its length if `afinfo` could read it.
    Ready { path: PathBuf, secs: Option<f32> },
    Failed,
}

pub(super) struct Playing {
    key: String,
    path: PathBuf,
    child: Child,
    /// Shifted forward by time spent paused.
    started: Instant,
    paused: Option<Instant>,
    seq: u64,
}

impl Playing {
    fn elapsed(&self) -> f32 {
        self.paused.unwrap_or_else(Instant::now).duration_since(self.started).as_secs_f32()
    }
    fn signal(&self, sig: &str) {
        let _ = Command::new("kill").arg(sig).arg(self.child.id().to_string()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// "0:07" (core's clock, as the phone's).
fn mm_ss(secs: f32) -> String {
    guild_core::fmt::clock((secs.max(0.) * 1000.) as u64)
}

/// What a copy for the system player may be called: audio and video only.
/// The sender chooses the file name, and the copy is opened with the
/// system, so `x.command` (Terminal) or `x.app` must never come through.
const MEDIA_EXTS: &[&str] = &["m4a", "aac", "mp3", "wav", "caf", "aif", "aiff", "flac", "ogg", "oga", "opus", "mp4", "m4v", "mov", "webm", "3gp"];

fn media_ext(name: &str) -> &'static str {
    let ext = std::path::Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    MEDIA_EXTS.iter().find(|e| **e == ext).copied().unwrap_or("bin")
}

/// A copy of an attachment on disk for the system player.
fn media_copy(key: &str, name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join("signal-guilds-attachments");
    std::fs::create_dir_all(&dir)?;
    let stem: String = key.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(64).collect();
    let path = dir.join(format!("{}.{}", if stem.is_empty() { "media" } else { &stem }, media_ext(name)));
    std::fs::write(&path, bytes)?;
    Ok(path)
}

/// `afinfo`'s "estimated duration: 7.250000 sec".
fn audio_secs(path: &std::path::Path) -> Option<f32> {
    let out = Command::new("afinfo").arg(path).stderr(Stdio::null()).output().ok()?;
    parse_afinfo(&String::from_utf8_lossy(&out.stdout))
}

fn parse_afinfo(text: &str) -> Option<f32> {
    let line = text.lines().find(|l| l.trim_start().starts_with("estimated duration:"))?;
    line.split(':').nth(1)?.trim().trim_end_matches("sec").trim().parse().ok()
}

impl GuildApp {
    /// A local copy of a voice message (and its length), made on first use.
    fn voice_file(&mut self, src: &AttSrc, cx: &mut Context<Self>) -> Option<(PathBuf, Option<f32>)> {
        let key = src.key();
        match self.voice_files.get(&key) {
            Some(VoiceFile::Ready { path, secs }) => return Some((path.clone(), *secs)),
            Some(_) => return None,
            None => {}
        }
        self.voice_files.insert(key.clone(), VoiceFile::Loading);
        let h = self.att_bytes(src);
        let name = src.name();
        cx.spawn(async move |this, cx| {
            let bytes = h.await.map_err(|e| e.to_string()).and_then(|r| r);
            let k2 = key.clone();
            let ready = cx
                .background_executor()
                .spawn(async move {
                    let path = media_copy(&k2, &name, &bytes?).map_err(|e| e.to_string())?;
                    let secs = audio_secs(&path);
                    Ok::<_, String>((path, secs))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                let state = match ready {
                    Ok((path, secs)) => VoiceFile::Ready { path, secs },
                    Err(e) => {
                        tracing::warn!("voice message fetch failed: {e}");
                        VoiceFile::Failed
                    }
                };
                app.voice_files.insert(key, state);
                cx.notify();
            });
        })
        .detach();
        None
    }

    /// Play, pause or resume a voice message. Another one stops. Starting
    /// it plays someone's message: the core tells them, once (DESIGN.md,
    /// Viewed receipts).
    fn toggle_voice(&mut self, key: String, path: PathBuf, of: MessageRef, cx: &mut Context<Self>) {
        if let Some(p) = self.playing.as_mut().filter(|p| p.key == key) {
            match p.paused.take() {
                Some(at) => {
                    p.started += at.elapsed();
                    p.signal("-CONT");
                }
                None => {
                    p.paused = Some(Instant::now());
                    p.signal("-STOP");
                }
            }
            cx.notify();
            return;
        }
        self.playing = None;
        self.client.viewed(&of);
        match Command::new("afplay").arg(&path).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            Ok(child) => {
                self.play_seq += 1;
                let seq = self.play_seq;
                self.playing = Some(Playing { key, path, child, started: Instant::now(), paused: None, seq });
                // Move the progress bar along until it ends.
                cx.spawn(async move |this, cx| loop {
                    cx.background_executor().timer(Duration::from_millis(200)).await;
                    let more = this
                        .update(cx, |app, cx| {
                            let Some(p) = app.playing.as_mut().filter(|p| p.seq == seq) else { return false };
                            match p.child.try_wait() {
                                Ok(Some(status)) => {
                                    // afplay couldn't read it: hand it to the system player.
                                    if !status.success() && p.elapsed() < 1.5 {
                                        cx.open_with_system(&p.path);
                                    }
                                    app.playing = None;
                                    cx.notify();
                                    false
                                }
                                _ => {
                                    if p.paused.is_none() {
                                        cx.notify();
                                    }
                                    true
                                }
                            }
                        })
                        .unwrap_or(false);
                    if !more {
                        break;
                    }
                })
                .detach();
            }
            // No afplay (not a Mac): the system player.
            Err(_) => cx.open_with_system(&path),
        }
        cx.notify();
    }

    /// Discord's voice message: play button, progress, time.
    pub(super) fn render_voice(&mut self, id: usize, src: AttSrc, of: MessageRef, cx: &mut Context<Self>) -> AnyElement {
        let key = src.key();
        let file = self.voice_file(&src, cx);
        let failed = matches!(self.voice_files.get(&key), Some(VoiceFile::Failed));
        let (playing, paused, elapsed) = match self.playing.as_ref().filter(|p| p.key == key) {
            Some(p) => (true, p.paused.is_some(), p.elapsed()),
            None => (false, false, 0.),
        };
        let total = file.as_ref().and_then(|f| f.1);
        let frac = match total {
            Some(t) if t > 0. && playing => (elapsed / t).clamp(0., 1.),
            _ => 0.,
        };
        let time = match (playing, total) {
            (true, Some(t)) => format!("{} / {}", mm_ss(elapsed.min(t)), mm_ss(t)),
            (true, None) => mm_ss(elapsed),
            (false, Some(t)) => mm_ss(t),
            (false, None) if failed => "unavailable".into(),
            (false, None) => "–:––".into(),
        };
        let icon = if playing && !paused { "pause" } else { "play" };
        let save_src = src.clone();
        let button = div()
            .id(("voice-play", id))
            .size(px(36.))
            .flex_none()
            .rounded_full()
            .bg(if file.is_some() { t::accent() } else { t::hover_strong() })
            .flex()
            .items_center()
            .justify_center()
            .child(tw::icon(icon, px(18.)).text_color(t::text_strong()))
            .when_some(file.clone(), |d, (path, _)| {
                d.cursor_pointer()
                    .hover(|s| s.opacity(0.9))
                    .tooltip_text(if playing && !paused { "Pause" } else { "Play" })
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_voice(key.clone(), path.clone(), of.clone(), cx)))
            });
        div()
            .mt_1()
            .w(px(360.))
            .h(px(56.))
            .px_3()
            .rounded(px(28.))
            .bg(t::sidebar())
            .border_1()
            .border_color(t::border())
            .flex()
            .items_center()
            .gap_3()
            .child(button)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .child(div().flex().items_center().gap_1().text_xs().text_color(t::muted()).child(tw::icon("mic", px(12.)).text_color(t::muted())).child("Voice message"))
                    .child(div().h(px(4.)).rounded_full().bg(t::hover_strong()).child(div().h_full().w(relative(frac)).rounded_full().bg(t::text_strong()))),
            )
            .child(div().flex_none().text_xs().text_color(t::muted()).child(SharedString::from(time)))
            .child(
                div()
                    .id(("voice-save", id))
                    .size(px(28.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .tooltip_text("Save voice message")
                    .child(tw::icon("download", px(16.)).text_color(t::muted()))
                    .on_click(cx.listener(move |this, _, _, cx| this.save_attachment(save_src.clone(), cx))),
            )
            .into_any_element()
    }

    /// A GIF: looping in the chat while it's on screen (playback.rs). A
    /// picture or video we can't play shows as one.
    pub(super) fn render_gif(&mut self, id: usize, src: AttSrc, cx: &mut Context<Self>) -> AnyElement {
        if let AttSrc::Remote(a) = &src {
            let played = if src.looks_like_image() { self.render_gif_image(id, a.clone(), cx) } else { self.render_gif_video(id, a.clone(), cx) };
            if let Some(el) = played {
                return el;
            }
        }
        self.render_attachment(id, src, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{media_ext, mm_ss, parse_afinfo};

    #[test]
    fn a_senders_file_name_never_picks_what_opens_the_copy() {
        assert_eq!(media_ext("hello.M4A"), "m4a");
        assert_eq!(media_ext("clip.mp4"), "mp4");
        for bad in ["x.command", "x.app", "x.sh", "x.terminal", "x.pkg", "x.html", "x.webloc", "x", "x.mp4.command"] {
            assert_eq!(media_ext(bad), "bin", "{bad}");
        }
    }

    #[test]
    fn reads_afinfo() {
        let out = "File:           a.m4a\nFile type ID:   m4af\nestimated duration: 7.250000 sec\naudio bytes: 1\n";
        assert_eq!(parse_afinfo(out), Some(7.25));
        assert_eq!(parse_afinfo("nothing"), None);
        assert_eq!(mm_ss(7.25), "0:07");
    }
}
