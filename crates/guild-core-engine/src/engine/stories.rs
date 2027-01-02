//! Stories, as Signal's apps keep them (see DESIGN.md, Stories).
//!
//! Someone's story is kept for 24 hours from when it was sent, if Signal
//! would show it: stories are on, it isn't from someone blocked, and it
//! came from a member of its group (a group story) or from one of our
//! connections (a 1:1 story; Signal-Android's `StoryMessageProcessor`
//! drops others'). Ours come as our phone's sent transcripts, or as we post
//! them here, with who they went to; viewed receipts for them (which name
//! a story by its time alone, as for messages) count from those people.
//!
//! Viewing one is Signal's viewed sync to our other devices, and with story
//! view receipts on, a VIEWED receipt to its author (the client sends
//! both). A viewed sync from our phone marks it viewed here.
//!
//! Turning stories off here (Signal's "Turn off stories") drops what's
//! held, takes nothing more, and sends nothing; hiding a person's or a
//! group's stories moves them under "Hidden stories", as Signal does.
//! Signal's own settings for both come from the storage service; ours
//! here override them on this device only (we never write to Signal).

use super::*;
use crate::stories::*;
use crate::lang::Word;
use crate::{tr, tr_n, word};

const MY_STORY_NAME: Word = word!("My Story", in "what Signal calls a story for all your connections, or those you chose");
const NO_NAME: Word = word!("Group", in "a Signal group that has no name");
const YOU: Word = word!("You", in "whose story it is");

/// A story we hold.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Story {
    pub author: Aci,
    pub sent_at: u64,
    pub received_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<GroupId>,
    pub content: StoryContent,
    /// Someone else's: viewed, here or on another of our devices.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub viewed: bool,
    /// Ours: who it went to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recipients: Vec<StoryRecipient>,
    /// Ours: who viewed it, and when we heard.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<(Aci, u64)>,
}

impl Story {
    pub fn key(&self) -> StoryRef {
        StoryRef { author: self.author.clone(), sent_at: self.sent_at }
    }

    pub fn expires_at(&self) -> u64 {
        self.sent_at.saturating_add(LIFESPAN_MS)
    }

    /// The file it shows, if it has one.
    fn file(&self) -> Option<&str> {
        let a = match &self.content.body {
            StoryBody::File { attachment, .. } => Some(attachment),
            StoryBody::Text(t) => t.preview.as_ref().and_then(|p| p.image.as_ref()),
        };
        a.map(|a| a.id.as_str())
    }
}

/// What the engine keeps (with its snapshot: a day's stories are few).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StoryState {
    #[serde(default)]
    pub list: Vec<Story>,
    /// "Turn off stories" on this device; none follows Signal's setting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off: Option<bool>,
    /// People (their 1:1 chat) and groups hidden (true) or shown (false)
    /// here, over Signal's own `hideStory`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub hidden: BTreeMap<GroupId, bool>,
    /// Files of stories that are over, for the store to let go at the next
    /// flush.
    #[serde(skip)]
    pub(super) over: Vec<String>,
}

/// At most this many stories are held (Signal shows a day's; this only
/// stops a flood).
const MAX_STORIES: usize = 2000;

impl Engine {
    /// Stories on: ours here, else Signal's.
    pub fn stories_on(&self) -> bool {
        !self.stories.off.unwrap_or(self.chats.org.stories_off)
    }

    /// Our story view receipts (Signal's setting; it follows read receipts
    /// unless set).
    pub fn story_view_receipts(&self) -> bool {
        let o = &self.chats.org;
        o.story_view_receipts.or(o.read_receipts).unwrap_or(true)
    }

    /// Whose stories a row is: the person's 1:1 chat, or the group.
    fn story_chat(s: &Story) -> Option<GroupId> {
        s.group.or_else(|| dm_group(&s.author))
    }

    pub fn story_hidden(&self, chat: &GroupId) -> bool {
        match self.stories.hidden.get(chat) {
            Some(h) => *h,
            None => self.chats.org.hidden_stories.contains(chat),
        }
    }

    pub fn find_story(&self, r: &StoryRef) -> Option<&Story> {
        self.stories.list.iter().find(|s| s.author == r.author && s.sent_at == r.sent_at)
    }

    /// Someone's story arrived. Kept if Signal would show it.
    pub(super) fn story_arrived(&mut self, author: Aci, sent_at: u64, group: Option<GroupId>, content: StoryContent) -> Vec<Change> {
        let now = now_ms();
        if !self.stories_on() || author == self.me || sent_at.saturating_add(LIFESPAN_MS) <= now {
            return vec![];
        }
        let allowed = match &group {
            // A group story: from a member, in a group we're in.
            Some(g) => self.groups.get(g).is_some_and(|i| i.members.contains(&author) && i.members.contains(&self.me)),
            // A 1:1 story: from one of our connections (not a message
            // request), as Signal-Android insists.
            None => dm_group(&author).is_some_and(|g| !self.is_request(&g)),
        };
        if !allowed || self.find_story(&StoryRef { author: author.clone(), sent_at }).is_some() {
            return vec![];
        }
        let mut s = Story { author, sent_at, received_at: now, group, content, viewed: false, recipients: vec![], views: vec![] };
        // Our phone viewed it before it reached us.
        if let Some(who) = self.take_early_views(&s.author, sent_at) {
            s.viewed = who.contains(&self.me);
        }
        self.keep_story(s);
        vec![Change::Stories]
    }

    /// One of ours, posted from another device or here (`recipients`: who
    /// it went to; a group story's carry no lists).
    pub fn story_sent(&mut self, sent_at: u64, group: Option<GroupId>, content: StoryContent, recipients: Vec<StoryRecipient>) -> Vec<Change> {
        let me = self.me.clone();
        if !self.stories_on() || self.find_story(&StoryRef { author: me.clone(), sent_at }).is_some() || sent_at.saturating_add(LIFESPAN_MS) <= now_ms() {
            return vec![];
        }
        let mut s = Story { author: me.clone(), sent_at, received_at: now_ms(), group, content, viewed: true, recipients, views: vec![] };
        if let Some(who) = self.take_early_views(&me, sent_at) {
            let at = now_ms();
            s.views = who.into_iter().filter(|by| by != &me).map(|by| (by, at)).collect();
        }
        self.keep_story(s);
        vec![Change::Stories]
    }

    /// Who has one of ours, as another of our devices now says (Signal
    /// Desktop's `onStoryRecipientUpdate`): people left with no list lost
    /// it; with no one left (a list story) it was deleted for everyone.
    pub fn story_recipients(&mut self, sent_at: u64, recipients: Vec<StoryRecipient>) -> Vec<Change> {
        let me = self.me.clone();
        let Some(s) = self.stories.list.iter_mut().find(|s| s.author == me && s.sent_at == sent_at) else { return vec![] };
        if s.group.is_some() {
            return vec![];
        }
        let left: Vec<StoryRecipient> = recipients.into_iter().filter(|r| !r.lists.is_empty()).collect();
        if left.is_empty() {
            self.story_deleted(&me, sent_at);
        } else {
            s.recipients = left;
            self.state_dirty = true;
        }
        vec![Change::Stories]
    }

    fn keep_story(&mut self, s: Story) {
        if self.stories.list.len() >= MAX_STORIES {
            let oldest = self.stories.list[0].key();
            self.drop_stories(|s| s.key() == oldest);
        }
        let at = self.stories.list.partition_point(|x| x.sent_at <= s.sent_at);
        self.stories.list.insert(at, s);
        self.state_dirty = true;
    }

    /// The stories that `go` are over, and their files with them.
    fn drop_stories(&mut self, go: impl Fn(&Story) -> bool) -> Vec<Story> {
        let (gone, stay): (Vec<Story>, Vec<Story>) = std::mem::take(&mut self.stories.list).into_iter().partition(|s| go(s));
        self.stories.list = stay;
        if !gone.is_empty() {
            self.state_dirty = true;
        }
        if self.store.is_some() {
            self.stories.over.extend(gone.iter().filter_map(Story::file).map(str::to_string));
        }
        gone
    }

    /// A delete for everyone naming one of `author`'s stories.
    pub(super) fn story_deleted(&mut self, author: &Aci, sent_at: u64) -> bool {
        !self.drop_stories(|s| &s.author == author && s.sent_at == sent_at).is_empty()
    }

    /// We're deleting one of ours: who it went to (and its group), to tell
    /// them; it goes from here at once.
    pub fn take_own_story(&mut self, sent_at: u64) -> Option<Story> {
        let me = self.me.clone();
        self.drop_stories(|s| s.author == me && s.sent_at == sent_at).pop()
    }

    /// Stories past their 24 hours go.
    pub fn expire_stories(&mut self, now: u64) -> Vec<Change> {
        match self.drop_stories(|s| s.expires_at() <= now).is_empty() {
            true => vec![],
            false => vec![Change::Stories],
        }
    }

    /// We opened someone's story here. If that's news, it's marked viewed
    /// and the answer is whether its author may get a receipt (our story
    /// view receipts); else `None`, and no one is told.
    pub fn story_viewed_here(&mut self, r: &StoryRef) -> Option<bool> {
        if !self.stories_on() || r.author == self.me {
            return None;
        }
        let s = self.stories.list.iter_mut().find(|s| s.author == r.author && s.sent_at == r.sent_at)?;
        if s.viewed {
            return None;
        }
        s.viewed = true;
        self.state_dirty = true;
        Some(self.story_view_receipts())
    }

    /// Our phone viewed someone's story (a viewed sync). True if it names
    /// a story we hold (viewed now or before).
    pub(super) fn story_viewed_elsewhere(&mut self, author: &Aci, sent_at: u64) -> bool {
        let Some(s) = self.stories.list.iter_mut().find(|s| &s.author == author && s.sent_at == sent_at) else { return false };
        if !s.viewed {
            s.viewed = true;
            self.state_dirty = true;
        }
        true
    }

    /// `by` viewed our story sent at `sent_at` (a VIEWED receipt). None if
    /// no story of ours has that time; else whether it's news. It counts
    /// only from someone it went to.
    pub(super) fn story_viewed_by(&mut self, by: &Aci, sent_at: u64) -> Option<bool> {
        let me = self.me.clone();
        let i = self.stories.list.iter().position(|s| s.author == me && s.sent_at == sent_at)?;
        // With our story view receipts off, theirs are dropped (Signal
        // Desktop's `shouldDropReceipt`): "Views off".
        if !self.story_view_receipts() {
            return Some(false);
        }
        let s = &self.stories.list[i];
        let theirs = s.recipients.iter().any(|r| &r.aci == by) || s.group.is_some_and(|g| self.in_chat(&g, by));
        if !theirs || s.views.iter().any(|(a, _)| a == by) {
            return Some(false);
        }
        self.stories.list[i].views.push((by.clone(), now_ms()));
        self.state_dirty = true;
        Some(true)
    }

    /// "Turn off stories" (or on again) here. Off drops every story held,
    /// as Signal deletes them.
    pub fn set_stories_on(&mut self, on: bool) -> Vec<Change> {
        if self.stories_on() == on && self.stories.off.is_some() {
            return vec![];
        }
        self.stories.off = Some(!on);
        if !on {
            self.drop_stories(|_| true);
        }
        self.state_dirty = true;
        vec![Change::Stories]
    }

    /// Hide (or show again) a person's or a group's stories.
    pub fn set_story_hidden(&mut self, chat: GroupId, hidden: bool) -> Vec<Change> {
        if self.story_hidden(&chat) == hidden {
            return vec![];
        }
        self.stories.hidden.insert(chat, hidden);
        self.state_dirty = true;
        vec![Change::Stories]
    }

    /// Our connections (Signal's "Signal connections", My Story's
    /// audience): people whose 1:1 chat isn't a message request (we
    /// accepted it, or have their number), not blocked.
    pub fn connections(&self) -> Vec<Aci> {
        let dms = self.groups.keys().filter_map(dm_peer);
        let known = self.accepted.iter().chain(self.contacts.keys()).cloned();
        let all: BTreeSet<Aci> = dms.chain(known).collect();
        all.into_iter().filter(|p| *p != self.me && !self.blocked.contains(p) && dm_group(p).is_some_and(|g| !self.is_request(&g))).collect()
    }

    /// Who a list story goes to now: My Story (or a custom list) as Signal
    /// keeps it, else all our connections.
    pub fn list_recipients(&self, list: &str) -> Vec<Aci> {
        let all = self.connections();
        match self.chats.org.story_lists.iter().find(|l| l.id == list) {
            Some(l) if l.block_list => all.into_iter().filter(|a| !l.members.contains(a)).collect(),
            Some(l) => l.members.iter().filter(|a| **a != self.me && !self.blocked.contains(*a)).cloned().collect(),
            None if list == MY_STORY => all,
            None => vec![],
        }
    }

    /// Whether replies are on for a list (Signal's per-list setting; My
    /// Story's is on unless the phone turned it off).
    pub fn list_allows_replies(&self, list: &str) -> bool {
        self.chats.org.story_lists.iter().find(|l| l.id == list).map(|l| l.allows_replies).unwrap_or(true)
    }

    /// Where we can post: My Story, then groups we're in (not servers'
    /// channels: those are a server's, not a group of friends).
    pub fn story_destinations(&self) -> Vec<Destination> {
        let my = self.chats.org.story_lists.iter().find(|l| l.id == MY_STORY);
        let detail = match my {
            Some(l) if l.block_list && !l.members.is_empty() => tr_n!(n = l.members.len(), "All Signal connections, {n} excluded", in "who sees your story"),
            Some(l) if !l.block_list => tr_n!(n = l.members.len(), "Only share with {n}", in "who sees your story: how many people"),
            _ => tr!("All Signal connections", in "who sees your story").into(),
        };
        let mut out = vec![Destination { id: MY_STORY.into(), name: MY_STORY_NAME.text().into(), detail, is_group: false }];
        let mut groups: Vec<(&GroupId, &GroupInfo)> =
            self.groups.iter().filter(|(g, i)| dm_peer(g).is_none() && self.locate(g).is_none() && i.members.contains(&self.me)).collect();
        groups.sort_by_key(|(_, i)| i.title.to_lowercase());
        for (g, i) in groups {
            let n = i.members.len();
            out.push(Destination {
                id: g.to_base64(),
                name: if i.title.is_empty() { NO_NAME.text().into() } else { i.title.clone() },
                detail: crate::lang::facts([tr!("Group story", in "where a story can be posted: for the members of a group").to_string(), tr_n!(n, "1 member", "{n} members")]),
                is_group: true,
            });
        }
        out
    }

    fn story_group_name(&self, g: &GroupId) -> String {
        match self.locate(g) {
            Some((s, Some(c))) => format!("{} #{}", s.manifest.name, c.name),
            _ => self.groups.get(g).map(|i| i.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| NO_NAME.text().into()),
        }
    }

    /// Replies and reactions to a story that we hold: a group story's in
    /// its group; someone's 1:1 story's in their chat; ours in the chats
    /// of each person it went to.
    fn story_replies(&self, s: &Story) -> u32 {
        let chats: Vec<GroupId> = match (s.group, s.author == self.me) {
            (Some(g), _) => vec![g],
            (None, false) => dm_group(&s.author).into_iter().collect(),
            (None, true) => s.recipients.iter().filter_map(|r| dm_group(&r.aci)).collect(),
        };
        let key = s.key();
        let mut n = 0;
        for chat in chats {
            for list in [self.messages.get(&chat), self.pending.get(&chat)].into_iter().flatten() {
                n += list.iter().filter(|m| !m.deleted && m.special.as_ref().and_then(|x| x.story_ref()).as_ref() == Some(&key)).count() as u32;
            }
        }
        n
    }

    fn story_view(&self, s: &Story, now: u64) -> StoryView {
        let is_me = s.author == self.me;
        let author_name = if is_me { YOU.to_string() } else { self.display_name(&s.author, None) };
        let group_name = s.group.map(|g| self.story_group_name(&g));
        let title = match &group_name {
            Some(group) if is_me => tr!("You to {group}", in "whose story it is, and the group it was posted to"),
            Some(group) => tr!("{name} to {group}", in "whose story it is, and the group it was posted to", name = author_name),
            None => author_name.clone(),
        };
        let first = author_name.split_whitespace().next().unwrap_or(&author_name).to_string();
        let still_in = s.group.is_none_or(|g| self.groups.get(&g).is_some_and(|i| i.members.contains(&self.me)));
        // A group story always takes replies (Signal's apps send them so).
        let allows = s.content.allows_replies || s.group.is_some();
        let (text, video) = match &s.content.body {
            StoryBody::Text(t) => (Some(text_layout(t)), false),
            StoryBody::File { attachment, .. } => (None, is_video(attachment)),
        };
        let views = is_me.then(|| {
            let on = self.story_view_receipts();
            let mut by: Vec<&(Aci, u64)> = s.views.iter().collect();
            by.sort_by_key(|v| std::cmp::Reverse(v.1));
            let count = by.len() as u32;
            let label = match (on, count) {
                (false, _) => tr!("Views off", in "under your story: you don't see who viewed it").to_string(),
                (true, 0) => tr!("No views yet", in "under your story").into(),
                (true, n) => tr_n!(n, "1 view", "{n} views", in "under your story: how many people saw it"),
            };
            ViewsView {
                count,
                label,
                by: if on { by.into_iter().map(|(a, at)| Viewer { aci: a.clone(), name: self.display_name(a, None), time: age_label(*at, now) }).collect() } else { vec![] },
                receipts_on: on,
            }
        });
        let audience = is_me.then(|| match &group_name {
            Some(g) => g.clone(),
            None => {
                let lists: BTreeSet<&str> = s.recipients.iter().flat_map(|r| r.lists.iter().map(String::as_str)).collect();
                let names: Vec<String> = lists
                    .iter()
                    .map(|id| if *id == MY_STORY { MY_STORY_NAME.to_string() } else { self.chats.org.story_lists.iter().find(|l| l.id == *id).map(|l| l.name.clone()).unwrap_or_else(|| tr!("Custom story", in "a story for people you chose, whose name isn't known").into()) })
                    .collect();
                if names.is_empty() { MY_STORY_NAME.text().into() } else { crate::lang::commas(&names) }
            }
        });
        StoryView {
            author: s.author.clone(),
            sent_at: s.sent_at,
            is_me,
            author_name,
            group: s.group,
            group_name,
            title,
            time: age_label(s.sent_at, now),
            what: what(&s.content.body),
            body: s.content.body.clone(),
            text,
            video,
            allows_replies: allows,
            can_reply: !is_me && allows && still_in,
            reply_hint: if s.group.is_some() { tr!("Reply to Group", in "in the empty box under a story that was posted to a group").into() } else { tr!("Reply to {name}", in "in the empty box under somebody's story", name = first) },
            viewed: is_me || s.viewed,
            duration_ms: duration_ms(&s.content.body),
            expires_at: s.expires_at(),
            views,
            replies: self.story_replies(s),
            audience,
        }
    }

    /// The Stories tab at `now`.
    pub fn stories_view(&self, now: u64) -> StoriesView {
        let on = self.stories_on();
        if !on {
            return StoriesView { on, view_receipts: self.story_view_receipts(), ..Default::default() };
        }
        let live = self.stories.list.iter().filter(|s| s.expires_at() > now);
        let mine: Vec<StoryView> = live.clone().filter(|s| s.author == self.me).map(|s| self.story_view(s, now)).collect();
        let mut by_chat: BTreeMap<GroupId, Vec<&Story>> = BTreeMap::new();
        for s in live.filter(|s| s.author != self.me && !self.blocked.contains(&s.author)) {
            if let Some(c) = Self::story_chat(s) {
                by_chat.entry(c).or_default().push(s);
            }
        }
        let mut rows: Vec<StoryRow> = by_chat
            .into_iter()
            .map(|(chat, list)| {
                let stories: Vec<StoryView> = list.iter().map(|s| self.story_view(s, now)).collect();
                let newest_at = list.iter().map(|s| s.sent_at).max().unwrap_or(0);
                let start = stories.iter().position(|v| !v.viewed).unwrap_or(0);
                let is_group = dm_peer(&chat).is_none();
                StoryRow {
                    chat,
                    name: if is_group { self.story_group_name(&chat) } else { stories[0].author_name.clone() },
                    aci: (!is_group).then(|| list[0].author.clone()),
                    is_group,
                    unviewed: stories.iter().any(|v| !v.viewed),
                    newest_at,
                    time: age_label(newest_at, now),
                    stories,
                    start,
                    hidden: self.story_hidden(&chat),
                }
            })
            .collect();
        // Signal's order: not yet viewed first, then the newest first.
        rows.sort_by(|a, b| b.unviewed.cmp(&a.unviewed).then(b.newest_at.cmp(&a.newest_at)));
        let (hidden, rows): (Vec<StoryRow>, Vec<StoryRow>) = rows.into_iter().partition(|r| r.hidden);
        let unviewed = rows.iter().filter(|r| r.unviewed).count() as u32;
        StoriesView { on, mine, rows, hidden, unviewed, view_receipts: self.story_view_receipts() }
    }

    /// A story reply's or reaction's link back to its story, while we hold
    /// it (Signal Desktop's "Ada · Story" quote).
    pub(crate) fn story_link(&self, special: &crate::special::Special) -> Option<crate::special::StoryLink> {
        let r = special.story_ref()?;
        let s = self.find_story(&r).filter(|s| s.expires_at() > now_ms())?;
        let who = if s.author == self.me { YOU.to_string() } else { self.display_name(&s.author, None) };
        Some(crate::special::StoryLink { author: r.author, sent_at: r.sent_at, label: crate::lang::facts([who, tr!("Story", in "over an answer to a story, after whose it was").into()]), what: what(&s.content.body) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::Attachment;

    fn text(t: &str) -> StoryBody {
        StoryBody::Text(TextStory { text: t.into(), ..Default::default() })
    }

    #[test]
    fn durations_follow_signal_desktop() {
        assert_eq!(duration_ms(&text("")), 4000);
        assert_eq!(duration_ms(&text("hi")), 5000);
        assert_eq!(duration_ms(&text(&"a".repeat(15))), 5000);
        assert_eq!(duration_ms(&text(&"a".repeat(16))), 6000);
        assert_eq!(duration_ms(&text(&"a".repeat(46))), 8000);
        let link = StoryBody::Text(TextStory { preview: Some(crate::backend::LinkPreview { url: "https://example.org".into(), ..Default::default() }), ..Default::default() });
        assert_eq!(duration_ms(&link), 5000 + 2000);
        let photo = |caption: &str| StoryBody::File { attachment: Attachment { content_type: "image/jpeg".into(), ..Default::default() }, caption: caption.into(), ranges: vec![] };
        assert_eq!(duration_ms(&photo("")), 5000);
        assert_eq!(duration_ms(&photo(&"b".repeat(31))), 7000);
        assert_eq!(video_ms(4000, false), 4000);
        assert_eq!(video_ms(45_000, false), 30_000);
        assert_eq!(video_ms(1000, true), 5000);
        assert_eq!(video_ms(4000, true), 12_000);
    }

    #[test]
    fn text_sizes_step_down_as_signals_do() {
        let l = |n: usize, style| text_layout(&TextStory { text: "x".repeat(n), style, ..Default::default() });
        assert_eq!((l(49, TextStyle::Regular).font_px, l(49, TextStyle::Regular).left), (59., false));
        assert_eq!(l(50, TextStyle::Regular).font_px, 42.);
        assert_eq!((l(200, TextStyle::Regular).font_px, l(200, TextStyle::Regular).left), (32., true));
        assert_eq!(l(1, TextStyle::Script).family, "script");
        assert!(l(1, TextStyle::Bold).bold);
        assert_eq!(l(1, TextStyle::Default).color, DEFAULT_TEXT_COLOR);
    }

    #[test]
    fn ages_read_now_minutes_hours() {
        let t = 1_000_000_000;
        assert_eq!(age_label(t, t + 30_000), "Now");
        assert_eq!(age_label(t, t + 5 * 60_000), "5m");
        assert_eq!(age_label(t, t + 125 * 60_000), "2h");
    }

    #[test]
    fn eight_backgrounds_as_the_composers_offer() {
        let b = backgrounds();
        assert_eq!(b.len(), 8);
        assert_eq!(b[0], Background::Color { color: 0xFF68_8BD4 });
        assert!(matches!(&b[7], Background::Gradient { colors, angle: 180, .. } if colors.len() == 4));
    }
}
