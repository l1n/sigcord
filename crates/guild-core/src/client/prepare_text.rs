//! What was typed, made into what goes out: the one way for a message, an
//! edit and a file's caption. The apps hand core the text as typed (with
//! `<@aci>` for picked mentions: crate::mention) and do nothing to it
//! themselves, so the same words reach people the same from either
//! (see DESIGN.md, What we type).

use super::*;

impl Client {
    /// AutoMod's check, on what was typed and on what goes out; trailing
    /// space trimmed (leading space is kept, as
    /// someone may indent on purpose); refused if nothing's left (a
    /// caption may be empty) or if it would read as a control message;
    /// `:shortcodes:` (this server's emoji too) expanded; and the
    /// Discord-style formatting and `<@aci>` mentions made Signal's body
    /// and ranges.
    pub(super) fn prepare_text(&self, group: &GroupId, text: &str, may_be_empty: bool) -> CResult<(String, Vec<crate::rich::BodyRange>)> {
        self.automod_check(group, text)?;
        let text = text.trim_end();
        let manifest = self.server_of_group(group).and_then(|sid| self.manifest(&sid));
        let expanded = crate::emoji::expand_shortcodes(text, manifest.as_ref());
        // And on what goes out: a blocked emoji typed as `:its_name:` is
        // only the emoji once expanded.
        if expanded != text {
            self.automod_check(group, &expanded)?;
        }
        let (body, ranges) = crate::rich::compose(&expanded);
        if body.is_empty() && !may_be_empty {
            return Err(ClientError::Invalid(word!("There's nothing in that message.").into()));
        }
        // On what goes out, so formatting can't slip one past.
        if control::is_control_body(&body) {
            return Err(ClientError::Invalid(word!("That message looks like a control message.").into()));
        }
        Ok((body, ranges))
    }

    /// A forwarded message's text as it goes to `group`: AutoMod's check
    /// and the control messages' as above (a webhook's post may hide one
    /// under its head), the text itself as it was, but for a mention of
    /// everyone or a command, which it isn't there.
    pub(super) fn prepare_forwarded(&self, group: &GroupId, parts: &crate::engine::forward::Parts) -> CResult<(String, Vec<crate::rich::BodyRange>)> {
        let word = parts.body.trim_start().strip_prefix('/').and_then(|r| r.split_whitespace().next()).unwrap_or("");
        let command = !word.is_empty() && self.commands_in(group, "").iter().any(|c| c.name.eq_ignore_ascii_case(word));
        let manifest = self.server_of_group(group).and_then(|sid| self.manifest(&sid));
        let (body, ranges) = crate::forward::hushed(parts.body.clone(), parts.ranges.clone(), manifest.as_ref(), &self.me(), command);
        self.automod_check_made(group, &body, &ranges)?;
        if control::is_control_body(&body) || control::is_control_body(body.trim_start()) {
            return Err(ClientError::Invalid(crate::forward::CANT.into()));
        }
        Ok((body, ranges))
    }
}

/// A forum post as typed: its title, then its text, less blank lines
/// around it (its first line may be indented on purpose).
pub(super) fn post_source(title: &str, body: &str) -> String {
    let body = body.trim_end();
    let blank = body.len() - body.trim_start().len();
    let from = body[..blank].rfind('\n').map_or(0, |i| i + 1);
    match &body[from..] {
        "" => format!("**{title}**"),
        body => format!("**{title}**\n{body}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::MockNetwork;
    use crate::rich::RangeKind;

    async fn you_and_ada() -> (Client, Aci, GroupId) {
        let net = MockNetwork::new();
        let you_b = net.account("You");
        let ada = net.account("Ada").me();
        let you = Client::start(Arc::new(you_b.clone()), ClientOptions { data_dir: None, ..Default::default() }).await;
        let g = you_b.create_group("Friends", "", &[ada.clone()]).await.unwrap();
        (you, ada, g.id)
    }

    #[tokio::test]
    async fn shortcodes_formatting_and_mentions_go_out_made() {
        let (you, ada, g) = you_and_ada().await;
        let (body, ranges) = you.prepare_text(&g, &format!("  <@{}> **done** :white_check_mark:  \n", ada.0), false).unwrap();
        assert_eq!(body, format!("  {} done ✅", crate::rich::MENTION), "leading space kept, trailing trimmed");
        assert!(ranges.iter().any(|r| r.kind == RangeKind::Mention { aci: ada.clone() }));
        assert!(ranges.iter().any(|r| r.kind == RangeKind::Bold));
    }

    #[tokio::test]
    async fn empty_is_refused_but_for_a_caption() {
        let (you, _, g) = you_and_ada().await;
        assert!(matches!(you.prepare_text(&g, " \n ", false), Err(ClientError::Invalid(_))));
        assert_eq!(you.prepare_text(&g, " \n ", true).unwrap(), (String::new(), vec![]));
        assert_eq!(you.prepare_text(&g, "", true).unwrap(), (String::new(), vec![]));
    }

    #[tokio::test]
    async fn control_messages_are_refused_even_dressed_up() {
        let (you, _, g) = you_and_ada().await;
        let prefix = control::PREFIX;
        for typed in [format!("{prefix}hello"), format!("**{}**{}hello", prefix.trim_end(), " "), format!("~~{}~~ hello", prefix.trim_end())] {
            assert!(matches!(you.prepare_text(&g, &typed, false), Err(ClientError::Invalid(_))), "{typed}");
            assert!(you.prepare_text(&g, &typed, true).is_err(), "as a caption too: {typed}");
        }
        assert!(you.prepare_text(&g, &format!("about {prefix}"), false).is_ok(), "only at the start");
    }

    /// AutoMod sees the emoji a `:shortcode:` becomes, in a send, an edit
    /// and a caption alike.
    #[tokio::test]
    async fn automod_sees_shortcodes_as_what_they_become() {
        use crate::automod::Reason;
        let net = MockNetwork::new();
        let (owner_b, ada_b) = (net.account("Owner"), net.account("Ada"));
        let owner = Client::start(Arc::new(owner_b), ClientOptions { data_dir: None, ..Default::default() }).await;
        let ada = Client::start(Arc::new(ada_b), ClientOptions { data_dir: None, ..Default::default() }).await;
        let sid = owner.create_server("Garden", None).await.unwrap();
        let g = owner.manifest(&sid).unwrap().channels[0].group.id;
        owner.set_automod(&sid, vec!["🍆".into()], Default::default()).await.unwrap();
        owner.invite(&sid, &ada.me(), true).await.unwrap();
        for _ in 0..500 {
            if ada.manifest(&sid).is_some_and(|m| !m.automod.is_off()) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(ada.manifest(&sid).is_some_and(|m| !m.automod.is_off()), "Ada has the filter");
        let blocked = |r: CResult<(String, Vec<crate::rich::BodyRange>)>| matches!(r, Err(ClientError::AutoMod { reason: Reason::Word { word } }) if word == "🍆");
        assert!(blocked(ada.prepare_text(&g, "look 🍆", false)), "typed as the emoji");
        assert!(blocked(ada.prepare_text(&g, "look :eggplant:", false)), "typed as its shortcode");
        assert!(blocked(ada.prepare_text(&g, ":eggplant:", true)), "as a caption");
        assert!(ada.prepare_text(&g, "look :peach:", false).is_ok());
    }

    #[test]
    fn a_posts_text_keeps_its_lines() {
        assert_eq!(post_source("T", " \n "), "**T**");
        assert_eq!(post_source("T", "one"), "**T**\none");
        assert_eq!(post_source("T", "\n \n    code\n\n  more \n"), "**T**\n    code\n\n  more");
    }

    #[tokio::test]
    async fn edits_are_made_as_sends_are() {
        let (you, _, g) = you_and_ada().await;
        let at = you.send_text(&g, "first", None).await.unwrap();
        assert!(you.edit_message(&g, at, "   ").await.is_err(), "an emptied edit doesn't go");
        assert!(you.edit_message(&g, at, &format!("{}x", control::PREFIX)).await.is_err());
        you.edit_message(&g, at, "done :white_check_mark: ").await.unwrap();
        let m = you.messages(&g, 5, None).into_iter().find(|m| m.sent_at == at).unwrap();
        assert_eq!((m.body.as_str(), m.edited), ("done ✅", true));
    }
}
