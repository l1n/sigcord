//! Notifications while App lock has sigcord locked: who, but not what, and
//! nothing to answer with (docs/design/app-lock.md, Notifications).

use super::*;
pub(super) use crate::app_lock::words::LOCKED_MESSAGE;
use crate::app_lock::words::{LOCKED_EVENT, LOCKED_REACTION};

/// Events' and reactions' kept to say again. A chat's is made anew from its
/// messages.
const KEEP: usize = 32;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Lock {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on: bool,
    /// It has just been locked or unlocked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    turned: bool,
    /// Events' and reactions' that may be up, as they'd be unlocked, the
    /// newest last. (The app keeps this in memory alone.)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    up: Vec<Shown>,
}

impl Lock {
    pub fn is_empty(&self) -> bool {
        *self == Default::default()
    }
}

impl FoldState {
    /// sigcord is locked now, or isn't: the next [`fold`] says what's up
    /// again to match.
    pub fn lock(&mut self, on: bool) {
        self.lock.turned |= self.lock.on != on;
        self.lock.on = on;
    }

    /// What a fold came to, for a locked sigcord if it is, and with what's
    /// up said again if that has just changed.
    pub fn locked(&mut self, gone: &[String], shown: &mut Vec<Shown>) {
        let Lock { on, turned, up } = &mut self.lock;
        up.retain(|s| !gone.contains(&s.tag) && !shown.iter().any(|n| n.tag == s.tag));
        if std::mem::take(turned) {
            let again = |s: Shown| Shown { quiet: true, silent: false, mention: false, ..s };
            shown.extend(up.drain(..).map(again));
            let chats = self.chats.iter().filter(|(g, c)| c.said > 0 && !shown.iter().any(|s| s.tag == **g));
            let chats: Vec<Shown> = chats.map(|(g, c)| again(chat_shown(g, c, *on))).collect();
            shown.extend(chats);
        }
        up.extend(shown.iter().filter(|s| s.event.is_some() || s.message.is_some()).cloned());
        up.drain(..up.len().saturating_sub(KEEP));
        if *on {
            shown.iter_mut().for_each(hush);
        }
    }
}

/// It keeps the names, and loses the rest and its buttons. (A chat's
/// messages have gone already, `chat_shown`'s; one for many names chats
/// alone.)
fn hush(s: &mut Shown) {
    (s.locked, s.reply) = (true, false);
    if s.event.is_some() {
        s.body = LOCKED_EVENT.text().into();
    } else if s.message.is_some() {
        s.body = LOCKED_REACTION.text().into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::Reacted;

    const T: u64 = 1_000_000;

    fn note(group: &str, author: &str, body: &str, at: u64) -> Notification {
        Notification {
            group: group.into(),
            title: format!("#{group}"),
            author: author.into(),
            author_name: author.into(),
            body: body.into(),
            sent_at: at,
            can_send: true,
            ..Default::default()
        }
    }

    fn all_kinds() -> Vec<Notification> {
        vec![
            note("g1", "Ada", "secret one", 1),
            note("g1", "Bo", "secret two", 2),
            Notification { direct: true, title: "Cy".into(), ..note("g2", "Cy", "secret three", 3) },
            Notification { reacted: Some(Reacted::New), ..note("g3", "", "Di: 👍 to secret four", 4) },
            Notification { event: Some("e1".into()), title: "Owls".into(), body: "secret party is starting now".into(), ..Default::default() },
        ]
    }

    fn lines(f: &Folded) -> Vec<(&str, &str, &str, bool, bool)> {
        let mut v: Vec<_> = f.shown.iter().map(|s| (s.tag.as_str(), s.title.as_str(), s.body.as_str(), s.quiet, s.reply)).collect();
        v.sort();
        v
    }

    /// Locked: the names, and nothing said. Unlocked: said again in full,
    /// without a sound; and back.
    #[test]
    fn who_but_not_what() {
        let mut s = FoldState::default();
        s.lock(true);
        let f = fold(&mut s, all_kinds(), None, T);
        assert!(!serde_json::to_string(&f).unwrap().contains("secret"), "{f:?}");
        assert!(f.shown.iter().all(|s| s.locked));
        let hushed = [
            ("event:e1", "Owls", LOCKED_EVENT.text(), false, false),
            ("g1", "#g1", "Bo: Locked message (+1 more)", false, false),
            ("g2", "Cy", "Locked message", false, false),
            ("reactions:g3:4", "#g3", LOCKED_REACTION.text(), false, false),
        ];
        assert_eq!(lines(&f), hushed);
        assert_eq!(f.shown.iter().find(|s| s.tag == "g1").unwrap().messages.iter().map(|m| (m.name.as_str(), m.text.as_str())).collect::<Vec<_>>(), [("Ada", LOCKED_MESSAGE.text()), ("Bo", LOCKED_MESSAGE.text())]);
        assert!(fold(&mut s, vec![], None, T + 1).shown.is_empty(), "once");
        s.lock(false);
        let f = fold(&mut s, vec![], None, T + 2);
        assert_eq!(
            lines(&f),
            [
                ("event:e1", "Owls", "secret party is starting now", true, false),
                ("g1", "#g1", "Bo: secret two (+1 more)", true, true),
                ("g2", "Cy", "secret three", true, true),
                ("reactions:g3:4", "#g3", "Di: 👍 to secret four", true, false),
            ]
        );
        assert!(f.shown.iter().all(|s| !s.locked && !s.silent));
        s.lock(true);
        assert_eq!(lines(&fold(&mut s, vec![], None, T + 3)), hushed.map(|(a, b, c, _, e)| (a, b, c, true, e)));
    }

    /// Only what's up is said again: not what was read, nor a chat in front.
    #[test]
    fn what_has_gone_stays_gone() {
        let mut s = FoldState::default();
        fold(&mut s, all_kinds(), None, T);
        fold(&mut s, vec![Notification { read: Some(0), read_up_to: 9, ..note("g1", "", "", 0) }], None, T + 10);
        fold(&mut s, vec![Notification { reacted: Some(Reacted::Gone), ..note("g3", "", "", 4) }], None, T + 20);
        s.lock(true);
        s.lock(false);
        s.lock(true);
        assert_eq!(lines(&fold(&mut s, vec![], Some("g2"), T + 30)).iter().map(|l| l.0).collect::<Vec<_>>(), ["event:e1"]);
    }

    /// Another in a chat whose alert is held back: what's up is hushed now,
    /// and the new one shows, hushed, when it's due.
    #[test]
    fn with_one_held() {
        let mut s = FoldState::default();
        fold(&mut s, vec![note("g1", "Ada", "secret one", 1)], None, T);
        let f = fold(&mut s, vec![note("g1", "Ada", "secret two", 2)], None, T + 1_000);
        assert_eq!((f.shown.len(), f.wake_at), (0, Some(T + PER_CHAT_MS)));
        s.lock(true);
        let f = fold(&mut s, vec![], None, T + 2_000);
        assert_eq!((lines(&f)[0].2, f.shown[0].quiet, f.wake_at), ("Ada: Locked message (+1 more)", true, Some(T + PER_CHAT_MS)));
        let f = fold(&mut s, vec![], None, T + PER_CHAT_MS);
        assert_eq!((lines(&f)[0].2, f.shown[0].quiet), ("Ada: Locked message (+1 more)", false));
    }

    /// Through the phone's JSON, as every fold there.
    #[test]
    fn the_state_survives_json() {
        let mut s = FoldState::default();
        fold(&mut s, all_kinds(), None, T);
        s.lock(true);
        let mut back: FoldState = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        assert_eq!(fold(&mut back, vec![], None, T + 1).shown.len(), 4);
        assert_eq!(serde_json::to_string(&FoldState::default()).unwrap(), r#"{"chats":{}}"#);
    }
}
