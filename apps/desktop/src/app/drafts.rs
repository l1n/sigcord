//! What was typed or picked in each chat and not sent, so it's there when
//! the chat is opened again (docs/design/composing.md, Drafts), as on the
//! phone. One box serves every chat, and took its words along to the next
//! one. Kept while the app runs, not on disk.

use super::*;
use gpui_kit::component::input::InputContent;
use guild_core::engine::waiting_replies::after;

#[derive(Default)]
pub(super) struct Drafts {
    /// Whose words are in the box.
    at: Option<String>,
    /// The files that waited there when it was left (`clear_channel_state`
    /// has no box to read), and whether as view-once.
    files: Option<(Vec<PendingFile>, bool)>,
    of: HashMap<String, Draft>,
    /// Threads', by id: each has a box of its own, kept as it was left, and
    /// the files that waited there.
    threads: HashMap<String, ThreadBox>,
}

type ThreadBox = (Entity<MessageBox>, Vec<PendingFile>);

struct Draft {
    text: InputContent,
    files: Vec<PendingFile>,
    view_once: bool,
}

impl Drafts {
    /// Something is written somewhere, and would go with a restart.
    #[cfg_attr(feature = "app-store", allow(dead_code))] // Only an update restarts.
    pub(super) fn any(&self) -> bool {
        !self.of.is_empty() || !self.threads.is_empty()
    }
}

impl GuildApp {
    /// The open chat is being left: its files stay behind.
    pub(super) fn leave_files(&mut self) {
        let files = (std::mem::take(&mut self.pending_files), std::mem::take(&mut self.view_once));
        // The first left since the box was last drawn is the box's.
        if self.drafts.files.is_none() {
            self.drafts.files = Some(files);
        }
    }

    /// The open thread is being left, whoever closes it: its box stays.
    pub(super) fn leave_thread(&mut self) {
        if self.composer_picker.is_some_and(|p| p.at() == paste::Stage::Thread) {
            self.composer_picker = None;
        }
        if let Some(t) = self.thread.take() {
            self.drafts.threads.insert(t.id, (t.composer, t.files));
        }
    }

    /// The box a thread was left with, if anything's in it.
    pub(super) fn thread_box(&mut self, id: &str) -> Option<ThreadBox> {
        self.drafts.threads.remove(id)
    }

    /// Before drawing: the box holds the open chat's words.
    pub(super) fn sync_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drafts.threads.retain(|_, (b, files)| !files.is_empty() || !b.read(cx).value().trim().is_empty());
        if self.drafts.at == self.selected_group {
            // Tapped again, or left and come back between two frames.
            if let Some((files, once)) = self.drafts.files.take().filter(|_| self.pending_files.is_empty()) {
                (self.pending_files, self.view_once) = (files, once);
            }
            return;
        }
        let text = self.composer.read(cx).content();
        let (files, view_once) = self.drafts.files.take().unwrap_or_default();
        let left = std::mem::replace(&mut self.drafts.at, self.selected_group.clone());
        if let Some(left) = left.filter(|_| !files.is_empty() || !self.composer.read(cx).value().trim().is_empty()) {
            self.drafts.of.insert(left, Draft { text, files, view_once });
        }
        let next = self.selected_group.as_ref().and_then(|g| self.drafts.of.remove(g));
        match next {
            Some(d) => {
                message_box::put(&self.composer, d.text, window, cx);
                if self.pending_files.is_empty() {
                    (self.pending_files, self.view_once) = (d.files, d.view_once);
                }
            }
            None if self.composer.read(cx).value().is_empty() => {}
            None => self.composer.update(cx, |s, cx| s.set_value("", window, cx)),
        }
        self.close_lists();
    }

    /// A send was refused after its chat was left: what it had goes back
    /// there, unless something newer is.
    pub(super) fn draft_back(&mut self, group: &str, text: &str, files: Vec<PendingFile>) {
        let text = self.source_to_content(text);
        self.drafts.of.entry(group.to_string()).or_insert(Draft { text, files, view_once: false });
    }

    /// `text` for `group` from outside its box (a reply that waited behind
    /// App lock): after what's there.
    pub(super) fn draft_add(&mut self, group: &str, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        // The box is the open chat's from here on.
        self.sync_draft(window, cx);
        if self.selected_group.as_deref() == Some(group) {
            let text = if self.composer.read(cx).value().trim().is_empty() { text.to_string() } else { format!("\n{text}") };
            self.composer.update(cx, |s, cx| {
                let end = s.value().len();
                s.set_selected_range(end..end, cx);
                s.insert(text, window, cx);
            });
        } else {
            let d = self.drafts.of.entry(group.to_string()).or_insert_with(|| Draft { text: InputContent::new(""), files: vec![], view_once: false });
            let mut all = InputContent::new(after(d.text.text(), text));
            for t in d.text.tokens() {
                if let Ok(c) = all.clone().with_token(t.range(), t.token().clone()) {
                    all = c;
                }
            }
            d.text = all;
        }
        cx.notify();
    }

    /// The same for a thread, its text in its box again.
    pub(super) fn thread_draft_back(&mut self, id: &str, composer: Entity<MessageBox>, files: Vec<PendingFile>) {
        self.drafts.threads.entry(id.to_string()).or_insert((composer, files));
    }
}
