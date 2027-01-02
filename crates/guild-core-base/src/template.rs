//! Server templates (Discord's): a server's structure (roles, categories,
//! channels and their settings, @everyone's permissions, AutoMod, rules)
//! without its people, messages, emoji or events. Shared as JSON.

use crate::ids::{CategoryId, RoleId};
use crate::manifest::*;
use crate::{lang, tr, tr_n};
use serde::{Deserialize, Serialize};

pub const FORMAT: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Template {
    /// The format's version.
    pub template: u32,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub icon_emoji: Option<String>,
    pub everyone_permissions: Permissions,
    #[serde(default)]
    pub roles: Vec<Role>,
    #[serde(default)]
    pub categories: Vec<Category>,
    #[serde(default)]
    pub channels: Vec<TemplateChannel>,
    #[serde(default)]
    pub automod: AutoMod,
    #[serde(default)]
    pub rules: Vec<String>,
}

/// A channel without its Signal group, id or member overrides.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemplateChannel {
    pub name: String,
    #[serde(default)]
    pub topic: String,
    #[serde(default)]
    pub category: Option<CategoryId>,
    #[serde(default)]
    pub position: i32,
    #[serde(default)]
    pub kind: ChannelKind,
    #[serde(default)]
    pub visibility: Visibility,
    #[serde(default)]
    pub opt_in: bool,
    #[serde(default)]
    pub slowmode: u32,
    #[serde(default)]
    pub forum: bool,
    #[serde(default)]
    pub media: bool,
    #[serde(default)]
    pub age_restricted: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub overrides: Vec<Override>,
}

impl Template {
    pub fn of(m: &Manifest) -> Template {
        Template {
            template: FORMAT,
            name: m.name.clone(),
            description: m.description.clone(),
            icon_emoji: m.icon_emoji.clone(),
            everyone_permissions: m.everyone_permissions,
            roles: m.roles.clone(),
            categories: m.categories.clone(),
            channels: m
                .channels
                .iter()
                .map(|c| TemplateChannel {
                    name: c.name.clone(),
                    topic: c.topic.clone(),
                    category: c.category.clone(),
                    position: c.position,
                    kind: c.kind,
                    visibility: c.visibility.clone(),
                    opt_in: c.opt_in,
                    slowmode: c.slowmode,
                    forum: c.forum,
                    media: c.media,
                    age_restricted: c.age_restricted,
                    tags: c.tags.clone(),
                    overrides: c.overrides.iter().filter(|o| !matches!(o.target, OverrideTarget::Member(_))).cloned().collect(),
                })
                .collect(),
            // Not who responds or where alerts go: those are this server's.
            automod: AutoMod { alert_channel: None, responder: None, ..m.automod.clone() },
            rules: m.rules.clone(),
        }
    }

    /// "Night Owls — 6 channels · 3 roles": a pasted one, before it's used.
    pub fn line(&self) -> String {
        tr!("{name} — {summary}", in "a server template, and what's in it: Night Owls — 6 channels · 3 roles", name = self.name, summary = self.summary())
    }

    /// "6 channels · 3 roles · 2 categories · AutoMod · 4 rules": what
    /// creating from it makes (a server always gets one channel).
    pub fn summary(&self) -> String {
        lang::facts([
            tr_n!(n = self.channels.len().max(1), "1 channel", "{n} channels"),
            tr_n!(n = self.roles.len(), "1 role", "{n} roles"),
            tr_n!(n = self.categories.len(), "1 category", "{n} categories"),
            // Not translated: a name.
            if self.automod.words.is_empty() { String::new() } else { "AutoMod".into() },
            if self.rules.is_empty() { String::new() } else { tr_n!(n = self.rules.len(), "1 rule", "{n} rules") },
        ])
    }

    /// Read one, dropping what points nowhere (a channel's missing
    /// category, roles that aren't in it, member overrides, bits a channel
    /// override can't carry).
    pub fn parse(json: &str) -> Result<Template, String> {
        let mut t: Template = serde_json::from_str(json).map_err(|e| tr!("not a server template: {why}", why = e))?;
        if t.template != FORMAT {
            return Err(tr!("template format {theirs} (this app reads {ours})", in "a server template from another version of sigcord: each is a number", theirs = t.template, ours = FORMAT));
        }
        let mut seen = std::collections::BTreeSet::new();
        t.roles.retain(|r| seen.insert(r.id.clone()));
        let roles: std::collections::BTreeSet<RoleId> = t.roles.iter().map(|r| r.id.clone()).collect();
        let mut seen = std::collections::BTreeSet::new();
        t.categories.retain(|c| seen.insert(c.id.clone()));
        let cats: std::collections::BTreeSet<CategoryId> = t.categories.iter().map(|c| c.id.clone()).collect();
        t.automod.exempt_roles.retain(|r| roles.contains(r));
        t.automod.alert_channel = None;
        t.automod.responder = None;
        const MOST: usize = 500;
        if t.channels.len() > MOST {
            return Err(tr_n!(n = MOST, "a template has at most 1 channel", "a template has at most {n} channels"));
        }
        for c in &mut t.channels {
            if c.category.as_ref().is_some_and(|k| !cats.contains(k)) {
                c.category = None;
            }
            if let Visibility::Roles(rs) = &mut c.visibility {
                rs.retain(|r| roles.contains(r));
            }
            let mut targets = std::collections::BTreeSet::new();
            c.overrides.retain(|o| match &o.target {
                OverrideTarget::Member(_) => false,
                OverrideTarget::Role(r) if !roles.contains(r) => false,
                t => targets.insert(t.clone()),
            });
            for o in &mut c.overrides {
                o.allow = o.allow.intersection(Permissions::CHANNEL_SCOPED);
                o.deny = o.deny.intersection(Permissions::CHANNEL_SCOPED);
            }
            c.overrides.retain(|o| o.allow != Permissions::NONE || o.deny != Permissions::NONE);
            c.slowmode = c.slowmode.min(6 * 3600);
        }
        Ok(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::Aci;

    #[test]
    fn parse_drops_what_points_nowhere() {
        let ghost = RoleId("ghost".into());
        let real = RoleId("real".into());
        let t = Template {
            template: FORMAT,
            name: "S".into(),
            description: String::new(),
            icon_emoji: None,
            everyone_permissions: Permissions::DEFAULT_EVERYONE,
            roles: vec![Role { id: real.clone(), name: "R".into(), color: 0, emoji: None, position: 1, permissions: Permissions::NONE, hoist: false, mentionable: false }],
            categories: vec![],
            channels: vec![TemplateChannel {
                name: "c".into(),
                topic: String::new(),
                category: Some(CategoryId("gone".into())),
                position: 0,
                kind: ChannelKind::Text,
                visibility: Visibility::Roles([real.clone(), ghost.clone()].into()),
                opt_in: false,
                slowmode: 999_999,
                forum: false,
                media: false,
                age_restricted: false,
                tags: vec![],
                overrides: vec![
                    Override { target: OverrideTarget::Member(Aci::new("x")), allow: Permissions::NONE, deny: Permissions::SEND_MESSAGES },
                    Override { target: OverrideTarget::Role(ghost.clone()), allow: Permissions::NONE, deny: Permissions::SEND_MESSAGES },
                    Override { target: OverrideTarget::Role(real.clone()), allow: Permissions::KICK_MEMBERS, deny: Permissions::NONE },
                    Override { target: OverrideTarget::Everyone, allow: Permissions::KICK_MEMBERS, deny: Permissions::ADD_REACTIONS },
                ],
            }],
            automod: AutoMod { words: vec![], exempt_roles: [ghost.clone()].into(), ..Default::default() },
            rules: vec![],
        };
        let p = Template::parse(&serde_json::to_string(&t).unwrap()).unwrap();
        let c = &p.channels[0];
        assert_eq!(c.category, None);
        assert_eq!(c.visibility, Visibility::Roles([real].into()));
        assert_eq!(c.slowmode, 6 * 3600);
        assert_eq!(c.overrides, vec![Override { target: OverrideTarget::Everyone, allow: Permissions::NONE, deny: Permissions::ADD_REACTIONS }]);
        assert!(p.automod.exempt_roles.is_empty());
        assert!(Template::parse(r#"{"template": 9, "name": "x", "everyone_permissions": 0}"#).is_err());
    }
}
