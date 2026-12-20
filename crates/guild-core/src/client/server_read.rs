//! Mark a whole server read: the desktop's Shift+Esc and server menu, and
//! the phone's rail long-press, one rule (see DESIGN.md, Navigation).

use super::*;

impl Client {
    /// Every channel of `server` we're in with something unread (or a
    /// mention) is read, as opening each would read it. Not Home's chats:
    /// that would send read receipts to everyone at once. How many were.
    /// The server menus offer it where the tree's `can_mark_read` says,
    /// from the same rule (`chat_flags::server_to_read`).
    pub fn mark_server_read(&self, server: &str) -> usize {
        if server == crate::HOME {
            return 0;
        }
        let tree = self.channels(server);
        let unread: Vec<GroupId> = crate::views::chat_flags::server_to_read(&tree.categories).filter_map(|c| GroupId::from_base64(&c.group).ok()).collect();
        for g in &unread {
            self.mark_read(g);
        }
        unread.len()
    }
}
