//! Dragging channels and categories in the sidebar (manage_channels only).
//! A channel dropped on another goes before it; on a category's name, to
//! the top of that category; on the gap after a category, to its end. A
//! category dropped on another goes before it; on the gap after one, after
//! it (the gap after the last moves it to the end).

use super::*;
use guild_core::{CategoryId, ChannelId};

/// Where a dropped channel goes in its category.
pub(super) enum Place {
    Before(String),
    Top,
    End,
}

#[derive(Clone)]
pub(super) struct DraggedChannel {
    pub id: String,
    pub name: String,
}

#[derive(Clone)]
pub(super) struct DraggedCategory {
    pub id: String,
    pub name: String,
}

/// What follows the pointer while dragging.
pub(super) struct DragGhost(String);

impl Render for DragGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded(px(4.))
            .bg(t::selected())
            .border_1()
            .border_color(t::accent())
            .shadow_lg()
            .text_sm()
            .text_color(t::text_strong())
            .child(SharedString::from(self.0.clone()))
    }
}

pub(super) fn ghost(label: String, cx: &mut App) -> Entity<DragGhost> {
    cx.new(|_| DragGhost(label))
}

/// Where in `ids` (siblings, the moved one left out) to insert: before
/// `before`, or at the end.
pub(super) fn index_before(ids: &[String], before: Option<&str>) -> usize {
    before.and_then(|b| ids.iter().position(|i| i == b)).unwrap_or(ids.len())
}

impl GuildApp {
    /// Move a channel into `category` (None: no category), before `before`
    /// or at the end. Indexes count every channel there, hidden ones too.
    pub(super) fn drop_channel(&mut self, chan: &str, category: Option<String>, place: Place, cx: &mut Context<Self>) {
        let (Some(sid), Some(m)) = (self.server_id(), self.manifest.as_ref()) else { return };
        if matches!(&place, Place::Before(b) if b == chan) {
            return;
        }
        let siblings: Vec<String> = m
            .channel_tree()
            .into_iter()
            .find(|(k, _)| k.map(|k| k.id.0.clone()) == category)
            .map(|(_, chans)| chans.iter().map(|c| c.id.0.clone()).filter(|id| id != chan).collect())
            .unwrap_or_default();
        let index = match &place {
            Place::Before(b) => index_before(&siblings, Some(b)),
            Place::Top => 0,
            Place::End => siblings.len(),
        };
        let (id, cat) = (ChannelId(chan.to_string()), category.map(CategoryId));
        self.run(cx, move |c| async move { c.move_channel(&sid, &id, cat, index).await });
    }

    /// Move a category before another, or after one (`after`: None for
    /// the top).
    pub(super) fn drop_category(&mut self, cat: &str, place: Result<String, Option<String>>, cx: &mut Context<Self>) {
        let (Some(sid), Some(m)) = (self.server_id(), self.manifest.as_ref()) else { return };
        if matches!(&place, Ok(b) | Err(Some(b)) if b == cat) {
            return;
        }
        let mut cats: Vec<(i32, String, String)> = m.categories.iter().map(|c| (c.position, c.name.clone(), c.id.0.clone())).collect();
        cats.sort();
        let ids: Vec<String> = cats.into_iter().map(|c| c.2).filter(|id| id != cat).collect();
        let index = match &place {
            Ok(before) => index_before(&ids, Some(before)),
            Err(None) => 0,
            Err(Some(after)) => ids.iter().position(|i| i == after).map_or(ids.len(), |i| i + 1),
        };
        let id = CategoryId(cat.to_string());
        self.run(cx, move |c| async move { c.move_category(&sid, &id, index).await });
    }

    /// The gap after a category's channels: drop a channel there to put it
    /// last.
    pub(super) fn render_drop_end(&mut self, ci: usize, category: Option<String>, cx: &mut Context<Self>) -> AnyElement {
        let after = category.clone();
        div()
            .id(("drop-end", ci))
            .h(px(6.))
            .rounded(px(2.))
            .drag_over::<DraggedChannel>(|s, _, _, _| s.bg(t::link()))
            .drag_over::<DraggedCategory>(|s, _, _, _| s.bg(t::link()))
            .on_drop(cx.listener(move |this, d: &DraggedChannel, _, cx| this.drop_channel(&d.id, category.clone(), Place::End, cx)))
            .on_drop(cx.listener(move |this, d: &DraggedCategory, _, cx| this.drop_category(&d.id, Err(after.clone()), cx)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::index_before;
    use core::prelude::v1::test;

    #[test]
    fn drops_before_or_at_the_end() {
        let ids: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        assert_eq!(index_before(&ids, Some("a")), 0);
        assert_eq!(index_before(&ids, Some("c")), 2);
        assert_eq!(index_before(&ids, None), 3);
        assert_eq!(index_before(&ids, Some("gone")), 3);
    }
}
