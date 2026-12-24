//! An update goes in as the app quits, also when that's by closing the
//! window, as on Linux and Windows: the view that has the card is gone by
//! then.

use super::*;
use crate::updates::folder::tests::{fake_folder, marker};
use crate::updates::{folder, unzip};
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;

/// What has the card, as the app's window does.
struct Has(#[allow(dead_code)] Entity<Banner>);

impl Render for Has {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

#[gpui_kit::test]
fn closing_the_window_installs_a_ready_update(cx: &mut TestAppContext) {
    let d = unzip::tests::tmp("quit-by-the-window");
    let p = crate::updates::platform();
    let bundle = fake_folder(&d, "sigcord", folder::ID, "0.1.0", "1", "old", p);
    let staged = fake_folder(&d.join("cache"), "staged", folder::ID, "0.1.1", "2", "new", p);
    let build = |s: &str| Build::parse(s).unwrap();
    let ready = Ready { name: "0.1.1".into(), build: build("2"), build_text: "2".into(), staged, zip: d.join("cache/sigcord.zip"), blocked: None };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (dir, app_dir, rt) = (d.join("cache"), bundle.clone(), Rt::new(runtime.handle().clone()));
    let window = cx.add_window(|_, cx| {
        let banner = cx.new(|_| Banner {
            rt,
            bundle: app_dir,
            ours: "0.1.0".into(),
            ours_build: build("1"),
            ready: Some(ready),
            phase: Phase::Ready,
            dismissed: false,
            updated: None,
            went_back: None,
            app: WeakEntity::new_invalid(),
            window: None,
            dir,
            waiting: None,
        });
        install_as_it_quits(&banner, cx);
        Has(banner)
    });
    window.update(cx, |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    assert_eq!(marker(&bundle), "old", "not before it quits");
    cx.app.borrow_mut().shutdown();
    assert_eq!(marker(&bundle), "new", "in for the next start");
    assert_eq!(auto::tried(&d.join("cache")), Some(build("2")), "and never tried by itself again");
    std::fs::remove_dir_all(&d).unwrap();
}
