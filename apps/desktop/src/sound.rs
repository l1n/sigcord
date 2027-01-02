//! Sounds out loud (voice messages, the soundboard, rings) through the OS's
//! own player program, since GPUI has no audio: macOS's `afplay`, and on
//! Linux PipeWire's `pw-play`, PulseAudio's `paplay` or ALSA's `aplay`,
//! whichever is there. Windows has no such program: there a sound effect's
//! WAV plays through the system's PlaySound, and a voice message's through
//! our own player (wave_out.rs), which can pause; anything else opens in
//! the system's player (docs/design/desktop-platforms.md). A video's sound
//! goes to the system's output itself off the Mac (stream.rs). In a browser
//! it's the page's own player (web.rs).

use std::path::Path;
#[cfg(not(target_arch = "wasm32"))]
use std::process::{Child, Command, Stdio};

#[cfg(not(any(target_os = "macos", target_arch = "wasm32")))]
pub mod stream;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(windows)]
mod wave_out;

/// A voice message playing, which pauses and says when it's over: the
/// player program (Mac, Linux), or on Windows our own player of a WAV.
pub enum Playback {
    #[cfg(not(any(windows, target_arch = "wasm32")))]
    Program(Child),
    #[cfg(windows)]
    Wave(wave_out::Player),
    #[cfg(target_arch = "wasm32")]
    Page(web::Player),
}

impl Playback {
    /// Start playing `path`: through the player program, or on Windows our
    /// own player, which takes a 16-bit PCM WAV (`voice_play::to_wav`'s).
    /// An error where nothing here can play it: the caller opens it in the
    /// system's player instead.
    pub fn start(path: &Path) -> std::io::Result<Self> {
        #[cfg(windows)]
        return wave_out::Player::start(path).map(Playback::Wave);
        #[cfg(target_arch = "wasm32")]
        return web::Player::start(path).map(Playback::Page);
        #[cfg(not(any(windows, target_arch = "wasm32")))]
        {
            // aplay reads only WAV, and plays anything else as noise.
            if program() == Some("aplay") && !is_wav(path) {
                // Not translated: the caller opens it in another program.
                return Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "aplay plays only WAV"));
            }
            spawn(path).map(Playback::Program)
        }
    }

    pub fn pause(&mut self) {
        self.hold(true);
    }

    pub fn resume(&mut self) {
        self.hold(false);
    }

    fn hold(&mut self, on: bool) {
        match self {
            // The program stops where it is and carries on from there.
            #[cfg(not(any(windows, target_arch = "wasm32")))]
            Playback::Program(c) => {
                let _ = Command::new("kill").arg(if on { "-STOP" } else { "-CONT" }).arg(c.id().to_string()).stdout(Stdio::null()).stderr(Stdio::null()).status();
            }
            #[cfg(windows)]
            Playback::Wave(p) => p.pause(on),
            #[cfg(target_arch = "wasm32")]
            Playback::Page(p) => p.pause(on),
        }
    }

    /// Once it's over, whether it played to its end (false: it couldn't
    /// play the file); None while it plays.
    pub fn ended(&mut self) -> Option<bool> {
        match self {
            #[cfg(not(any(windows, target_arch = "wasm32")))]
            Playback::Program(c) => match c.try_wait() {
                Ok(Some(status)) => Some(status.success()),
                Ok(None) => None,
                Err(_) => Some(false),
            },
            #[cfg(windows)]
            Playback::Wave(p) => p.ended(),
            #[cfg(target_arch = "wasm32")]
            Playback::Page(p) => p.ended(),
        }
    }
}

/// Stopping it: the program ends, paused or not (Windows' player stops
/// itself, and so does a page's).
#[cfg(not(any(windows, target_arch = "wasm32")))]
impl Drop for Playback {
    fn drop(&mut self) {
        let Playback::Program(c) = self;
        let _ = c.kill();
        let _ = c.wait();
    }
}

/// The player program here, if there is one.
#[cfg(not(target_arch = "wasm32"))]
fn program() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        return Some("afplay");
    }
    if cfg!(windows) {
        return None;
    }
    static FOUND: std::sync::OnceLock<Option<&'static str>> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| ["pw-play", "paplay", "aplay"].into_iter().find(|p| on_path(p)))
}

/// Whether the file at `path` is a WAV (RIFF, WAVE).
#[cfg(not(windows))]
fn is_wav(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 12];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && &head[..4] == b"RIFF" && &head[8..] == b"WAVE"
}

/// Whether `name` is a program on PATH.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(any(target_os = "macos", windows), allow(dead_code))]
fn on_path(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|d| d.join(name).is_file()))
}

/// Start playing `path`; it plays to its end unless the child is stopped.
/// An error where there's no player program (Windows) or it won't start:
/// the caller opens it in the system's player instead.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(windows, allow(dead_code))]
pub fn spawn(path: &Path) -> std::io::Result<Child> {
    // Not translated: the caller opens it in another program.
    let prog = program().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no sound player program here"))?;
    Command::new(prog).arg(path).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
}

/// Play the WAV at `path` and forget it (a sound effect). Tests make none.
#[cfg_attr(test, allow(dead_code))]
pub fn play_wav(path: &Path) {
    #[cfg(windows)]
    {
        windows_wav(path);
    }
    #[cfg(target_arch = "wasm32")]
    if let Ok(p) = web::Player::start(path) {
        p.forget();
    }
    #[cfg(not(any(windows, target_arch = "wasm32")))]
    if let Ok(mut child) = spawn(path) {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

/// PlaySoundW from winmm, asynchronously, without the default beep if
/// the file won't play.
#[cfg(windows)]
fn windows_wav(path: &Path) {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "winmm")]
    extern "system" {
        fn PlaySoundW(sound: *const u16, module: *mut core::ffi::c_void, flags: u32) -> i32;
    }
    const SND_ASYNC: u32 = 0x0001;
    const SND_NODEFAULT: u32 = 0x0002;
    const SND_FILENAME: u32 = 0x0002_0000;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: a NUL-terminated wide path that outlives the call (SND_ASYNC
    // copies the name before returning) and no module.
    let played = unsafe { PlaySoundW(wide.as_ptr(), std::ptr::null_mut(), SND_ASYNC | SND_NODEFAULT | SND_FILENAME) };
    if played == 0 {
        tracing::warn!("PlaySound couldn't play {}", path.display());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_player_by_os() {
        match super::program() {
            Some(p) if cfg!(target_os = "macos") => assert_eq!(p, "afplay"),
            Some(p) => assert!(["pw-play", "paplay", "aplay"].contains(&p)),
            None => assert!(!cfg!(target_os = "macos")),
        }
        assert!(!super::on_path("surely-no-such-program-sigcord"));
    }

    /// What aplay is given: only a WAV.
    #[cfg(not(windows))]
    #[test]
    fn knows_a_wav() {
        let d = std::env::temp_dir().join(format!("sg-sound-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (wav, mp3) = (d.join("a.wav"), d.join("a.mp3"));
        std::fs::write(&wav, b"RIFF\x24\0\0\0WAVEfmt ").unwrap();
        std::fs::write(&mp3, b"ID3\x04\0\0\0\0\0\0\xff\xfb").unwrap();
        assert!(super::is_wav(&wav));
        assert!(!super::is_wav(&mp3));
        assert!(!super::is_wav(&d.join("none.wav")));
        let _ = std::fs::remove_dir_all(d);
    }
}
