//! The composers' placeholders in core's words (`app_words::placeholder`,
//! the phone's too): "Message #general", "Message @Ada", a thread's name;
//! "Add a caption" while files wait (`chat_words::waiting_placeholder`).
//! The channel's box said only "Message", and a thread's "Message the
//! thread" until it loaded. Kept in step as the chat, the thread or its
//! name changes.

use super::*;

impl GuildApp {
    /// Each open composer's placeholder, for `ch` (the open chat) and the
    /// open thread.
    pub(super) fn sync_placeholders(&mut self, ch: Option<&ChannelView>, window: &mut Window, cx: &mut Context<Self>) {
        // Files waiting for a new message (not under an edit): core's
        // caption words instead, the phone's too.
        let waiting = |files: &[PendingFile], once: bool| (!files.is_empty() && self.editing.is_none()).then(|| guild_core::chat_words::waiting_placeholder(once).to_string());
        if let Some(ch) = ch {
            let once = self.view_once && guild_core::staging::view_once_ok(&staged_files(&self.pending_files), guild_core::paste::Composer::Chat);
            let want = waiting(&self.pending_files, once).unwrap_or_else(|| guild_core::app_words::placeholder(&ch.kind, &ch.name, ch.note_to_self));
            set(&self.composer, want, window, cx);
        }
        if let Some((composer, v, files)) = self.thread.as_ref().and_then(|t| Some((t.composer.clone(), t.view.as_ref()?, t.files.as_slice()))) {
            let want = waiting(files, false).unwrap_or_else(|| guild_core::app_words::placeholder("thread", &v.name, false));
            set(&composer, want, window, cx);
        }
    }
}

/// `want` on `input`, if it says something else (a change redraws it).
fn set(input: &Entity<MessageBox>, want: String, window: &mut Window, cx: &mut App) {
    if input.read(cx).presentation().placeholder().as_ref() != want.as_str() {
        input.update(cx, |s, cx| s.set_placeholder(want, window, cx));
    }
}
