//! New Group and Introduce (app/new_group.rs): nothing is made before the
//! button, a double click makes one group, and it opens.

use super::*;
use crate::app::new_group::NewGroupForm;

impl Sweep {
    /// Draw until `f` holds of the form.
    fn until_form(&self, what: &str, form: &Entity<NewGroupForm>, f: impl Fn(&NewGroupForm) -> bool) {
        let start = Instant::now();
        while !self.vcx().update(|_, cx| f(form.read(cx))) {
            assert!(start.elapsed() < crate::test_wait::WAIT, "waited for {what}");
            self.cx.executor().advance_clock(Duration::from_millis(50));
            self.draw();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Our plain groups by this name.
    fn groups_called(&self, name: &str) -> usize {
        self.demo.you.channels(HOME).categories.iter().flat_map(|c| &c.channels).filter(|c| c.kind != "dm" && c.name == name).count()
    }
}

fn pick(s: &Sweep, form: &Entity<NewGroupForm>, n: usize) -> String {
    s.vcx().update(|w, cx| {
        form.update(cx, |f, cx| {
            let p = f.debug_people()[n].clone();
            f.toggle(p.clone(), w, cx);
            p.name
        })
    })
}

#[gpui_kit::test]
fn a_new_group_pressed_twice_is_one(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let form = s.update(|a, w, cx| a.debug_new_group(w, cx));
    s.until_form("people", &form, |f| f.debug_people().len() > 1);
    pick(&s, &form, 0);
    let go = |s: &Sweep| s.vcx().update(|w, cx| form.update(cx, |f, cx| f.go(w, cx)));
    // No name yet: nothing happens.
    go(&s);
    s.draw();
    s.vcx().update(|w, cx| form.update(cx, |f, cx| f.debug_fill(Some("Moths"), None, w, cx)));
    assert_eq!(s.groups_called("Moths"), 0);
    go(&s);
    go(&s);
    s.until("the new group", |a| a.current_channel().is_some_and(|c| c.name == "Moths"));
    assert_eq!(s.groups_called("Moths"), 1);
}

#[gpui_kit::test]
fn an_introduction_is_confirmed_then_posted(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let ada = s.demo.bots[0].me();
    let form = s.update(|a, w, cx| a.debug_introduce(ada.clone(), w, cx));
    s.until_form("people", &form, |f| !f.debug_people().is_empty());
    assert!(s.vcx().update(|_, cx| form.read(cx).debug_people().iter().all(|p| p.aci != ada.0)), "not to themselves");
    pick(&s, &form, 0);
    s.until_form("what to confirm", &form, |f| f.debug_review().is_some());
    let name = s.vcx().update(|_, cx| form.read(cx).debug_review().unwrap().name.clone());
    assert_eq!(s.groups_called(&name), 0, "nothing before the button");
    s.vcx().update(|w, cx| {
        form.update(cx, |f, cx| {
            f.debug_fill(None, Some("You two both like moths."), w, cx);
            f.go(w, cx);
        })
    });
    s.until("their group", |a| a.current_channel().is_some_and(|c| c.name == name));
    let g = s.update(|a, _, _| group_id(&a.current_channel().unwrap().group).unwrap());
    let texts: Vec<String> = s.demo.you.messages(&g, 10, None).into_iter().map(|m| m.body).collect();
    assert_eq!(texts.iter().filter(|t| *t == "You two both like moths.").count(), 1, "{texts:?}");
}
