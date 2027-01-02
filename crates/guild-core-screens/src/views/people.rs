//! People as an app lists them, and who gave a message's reactions (see
//! DESIGN.md, Who reacted). A list of people carries who each one is, not
//! only a name: with names alone the phone drew no photo, coloured the
//! initial by the name, and couldn't tell two people called the same apart
//! or open a card.

use super::{PollView, ReactionView, ViewedView};
use crate::ids::Aci;
use crate::{lang, tr, tr_n};
use serde::{Deserialize, Serialize};

/// Someone in a list: whose photo and card, and what to call them ("You"
/// for us).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonRef {
    pub aci: Aci,
    pub name: String,
    #[serde(default)]
    pub me: bool,
}

impl PersonRef {
    pub fn new(aci: &Aci, name: String, me: bool) -> Self {
        PersonRef { aci: aci.clone(), name: if me { tr!("You", in "yourself, in a list of people").into() } else { name }, me }
    }
}

/// A list of people under headings: a message's reactions, a poll's
/// votes, who has played one of ours.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeopleList {
    pub title: String,
    pub tabs: Vec<PeopleTab>,
}

/// One choice of the strip along the top (no strip for one tab).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeopleTab {
    /// Which it is, in every language and whatever it's called: "all", the
    /// emoji's label, or the answer's place in the poll. The open one is
    /// kept by it.
    #[serde(default)]
    pub key: String,
    /// "All", or the emoji's label or the poll's answer.
    pub label: String,
    /// The reaction it's for, by its place on the message: the app draws
    /// its picture. None for "All" and for lists that aren't reactions.
    #[serde(default)]
    pub reaction: Option<usize>,
    pub count: usize,
    /// For a screen reader: "🔥, 3 reactions".
    pub spoken: String,
    pub rows: Vec<PeopleRow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeopleRow {
    pub person: PersonRef,
    /// What they gave (shown at the row's end), in the message's order:
    /// one under an emoji's own tab, all of theirs under "All".
    #[serde(default)]
    pub gave: Vec<Gave>,
}

/// One reaction someone gave.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gave {
    /// By its place on the message.
    pub reaction: usize,
    /// A super reaction.
    #[serde(default)]
    pub burst: bool,
}

/// What a list of people is of, as the message's view has it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeopleOf {
    Reactions(Vec<ReactionView>),
    Poll(PollView),
    Viewed(ViewedView),
}

pub fn list(of: &PeopleOf) -> PeopleList {
    match of {
        PeopleOf::Reactions(r) => reactors(r),
        PeopleOf::Poll(p) => voters(p),
        PeopleOf::Viewed(v) => viewers(v),
    }
}

fn said(tab: &str, n: usize) -> String {
    lang::said([tab.to_string(), tr_n!(n, "1 reaction", "{n} reactions")])
}

/// Who reacted: "All", then each reaction in the message's order; in
/// each, super reactions first. "All" has each person once, with all they
/// gave, and still counts reactions. A message with one emoji has only it.
pub fn reactors(reactions: &[ReactionView]) -> PeopleList {
    let each: Vec<PeopleTab> = reactions
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let row = |burst| move |p: &PersonRef| PeopleRow { person: p.clone(), gave: vec![Gave { reaction: i, burst }] };
            let rows: Vec<PeopleRow> = r.burst_people.iter().map(row(true)).chain(r.people.iter().map(row(false))).collect();
            PeopleTab { key: r.label.clone(), label: r.label.clone(), reaction: Some(i), count: rows.len(), spoken: said(&r.label, rows.len()), rows }
        })
        .collect();
    let mut tabs = vec![];
    if each.len() > 1 {
        let mut rows: Vec<PeopleRow> = vec![];
        for row in each.iter().flat_map(|t| &t.rows) {
            match rows.iter_mut().find(|r| r.person.aci == row.person.aci) {
                Some(r) => r.gave.extend(&row.gave),
                None => rows.push(row.clone()),
            }
        }
        let count = each.iter().map(|t| t.count).sum();
        let all = tr!("All", in "the first tab of who reacted: with every emoji");
        tabs.push(PeopleTab { key: "all".into(), label: all.into(), reaction: None, count, spoken: said(all, count), rows });
    }
    tabs.extend(each);
    PeopleList { title: tr!("Reactions", in "a title: who reacted to a message").into(), tabs }
}

fn plain(people: &[PersonRef]) -> Vec<PeopleRow> {
    people.iter().map(|p| PeopleRow { person: p.clone(), gave: vec![] }).collect()
}

/// A poll's votes, a tab for each answer.
pub fn voters(poll: &PollView) -> PeopleList {
    PeopleList {
        title: tr!("Votes", in "a title: who voted for what in a poll").into(),
        tabs: poll
            .options
            .iter()
            .enumerate()
            .map(|(i, o)| PeopleTab { key: i.to_string(), label: o.text.clone(), reaction: None, count: o.people.len(), spoken: lang::said([o.text.clone(), tr_n!(n = o.people.len(), "1 vote", "{n} votes")]), rows: plain(&o.people) })
            .collect(),
    }
}

/// Everyone who has opened or played one of ours.
pub fn viewers(v: &ViewedView) -> PeopleList {
    let title = if v.played { tr!("Played by", in "a title: the people who played a voice message of yours") } else { tr!("Viewed by", in "a title: the people who opened a photo of yours that can be seen once") };
    PeopleList { title: title.into(), tabs: vec![PeopleTab { key: "viewers".into(), label: title.into(), reaction: None, count: v.people.len(), spoken: title.into(), rows: plain(&v.people) }] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::ReactionEmoji;

    fn who(id: &str, name: &str) -> PersonRef {
        PersonRef::new(&Aci::new(id), name.into(), id == "me")
    }

    fn chip(label: &str, people: Vec<PersonRef>, burst: Vec<PersonRef>) -> ReactionView {
        ReactionView {
            emoji: ReactionEmoji::Unicode(label.into()),
            label: label.into(),
            custom: None,
            twemoji: vec![],
            fallback: label.into(),
            count: (people.len() + burst.len()) as u32,
            me: false,
            users: people.iter().map(|p| p.name.clone()).collect(),
            people,
            burst_count: burst.len() as u32,
            me_burst: false,
            burst_users: burst.iter().map(|p| p.name.clone()).collect(),
            burst_people: burst,
        }
    }

    #[test]
    fn all_then_each_with_super_ones_first() {
        // Two people called Sam stay two people.
        let l = reactors(&[chip("🔥", vec![who("a", "Sam"), who("me", "Lin")], vec![who("b", "Sam")]), chip("👀", vec![who("a", "Sam")], vec![])]);
        assert_eq!(l.tabs.iter().map(|t| (t.label.as_str(), t.count)).collect::<Vec<_>>(), [("All", 4), ("🔥", 3), ("👀", 1)]);
        assert_eq!(l.tabs.iter().map(|t| t.key.as_str()).collect::<Vec<_>>(), ["all", "🔥", "👀"]);
        let fire = &l.tabs[1];
        assert_eq!(fire.spoken, "🔥, 3 reactions");
        assert_eq!(fire.rows.iter().map(|r| (r.person.aci.0.as_str(), r.person.name.as_str(), r.gave[0].burst)).collect::<Vec<_>>(), [("b", "Sam", true), ("a", "Sam", false), ("me", "You", false)]);
        // Under All each is there once, with all they gave.
        let all = l.tabs[0].rows.iter().map(|r| (r.person.aci.0.as_str(), r.gave.iter().map(|g| g.reaction).collect::<Vec<_>>())).collect::<Vec<_>>();
        assert_eq!(all, [("b", vec![0]), ("a", vec![0, 1]), ("me", vec![0])]);
    }

    #[test]
    fn one_emoji_has_no_all() {
        let l = reactors(&[chip("🔥", vec![who("a", "Ada")], vec![])]);
        assert_eq!(l.tabs.len(), 1);
        assert_eq!((l.tabs[0].label.as_str(), l.tabs[0].spoken.as_str()), ("🔥", "🔥, 1 reaction"));
        assert!(reactors(&[]).tabs.is_empty());
    }
}
