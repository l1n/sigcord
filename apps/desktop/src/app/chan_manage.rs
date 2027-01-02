//! A server channel's right-click, for people who manage channels: Edit
//! Channel, Permissions and Delete Channel, as the phone's channel sheet has
//! them (admin.dart, showChannelSheet), by the same core flags: Manage
//! Channels for each, and Manage Roles as well for Permissions (overrides
//! are manage_roles in core; the settings' Permissions page asks the same).
//! Each opens the computer's own form: the channel's settings (the gear's),
//! the same on its Permissions page, and core's question before deleting.
//! After the notification items, before Developer Mode's ids, as Discord
//! orders its channel menu.

use super::*;
use moderation::menu_item;

#[cfg(test)]
mod ui_tests;

impl GuildApp {
    /// The rows for `menu`'s channel, under a line: none outside a server
    /// or where the tree's `can` says we may not.
    pub(super) fn chan_manage_items(&mut self, menu: &ChanMenu, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let can = self.tree.can;
        if !menu.in_server || !can.manage_channels {
            return vec![];
        }
        let Some(ch) = self.tree.categories.iter().flat_map(|c| &c.channels).find(|c| c.group == menu.group).cloned() else { return vec![] };
        let mut rows = vec![div().h(px(1.)).mx_1().my_0p5().bg(t::hover_strong()).into_any_element()];
        let id = ch.id.clone();
        rows.push(
            menu_item("chan-menu-edit", guild_core::menu_words::EDIT_CHANNEL.text(), false)
                .on_click(cx.listener(move |this, _, w, cx| {
                    this.chan_menu = None;
                    forms::open_channel_settings(cx.entity(), this, id.clone(), w, cx);
                }))
                .into_any_element(),
        );
        if can.manage_roles {
            let id = ch.id.clone();
            rows.push(
                menu_item("chan-menu-perms", guild_core::menu_words::PERMISSIONS.text(), false)
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.chan_menu = None;
                        forms::open_channel_settings_page(cx.entity(), this, id.clone(), true, w, cx);
                    }))
                    .into_any_element(),
            );
        }
        let (id, name) = (ch.id.clone(), ch.name.clone());
        rows.push(
            menu_item("chan-menu-delete", guild_core::menu_words::DELETE_CHANNEL.text(), true)
                .on_click(cx.listener(move |this, _, w, cx| {
                    this.chan_menu = None;
                    let Some(sid) = this.server_id() else { return };
                    // Core's question first (asks::delete_channel_confirm).
                    forms::confirm_delete_channel(cx.entity(), sid, guild_core::ChannelId(id.clone()), name.clone(), w, cx);
                }))
                .into_any_element(),
        );
        rows
    }
}
