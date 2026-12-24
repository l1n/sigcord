//! The camera's thread with cameras made up here, on every system
//! alike; then each system's own reading of a stand-in's frames.

use super::made_up::{Does, MadeUp};
use super::*;
use crate::test_wait::until_blocking as until;
use core::prelude::v1::test;
use std::sync::mpsc;

/// A look at a camera: what it's shown and told.
struct Look {
    camera: Option<Camera>,
    frames: mpsc::Receiver<Pixels>,
    said: mpsc::Receiver<Said>,
}

fn look(w: &Webcams, chosen: Option<&str>) -> Look {
    let ((tx, frames), (stx, said)) = (mpsc::channel(), mpsc::channel());
    let camera = w.open(chosen.map(String::from), move |p| drop(tx.send(p)), move |s| drop(stx.send(s)));
    Look { camera: Some(camera), frames, said }
}

impl Look {
    fn next(&self) -> Said {
        self.said.recv_timeout(crate::test_wait::WAIT).expect("a word from the camera")
    }
    fn frame(&self) -> Pixels {
        self.frames.recv_timeout(crate::test_wait::WAIT).expect("a frame")
    }
    fn close(&mut self) {
        self.camera = None;
        while self.frames.try_recv().is_ok() {}
    }
}

#[test]
fn on_and_off() {
    let sys = MadeUp::new(&["Front", "Side"]);
    let w = Webcams::on(Arc::new(sys.clone()));
    assert!(sys.log().is_empty(), "nothing is asked before it's turned on");
    let mut a = look(&w, None);
    let Said::There { cameras, using } = a.next() else { panic!() };
    assert_eq!((cameras.len(), using.as_str()), (2, "front"));
    assert_eq!(a.next(), Said::Ready);
    a.frame();
    assert_eq!(sys.on(), 1);
    a.close();
    until("it closes", || sys.on() == 0);
    assert!(a.frames.try_recv().is_err(), "and shows nothing after");
    assert!(a.said.try_recv().is_err(), "turning it off is no trouble");
    assert_eq!(sys.log(), ["list", "open front", "closed"]);

    // The other one, by choice; one that's gone falls back.
    let b = look(&w, Some("side"));
    assert!(matches!(b.next(), Said::There { using, .. } if using == "side"));
    drop(b);
    let c = look(&w, Some("left at work"));
    assert!(matches!(c.next(), Said::There { using, .. } if using == "front"));
}

/// The check in Settings during a call: one open camera, two looks, and
/// it's on until both have gone.
#[test]
fn two_looks_at_one_camera() {
    let sys = MadeUp::new(&["Front"]);
    let w = Webcams::on(Arc::new(sys.clone()));
    let mut call = look(&w, None);
    call.frame();
    let mut check = look(&w, None);
    assert!(matches!(check.next(), Said::There { .. }));
    assert_eq!(check.next(), Said::Ready);
    check.frame();
    call.close();
    check.frame();
    assert_eq!(sys.log(), ["list", "open front"]);
    check.close();
    until("it closes", || sys.on() == 0);
    // Then a look starts afresh.
    let again = look(&w, None);
    again.frame();
    assert_eq!(sys.log(), ["closed", "list", "open front"]);
}

#[test]
fn trouble_says_so_once_and_closes() {
    let sys = MadeUp::new(&["Front"]);
    let w = Webcams::on(Arc::new(sys.clone()));
    let a = look(&w, None);
    a.frame();
    sys.does(Does::Fails(CameraTrouble::Unplugged));
    assert!(matches!(a.next(), Said::There { .. }));
    assert_eq!((a.next(), a.next()), (Said::Ready, Said::Over(CameraTrouble::Unplugged)));
    until("it closes", || sys.on() == 0);
    assert!(a.said.recv().is_err(), "nothing after Over");
    // Plugged in again, it opens again though the first look isn't put away.
    sys.does(Does::Frame);
    look(&w, None).frame();

    let none = Webcams::on(Arc::new(MadeUp::new(&[])));
    assert_eq!(look(&none, None).next(), Said::Over(CameraTrouble::None));
}

#[test]
fn a_busy_camera_is_tried_again_for_a_moment() {
    let sys = MadeUp::new(&["Front"]);
    let w = Webcams::on(Arc::new(sys.clone()));
    // Ours, still closing.
    sys.refuses(CameraTrouble::Busy, 3);
    look(&w, None).frame();
    // Another app's.
    sys.refuses(CameraTrouble::Busy, u32::MAX);
    let start = Instant::now();
    let a = look(&w, None);
    assert!(matches!(a.next(), Said::There { .. }));
    assert_eq!(a.next(), Said::Over(CameraTrouble::Busy));
    assert!(start.elapsed() >= BUSY_FOR);
    // Taken while it ran: not taken back.
    sys.refuses(CameraTrouble::Busy, 0);
    let b = look(&w, None);
    b.frame();
    sys.log();
    sys.does(Does::Fails(CameraTrouble::Busy));
    assert!(matches!((b.next(), b.next(), b.next()), (Said::There { .. }, Said::Ready, Said::Over(CameraTrouble::Busy))));
    assert_eq!(sys.log(), ["closed"]);
}

#[test]
fn a_dark_camera_is_given_up() {
    let sys = MadeUp::new(&["Front"]);
    sys.does(Does::Nothing);
    let a = look(&Webcams::on(Arc::new(sys.clone())), None);
    assert!(matches!(a.next(), Said::There { .. }));
    assert_eq!(a.next(), Said::Over(CameraTrouble::NoPicture));
    until("it closes", || sys.on() == 0);
}

/// Through the kernel's interface, to stand-in cameras (stand_in.rs), in a
/// copy of the tests that has them.
#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use crate::webcam::stand_in::{Cameras, WEBCAM};
    use crate::webcam::unpack::tests::{assert_corners, bgra};

    #[test]
    fn through_v4l2() {
        let dir = std::env::temp_dir().join(format!("sg-cameras-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut copy = std::process::Command::new(std::env::current_exe().unwrap());
        copy.args(["--exact", "--ignored", "--nocapture", "--test-threads=1", "webcam::tests::linux::with_stand_ins"]);
        Cameras::load_into(&mut copy, &dir).expect("cc and linux/videodev2.h build the stand-in cameras");
        let out = copy.output().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success() && said.contains("1 passed"), "{said}");
    }

    /// The words up to `Ready` or the end.
    fn opened(l: &Look) -> Result<(Vec<String>, String), CameraTrouble> {
        let mut there = (vec![], String::new());
        loop {
            match l.next() {
                Said::There { cameras, using } => there = (cameras.into_iter().map(|c| c.name).collect(), using),
                Said::Ready => return Ok(there),
                Said::Over(t) => return Err(t),
            }
        }
    }

    #[test]
    #[ignore = "through_v4l2 runs it with the stand-in cameras loaded"]
    fn with_stand_ins() {
        let Some(cams) = Cameras::here() else { return };
        let w = Webcams::default();
        assert_eq!(opened(&look(&w, None)), Err(CameraTrouble::None));

        // A webcam: its picture, its metadata file, its infrared camera.
        cams.set(0, WEBCAM);
        cams.set(1, "card=Front_Camera meta");
        cams.set(2, "card=Front_Camera GREY:640x360@30");
        let mut a = look(&w, None);
        let (names, using) = opened(&a).unwrap();
        assert_eq!(names, ["Front Camera"]);
        assert!(using.contains("usb-stand-in-0"), "{using}");
        let p = a.frame();
        assert_corners(&p, "NV12 with padded rows");
        assert_eq!(bgra(&p).0, 1280);
        a.close();
        let mut log = vec![];
        until("closed", || {
            log.extend(cams.log());
            log.last().is_some_and(|l| l.contains("closed"))
        });
        assert_eq!(log, ["video0 set to NV12 1280x720", "video0 on", "video0 off", "video0 closed"]);

        // Off and on again at once: ours is still closing.
        look(&w, None).frame();
        look(&w, None).frame();

        // Two, the second chosen; YUYV, then JPEG.
        cams.set(3, "card=USB_Camera YUYV:640x480@30+32");
        let b = look(&w, Some("usb-stand-in-3 USB Camera"));
        assert_eq!(opened(&b).unwrap(), (vec!["Front Camera".into(), "USB Camera".into()], "usb-stand-in-3 USB Camera".into()));
        assert_corners(&b.frame(), "YUYV with padded rows");
        drop(b);
        cams.set(3, "card=USB_Camera MJPG:64x48@30");
        let c = look(&w, Some("usb-stand-in-3 USB Camera"));
        assert_corners(&c.frame(), "JPEG");
        drop(c);

        // Broken frames show nothing, and good ones after them do.
        for bad in ["cut", "errors"] {
            cams.set(3, &format!("card=USB_Camera YUYV:640x480@30 {bad}"));
            cams.log();
            let d = look(&w, Some("usb-stand-in-3 USB Camera"));
            let mut given = 0;
            until("three bad frames", || {
                given += cams.log().iter().filter(|l| l.contains("bad frame")).count();
                given >= 3
            });
            assert!(d.frames.try_recv().is_err(), "{bad}");
            cams.set(3, "card=USB_Camera YUYV:640x480@30");
            assert_corners(&d.frame(), bad);
        }

        // Unplugged while it runs, and while nothing comes.
        for how in ["", " dark"] {
            cams.set(0, &format!("{WEBCAM}{how}"));
            let e = look(&w, None);
            if how.is_empty() {
                e.frame();
                cams.unplug(0);
                assert!(matches!(e.next(), Said::There { .. }));
                assert_eq!((e.next(), e.next()), (Said::Ready, Said::Over(CameraTrouble::Unplugged)));
            } else {
                assert_eq!(opened(&e), Err(CameraTrouble::NoPicture));
            }
        }

        // Another app has it; then this account may not.
        cams.unplug(3);
        cams.set(0, &format!("{WEBCAM} busy"));
        assert_eq!(opened(&look(&w, None)), Err(CameraTrouble::Busy));
        cams.set(0, &format!("{WEBCAM} denied"));
        assert_eq!(opened(&look(&w, None)), Err(CameraTrouble::NotAllowed));
        // Only formats we don't read: no camera of ours.
        cams.set(0, "card=Thermal Y16:160x120@9");
        assert_eq!(opened(&look(&w, None)), Err(CameraTrouble::None));
    }
}
