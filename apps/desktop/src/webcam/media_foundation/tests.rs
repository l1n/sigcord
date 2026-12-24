//! The system's own source reader on a camera made up here
//! (stand_in.rs). Under Wine that reader is Wine's.

use super::stand_in::Plan;
use super::*;
use crate::test_wait::{until_blocking, WAIT};
use crate::webcam::unpack::tests::{assert_corners, bgra, packed, JPEG};
use crate::webcam::{Said, Webcams};
use core::prelude::v1::test;
use std::sync::Arc;

/// One at a time: the switch below is the whole account's.
fn alone() -> std::sync::MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    lock(&ONE)
}

fn camera(kinds: Vec<stand_in::Kind>) -> (Webcams, Arc<Plan>) {
    let plan = Arc::new(Plan { kinds, ..Default::default() });
    let info = CameraInfo { id: "usb-1".into(), name: "Stand-in".into() };
    (Webcams::on(Arc::new(Devices { stand_ins: vec![(info, plan.clone())] })), plan)
}

fn webcam() -> Vec<stand_in::Kind> {
    vec![
        (MFVideoFormat_YUY2, 640, 480, 30, packed(CameraFormat::Yuyv, 640, 480, 1280, false)),
        (MFVideoFormat_NV12, 1280, 720, 30, packed(CameraFormat::Nv12, 1280, 720, 1280, false)),
        (MFVideoFormat_YUY2, 1280, 720, 10, packed(CameraFormat::Yuyv, 1280, 720, 2560, false)),
    ]
}

/// What a look at it is shown first, and told until `Over`.
struct Look(Option<crate::webcam::Camera>, Receiver<Pixels>, Receiver<Said>);

fn look(w: &Webcams) -> Look {
    let ((tx, frames), (stx, said)) = (mpsc::channel(), mpsc::channel());
    let c = w.open(None, move |p| drop(tx.send(p)), move |s| drop(stx.send(s)));
    Look(Some(c), frames, said)
}

impl Look {
    fn over(&self) -> CameraTrouble {
        loop {
            if let Said::Over(t) = self.2.recv_timeout(WAIT).expect("a word from the camera") {
                return t;
            }
        }
    }
}

#[test]
fn its_picture_keeps_its_colours() {
    let _alone = alone();
    let one = |k: Vec<stand_in::Kind>, what: &str| {
        let (w, plan) = camera(k);
        let mut l = look(&w);
        let p = l.1.recv_timeout(WAIT).unwrap_or_else(|_| panic!("{what}: {:?}", l.2.try_iter().collect::<Vec<_>>()));
        assert_corners(&p, what);
        l.0 = None;
        until_blocking("it closes", || lock(&plan.log).last() == Some(&"off"));
        assert_eq!(*lock(&plan.log), ["on", "off"], "{what}");
        bgra(&p).0
    };
    assert_eq!(one(webcam(), "NV12, of a webcam's three"), 1280);
    assert_eq!(one(vec![webcam().remove(0)], "YUY2"), 640);
    assert_eq!(one(vec![(MFVideoFormat_MJPG, 64, 48, 30, JPEG.to_vec())], "JPEG"), 64);
}

#[test]
fn its_troubles() {
    let _alone = alone();
    let (w, plan) = camera(webcam());
    let l = look(&w);
    l.1.recv_timeout(WAIT).unwrap();
    *lock(&plan.fails) = Some(MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED);
    assert_eq!(l.over(), CameraTrouble::Unplugged);
    until_blocking("it closes", || lock(&plan.log).last() == Some(&"off"));

    for (why, said) in [(MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED, CameraTrouble::Busy), (HRESULT(0x8007_0005_u32 as i32), CameraTrouble::NotAllowed)] {
        let (w, plan) = camera(webcam());
        *lock(&plan.refuses) = Some(why);
        assert_eq!(look(&w).over(), said);
    }
    // Only kinds we don't read.
    let (w, _) = camera(vec![(MFVideoFormat_H264, 1280, 720, 30, vec![0; 100])]);
    assert_eq!(look(&w).over(), CameraTrouble::Unreadable);
}

/// Windows' own list, whatever it holds: under Wine on the build server,
/// nothing. No camera is opened.
#[test]
fn the_systems_list() {
    let _alone = alone();
    let there = Devices::default().list();
    assert!(there.is_ok() || there == Err(CameraTrouble::NotAllowed), "{there:?}");
}

/// Settings' camera switch, as Windows keeps it (windows_privacy.rs), in
/// this account's registry; put back after. Wine's has none.
#[test]
fn the_switch_in_settings() {
    let _alone = alone();
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
    // A real Windows' own switch is left alone.
    if !crate::wine_exit::under_wine() {
        return;
    }
    let key = HSTRING::from(r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\webcam\NonPackaged");
    let deny: Vec<u16> = "Deny\0".encode_utf16().collect();
    // SAFETY: a string and its length in bytes.
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &key, w!("Value"), REG_SZ.0, Some(deny.as_ptr().cast()), (deny.len() * 2) as u32).ok().unwrap() };
    let (w, plan) = camera(webcam());
    let said = look(&w).over();
    // SAFETY: the value just made.
    let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, w!("Value")) };
    assert_eq!(said, CameraTrouble::NotAllowed);
    assert!(lock(&plan.log).is_empty(), "it wasn't touched");
}
