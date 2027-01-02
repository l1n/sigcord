//! Our own camera and screen in a call, as every app decides them: which
//! of several cameras, which of its picture sizes, and what we say when
//! one can't be used. Getting the frames is each platform's
//! (docs/design/desktop-capture.md); what's asked for, and the words, are
//! here, so a reason reads the same wherever it's met.

use crate::{lang, tr};
use crate::desktop_os::DesktopOs;

mod share_list;
pub use share_list::{camera_numbered, numbered, share_heading, share_list, share_note, SeenWindow, ShareChoice, ShareKind, NO_SCREEN, REFUSED};

/// What we ask a camera for, as Signal's apps send: 1280×720, 30 a second.
pub const CAMERA_SIZE: (u32, u32) = (1280, 720);
pub const CAMERA_FPS: u32 = 30;
/// The biggest picture of a screen we send, and how many a second.
pub const SCREEN_MAX: (u32, u32) = (1920, 1080);
pub const SCREEN_FPS: u32 = 15;

/// The size to send a screen's or window's picture at: its own, or shrunk
/// in its shape to fit [`SCREEN_MAX`]; even, as encoders like.
pub fn screen_size(w: u32, h: u32) -> (u32, u32) {
    let (w, h) = (f64::from(w.max(1)), f64::from(h.max(1)));
    let by = (f64::from(SCREEN_MAX.0) / w).min(f64::from(SCREEN_MAX.1) / h).min(1.);
    let even = |v: f64| ((v * by).round() as u32 & !1).max(2);
    (even(w), even(h))
}

/// A camera, as a list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CameraInfo {
    /// The same for the same camera in the same place, whatever else is
    /// plugged in.
    pub id: String,
    pub name: String,
}

/// The camera to open: the chosen one if it's there, else the system's
/// first (what's plugged in changes; a call shouldn't fail for it).
pub fn pick_camera<'a>(there: &'a [CameraInfo], chosen: Option<&str>) -> Option<&'a CameraInfo> {
    chosen.and_then(|c| there.iter().find(|i| i.id == c)).or_else(|| there.first())
}

/// How a camera packs its picture, of the ways we read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CameraFormat {
    /// Y, then half-size interleaved U and V.
    Nv12,
    /// Y, then half-size U, then V.
    I420,
    /// Y U Y V, two pixels in four bytes.
    Yuyv,
    /// B G R and a spare byte.
    Bgrx,
    /// A JPEG a frame.
    Mjpg,
}

/// One way a camera can work. `fps`: at most so many a second, 0 if it
/// doesn't say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraMode {
    pub format: CameraFormat,
    pub w: u32,
    pub h: u32,
    pub fps: u32,
}

/// Which of a camera's modes to use: one that moves smoothly first (most
/// USB cameras give 720p uncompressed at only 10 a second, and as JPEG at
/// 30), then the size nearest [`CAMERA_SIZE`], then the format that costs
/// least to read, then the rate nearest [`CAMERA_FPS`]. None if there's
/// no mode with a picture.
pub fn pick_mode(modes: &[CameraMode]) -> Option<usize> {
    let want = f64::from(CAMERA_SIZE.0) * f64::from(CAMERA_SIZE.1);
    let rank = |m: &CameraMode| {
        let choppy = m.fps != 0 && m.fps < CAMERA_FPS * 4 / 5;
        let too_big = m.w > SCREEN_MAX.0 || m.h > SCREEN_MAX.1;
        let area = f64::from(m.w) * f64::from(m.h);
        // How many times bigger or smaller, in hundredths.
        let off = ((area / want).max(want / area) * 100.) as u64;
        let cost = match m.format {
            CameraFormat::Nv12 => 0,
            CameraFormat::I420 => 1,
            CameraFormat::Yuyv => 2,
            CameraFormat::Bgrx => 3,
            CameraFormat::Mjpg => 4,
        };
        // Of the choppy, the least so.
        let slow = if choppy { CAMERA_FPS - m.fps } else { 0 };
        (too_big, choppy, slow, off, cost, m.fps.abs_diff(CAMERA_FPS))
    };
    modes.iter().enumerate().filter(|(_, m)| m.w > 1 && m.h > 1).min_by_key(|(_, m)| rank(m)).map(|(i, _)| i)
}

/// Why there's no picture from the camera.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CameraTrouble {
    /// There isn't one.
    None,
    /// Another app has it.
    Busy,
    /// The system doesn't let us: Windows' and macOS's switches, or on
    /// Linux whom the device's file belongs to.
    NotAllowed,
    /// It went while it ran.
    Unplugged,
    /// It's on and gives nothing.
    NoPicture,
    /// No format of its is one we read.
    Unreadable,
    /// Windows' N editions come without the part that reads cameras.
    NoMedia,
    /// Anything else, in the system's words.
    Failed(String),
}

impl CameraTrouble {
    pub fn words(&self, os: DesktopOs) -> String {
        match (self, os) {
            (CameraTrouble::None, _) => tr!("No camera was found. Connect one, then try again.").into(),
            (CameraTrouble::Busy, _) => tr!("Another app is using the camera. Close it there, then try again.").into(),
            (CameraTrouble::NotAllowed, DesktopOs::Mac) => tr!("Camera access is off. Turn it on in System Settings → Privacy & Security → Camera.", in "macOS: Settings' own words, as the system has them in your language").into(),
            (CameraTrouble::NotAllowed, DesktopOs::Windows) => {
                tr!("Camera access is off for sigcord. In Settings › Privacy & security › Camera, turn on Camera access and Let desktop apps access your camera, then try again.", in "Windows: Settings' own words, as the system has them in your language").into()
            }
            (CameraTrouble::NotAllowed, DesktopOs::Linux) => {
                tr!("This account may not use the camera. On most systems it has to be in the \"video\" group: add it, sign out and in again, then try again.", in "Linux: video is the group's own name").into()
            }
            (CameraTrouble::NotAllowed, DesktopOs::Web) => tr!("Your browser didn't let this page use the camera. Allow it in the page's settings, then try again.").into(),
            (CameraTrouble::Unplugged, _) => tr!("The camera was unplugged, so it's off.").into(),
            (CameraTrouble::NoPicture, _) => tr!("The camera isn't giving a picture. Check its cover or switch, or plug it in again.").into(),
            (CameraTrouble::Unreadable, _) => tr!("sigcord can't read this camera's kind of picture yet. Try another camera.").into(),
            (CameraTrouble::NoMedia, _) => tr!("This Windows has no Media Foundation, which reads cameras. Add the Media Feature Pack in Settings › System › Optional features, then try again.", in "Windows: Settings' own words, as the system has them in your language").into(),
            (CameraTrouble::Failed(e), _) => lang::because(tr!("Couldn't open the camera"), e),
        }
    }
}

/// Why there's no share of the screen, or no more of one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenTrouble {
    /// The person said no to the system's question.
    Cancelled,
    /// The system ended it: its own Stop button, or what was shared went.
    Ended,
    /// Linux: a Wayland desktop with nothing that shares its screen.
    NoPortal,
    /// Linux: the desktop shares through PipeWire, which isn't here.
    NoPipeWire,
    /// Anything else, in the system's words.
    Failed(String),
}

impl ScreenTrouble {
    /// None where the person knows already.
    pub fn words(&self) -> Option<String> {
        Some(match self {
            ScreenTrouble::Cancelled => return None,
            ScreenTrouble::Ended => tr!("Your screen isn't shared any more.").into(),
            ScreenTrouble::NoPortal => tr!("Your desktop has nothing that can share its screen. Under Wayland that's its portal: install xdg-desktop-portal and the one for your desktop, then sign in again.").into(),
            ScreenTrouble::NoPipeWire => tr!("Sharing your screen needs PipeWire, which isn't on this computer. Install it (the package is pipewire, or libpipewire-0.3-0), then restart sigcord.").into(),
            ScreenTrouble::Failed(e) => lang::because(tr!("Couldn't share your screen"), e),
        })
    }
}

/// Over the camera check in Settings.
pub fn check_note(os: DesktopOs) -> String {
    match os {
        DesktopOs::Mac => tr!("See how you look before a call. The picture stays on this Mac."),
        _ => tr!("See how you look before a call. The picture stays on this computer."),
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(format: CameraFormat, w: u32, h: u32, fps: u32) -> CameraMode {
        CameraMode { format, w, h, fps }
    }

    fn picked(modes: &[CameraMode]) -> CameraMode {
        modes[pick_mode(modes).unwrap()]
    }

    #[test]
    fn a_usual_webcam_gives_720p_as_jpeg() {
        use CameraFormat::*;
        // A USB 2 webcam's list: big pictures uncompressed are slow.
        let c920 = [
            mode(Yuyv, 640, 480, 30),
            mode(Yuyv, 1280, 720, 10),
            mode(Yuyv, 1920, 1080, 5),
            mode(Mjpg, 640, 480, 30),
            mode(Mjpg, 1280, 720, 30),
            mode(Mjpg, 1280, 720, 60),
            mode(Mjpg, 1920, 1080, 30),
        ];
        assert_eq!(picked(&c920), mode(Mjpg, 1280, 720, 30));
        // One on USB 3 gives it uncompressed: no JPEG to decode.
        let mut fast = c920.to_vec();
        fast.push(mode(Yuyv, 1280, 720, 30));
        fast.push(mode(Nv12, 1280, 720, 30));
        assert_eq!(picked(&fast), mode(Nv12, 1280, 720, 30));
    }

    #[test]
    fn smooth_goes_before_size() {
        use CameraFormat::*;
        assert_eq!(picked(&[mode(Yuyv, 1280, 720, 10), mode(Yuyv, 640, 480, 30)]), mode(Yuyv, 640, 480, 30));
        // Nothing smooth: the smoothest.
        assert_eq!(picked(&[mode(Yuyv, 1280, 720, 5), mode(Yuyv, 800, 600, 15)]), mode(Yuyv, 800, 600, 15));
        // A driver that says no rate isn't held against it.
        assert_eq!(picked(&[mode(Yuyv, 640, 480, 30), mode(Yuyv, 1280, 720, 0)]), mode(Yuyv, 1280, 720, 0));
    }

    #[test]
    fn the_nearest_size_but_not_a_huge_one() {
        use CameraFormat::*;
        assert_eq!(picked(&[mode(Mjpg, 3840, 2160, 30), mode(Mjpg, 320, 240, 30)]), mode(Mjpg, 320, 240, 30));
        assert_eq!(picked(&[mode(Nv12, 320, 240, 30), mode(Nv12, 1920, 1080, 30)]), mode(Nv12, 1920, 1080, 30));
        assert_eq!(picked(&[mode(Mjpg, 3840, 2160, 30)]).w, 3840, "all there is");
        assert_eq!(pick_mode(&[]), None);
        assert_eq!(pick_mode(&[mode(Nv12, 0, 720, 30)]), None);
    }

    #[test]
    fn the_chosen_camera_if_its_there() {
        let cam = |id: &str| CameraInfo { id: id.into(), name: id.to_uppercase() };
        let two = [cam("built-in"), cam("usb-3")];
        assert_eq!(pick_camera(&two, Some("usb-3")).unwrap().name, "USB-3");
        assert_eq!(pick_camera(&two, None).unwrap().id, "built-in");
        assert_eq!(pick_camera(&two, Some("left at work")).unwrap().id, "built-in");
        assert_eq!(pick_camera(&[], Some("usb-3")), None);
    }

    #[test]
    fn a_screens_size_keeps_its_shape() {
        assert_eq!(screen_size(1280, 800), (1280, 800), "never bigger");
        assert_eq!(screen_size(3840, 2160), (1920, 1080));
        assert_eq!(screen_size(3024, 1964), (1662, 1080));
        assert_eq!(screen_size(5000, 300), (1920, 114));
        assert_eq!(screen_size(601, 1201), (540, 1080));
        assert_eq!(screen_size(0, 0), (2, 2));
        for (w, h) in [(1, 9000), (9000, 1), (777, 333), (u32::MAX, u32::MAX)] {
            let (a, b) = screen_size(w, h);
            assert!(a <= SCREEN_MAX.0 && b <= SCREEN_MAX.1 && a % 2 == 0 && b % 2 == 0, "{w}x{h}: {a}x{b}");
        }
    }

    /// The Mac's words as they were before they moved here.
    #[test]
    fn the_macs_words_are_unchanged() {
        assert_eq!(CameraTrouble::NotAllowed.words(DesktopOs::Mac), "Camera access is off. Turn it on in System Settings → Privacy & Security → Camera.");
        assert_eq!(CameraTrouble::Failed("The camera is in use.".into()).words(DesktopOs::Mac), "Couldn't open the camera: The camera is in use.");
        assert_eq!(check_note(DesktopOs::Mac), "See how you look before a call. The picture stays on this Mac.");
    }

    #[test]
    fn a_no_needs_no_words() {
        assert_eq!(ScreenTrouble::Cancelled.words(), None);
        for t in [ScreenTrouble::Ended, ScreenTrouble::NoPortal, ScreenTrouble::NoPipeWire, ScreenTrouble::Failed("no.".into())] {
            let w = t.words().unwrap();
            assert!(w.ends_with('.') && w.to_lowercase().contains("screen"), "{w}");
        }
    }

    #[test]
    fn every_trouble_has_words() {
        let all = [
            CameraTrouble::None,
            CameraTrouble::Busy,
            CameraTrouble::NotAllowed,
            CameraTrouble::Unplugged,
            CameraTrouble::NoPicture,
            CameraTrouble::Unreadable,
            CameraTrouble::NoMedia,
        ];
        for os in [DesktopOs::Mac, DesktopOs::Linux, DesktopOs::Windows] {
            for t in &all {
                let w = t.words(os);
                assert!(w.ends_with('.') && w.to_lowercase().contains("camera") && !w.contains("Mac"), "{os:?} {t:?}: {w}");
            }
            assert_eq!(check_note(os).contains("Mac"), os == DesktopOs::Mac);
        }
        assert!(CameraTrouble::NotAllowed.words(DesktopOs::Windows).contains("Let desktop apps access your camera"));
        assert!(CameraTrouble::NotAllowed.words(DesktopOs::Linux).contains("video"));
    }
}
