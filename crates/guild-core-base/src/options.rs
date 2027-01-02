//! Typed options for slash commands (Discord's application command
//! options). A use is still an ordinary message, so people on Signal's own
//! apps can type it too:
//!
//! * by name: `/weather city: Paris units: metric`
//! * or in order: `/remind 10m water the plants`. Each option takes one
//!   word, and the last free-text one takes the rest of the line; options
//!   after that one are given by name.
//!
//! A user is an @mention (`<@aci>`, as our apps write one) or a member's
//! name, a channel is `#name`, and a role is `@Role` or its name. Our apps
//! show what a command takes while it's typed and won't send a use that's
//! missing something. Signal's apps can, so the bot's app checks again
//! (`Interaction::invalid`).

use crate::{lang, tr};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// At most this many options per command, and choices per option.
pub const MAX_OPTIONS: usize = 25;
pub const MAX_CHOICES: usize = 25;
/// Suggestions: at most this many per option, and this much text in all
/// of a command's.
pub const MAX_SUGGESTIONS: usize = 200;
pub const MAX_SUGGESTION_TEXT: usize = 20_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OptionKind {
    #[default]
    String,
    Integer,
    Number,
    Boolean,
    User,
    Channel,
    Role,
}

impl OptionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            OptionKind::String => "string",
            OptionKind::Integer => "integer",
            OptionKind::Number => "number",
            OptionKind::Boolean => "boolean",
            OptionKind::User => "user",
            OptionKind::Channel => "channel",
            OptionKind::Role => "role",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "" | "string" | "text" => OptionKind::String,
            "integer" | "int" => OptionKind::Integer,
            "number" | "float" => OptionKind::Number,
            "boolean" | "bool" => OptionKind::Boolean,
            "user" | "member" => OptionKind::User,
            "channel" => OptionKind::Channel,
            "role" => OptionKind::Role,
            _ => return None,
        })
    }

    pub fn is_string(&self) -> bool {
        *self == OptionKind::String
    }

    /// What the apps show for it: "text", "member", …
    pub fn label(self) -> &'static str {
        match self {
            OptionKind::String => tr!("text", in "what a command's option takes"),
            OptionKind::Integer => tr!("whole number", in "what a command's option takes"),
            OptionKind::Number => tr!("number", in "what a command's option takes"),
            OptionKind::Boolean => tr!("true or false", in "what a command's option takes: one of these two words, typed in English"),
            OptionKind::User => tr!("member", in "what a command's option takes"),
            OptionKind::Channel => tr!("channel", in "what a command's option takes"),
            OptionKind::Role => tr!("role", in "what a command's option takes"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandOption {
    /// As typed before the colon: a-z, 0-9, - and _.
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "OptionKind::is_string")]
    pub kind: OptionKind,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
    /// The only values it takes (Discord's choices), as typed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    /// Values to offer as it's typed, though others are fine too: our
    /// apps filter them as you type (Discord's autocomplete, without
    /// telling the bot each keystroke). The bot updates them by
    /// registering again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suggestions: Vec<String>,
}

/// A command's options make sense: valid, different names; required ones
/// first (as Discord asks, so that typing them in order works); choices
/// only for text and numbers, each different.
pub fn valid_options(opts: &[CommandOption]) -> bool {
    if opts.len() > MAX_OPTIONS {
        return false;
    }
    let mut names = std::collections::BTreeSet::new();
    let mut optional_seen = false;
    if opts.iter().flat_map(|o| &o.suggestions).map(|s| s.len()).sum::<usize>() > MAX_SUGGESTION_TEXT {
        return false;
    }
    for o in opts {
        if !o.suggestions.is_empty()
            && (!o.choices.is_empty()
                || !matches!(o.kind, OptionKind::String | OptionKind::Integer | OptionKind::Number)
                || o.suggestions.len() > MAX_SUGGESTIONS
                || o.suggestions.iter().any(|v| v.is_empty() || v.chars().count() > 100 || v.trim() != v))
        {
            return false;
        }
        if !crate::manifest::valid_command_name(&o.name) || !names.insert(o.name.as_str()) || o.description.chars().count() > 100 {
            return false;
        }
        if o.required && optional_seen {
            return false;
        }
        optional_seen |= !o.required;
        if !o.choices.is_empty() {
            if !matches!(o.kind, OptionKind::String | OptionKind::Integer | OptionKind::Number) || o.choices.len() > MAX_CHOICES {
                return false;
            }
            let mut seen = std::collections::BTreeSet::new();
            for c in &o.choices {
                let n = c.chars().count();
                if n == 0 || n > 100 || c.trim() != c || !seen.insert(c.to_lowercase()) || check(&CommandOption { choices: vec![], ..o.clone() }, c, &Lookup::none()).is_err() {
                    return false;
                }
            }
        }
    }
    true
}

/// "<city> [units]": the options as the autocomplete shows them.
pub fn usage(opts: &[CommandOption]) -> String {
    opts.iter().map(|o| if o.required { format!("<{}>", o.name) } else { format!("[{}]", o.name) }).collect::<Vec<_>>().join(" ")
}

/// How to find members, channels and roles by what was typed (an id, or
/// a name): each gives back an id and a name to show.
pub struct Lookup<'a> {
    pub user: &'a dyn Fn(&str) -> Option<(String, String)>,
    pub channel: &'a dyn Fn(&str) -> Option<(String, String)>,
    pub role: &'a dyn Fn(&str) -> Option<(String, String)>,
}

impl Lookup<'static> {
    pub fn none() -> Self {
        Lookup { user: &|_| None, channel: &|_| None, role: &|_| None }
    }
}

/// What a use gave each option: the value (ids for members, channels and
/// roles) and what to show for it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Parsed {
    pub values: BTreeMap<String, String>,
    pub labels: BTreeMap<String, String>,
}

/// Read a use's options from what followed the command's name.
pub fn parse(opts: &[CommandOption], args: &str, look: &Lookup) -> Result<Parsed, String> {
    let given = split(opts, args)?;
    let mut out = Parsed::default();
    for (i, text) in given.parts {
        let o = &opts[i];
        let (value, label) = check(o, &text, look)?;
        out.values.insert(o.name.clone(), value);
        out.labels.insert(o.name.clone(), label);
    }
    if let Some(o) = opts.iter().find(|o| o.required && !out.values.contains_key(&o.name)) {
        return Err(tr!("{option} is needed", in "a command's option, by its name", option = o.name));
    }
    Ok(out)
}

/// One option's value, checked: (the value, what to show).
fn check(o: &CommandOption, text: &str, look: &Lookup) -> Result<(String, String), String> {
    let t = text.trim();
    if !o.choices.is_empty() {
        return match o.choices.iter().find(|c| c.eq_ignore_ascii_case(t)) {
            Some(c) => Ok((c.clone(), c.clone())),
            None => Err(tr!("{option} is one of: {choices}", in "a command's option, by its name, and what may be typed for it", option = o.name, choices = lang::commas(&o.choices))),
        };
    }
    let same = |v: String| Ok((v.clone(), v));
    match o.kind {
        OptionKind::String => same(t.to_string()),
        OptionKind::Integer => t.parse::<i64>().map(|n| (n.to_string(), n.to_string())).map_err(|_| tr!("{option} is a whole number", in "what may be typed for a command's option", option = o.name)),
        OptionKind::Number => match t.parse::<f64>() {
            Ok(n) if n.is_finite() => same(t.to_string()),
            _ => Err(tr!("{option} is a number", in "what may be typed for a command's option", option = o.name)),
        },
        OptionKind::Boolean => match t.to_ascii_lowercase().as_str() {
            "true" | "yes" | "y" | "on" | "1" => same("true".into()),
            "false" | "no" | "n" | "off" | "0" => same("false".into()),
            _ => Err(tr!("{option} is {yes} or {no}", in "what may be typed for a command's option, and the two words it knows: silent is true or false", option = o.name, yes = "true", no = "false")),
        },
        OptionKind::User => {
            let who = t.strip_prefix("<@").and_then(|r| r.strip_suffix('>')).unwrap_or(t.trim_start_matches('@'));
            (look.user)(who).ok_or_else(|| tr!("{option}: there's no member {name}", in "a command's option, and what was typed for it", option = o.name, name = t))
        }
        OptionKind::Channel => (look.channel)(t.trim_start_matches('#')).ok_or_else(|| tr!("{option}: there's no channel {name}", in "a command's option, and what was typed for it", option = o.name, name = t)),
        OptionKind::Role => (look.role)(t.trim_start_matches('@')).ok_or_else(|| tr!("{option}: there's no role {name}", in "a command's option, and what was typed for it", option = o.name, name = t)),
    }
}

/// Where each option's text is: `(option, text)` in the order given, and
/// which option the end of the line is in (what's being typed), with the
/// text typed for it so far.
struct Split {
    parts: Vec<(usize, String)>,
    current: Option<(usize, String)>,
}

fn split(opts: &[CommandOption], args: &str) -> Result<Split, String> {
    // "name:" at the start or after a space, for one of the options.
    let mut keys: Vec<(usize, usize, usize)> = vec![]; // (byte, option, length)
    for (at, _) in args.char_indices() {
        if at > 0 && !args[..at].ends_with(char::is_whitespace) {
            continue;
        }
        let rest = &args[at..];
        if let Some(i) = opts.iter().position(|o| rest.len() > o.name.len() && rest.as_bytes()[o.name.len()] == b':' && rest[..o.name.len()].eq_ignore_ascii_case(&o.name)) {
            keys.push((at, i, opts[i].name.len() + 1));
        }
    }
    let lead = &args[..keys.first().map(|k| k.0).unwrap_or(args.len())];
    let named: Vec<usize> = keys.iter().map(|k| k.1).collect();
    for (n, i) in named.iter().enumerate() {
        if named[..n].contains(i) {
            return Err(tr!("{option} is given twice", in "a command's option, by its name", option = opts[*i].name));
        }
    }
    let mut parts = vec![];
    let mut current = None;
    // The words before any "name:" go to the others, in order: one word
    // each, and the last free-text one takes the rest (or the last, if
    // none is free text).
    let mut unnamed: Vec<usize> = (0..opts.len()).filter(|i| !named.contains(i)).collect();
    if let Some(t) = unnamed.iter().rposition(|&i| opts[i].kind == OptionKind::String && opts[i].choices.is_empty()) {
        unnamed.truncate(t + 1);
    }
    let mut rest = lead.trim_start();
    let mut last_word = "";
    while !rest.is_empty() {
        let Some(&i) = unnamed.get(parts.len()) else {
            return Err(tr!("there's more than it takes: “{text}”", in "a command, and what was typed after it", text = rest.trim()));
        };
        let (word, after) = if parts.len() + 1 == unnamed.len() { (rest, "") } else { rest.split_once(char::is_whitespace).unwrap_or((rest, "")) };
        parts.push((i, word.trim().to_string()));
        last_word = word;
        rest = after.trim_start();
    }
    if keys.is_empty() {
        let filled = parts.len();
        current = if filled == 0 {
            unnamed.first().map(|&i| (i, String::new()))
        } else if lead.ends_with(char::is_whitespace) && filled < unnamed.len() {
            Some((unnamed[filled], String::new()))
        } else {
            Some((unnamed[filled - 1], last_word.to_string()))
        };
    }
    for (n, (at, i, len)) in keys.iter().enumerate() {
        let end = keys.get(n + 1).map(|k| k.0).unwrap_or(args.len());
        let text = &args[at + len..end];
        if n + 1 == keys.len() {
            current = Some((*i, text.trim_start().to_string()));
        }
        if !text.trim().is_empty() {
            parts.push((*i, text.trim().to_string()));
        }
    }
    Ok(Split { parts, current })
}

/// What the apps show under a command being typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionsHint {
    pub options: Vec<OptionHint>,
    /// The option being typed ("" if none), and its text so far, which
    /// ends the draft: picking a choice replaces it.
    pub current: String,
    pub typed: String,
    /// Its choices that start with what's typed, or the suggestions that
    /// contain it (those starting with it first; at most 25).
    pub choices: Vec<String>,
    /// Why it can't be sent yet ("" if it can).
    pub problem: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionHint {
    pub name: String,
    pub description: String,
    /// What it takes ("text", "member", …).
    pub kind: String,
    pub required: bool,
    pub filled: bool,
}

pub fn hint(opts: &[CommandOption], args: &str, look: &Lookup) -> OptionsHint {
    let s = split(opts, args);
    let filled: Vec<usize> = s.as_ref().map(|s| s.parts.iter().map(|p| p.0).collect()).unwrap_or_default();
    let (current, typed) = s.as_ref().ok().and_then(|s| s.current.clone()).unwrap_or((usize::MAX, String::new()));
    let t = typed.trim().to_lowercase();
    let choices = opts
        .get(current)
        .map(|o| {
            if !o.choices.is_empty() {
                return o.choices.iter().filter(|c| c.to_lowercase().starts_with(&t) && !c.eq_ignore_ascii_case(&t)).cloned().collect();
            }
            let mut found: Vec<&String> = o.suggestions.iter().filter(|c| c.to_lowercase().contains(&t) && !c.eq_ignore_ascii_case(&t)).collect();
            found.sort_by_key(|c| !c.to_lowercase().starts_with(&t));
            found.into_iter().take(MAX_CHOICES).cloned().collect()
        })
        .unwrap_or_default();
    OptionsHint {
        options: opts
            .iter()
            .enumerate()
            .map(|(i, o)| OptionHint { name: o.name.clone(), description: o.description.clone(), kind: o.kind.label().into(), required: o.required, filled: filled.contains(&i) })
            .collect(),
        current: opts.get(current).map(|o| o.name.clone()).unwrap_or_default(),
        typed,
        choices,
        problem: parse(opts, args, look).err().unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opt(name: &str, kind: OptionKind, required: bool, choices: &[&str]) -> CommandOption {
        CommandOption { name: name.into(), kind, required, choices: choices.iter().map(|c| c.to_string()).collect(), ..Default::default() }
    }

    fn look() -> Lookup<'static> {
        Lookup {
            user: &|t| match t {
                "11111111-1111-4111-8111-111111111111" | "Grace" | "grace" => Some(("11111111-1111-4111-8111-111111111111".into(), "Grace".into())),
                _ => None,
            },
            channel: &|t| (t == "general").then(|| ("ch1".into(), "#general".into())),
            role: &|t| (t.eq_ignore_ascii_case("mods")).then(|| ("r1".into(), "Mods".into())),
        }
    }

    #[test]
    fn named_and_in_order() {
        let w = [opt("city", OptionKind::String, true, &[]), opt("units", OptionKind::String, false, &["metric", "imperial"])];
        let v = |a: &str| parse(&w, a, &look()).map(|p| p.values);
        let m = |pairs: &[(&str, &str)]| Ok(pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
        assert_eq!(v("city: New York units: Metric"), m(&[("city", "New York"), ("units", "metric")]));
        assert_eq!(v("units:imperial city:Paris"), m(&[("city", "Paris"), ("units", "imperial")]));
        assert_eq!(v("Paris metric"), m(&[("city", "Paris metric")]), "free text takes the rest");
        assert_eq!(v("New York"), m(&[("city", "New York")]));
        assert_eq!(v("Paris"), m(&[("city", "Paris")]));
        assert_eq!(v("Paris units: metric"), m(&[("city", "Paris"), ("units", "metric")]));
        assert_eq!(v(""), Err("city is needed".into()));
        assert_eq!(v("Paris units: kelvin"), Err("units is one of: metric, imperial".into()));
        assert_eq!(v("city: a city: b"), Err("city is given twice".into()));
        let r2 = [opt("when", OptionKind::String, true, &[]), opt("what", OptionKind::String, true, &[])];
        assert_eq!(parse(&r2, "10m water the plants", &look()).map(|p| p.values), m(&[("when", "10m"), ("what", "water the plants")]));
        // "city:" inside a value isn't a key; only at a word's start.
        assert_eq!(v("city: Xcity:Y"), m(&[("city", "Xcity:Y")]));

        let r = [opt("sides", OptionKind::Integer, false, &[])];
        assert_eq!(parse(&r, "20", &look()).unwrap().values["sides"], "20");
        assert_eq!(parse(&r, "twenty", &look()), Err("sides is a whole number".into()));
        assert_eq!(parse(&r, "", &look()).unwrap().values.len(), 0);

        let t = [opt("who", OptionKind::User, true, &[]), opt("why", OptionKind::String, false, &[]), opt("loud", OptionKind::Boolean, false, &[])];
        let p = parse(&t, "<@11111111-1111-4111-8111-111111111111> why: for the help loud: yes", &look()).unwrap();
        assert_eq!((p.values["who"].as_str(), p.labels["who"].as_str(), p.values["why"].as_str(), p.values["loud"].as_str()), ("11111111-1111-4111-8111-111111111111", "Grace", "for the help", "true"));
        assert_eq!(parse(&t, "@Grace all of it", &look()).unwrap().values["why"], "all of it");
        assert_eq!(parse(&t, "@Bob", &look()), Err("who: there's no member @Bob".into()));
        let c = [opt("where", OptionKind::Channel, true, &[]), opt("who", OptionKind::Role, false, &[])];
        let p = parse(&c, "#general @mods", &look()).unwrap();
        assert_eq!((p.values["where"].as_str(), p.values["who"].as_str()), ("ch1", "r1"));
    }

    #[test]
    fn hints_while_typing() {
        let w = [opt("city", OptionKind::String, true, &[]), opt("units", OptionKind::String, false, &["metric", "imperial"])];
        let h = |a: &str| hint(&w, a, &look());
        let x = h("");
        assert_eq!((x.current.as_str(), x.problem.as_str()), ("city", "city is needed"));
        let x = h("Paris units: ");
        assert_eq!((x.current.as_str(), x.typed.as_str(), x.choices.clone(), x.problem.as_str()), ("units", "", vec!["metric".to_string(), "imperial".into()], ""));
        assert!(x.options[0].filled && !x.options[1].filled);
        let x = h("Paris units: im");
        assert_eq!((x.current.as_str(), x.typed.as_str(), x.choices.clone()), ("units", "im", vec!["imperial".to_string()]));
        let x = h("city: Paris units: ");
        assert_eq!((x.current.as_str(), x.choices.len()), ("units", 2));
        let x = h("city: Paris units: metric");
        assert!(x.choices.is_empty() && x.problem.is_empty() && x.options[1].filled);
        let x = h("Par");
        assert_eq!((x.current.as_str(), x.typed.as_str()), ("city", "Par"));
    }

    #[test]
    fn suggestions_as_you_type() {
        let mut city = opt("city", OptionKind::String, true, &[]);
        city.suggestions = ["Paris", "Oslo", "Port of Spain", "Lisbon", "Sapporo"].map(String::from).to_vec();
        let w = [city];
        let x = hint(&w, "", &look());
        assert_eq!(x.choices.len(), 5);
        assert_eq!(hint(&w, "po", &look()).choices, ["Port of Spain", "Sapporo"], "starting with it first, then containing it");
        assert!(hint(&w, "Oslo", &look()).choices.is_empty());
        assert_eq!(parse(&w, "Narnia", &look()).unwrap().values["city"], "Narnia", "others are fine too");
        assert!(valid_options(&w));
        let mut both = w[0].clone();
        both.choices = vec!["Paris".into()];
        assert!(!valid_options(&[both]), "choices or suggestions, not both");
        let mut who = opt("who", OptionKind::User, false, &[]);
        who.suggestions = vec!["x".into()];
        assert!(!valid_options(&[who]));
        let mut many = opt("n", OptionKind::String, false, &[]);
        many.suggestions = (0..201).map(|i| i.to_string()).collect();
        assert!(!valid_options(&[many]));
    }

    #[test]
    fn checks_the_options_themselves() {
        let ok = |o: &[CommandOption]| valid_options(o);
        assert!(ok(&[opt("city", OptionKind::String, true, &[]), opt("units", OptionKind::String, false, &["c", "f"])]));
        assert!(!ok(&[opt("a", OptionKind::String, false, &[]), opt("b", OptionKind::String, true, &[])]), "required first");
        assert!(!ok(&[opt("a", OptionKind::String, false, &[]), opt("a", OptionKind::Integer, false, &[])]), "names differ");
        assert!(!ok(&[opt("A b", OptionKind::String, false, &[])]));
        assert!(!ok(&[opt("who", OptionKind::User, false, &["x"])]), "choices are for text and numbers");
        assert!(!ok(&[opt("n", OptionKind::Integer, false, &["1", "two"])]), "a choice must be a value it takes");
        assert!(!ok(&[opt("u", OptionKind::String, false, &["c", "C"])]));
        assert_eq!(usage(&[opt("city", OptionKind::String, true, &[]), opt("units", OptionKind::String, false, &[])]), "<city> [units]");
    }
}
