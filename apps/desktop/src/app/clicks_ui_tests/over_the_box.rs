//! The lists that open over the message box (app/composer_lists.rs): all of
//! a server's commands are more than a window is high, and the first went
//! off its top, where no wheel or key brought them back.

use super::*;
use core::prelude::v1::test;

impl Sweep {
    /// The list's rows that are cut off, by what they say.
    fn rows_cut(&self) -> Vec<String> {
        self.stops();
        let tree = self.vcx().update(|w, _| w.debug_a11y_tree_json()).expect("the tree");
        crate::cut_off::in_tree(&tree).into_iter().filter(|c| c.starts_with("ListBoxOption")).collect()
    }
}

#[gpui_kit::test]
fn every_row_over_the_box_can_be_got_at(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.cx.update(|cx| crate::zoom::init(None, cx));
    for window in [size(px(WINDOW.0), px(WINDOW.1)), crate::zoom::LEAST] {
        s.open(Scene::General);
        s.vcx().simulate_resize(window);
        s.draw();
        for typed in ["/", "@", ":sm"] {
            s.update(|a, w, cx| a.debug_type(typed, w, cx));
            s.until(&format!("the list for {typed}"), |a| match typed {
                "/" => a.slash.is_some(),
                "@" => a.mention.is_some(),
                _ => a.emoji_popup.is_some(),
            });
            s.draw();
            assert_eq!(s.rows_cut(), Vec::<String>::new(), "{typed} at {window:?}");

            // Up from the first row is the last, and it's brought into view.
            for (key, by) in [("up", -1), ("down", 1)] {
                s.update(|a, _, cx| match typed {
                    "/" => a.move_slash(by, cx),
                    "@" => a.move_mention(by, cx),
                    _ => a.move_emoji(by, cx),
                });
                s.draw();
                s.draw();
                let scale = s.vcx().update(|w, _| w.scale_factor());
                let on = s.stops().into_iter().find(|x| x.role == "ListBoxOption" && x.on()).expect("the row it's on");
                let [_, top, _, bottom] = on.at.expect("drawn").map(|l| l / scale);
                let list = s.vcx().debug_bounds("list-over-box").expect("the list");
                assert!(top >= f32::from(list.top()) - 1. && bottom <= f32::from(list.bottom()) + 1., "{typed} at {window:?}, {key}: {} from {top} to {bottom}, its list {list:?}", on.says);
            }
        }
    }
}
