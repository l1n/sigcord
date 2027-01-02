//! Controls that can't be got at: outside the window, or cut off by what
//! they're in, where nothing scrolls them back. The incoming call's card
//! hung half out of the window for six days with Accept out there; of two
//! hundred pictures a release nobody looks at each, so the demo looks
//! itself, in every state it draws (shots.rs), and a test does in every
//! place it opens (docs/design/edit-loop.md, What's cut off).
//!
//! GPUI's tree for a screen reader has each control, and since our patch
//! what cuts it off too (`push_within`; an axis that scrolls doesn't).
//!
//! Not translated: whoever works on sigcord reads it, in the walk's log.

use serde_json::Value;

/// A control's own margin may be out.
const SLACK: f64 = 2.;

/// The controls in `tree` (`debug_a11y_tree_json`) that are cut off: what
/// each is, where it's made, and by how much on which side.
pub fn in_tree(tree: &str) -> Vec<String> {
    let Ok(tree) = serde_json::from_str::<Value>(tree) else { return vec![] };
    let scale = tree["frame"]["scale_factor"].as_f64().unwrap_or(1.);
    let size = |side: &str| tree["frame"]["viewport_size"][side].as_f64().unwrap_or(0.);
    let window = [0., 0., size("width"), size("height")];
    let mut out: Vec<String> = tree["nodes"].as_object().into_iter().flatten().filter_map(|(_, n)| one(n, scale, window)).collect();
    out.sort();
    out.dedup();
    out
}

fn one(n: &Value, scale: f64, window: [f64; 4]) -> Option<String> {
    let role = n["aria"]["role"].as_str()?;
    let pressed = n["aria"]["on_action"].as_array().is_some_and(|a| a.iter().any(|a| a == "Click"));
    // (A panel is a group that takes clicks only to keep them.)
    if !(pressed && role != "Group") && !matches!(role, "Slider" | "Switch" | "CheckBox" | "TextInput" | "MultilineTextInput") {
        return None;
    }
    let sides = |v: &Value| -> Option<[f64; 4]> { v.as_array()?.iter().map(|x| x.as_f64().map(|x| x / scale)).collect::<Option<Vec<_>>>()?.try_into().ok() };
    let at = sides(&n["bounds"])?;
    if at[2] - at[0] < 1. || at[3] - at[1] < 1. {
        return None;
    }
    // (Cut off by the window too, but for what's in a box that scrolls.)
    let within = sides(&n["within"]).unwrap_or(window);
    let over = [within[0] - at[0], within[1] - at[1], at[2] - within[2], at[3] - within[3]];
    let past: Vec<String> = ["left", "top", "right", "bottom"].iter().zip(over).filter(|(_, by)| *by > SLACK).map(|(side, by)| format!("{by:.0} px past the {side}")).collect();
    if past.is_empty() {
        return None;
    }
    let says = ["label", "value"].iter().filter_map(|k| n["aria"][k].as_str()).find(|s| !s.trim().is_empty()).unwrap_or_default();
    let says: String = says.chars().take(60).collect();
    Some(format!("{role} \"{says}\" {} ({}), {:.0} by {:.0}", past.join(", "), n["source_location"].as_str().unwrap_or("?"), at[2] - at[0], at[3] - at[1]))
}

#[cfg(test)]
mod tests {
    use super::in_tree;
    use core::prelude::v1::test;
    use gpui_kit::*;
    use serde_json::json;

    #[test]
    fn what_counts_as_cut_off() {
        let see = |bounds: [f32; 4], within: serde_json::Value, role: &str| {
            let mut n = json!({"bounds": bounds.map(|l| l * 2.), "source_location": "a.rs:1:2", "aria": {"role": role, "label": "Accept", "on_action": ["Click"]}});
            n["within"] = within;
            in_tree(&json!({"frame": {"scale_factor": 2., "viewport_size": {"width": 500., "height": 400.}}, "nodes": {"a": n}}).to_string())
        };
        let none = serde_json::Value::Null;
        assert!(see([10., 10., 90., 40.], none.clone(), "Button").is_empty());
        assert_eq!(see([10., 380., 90., 420.], none.clone(), "Button"), ["Button \"Accept\" 20 px past the bottom (a.rs:1:2), 80 by 40"]);
        assert_eq!(see([-30., 10., 50., 40.], none.clone(), "Button").len(), 1);
        // A panel, and one that isn't drawn.
        assert!(see([10., 380., 90., 420.], none.clone(), "Group").is_empty());
        assert!(see([600., 380., 600., 420.], none, "Button").is_empty());
        // In a list that scrolls down: further down is all right, a box of
        // its own there too; wider than the list is not.
        let list = json!([200., -2e6, 600., 2e6]);
        assert!(see([110., 900., 290., 940.], list.clone(), "Button").is_empty());
        assert!(see([110., 900., 290., 940.], json!([220., 1780., 580., 1880.]), "Button").is_empty());
        assert_eq!(see([110., 900., 310., 940.], list.clone(), "Button").len(), 1);
    }

    /// A box that cuts off, one that scrolls, with a button far down it in a
    /// box of its own, and one that scrolls in one that cuts off, with a
    /// button too wide for it.
    struct Boxes;
    impl Render for Boxes {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let button = |name: &'static str, wide: f32| div().id(name).flex_none().w(px(wide)).h(px(40.)).role(Role::Button).aria_label(name).on_click(|_, _, _| {});
            let holds = |name: &'static str| div().id(name).flex().flex_col().w(px(100.)).h(px(60.));
            div()
                .size_full()
                .flex()
                .child(holds("cuts").overflow_hidden().child(button("whole", 80.)).child(button("half", 80.)))
                .child(holds("scrolls").overflow_y_scroll().child(div().flex_none().h(px(500.))).child(holds("own").flex_none().overflow_hidden().child(button("further", 80.))))
                .child(holds("outer").overflow_hidden().child(holds("inner").overflow_y_scroll().child(button("one", 80.)).child(button("wide", 130.))))
        }
    }

    #[gpui_kit::test]
    fn what_gpui_says_cuts_it_off(cx: &mut TestAppContext) {
        let window = cx.open_window(size(px(400.), px(300.)), |_, _| Boxes);
        let tree = cx
            .update_window(window.into(), |_, window, cx| {
                window.debug_a11y_ask(true);
                window.refresh();
                window.draw(cx).clear(cx);
                window.debug_a11y_tree_json()
            })
            .unwrap();
        let cut: Vec<String> = in_tree(&tree.expect("the tree")).iter().map(|c| c.split(" (").next().unwrap().to_string()).collect();
        assert_eq!(cut, ["Button \"half\" 20 px past the bottom", "Button \"wide\" 30 px past the right"]);
    }
}
