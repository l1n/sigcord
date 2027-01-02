//! Voice messages and GIFs. GPUI has no audio, so a voice message plays
//! through a player of the system's (see DESIGN.md, Playing voice
//! messages): on a Mac the file itself, through `afplay`; on Linux and
//! Windows a WAV that core decodes from it, through `pw-play`, `paplay` or
//! `aplay`, or Windows' own player (sound/wave_out.rs). Its length is
//! core's reading of the file's index on every desktop, so they all agree;
//! a Mac's `afinfo` reads what core doesn't (MP3, WAV, CAF, ...). Core
//! decides which way each plays (`voice_play::route`); what can't play
//! here opens in the system's player, with core's words. Signal's GIFs
//! are silent looping videos: one that is a real GIF image is drawn (GPUI
//! animates it), a video gets a tile that opens it in the system player.

use super::*;
use guild_core::desktop_os::DesktopOs;
use crate::sound::Playback;
use guild_core::voice_note::System;
use guild_core::voice_play::{self as vp, Route};
use guild_core::chat_pages::voice::WORDS as W;

#[cfg(test)]
mod ui_tests;

pub(super) enum VoiceFile {
    Loading,
    /// A local copy; its length (core's, or on a Mac `afinfo`'s for what
    /// core doesn't read); and whether core reads it.
    Ready { path: PathBuf, ms: Option<u64>, readable: bool },
    Failed,
}

pub(super) struct Playing {
    key: String,
    path: PathBuf,
    /// Its length, for the clock and the line, and for when it ends where
    /// nothing plays it out loud.
    ms: Option<u64>,
    /// What plays it out loud: none while core makes its WAV, and none
    /// where nothing plays (sounds off: screenshots, tests), where only
    /// the clock runs.
    out: Option<Playback>,
    /// The WAV core made of it, removed when it stops.
    wav: Option<PathBuf>,
    /// Core is still making its WAV: the clock waits for it.
    starting: bool,
    /// Shifted forward by time spent paused.
    started: Instant,
    paused: Option<Instant>,
    seq: u64,
}

impl Playing {
    fn elapsed_ms(&self) -> u64 {
        if self.starting {
            return 0;
        }
        self.paused.unwrap_or_else(Instant::now).duration_since(self.started).as_millis() as u64
    }

    /// Paused, if it isn't. False: it hasn't started, and there's nothing to
    /// hold.
    pub(super) fn hold(&mut self) -> bool {
        if !self.starting && self.paused.is_none() {
            self.paused = Some(Instant::now());
            if let Some(o) = self.out.as_mut() {
                o.pause();
            }
        }
        !self.starting
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        // The player lets go of the WAV before it goes.
        self.out = None;
        if let Some(w) = self.wav.take() {
            let _ = std::fs::remove_file(w);
        }
    }
}

/// What the person sees of one: its clock, its line, its button.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Face {
    pub clock: String,
    pub progress: f32,
    pub playing: bool,
    pub paused: bool,
}

/// This desktop, for core's choices. Tests stand in another, to play
/// the way Linux and Windows do on any machine.
pub(super) fn here() -> System {
    #[cfg(test)]
    if let Some(s) = AS_IF.with(|a| a.get()) {
        return s;
    }
    if cfg!(target_os = "macos") {
        System::Mac
    } else if cfg!(windows) {
        System::Windows
    } else {
        System::Linux
    }
}

#[cfg(test)]
thread_local! {
    pub(super) static AS_IF: std::cell::Cell<Option<System>> = const { std::cell::Cell::new(None) };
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

/// `afinfo`'s length for what core doesn't read (MP3, WAV, CAF, ...).
/// Never for ADTS, whose length `afinfo` only estimates from the bit rate,
/// seconds out: core reads that.
#[cfg(target_os = "macos")]
fn afinfo_ms(path: &std::path::Path) -> Option<u64> {
    let out = std::process::Command::new("afinfo").arg(path).stderr(std::process::Stdio::null()).output().ok()?;
    parse_afinfo(&String::from_utf8_lossy(&out.stdout)).map(|s| (s * 1000.) as u64)
}

/// `afinfo`'s "estimated duration: 7.250000 sec".
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn parse_afinfo(text: &str) -> Option<f64> {
    let line = text.lines().find(|l| l.trim_start().starts_with("estimated duration:"))?;
    line.split(':').nth(1)?.trim().trim_end_matches("sec").trim().parse().ok().filter(|s: &f64| s.is_finite() && *s >= 0.)
}

impl GuildApp {
    /// A local copy of a voice message, its length and whether core reads
    /// it, made on first use, off the UI thread.
    fn voice_file(&mut self, src: &AttSrc, cx: &mut Context<Self>) -> Option<(PathBuf, Option<u64>, bool)> {
        let key = src.key();
        match self.voice_files.get(&key) {
            Some(VoiceFile::Ready { path, ms, readable }) => return Some((path.clone(), *ms, *readable)),
            Some(_) => return None,
            None => {}
        }
        self.voice_files.insert(key.clone(), VoiceFile::Loading);
        self.ask_for(src);
        let h = self.att_bytes(src);
        let name = src.name();
        cx.spawn(async move |this, cx| {
            let bytes = h.await.map_err(|e| e.to_string()).and_then(|r| r);
            let k2 = key.clone();
            let ready = cx
                .background_executor()
                .spawn(async move {
                    let bytes = bytes?;
                    // From its index: no decoding, and nothing past core's caps.
                    let ms = vp::length(&bytes);
                    let path = media_copy(&k2, &name, &bytes).map_err(|e| e.to_string())?;
                    let readable = ms.is_some();
                    #[cfg(target_os = "macos")]
                    let ms = ms.or_else(|| afinfo_ms(&path));
                    Ok::<_, String>((path, ms, readable))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                let state = match ready {
                    Ok((path, ms, readable)) => VoiceFile::Ready { path, ms, readable },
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

    /// Its clock, line and button now (`key`: the attachment's).
    pub(super) fn voice_face(&self, key: &str) -> Face {
        let file = match self.voice_files.get(key) {
            Some(VoiceFile::Ready { ms, .. }) => *ms,
            _ => None,
        };
        let p = self.playing.as_ref().filter(|p| p.key == key);
        let (ms, played) = (p.and_then(|p| p.ms).or(file), p.map(Playing::elapsed_ms));
        let clock = match self.voice_files.get(key) {
            Some(VoiceFile::Failed) => vp::UNAVAILABLE.text().to_string(),
            _ => vp::clock(ms, played),
        };
        Face { clock, progress: vp::progress(ms, played), playing: p.is_some(), paused: p.is_some_and(|p| p.paused.is_some()) }
    }

    /// Play, pause or resume a voice message. Another one stops. Starting
    /// it plays someone's message: the core tells them, once (DESIGN.md,
    /// Viewed receipts).
    fn toggle_voice(&mut self, key: String, path: PathBuf, ms: Option<u64>, readable: bool, of: MessageRef, cx: &mut Context<Self>) {
        if let Some(p) = self.playing.as_mut().filter(|p| p.key == key) {
            if p.starting {
                // Pressed again while its WAV is made: it doesn't start.
                self.playing = None;
            } else if let Some(at) = p.paused.take() {
                p.started += at.elapsed();
                if let Some(o) = p.out.as_mut() {
                    o.resume();
                }
            } else {
                p.paused = Some(Instant::now());
                if let Some(o) = p.out.as_mut() {
                    o.pause();
                }
            }
            cx.notify();
            return;
        }
        self.playing = None;
        self.client.viewed(&of);
        self.play_seq += 1;
        let seq = self.play_seq;
        let route = vp::route(here(), readable);
        let playing = |out, starting| Playing { key, path: path.clone(), ms, out, wav: None, starting, started: Instant::now(), paused: None, seq };
        match route {
            Route::System => self.voice_elsewhere(&path, cx),
            Route::File => {
                let out = match self.call.sounds.then(|| Playback::start(&path)) {
                    Some(Err(e)) => {
                        tracing::warn!("voice message: {e}");
                        self.voice_elsewhere(&path, cx);
                        return;
                    }
                    Some(Ok(o)) => Some(o),
                    None => None,
                };
                self.playing = Some(playing(out, false));
                self.heard_ticks(seq, cx);
            }
            Route::Wav => {
                // Decoded off the UI thread; only the latest press plays.
                self.playing = Some(playing(None, true));
                let (dir, src) = (vp::wav_dir(), path.clone());
                cx.spawn(async move |this, cx| {
                    let made = cx
                        .background_executor()
                        .spawn(async move {
                            vp::sweep(&dir);
                            let wav = vp::new_wav(&dir);
                            vp::to_wav(&src, &wav).map(|p| (wav, p.ms()))
                        })
                        .await;
                    let _ = this.update(cx, |app, cx| app.voice_wav_made(seq, made, cx));
                })
                .detach();
            }
        }
        cx.notify();
    }

    /// Core made the WAV of the voice message pressed (press `seq`), or
    /// couldn't decode it: it plays, or opens in the system's player.
    fn voice_wav_made(&mut self, seq: u64, made: Result<(PathBuf, u64), String>, cx: &mut Context<Self>) {
        let sounds = self.call.sounds;
        let Some(p) = self.playing.as_mut().filter(|p| p.seq == seq && p.starting) else {
            // Pressed again, or another one started: this WAV goes.
            if let Ok((wav, _)) = made {
                let _ = std::fs::remove_file(wav);
            }
            return;
        };
        let started = match made {
            Ok((wav, ms)) => {
                // The decoded length: what plays.
                p.ms = Some(ms);
                p.wav = Some(wav.clone());
                match sounds.then(|| Playback::start(&wav)) {
                    Some(Err(e)) => Err(e.to_string()),
                    out => {
                        p.out = out.and_then(Result::ok);
                        p.starting = false;
                        p.started = Instant::now();
                        Ok(())
                    }
                }
            }
            Err(e) => Err(e),
        };
        match started {
            Ok(()) => self.heard_ticks(seq, cx),
            Err(e) => {
                tracing::warn!("voice message: {e}");
                let path = p.path.clone();
                self.playing = None;
                self.voice_elsewhere(&path, cx);
            }
        }
        cx.notify();
    }

    /// It can't play here: the system's player, and core's words for why.
    pub(super) fn voice_elsewhere(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        crate::dialogs::open(path, cx);
        self.notify_error(vp::plays_elsewhere(DesktopOs::current()), cx);
    }

    /// Move the clock and the line along until it ends.
    fn heard_ticks(&mut self, seq: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(200)).await;
            if !this.update(cx, |app, cx| app.heard_tick(seq, cx)).unwrap_or(false) {
                break;
            }
        })
        .detach();
    }

    /// A tick of press `seq`'s playing: false once it's over.
    fn heard_tick(&mut self, seq: u64, cx: &mut Context<Self>) -> bool {
        let Some(p) = self.playing.as_mut().filter(|p| p.seq == seq) else { return false };
        let ended = match p.out.as_mut() {
            Some(o) => o.ended(),
            // Nothing out loud: it ends at its length.
            None if p.paused.is_some() => None,
            None => p.ms.is_none_or(|ms| p.elapsed_ms() >= ms).then_some(true),
        };
        match ended {
            None => {
                if p.paused.is_none() {
                    cx.notify();
                }
                true
            }
            Some(ok) => {
                // The player couldn't read it (it stopped at once): the
                // system's player.
                let elsewhere = (!ok && p.elapsed_ms() < 1_500).then(|| p.path.clone());
                self.playing = None;
                if let Some(path) = elsewhere {
                    self.voice_elsewhere(&path, cx);
                }
                cx.notify();
                false
            }
        }
    }

    /// Discord's voice message: play button, progress, time.
    pub(super) fn render_voice(&mut self, id: usize, src: AttSrc, of: MessageRef, cx: &mut Context<Self>) -> AnyElement {
        let key = src.key();
        let file = self.voice_file(&src, cx);
        let face = self.voice_face(&key);
        let icon = if face.playing && !face.paused { "pause" } else { "play" };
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
            .when_some(file, |d, (path, ms, readable)| {
                d.cursor_pointer()
                    .hover(|s| s.opacity(0.9))
                    .says_tip(if face.playing && !face.paused { W.pause } else { W.play }.text())
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_voice(key.clone(), path.clone(), ms, readable, of.clone(), cx)))
            });
        div()
            .debug_selector(|| "box-voice".into())
            .mt_1()
            .w(px(self.in_message(360.)))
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
                    .child(div().flex().items_center().gap_1().text_xs().text_color(t::muted()).child(tw::icon("mic", px(12.)).text_color(t::muted())).child(W.voice_message.text()))
                    .child(div().h(px(4.)).rounded_full().bg(t::hover_strong()).child(div().h_full().w(relative(face.progress)).rounded_full().bg(t::text_strong()))),
            )
            .child(div().flex_none().text_xs().text_color(t::muted()).child(SharedString::from(face.clock)))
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
                    .child(tw::icon("download", px(16.)).text_color(t::muted()))
                    .says_tip(W.save.text())
                    .on_click(cx.listener(move |this, _, _, cx| this.save_attachment(save_src.clone(), cx))),
            )
            .into_any_element()
    }

    // ----------------------------------------------------- for the screenshots

    /// Play the newest voice message someone sent in the open channel and,
    /// once it plays, hold it paused `at_ms` in.
    #[allow(dead_code)]
    pub fn debug_play_voice(&mut self, at_ms: u64, cx: &mut Context<Self>) {
        let found = self.messages.iter().rev().filter(|m| !m.is_me).find_map(|m| {
            let a = m.attachments.iter().find(|a| guild_core::media::kind(a) == guild_core::media::Kind::Voice)?;
            match self.voice_files.get(&a.id) {
                Some(VoiceFile::Ready { path, ms, readable }) => Some((a.id.clone(), path.clone(), *ms, *readable, self.message_ref(m)?)),
                _ => None,
            }
        });
        let Some((key, path, ms, readable, of)) = found else { return };
        self.toggle_voice(key, path, ms, readable, of, cx);
        self.debug_voice_hold(at_ms, cx);
    }

    /// The voice message playing is playing out loud, not only its clock.
    #[allow(dead_code)]
    pub fn debug_voice_out_loud(&self) -> bool {
        self.playing.as_ref().is_some_and(|p| p.out.is_some())
    }

    /// The voice message playing stops.
    #[allow(dead_code)]
    pub fn debug_stop_voice_message(&mut self, cx: &mut Context<Self>) {
        self.playing = None;
        cx.notify();
    }

    /// The voice message playing, held paused `at_ms` in (once its WAV is
    /// made, where one is).
    #[allow(dead_code)]
    pub fn debug_voice_hold(&mut self, at_ms: u64, cx: &mut Context<Self>) {
        let Some(p) = self.playing.as_mut().filter(|p| !p.starting) else { return };
        let now = Instant::now();
        p.started = now.checked_sub(Duration::from_millis(at_ms)).unwrap_or(now);
        p.paused = Some(now);
        if let Some(o) = p.out.as_mut() {
            o.pause();
        }
        cx.notify();
    }

    /// A GIF: looping in the chat while it's on screen (playback.rs). A
    /// picture or video we can't play shows as one.
    pub(super) fn render_gif(&mut self, id: usize, src: AttSrc, cx: &mut Context<Self>) -> AnyElement {
        if let AttSrc::Remote(a) = &src {
            let max = self.picture_most(guild_core::media::Kind::Gif);
            let played = if src.looks_like_image() { self.render_gif_image(id, a.clone(), max, cx) } else { self.render_gif_video(id, a.clone(), max, cx) };
            if let Some(el) = played {
                return el;
            }
        }
        self.render_attachment(id, src, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{media_ext, parse_afinfo};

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
        assert_eq!(parse_afinfo("estimated duration: nan sec"), None);
    }
}
