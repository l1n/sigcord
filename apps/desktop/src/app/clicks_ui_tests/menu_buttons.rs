//! A click on a menu's own button closes it (`closed_by_press`): its press
//! is outside the menu, which closed it, and the click opened it again.

use super::*;

#[gpui_kit::test]
fn a_menus_own_button_closes_it(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let app = s.app();
    type Open = fn(&GuildApp) -> bool;
    let both: [(&'static str, Open); 2] = [("user-panel", |a| a.faces.menu), ("threads-btn", |a| a.threads_open)];
    for (button, open) in both {
        let at = s.vcx().debug_bounds(button).unwrap_or_else(|| panic!("no {button}")).center();
        let mut now = Vec::new();
        for held in [0, 0, 0, 900, 0] {
            let mut cx = s.vcx();
            cx.simulate_event(hover(at));
            cx.simulate_event(press(at));
            s.draw();
            // However long it's held.
            s.cx.executor().advance_clock(Duration::from_millis(held));
            cx.simulate_event(release(at));
            s.draw();
            now.push(s.cx.read(|cx| open(app.read(cx))));
        }
        assert_eq!(now, [true, false, true, false, true], "{button}");
        // A press elsewhere closes it, and its button then opens it.
        s.click(Scene::General, point(px(700.), px(400.)));
        s.draw();
        assert!(!s.cx.read(|cx| open(app.read(cx))), "{button}");
        s.click(Scene::General, at);
        assert!(s.cx.read(|cx| open(app.read(cx))), "{button}");
        s.click(Scene::General, point(px(700.), px(400.)));
        s.draw();
    }
}
