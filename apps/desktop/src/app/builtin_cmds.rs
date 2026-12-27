//! Sending what may be more than a message: core runs a built-in "/"
//! command (see DESIGN.md, Built-in slash commands) or a typed shortcut
//! (docs/design/composing.md), or sends the text as typed
//! (`Client::run_typed`). What's left is the app's: a notice, core's
//! question before a hard-to-undo one, or what to open.

use super::screening::Restore;
use super::*;
use guild_core::client::{SlashOpen, SlashOutcome, TypedIn};

impl GuildApp {
    /// The composer's send, for text core may run
    /// (`guild_core::typed_shortcut::runs`).
    pub(super) fn send_command(&mut self, window: &mut Window, cx: &mut Context<Self>, g: GroupId, text: String, reply: Option<MessageRef>, restore: Restore) {
        let at = TypedIn { group: g, thread: None, seen: self.messages.last().map(Into::into) };
        self.run_typed_command(window, cx, at, text, reply, false, Some(restore));
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn run_typed_command(&mut self, window: &mut Window, cx: &mut Context<Self>, at: TypedIn, text: String, reply: Option<MessageRef>, confirmed: bool, restore: Option<Restore>) {
        let g = at.group;
        let h = {
            let (c, at, text, reply) = (self.client.clone(), at.clone(), text.clone(), reply.clone());
            self.rt.spawn(async move {
                if at.thread.is_none() {
                    c.typing_started(&g, false).await;
                }
                c.run_typed(&at, &text, reply.as_ref(), confirmed).await
            })
        };
        let (group, thread) = (g.to_base64(), at.thread.as_ref().map(|t| t.1.clone()));
        cx.spawn_in(window, async move |this, cx| {
            let res = h.await;
            let _ = this.update_in(cx, |a, w, cx| match res {
                Ok(Ok(out)) => {
                    // /giphy only opens the picker: the GIF picked is the reply.
                    let picks = matches!(out, SlashOutcome::Open { open: SlashOpen::Gifs { .. } });
                    if picks && thread.is_none() && a.reply.is_none() && a.selected_group.as_ref() == Some(&group) {
                        a.reply = restore.and_then(|r| r.reply);
                    }
                    a.command_outcome(out, at, text, reply, w, cx)
                }
                // What was typed comes back to fix.
                Ok(Err(e)) => a.send_refused(e, group, thread, restore, w, cx),
                Err(e) => a.notify_error(e.to_string(), cx),
            });
        })
        .detach();
    }

    fn command_outcome(&mut self, out: SlashOutcome, at: TypedIn, text: String, reply: Option<MessageRef>, window: &mut Window, cx: &mut Context<Self>) {
        let g = at.group;
        match out {
            SlashOutcome::Sent { .. } | SlashOutcome::Acted => {
                self.send_went(&g.to_base64(), at.thread.as_ref().map(|t| &t.1), cx);
            }
            SlashOutcome::Done { notice } => self.notify_error(notice, cx),
            SlashOutcome::Confirm { confirm } => {
                let app = cx.entity();
                forms::confirm_asked(window, cx, confirm, None, move |w, cx| {
                    let (at, text, reply) = (at.clone(), text.clone(), reply.clone());
                    app.update(cx, |a, cx| a.run_typed_command(w, cx, at, text, reply, true, None));
                });
            }
            SlashOutcome::Open { open } => match open {
                SlashOpen::Invite if self.client.is_plain_group(&g) => {
                    self.open_add_people(g.to_base64(), window, cx);
                }
                SlashOpen::Invite => forms::open_invite(cx.entity(), self, window, cx),
                SlashOpen::Chat { group } => {
                    // A chat just started is listed under Signal.
                    if self.selected_server == HOME {
                        self.reload_tree();
                    }
                    self.navigate(None, group, cx);
                }
                SlashOpen::Thread { id, .. } => self.open_thread(id, window, cx),
                SlashOpen::Gifs { query } => self.open_gif_search(&query, window, cx),
            },
        }
    }
}
