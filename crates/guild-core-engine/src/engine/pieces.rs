//! Control messages that come in pieces, as one that names many channels
//! does. Its file comes with one of them, and the whole is made by whichever
//! comes last. What's lost on the way is said in the log: nothing else shows
//! that somebody's answer came in part.

use super::*;

impl Engine {
    /// A control message, or a piece of one: what it says with the files it
    /// came with, once it's whole.
    pub(super) fn control_piece(&mut self, author: &Aci, body: &str, files: Vec<Attachment>) -> Option<(ControlEvent, Vec<Attachment>)> {
        let now = self.now();
        let id = control::message_id(body).map(|id| (author.clone(), id.to_string()));
        match self.reassembler.push(author, body, now) {
            Ok(Some(ev)) => {
                let kept = id.and_then(|id| self.piece_files.remove(&id));
                Some((ev, if files.is_empty() { kept.unwrap_or_default() } else { files }))
            }
            Ok(None) => {
                if let Some(id) = id.filter(|_| !files.is_empty()) {
                    self.piece_files.insert(id, files);
                }
                None
            }
            Err(e) => {
                id.and_then(|id| self.piece_files.remove(&id));
                tracing::debug!("bad control message from {author:?}: {e}");
                None
            }
        }
    }

    /// Messages whose other pieces haven't come in ten minutes are given up:
    /// how many pieces of how many had come.
    pub fn pieces_lost(&mut self) -> Vec<(usize, usize)> {
        let now = self.now();
        let lost = self.reassembler.lost(now);
        for (author, id, have, of) in &lost {
            self.piece_files.remove(&(author.clone(), id.clone()));
            // Not translated: for the log.
            tracing::warn!("only {have} of {of} pieces of a control message came from {author:?} in ten minutes: what it said is lost");
        }
        lost.into_iter().map(|(.., have, of)| (have, of)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::history_again::tests::{aci, asked, joined, pass};
    use super::*;

    const CONTROL: GroupId = GroupId([9; 32]);

    /// An answer that takes two messages, the file with the last, as it's
    /// sent (`Command::AnswerHistory`).
    fn answer(e: &Engine) -> [BackendEvent; 2] {
        let id = e.history_asked.keys().next().unwrap().clone();
        let many = (0..40).map(|_| GroupId(rand_id()));
        let mine: Vec<GroupId> = e.history_asked[&id].left.iter().copied().collect();
        let head = ControlEvent::HistoryRef { groups: mine.into_iter().chain(many).collect(), id, key: "k".into(), count: 1, sha256: String::new(), all: vec![] };
        let bodies = control::encode(&head);
        assert_eq!(bodies.len(), 2);
        let file: Attachment = serde_json::from_value(serde_json::json!({"id": "f", "content_type": "x"})).unwrap();
        let of = |(i, body): (usize, String)| BackendEvent::Message {
            group: CONTROL,
            author: aci(2),
            sent_at: 1000 + i as u64,
            body,
            quote: None,
            sticker: None,
            attachments: if i == 1 { vec![file.clone()] } else { vec![] },
            edit_of: None,
            meta: Default::default(),
        };
        let pieces: Vec<BackendEvent> = bodies.into_iter().enumerate().map(of).collect();
        pieces.try_into().unwrap()
    }

    fn rand_id() -> [u8; 32] {
        let mut id = [0; 32];
        id[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
        id[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
        id
    }

    fn fetched(cmds: &[Command]) -> usize {
        cmds.iter().filter(|c| matches!(c, Command::FetchHistory { attachment, .. } if attachment.id == "f")).count()
    }

    #[test]
    fn an_answer_in_two_messages_is_read() {
        let (mut e, _) = joined(2);
        let [first, last] = answer(&e);
        assert_eq!(fetched(&e.handle(first).1), 0);
        assert_eq!(fetched(&e.handle(last).1), 1);
        pass(&mut e, 10);
        assert!(e.pieces_lost().is_empty());
    }

    #[test]
    fn and_when_the_last_comes_first() {
        let (mut e, _) = joined(2);
        let [first, last] = answer(&e);
        assert_eq!(fetched(&e.handle(last).1), 0);
        assert_eq!(fetched(&e.handle(first).1), 1);
        assert!(e.piece_files.is_empty());
    }

    /// Whole, and nothing we can read: its file isn't kept.
    #[test]
    fn what_cant_be_read_leaves_nothing() {
        let (mut e, _) = joined(2);
        let [first, last] = answer(&e);
        let BackendEvent::Message { body, attachments, .. } = last else { unreachable!() };
        let id = control::message_id(&body).unwrap().to_string();
        assert!(e.control_piece(&aci(2), &body, attachments).is_none() && e.piece_files.len() == 1);
        assert!(e.control_piece(&aci(2), &format!("{}{id} 1/2 !", control::PREFIX), vec![]).is_none());
        assert!(e.piece_files.is_empty() && e.pieces_lost().is_empty());
        drop(first);
    }

    /// One that never comes: the log says so, and the history is asked for
    /// again, for nobody has answered as far as we know.
    #[test]
    fn a_piece_that_never_comes_is_noticed() {
        for which in [0, 1] {
            let (mut e, chans) = joined(2);
            let one = answer(&e).into_iter().nth(which).unwrap();
            assert_eq!(fetched(&e.handle(one).1), 0);
            pass(&mut e, 9);
            assert!(e.pieces_lost().is_empty() && e.ask_history_due().is_empty());
            pass(&mut e, 1);
            assert_eq!(asked(&e.ask_history_due()).into_iter().collect::<BTreeSet<_>>(), chans.into());
            assert_eq!(e.pieces_lost(), [(1, 2)]);
            assert!(e.pieces_lost().is_empty() && e.piece_files.is_empty(), "once");
        }
    }
}
