//! Reports to a server's moderators (see `crate::report` and DESIGN.md,
//! Reporting): sending one, a moderator's inbox (kept in reports.json
//! beside the data, never sent anywhere), and acting on one.

use super::*;
use crate::tr_n;
use crate::report::{self, Action, Inbox, Payload, Reason, Report, ReportAudience, ReportSent, ReportView, ReportedMessage};

/// What a report is about, before it's sent.
struct About {
    manifest: Manifest,
    member: Aci,
    message: Option<ReportedMessage>,
}

impl Client {
    /// Who a report on this message would reach, in words, with the
    /// reasons to pick from.
    pub fn report_message_audience(&self, target: &MessageRef) -> CResult<ReportAudience> {
        let about = self.about_message(target)?;
        Ok(self.audience(&about))
    }

    /// The same for a report on a member.
    pub fn report_member_audience(&self, server: &ServerId, who: &Aci) -> CResult<ReportAudience> {
        let about = self.about_member(server, who)?;
        Ok(self.audience(&about))
    }

    /// Report a message to its server's moderators.
    pub async fn report_message(&self, target: &MessageRef, reason: Reason, note: &str) -> CResult<ReportSent> {
        let about = self.about_message(target)?;
        self.send_report(about, reason, note).await
    }

    /// Report a member to the server's moderators.
    pub async fn report_member(&self, server: &ServerId, who: &Aci, reason: Reason, note: &str) -> CResult<ReportSent> {
        let about = self.about_member(server, who)?;
        self.send_report(about, reason, note).await
    }

    /// Are we one of this server's moderators (who get its reports)?
    pub fn is_moderator(&self, server: &ServerId) -> bool {
        self.manifest(server).is_some_and(|m| report::is_moderator(&m, &self.me()))
    }

    /// A server's reports, open ones first, each newest first. Nothing
    /// unless we're a moderator there now: losing the role hides them.
    pub fn reports(&self, server: &ServerId) -> Vec<ReportView> {
        let me = self.me();
        let Some(m) = self.manifest(server).filter(|m| report::is_moderator(m, &me)) else { return vec![] };
        let entries: Vec<report::Entry> = self.with_reports(|i| i.for_server(server).into_iter().cloned().collect());
        entries.iter().map(|e| self.report_view(&m, e)).collect()
    }

    /// How many of a server's reports wait for a moderator (0 if we aren't one).
    pub fn open_reports(&self, server: &ServerId) -> usize {
        if !self.is_moderator(server) {
            return 0;
        }
        self.with_reports(|i| i.open(server))
    }

    /// Deal with a report: delete the message, time out (for
    /// `timeout_secs`, an hour if None), kick, ban, or dismiss. The other
    /// moderators it went to hear what was done.
    pub async fn act_on_report(&self, server: &ServerId, id: &str, action: Action, timeout_secs: Option<u64>) -> CResult<()> {
        self.act_on_report_with_reason(server, id, action, timeout_secs, "").await
    }

    /// [`Client::act_on_report`], saying why (empty: no reason): a time
    /// out, kick or ban carries it to the audit log as the member menu's
    /// do (`mod_reason.rs`). A deleted message or a dismissal has nowhere
    /// to carry it.
    pub async fn act_on_report_with_reason(&self, server: &ServerId, id: &str, action: Action, timeout_secs: Option<u64>, reason: &str) -> CResult<()> {
        let me = self.me();
        let m = self.manifest(server).ok_or(ClientError::NoServer)?;
        if !report::is_moderator(&m, &me) {
            return Err(ClientError::Invalid(word!("only moderators deal with reports").into()));
        }
        let entry = self.with_reports(|i| i.get(server, id).cloned()).ok_or_else(|| ClientError::Invalid(word!("no such report").into()))?;
        if let Some(r) = &entry.resolved {
            let by = self.display_name(&r.by);
            return Err(ClientError::said(|| {
                let already = match r.action {
                    Action::Dismissed => crate::tr!("dismissed already", in "a report another moderator was faster with; who it was follows"),
                    _ => crate::tr!("dealt with already", in "a report another moderator was faster with; who it was follows"),
                };
                crate::lang::because(already, &r.action.done_by(&by))
            }));
        }
        let member = entry.report.member.clone();
        match action {
            Action::Dismissed => {}
            Action::Deleted => {
                let msg = entry.report.message.as_ref().ok_or_else(|| ClientError::Invalid(word!("this report isn't about a message").into()))?;
                self.delete_for_everyone(&MessageRef { group: msg.group, author: member.clone(), sent_at: msg.sent_at }).await?;
            }
            Action::TimedOut => {
                let until = now_ms() + timeout_secs.unwrap_or(3600).clamp(60, 28 * 24 * 3600) * 1000;
                self.timeout_with_reason(server, &member, Some(until), reason).await?;
            }
            Action::Kicked => self.kick_with_reason(server, &member, reason).await?,
            Action::Banned => self.ban_with_reason(server, &member, reason).await?,
        }
        let at = now_ms();
        let m = self.manifest(server).unwrap_or(m);
        self.with_reports(|i| i.resolve(&m, &me, id, action, at));
        self.save_reports();
        self.emit(vec![Change::Reports { server: server.0.clone() }]);
        // Tell the others, and our own other devices.
        let bytes = report::encode(&Payload::Resolved { server: server.clone(), id: id.to_string(), action, at });
        let mut to: Vec<Aci> = entry.report.to.iter().filter(|a| **a != me && m.is_member(a)).cloned().collect();
        to.push(me);
        for a in to {
            if let Err(e) = self.inner.backend.send_app_payload(&a, bytes.clone()).await {
                tracing::warn!("reports: couldn't tell a moderator: {e}");
            }
        }
        Ok(())
    }

    /// A report payload from `from` (one of our apps' payloads).
    pub(super) fn on_report_payload(&self, e: &Engine, from: Aci, bytes: &[u8]) {
        let Some(p) = report::decode(bytes) else { return };
        if e.is_blocked(&from) {
            return;
        }
        let me = e.me().clone();
        let server = match &p {
            Payload::Report(r) => r.server.clone(),
            Payload::Resolved { server, .. } => server.clone(),
        };
        let Some(m) = e.server_state(&server).map(|s| s.manifest.clone()) else { return };
        let changed = match p {
            Payload::Report(r) => match self.with_reports(|i| i.take(&m, &me, &from, r, now_ms())) {
                Ok(new) => new,
                Err(why) => {
                    tracing::info!("reports: one not kept ({why:?})");
                    false
                }
            },
            Payload::Resolved { id, action, at, .. } => self.with_reports(|i| i.resolve(&m, &from, &id, action, at)),
        };
        if changed {
            self.save_reports();
            self.emit(vec![Change::Reports { server: server.0 }]);
        }
    }

    fn about_message(&self, target: &MessageRef) -> CResult<About> {
        let e = self.inner.engine.lock().unwrap();
        let (s, ch) = e.locate(&target.group).ok_or_else(|| ClientError::Invalid(word!("only messages in a server's channels go to its moderators").into()))?;
        // Not translated: a caller's mistake.
        let ch = ch.ok_or_else(|| ClientError::Invalid("not a channel".into()))?;
        if target.author == *e.me() {
            return Err(ClientError::Invalid(word!("that's your own message", in "why a message can't be reported").into()));
        }
        let msg = e.lookup(target).filter(|m| !m.deleted).ok_or_else(|| ClientError::Invalid(word!("that message isn't here any more").into()))?;
        let quote = if msg.view_once { String::new() } else { report::cut(&e.passed(&target.group, &msg).0, report::MAX_QUOTE) };
        let files = (msg.attachments.len() + usize::from(msg.view_once) + usize::from(msg.sticker.is_some()) + usize::from(e.goes_with(target).is_some())) as u32;
        Ok(About {
            manifest: s.manifest.clone(),
            member: target.author.clone(),
            message: Some(ReportedMessage { group: target.group, sent_at: target.sent_at, channel: ch.id.clone(), quote, files }),
        })
    }

    fn about_member(&self, server: &ServerId, who: &Aci) -> CResult<About> {
        let m = self.manifest(server).ok_or(ClientError::NoServer)?;
        if who == &self.me() {
            return Err(ClientError::Invalid(word!("you can't report yourself").into()));
        }
        if !m.members.contains_key(who) {
            return Err(ClientError::Invalid(word!("not a member of this server").into()));
        }
        Ok(About { manifest: m, member: who.clone(), message: None })
    }

    fn audience(&self, a: &About) -> ReportAudience {
        let m = &a.manifest;
        let channel = a.message.as_ref().and_then(|x| m.channel(&x.channel));
        let (mods, official) = report::moderators(m, channel, &self.me(), &a.member);
        let e = self.inner.engine.lock().unwrap();
        let names: Vec<String> = mods.iter().map(|x| e.display_name(x, Some(m))).collect();
        ReportAudience {
            text: report::audience_text(&names, &m.name, official, a.message.is_some()),
            can_send: !names.is_empty(),
            moderators: names,
            official_only: official,
            reasons: report::reasons(),
            minor_safety: report::MINOR_SAFETY.text().into(),
            self_harm: report::SELF_HARM.text().into(),
            member_name: e.display_name(&a.member, Some(m)),
            quote: a.message.as_ref().map(|x| x.quote.clone()).unwrap_or_default(),
            title: crate::report_words::title(a.message.is_some(), &e.display_name(&a.member, Some(m))),
        }
    }

    async fn send_report(&self, a: About, reason: Reason, note: &str) -> CResult<ReportSent> {
        let me = self.me();
        let m = &a.manifest;
        if !m.is_member(&me) {
            return Err(ClientError::Invalid(word!("you're not in this server").into()));
        }
        let channel = a.message.as_ref().and_then(|x| m.channel(&x.channel));
        let (to, _) = report::moderators(m, channel, &me, &a.member);
        if to.is_empty() {
            return Err(ClientError::said(|| report::audience_text(&[], &m.name, 0, a.message.is_some())));
        }
        let now = now_ms();
        if !self.with_reports(|i| i.may_send(now)) {
            return Err(ClientError::said(|| crate::tr_n!(n = report::MAX_PER_MINUTE, "That's {n} reports in a minute: wait a moment.")));
        }
        let r = Report {
            id: report::new_id(),
            server: m.server_id.clone(),
            reason,
            note: report::cut(note, report::MAX_NOTE),
            member: a.member.clone(),
            message: a.message.clone(),
            at: now,
            to: to.clone(),
        };
        let bytes = report::encode(&Payload::Report(r));
        let mut reached = 0;
        let mut last_err = None;
        for mod_aci in &to {
            match self.inner.backend.send_app_payload(mod_aci, bytes.clone()).await {
                Ok(()) => reached += 1,
                Err(e) => {
                    tracing::warn!("reports: one moderator not reached: {e}");
                    last_err = Some(e);
                }
            }
        }
        if reached == 0 {
            return Err(last_err.map(ClientError::from).unwrap_or_else(|| ClientError::Invalid(word!("no moderator reached", in "why a report wasn't sent: none of the server's moderators got it").into())));
        }
        self.with_reports(|i| i.sent.push(now));
        let server = &m.name;
        // English writes a name that ends in "s" its own way.
        let text = if server.ends_with('s') {
            tr_n!(reached, "Sent to {reached} of {server}' moderators.")
        } else {
            tr_n!(reached, "Sent to {reached} of {server}'s moderators.")
        };
        Ok(ReportSent { moderators: reached, text })
    }

    fn report_view(&self, m: &Manifest, en: &report::Entry) -> ReportView {
        let me = self.me();
        let e = self.inner.engine.lock().unwrap();
        let r = &en.report;
        let name = |a: &Aci| e.display_name(a, Some(m));
        let msg_ref = r.message.as_ref().map(|x| MessageRef { group: x.group, author: r.member.clone(), sent_at: x.sent_at });
        let message_here = msg_ref.as_ref().is_some_and(|x| e.lookup(x).is_some_and(|s| !s.deleted));
        let mut actions = vec![];
        if en.resolved.is_none() {
            let signal_admin = |g: &GroupId| e.group(g).is_some_and(|g| g.admins.contains(&me));
            if message_here && msg_ref.as_ref().is_some_and(|x| signal_admin(&x.group)) {
                actions.push(Action::Deleted);
            }
            if m.is_member(&r.member) {
                for (a, p) in [(Action::TimedOut, Permissions::MODERATE_MEMBERS), (Action::Kicked, Permissions::KICK_MEMBERS)] {
                    if report::may_act(m, &me, &r.member, p) {
                        actions.push(a);
                    }
                }
            }
            if !m.bans.contains(&r.member) && report::may_act(m, &me, &r.member, Permissions::BAN_MEMBERS) {
                actions.push(Action::Banned);
            }
            actions.push(Action::Dismissed);
        }
        let help = match r.reason {
            Reason::MinorSafety => report::MINOR_SAFETY.text(),
            Reason::SelfHarm => report::SELF_HARM.text(),
            _ => "",
        };
        ReportView {
            id: r.id.clone(),
            server: r.server.0.clone(),
            reason: r.reason.id().into(),
            reason_label: r.reason.label().into(),
            note: r.note.clone(),
            reporter: en.from.0.clone(),
            reporter_name: name(&en.from),
            member: r.member.0.clone(),
            member_name: name(&r.member),
            channel: r.message.as_ref().and_then(|x| m.channel(&x.channel)).map(|c| format!("#{}", c.name)),
            group: r.message.as_ref().map(|x| x.group.to_base64()),
            sent_at: r.message.as_ref().map(|x| x.sent_at),
            quote: r.message.as_ref().map(|x| x.quote.clone()).unwrap_or_default(),
            files: r.message.as_ref().map(|x| x.files).unwrap_or(0),
            message_here,
            at: en.received_at,
            status: en.resolved.as_ref().map(|x| x.action.done_by(&name(&x.by))),
            actions: actions.into_iter().map(|a| report_action(a, &name(&r.member), m, r.message.as_ref().and_then(|x| m.channel(&x.channel)))).collect(),
            help: help.into(),
        }
    }

    /// No data folder (the demo, tests): kept in memory only.
    fn reports_path(&self) -> Option<std::path::PathBuf> {
        self.inner.opts.data_dir.as_ref().map(|d| d.join("reports.json"))
    }

    fn with_reports<T>(&self, f: impl FnOnce(&mut Inbox) -> T) -> T {
        let mut r = self.inner.reports.lock().unwrap();
        let state = r.get_or_insert_with(|| {
            self.reports_path().and_then(|p| self.vault().read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
        });
        f(state)
    }

    fn save_reports(&self) {
        let Some(path) = self.reports_path() else { return };
        let body = self.with_reports(|i| serde_json::to_vec(i).expect("reports to json"));
        if let Err(e) = self.vault().write(&path, &body) {
            tracing::warn!("reports: couldn't save: {e}");
        }
    }
}

/// `a`'s button and question for a report about `name` (`channel`: where
/// a reported message is).
fn report_action(a: Action, name: &str, m: &Manifest, channel: Option<&Channel>) -> report::ReportAction {
    use crate::admin_view::{ban_confirm, kick_confirm, Confirm};
    let confirm = match a {
        Action::Dismissed => None,
        Action::Deleted => Some(Confirm {
            title: crate::tr!("Delete this message?").into(),
            body: match channel {
                Some(c) => crate::tr!("{name}'s message is deleted for everyone in #{channel}.", channel = c.name),
                None => crate::tr!("{name}'s message is deleted for everyone in the channel."),
            },
            action: crate::asks::DELETE.text().into(),
            danger: true,
            reason: None,
        }),
        Action::TimedOut => Some(Confirm {
            title: crate::tr!("Time out {name} for 1 hour?"),
            body: crate::tr!("They can still read, but our apps won't let them post or react until it ends.").into(),
            action: crate::tr!("Time Out", in "a button under a question: a member can't write for a while").into(),
            danger: false,
            reason: Some(crate::mod_reason::field()),
        }),
        Action::Kicked => Some(kick_confirm(name, &m.name)),
        Action::Banned => Some(ban_confirm(name, &m.name)),
    };
    // act_on_report's time out is an hour unless asked otherwise.
    let label = if a == Action::TimedOut { crate::tr!("Time out 1 hour", in "a button in a report: they can't write for an hour") } else { a.verb() };
    report::ReportAction { id: a.id().into(), label: label.into(), spoken: a.spoken(name), confirm }
}
