//! The desktop app on macOS, Linux and Windows (docs/design/desktop-platforms.md),
//! and in a browser (docs/design/web.md):
//! what each build has, and what the app says where it lacks something.
//! Said once, here, so a gap reads the same wherever the app meets it, and
//! a build that fills one changes a line here rather than a sentence in
//! each place.

/// Which desktop build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopOs {
    Mac,
    Linux,
    Windows,
    /// The desktop app in a browser tab.
    Web,
}

/// Something a desktop build may not have yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    /// Our camera, in a call and in the camera check. Every build has it
    /// now: AVFoundation, V4L2 on Linux, Media Foundation on Windows; why
    /// there's no picture is capture::CameraTrouble's.
    Camera,
    /// Sharing a screen in a call. Every build has it now:
    /// ScreenCaptureKit, on Linux the desktop's portal or X11, on Windows
    /// Windows.Graphics.Capture or GDI.
    ScreenShare,
    /// Playing videos and video GIFs inside the app. Every build has it
    /// now: Linux and Windows through core's player (video_play).
    VideoPlayback,
    /// Real calls. Every build has it now, on RingRTC (the demo's are made
    /// up everywhere).
    Calls,
    /// This computer's own location, for the friend map. Every build has
    /// it now: CoreLocation, GeoClue on Linux, Windows' location service;
    /// why one gives none is friend_map::no_location's.
    Location,
    /// Updating itself from the update group. Every build has it now: a
    /// signed zip of the app's folder on Linux and Windows, as the Mac's
    /// of sigcord.app (guild_core::updates).
    SelfUpdate,
    /// Recording a voice message from the microphone (the demo's recorder
    /// is made up, and works everywhere). Every build has it now: Linux
    /// and Windows record through cpal and encode in core (voice_m4a).
    VoiceRecording,
}

impl DesktopOs {
    /// The build this is. Another Unix gets Linux's (its nearest).
    pub const fn current() -> Self {
        if cfg!(target_arch = "wasm32") {
            DesktopOs::Web
        } else if cfg!(target_os = "macos") {
            DesktopOs::Mac
        } else if cfg!(windows) {
            DesktopOs::Windows
        } else {
            DesktopOs::Linux
        }
    }

    /// What people call it: "macOS", "Linux", "Windows", "browser".
    pub const fn name(self) -> &'static str {
        match self {
            DesktopOs::Mac => "macOS",
            DesktopOs::Linux => "Linux",
            DesktopOs::Windows => "Windows",
            DesktopOs::Web => "browser",
        }
    }

    /// The machine, as a sentence names it: "this Mac", "this computer".
    pub const fn this_one(self) -> &'static str {
        match self {
            DesktopOs::Mac => "this Mac",
            _ => "this computer",
        }
    }

    /// Whether this build has `f`. The three desktops have all of them, a
    /// browser none; the next gap is a line here, and says its sentence
    /// wherever it's met.
    pub const fn has(self, f: Feature) -> bool {
        match (self, f) {
            (DesktopOs::Mac | DesktopOs::Linux | DesktopOs::Windows, _) => true,
            (DesktopOs::Web, _) => false,
        }
    }

    /// What the app says where `f` would be; None where this build has it.
    pub fn missing(self, f: Feature) -> Option<String> {
        if self.has(f) {
            return None;
        }
        let os = self.name();
        if self == DesktopOs::Web {
            return Some(in_a_browser(f).into());
        }
        Some(match f {
            Feature::Camera => format!("Camera isn't in the {os} build yet."),
            Feature::ScreenShare => format!("Screen sharing isn't in the {os} build yet."),
            Feature::VideoPlayback => format!("Videos don't play in the {os} build yet. Open it in your video player instead."),
            Feature::Calls => format!("Calls aren't in the {os} build yet."),
            Feature::Location => format!("Sharing this computer's location isn't in the {os} build yet."),
            Feature::SelfUpdate => format!("The {os} build doesn't update itself yet. Get new builds where you got this one."),
            Feature::VoiceRecording => format!("Recording voice messages isn't in the {os} build yet. Voice messages you get still play."),
        })
    }
}

/// A browser's sentences: some name a thing it can't do, not one that's
/// only not there yet.
const fn in_a_browser(f: Feature) -> &'static str {
    match f {
        Feature::Camera => "sigcord doesn't use the camera in a browser yet. The desktop and phone apps do.",
        Feature::ScreenShare => "sigcord doesn't share the screen in a browser yet. The desktop app does.",
        Feature::VideoPlayback => "Videos don't play in the browser yet.",
        Feature::Calls => "Calls don't work in the browser yet. Use the desktop or phone app.",
        Feature::Location => "sigcord doesn't share your location from a browser yet. The desktop and phone apps do.",
        Feature::SelfUpdate => "In a browser sigcord is always the newest the site has: reload the page to get it.",
        Feature::VoiceRecording => "sigcord doesn't record in a browser yet. Voice messages you get still play.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Feature; 7] = [Feature::Camera, Feature::ScreenShare, Feature::VideoPlayback, Feature::Calls, Feature::Location, Feature::SelfUpdate, Feature::VoiceRecording];

    /// The three desktops are level: RingRTC, the camera and the screen on
    /// Windows were the last to come.
    #[test]
    fn no_build_lacks_anything() {
        for os in [DesktopOs::Mac, DesktopOs::Linux, DesktopOs::Windows] {
            for f in ALL {
                assert!(os.has(f), "{os:?} {f:?}");
                assert_eq!(os.missing(f), None);
            }
        }
    }

    #[test]
    fn a_browser_says_what_it_lacks() {
        for f in ALL {
            let said = DesktopOs::Web.missing(f).unwrap();
            assert!(said.contains("browser") && said.ends_with('.'), "{f:?}: {said}");
        }
        // It has no other player: what won't play is downloaded.
        assert!(crate::video_play::elsewhere(DesktopOs::Web).starts_with("Download"));
        assert!(crate::voice_play::plays_elsewhere(DesktopOs::Web).contains("downloaded"));
        assert_eq!(crate::video_play::elsewhere(DesktopOs::Mac), crate::video_play::ELSEWHERE);
        assert_eq!(crate::voice_play::plays_elsewhere(DesktopOs::Linux), crate::voice_play::PLAYS_ELSEWHERE);
    }

    #[test]
    fn this_build() {
        let os = DesktopOs::current();
        assert_eq!(os == DesktopOs::Mac, cfg!(target_os = "macos"));
        assert_eq!(os.this_one(), if cfg!(target_os = "macos") { "this Mac" } else { "this computer" });
    }
}
