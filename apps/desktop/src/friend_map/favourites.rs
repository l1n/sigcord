//! What's offered to throw at a friend: up to core's most, each an emoji or
//! a sticker (guild_core's burst favourites), kept on this device.

use crate::says::Says as _;
use super::*;
use guild_core::friend_map::stickers::{Art, ShelfArt};

/// `art` in place `slot`; one that's in another swaps over with it, so all
/// stay different.
fn placed(mut all: Vec<ShelfArt>, slot: usize, art: ShelfArt) -> Vec<ShelfArt> {
    let same = |a: &ShelfArt| match (&a.sticker, &art.sticker) {
        (None, None) => a.emoji == art.emoji,
        (a, b) => a == b,
    };
    let other = all.iter().position(same);
    match other {
        _ if slot >= all.len() => {
            if other.is_none() {
                all.push(art);
            }
        }
        Some(o) => all.swap(o, slot),
        None => all[slot] = art,
    }
    all
}

impl MapScreen {
    fn keep_favourites(&mut self, all: Vec<Art>, cx: &mut Context<Self>) {
        let c = self.client.clone();
        self.run(cx, async move { c.map_burst_quick(all).await }, |s, _, _| s.said = None);
    }

    pub(super) fn render_favourites(&mut self, cx: &mut Context<Self>) -> Div {
        let rules = self.view.burst_rules.clone();
        let mut slots = div().flex().flex_wrap().gap_2();
        for i in 0..rules.quick_most.min(rules.quick.len() + 1) {
            let what = match rules.quick.get(i) {
                Some(a) => self.sticker_art(&a.emoji, &a.files, &a.sticker, 28., cx),
                None => tw::icon("plus", px(18.)).text_color(t::muted()).into_any_element(),
            };
            slots = slots.child(
                div()
                    .id(("map-slot", i))
                    .debug_selector(move || format!("map-slot-{i}"))
                    .size(px(46.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(t::chip())
                    .border_2()
                    .border_color(if self.slot == Some(i) { t::accent() } else { t::chip() })
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(what)
                    .says(rules.quick.get(i).map_or_else(|| P.add.to_string(), |a| guild_core::spoken::sticker(&a.emoji)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.slot = if s.slot == Some(i) { None } else { Some(i) };
                        s.load_shelves(cx);
                        cx.notify();
                    })),
            );
        }
        let chosen = self.slot.and_then(|i| rules.quick.get(i).cloned());
        let shelves = self.slot.map(|slot| {
            self.render_shelves(
                chosen.as_ref(),
                Rc::new(move |s: &mut MapScreen, art, cx: &mut Context<MapScreen>| {
                    let all = placed(s.view.burst_rules.quick.clone(), slot, art);
                    s.slot = None;
                    s.keep_favourites(all.iter().map(|a| a.art()).collect(), cx);
                }),
                cx,
            )
        });
        let reset = Button::new("map-slots-reset").small().ghost().label(rules.quick_reset).on_click(cx.listener(|s, _, _, cx| {
            s.slot = None;
            s.keep_favourites(vec![], cx);
        }));
        div().debug_selector(|| "map-favourites".into()).flex().flex_col().gap_2().child(slots).children(shelves).child(div().flex().child(div().debug_selector(|| "map-slots-reset".into()).child(reset)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn favourites_stay_different() {
        let art = |e: &str| ShelfArt { emoji: e.into(), files: vec![], sticker: None };
        let say = |v: Vec<ShelfArt>| v.into_iter().map(|a| a.emoji).collect::<String>();
        let all = vec![art("a"), art("b"), art("c")];
        assert_eq!(say(placed(all.clone(), 1, art("x"))), "axc");
        assert_eq!(say(placed(all.clone(), 0, art("c"))), "cba");
        assert_eq!(say(placed(all.clone(), 3, art("x"))), "abcx");
        assert_eq!(say(placed(all.clone(), 3, art("b"))), "abc");
        assert_eq!(say(placed(all, 1, art("b"))), "abc");
    }
}
