//! gettext's .po files, which every translators' tool reads and writes:
//! core's build script packs them, and `./dev words` checks them and writes
//! the list they start from. Only what those hold: comments, a context, one
//! and more, and the forms; `#~` and fuzzy ones are as good as not there.

use super::text;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Phrase {
    /// "#. " and "#: " lines: what's said to translators, and where it is.
    pub notes: Vec<String>,
    pub places: Vec<String>,
    pub context: String,
    pub one: String,
    pub more: Option<String>,
    /// Its translation: one, or a form for each way the language counts.
    pub forms: Vec<String>,
}

impl Phrase {
    /// Translated, and with the same parts as the English.
    pub fn is_right(&self) -> bool {
        !self.one.is_empty() && self.wrong().is_none() && self.forms.iter().all(|f| !f.is_empty())
    }

    /// What's wrong with a translation; an empty one isn't one yet.
    pub fn wrong(&self) -> Option<String> {
        let english: Vec<&str> = text::parts(&self.one).into_iter().chain(self.more.iter().flat_map(|m| text::parts(m))).collect();
        for form in self.forms.iter().filter(|f| !f.is_empty()) {
            if let Err(e) = text::check(form) {
                return Some(format!("“{form}”: {e}"));
            }
            let parts = text::parts(form);
            if let Some(p) = parts.iter().find(|p| !english.contains(p)) {
                return Some(format!("“{form}” has {{{p}}}, which the English doesn't"));
            }
            // A form for one may say "one server"; the rest name all there is.
            if self.more.is_none() {
                if let Some(p) = english.iter().find(|p| !parts.contains(p)) {
                    return Some(format!("“{form}” lacks {{{p}}}"));
                }
            }
        }
        None
    }
}

#[derive(Clone, Debug, Default)]
pub struct File {
    /// The first entry's lines, "Name: value".
    pub header: String,
    pub phrases: Vec<Phrase>,
}

impl File {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.header.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(':').map(str::trim)).filter(|v| !v.is_empty())
    }

    pub fn parse(s: &str) -> Result<File, String> {
        let mut file = File::default();
        let mut now = Phrase::default();
        // Which string a line in quotes goes on with: 0 the context, 1 one, 2 more, 3.. the forms.
        let (mut at, mut fuzzy, mut any) = (None::<usize>, false, false);
        let end = |now: &mut Phrase, fuzzy: &mut bool, any: &mut bool, file: &mut File| {
            let p = std::mem::take(now);
            if *any && p.one.is_empty() && p.context.is_empty() {
                file.header = p.forms.concat();
            } else if *any && !*fuzzy {
                file.phrases.push(p);
            }
            (*fuzzy, *any) = (false, false);
        };
        for (n, line) in s.lines().chain([""]).enumerate() {
            let line = line.trim();
            let bad = |why: &str| format!("line {}: {why}", n + 1);
            if line.is_empty() {
                end(&mut now, &mut fuzzy, &mut any, &mut file);
                at = None;
            } else if line.starts_with('#') {
                // The next one's comments, with no empty line before them.
                if at.is_some() {
                    end(&mut now, &mut fuzzy, &mut any, &mut file);
                    at = None;
                }
                match line.get(..2) {
                    Some("#.") => now.notes.push(line[2..].trim().into()),
                    Some("#:") => now.places.push(line[2..].trim().into()),
                    Some("#,") => fuzzy |= line.contains("fuzzy"),
                    _ => {}
                }
            } else {
                let quote = line.find('"').ok_or_else(|| bad("neither a comment nor a string"))?;
                let text = unquoted(&line[quote..]).ok_or_else(|| bad("a string that doesn't end, or has an escape gettext hasn't"))?;
                let word = line[..quote].trim();
                let next = match word {
                    "" => at.ok_or_else(|| bad("a string of nothing"))?,
                    "msgctxt" => 0,
                    "msgid" => 1,
                    "msgid_plural" => 2,
                    "msgstr" => 3,
                    _ => 3 + word.strip_prefix("msgstr[").and_then(|w| w.strip_suffix(']')).and_then(|w| w.parse::<usize>().ok()).filter(|i| *i < 6).ok_or_else(|| bad("not a word .po files have"))?,
                };
                if (next == 0 || next == 1 && at != Some(0)) && !word.is_empty() && any {
                    end(&mut now, &mut fuzzy, &mut any, &mut file);
                }
                (at, any) = (Some(next), true);
                match next {
                    0 => now.context += &text,
                    1 => now.one += &text,
                    2 => *now.more.get_or_insert_default() += &text,
                    f => {
                        if now.forms.len() <= f - 3 {
                            now.forms.resize(f - 2, String::new());
                        }
                        now.forms[f - 3] += &text;
                    }
                }
            }
        }
        Ok(file)
    }
}

fn unquoted(s: &str) -> Option<String> {
    let inner = s.trim_end().strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::with_capacity(inner.len());
    let mut it = inner.chars();
    while let Some(c) = it.next() {
        out.push(match c {
            '"' => return None,
            '\\' => match it.next()? {
                'n' => '\n',
                't' => '\t',
                c @ ('"' | '\\') => c,
                _ => return None,
            },
            c => c,
        });
    }
    Some(out)
}

pub fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\t', "\\t"))
}

/// `phrases` as a .po file; with none of them translated, the .pot that a
/// new language starts from.
pub fn write(header: &str, phrases: &[Phrase]) -> String {
    let mut out = String::from("msgid \"\"\nmsgstr \"\"\n");
    header.lines().for_each(|l| out += &format!("{}\n", quoted(&format!("{l}\n"))));
    for p in phrases {
        out.push('\n');
        p.notes.iter().for_each(|n| out += &format!("#. {n}\n"));
        p.places.iter().for_each(|n| out += &format!("#: {n}\n"));
        if !p.context.is_empty() {
            out += &format!("msgctxt {}\n", quoted(&p.context));
        }
        out += &format!("msgid {}\n", quoted(&p.one));
        let form = |i: usize| quoted(p.forms.get(i).map_or("", String::as_str));
        match &p.more {
            Some(more) => {
                out += &format!("msgid_plural {}\n", quoted(more));
                (0..p.forms.len().max(2)).for_each(|i| out += &format!("msgstr[{i}] {}\n", form(i)));
            }
            None => out += &format!("msgstr {}\n", form(0)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PO: &str = r#"# somebody's
msgid ""
msgstr ""
"Language: xx\n"
"Plural-Forms: nplurals=2; plural=(n != 1);\n"

#. for the menu
#: a.rs
msgctxt "a button"
msgid "Message"
msgstr "Schreiben"

msgid ""
"1 server "
"here"
msgid_plural "{n} servers here"
msgstr[0] "1 Server hier"
msgstr[1] "{n} Server \"hier\""

#, fuzzy
msgid "Guessed"
msgstr "Geraten"

msgid "Not yet"
msgstr ""

#~ msgid "Gone"
#~ msgstr "Weg"
"#;

    #[test]
    fn reads_what_translators_tools_write() {
        let f = File::parse(PO).unwrap();
        assert_eq!((f.header("Language"), f.header("Plural-Forms"), f.header("Nothing")), (Some("xx"), Some("nplurals=2; plural=(n != 1);"), None));
        let what: Vec<_> = f.phrases.iter().map(|p| (p.context.as_str(), p.one.as_str(), p.forms.concat(), p.is_right())).collect();
        assert_eq!(
            what,
            [
                ("a button", "Message", "Schreiben".to_string(), true),
                ("", "1 server here", "1 Server hier{n} Server \"hier\"".into(), true),
                ("", "Not yet", "".into(), false),
            ]
        );
        assert_eq!((f.phrases[0].notes.concat(), f.phrases[0].places.concat()), ("for the menu".into(), "a.rs".into()));
        // And what's written is read back the same.
        assert_eq!(File::parse(&write(&f.header, &f.phrases)).unwrap().phrases, f.phrases);
    }

    #[test]
    fn a_translation_with_other_parts_is_wrong() {
        let p = |one: &str, more: Option<&str>, forms: &[&str]| Phrase { one: one.into(), more: more.map(Into::into), forms: forms.iter().map(|f| f.to_string()).collect(), ..Default::default() };
        assert_eq!(p("Kick {name}", None, &["{name} hinauswerfen"]).wrong(), None);
        assert!(p("Kick {name}", None, &["Hinauswerfen"]).wrong().unwrap().contains("lacks {name}"));
        assert!(p("Kick {name}", None, &["{nmae} hinauswerfen"]).wrong().is_some());
        assert!(p("Kick {name}", None, &["{name} hinauswerfen "]).wrong().is_some());
        assert_eq!(p("1 server", Some("{n} servers"), &["ein Server", "{n} Server"]).wrong(), None);
        assert_eq!(p("Kick {name}", None, &[""]).wrong(), None, "not yet");
    }

    #[test]
    fn a_broken_file_says_where() {
        for (bad, line) in [("msgid \"a", "line 1"), ("\n\"a\"", "line 2"), ("msgid \"a\"\nmsgfoo \"b\"", "line 2"), ("msgid \"a\\q\"", "line 1"), ("msgid \"a\"\nmsgstr[9] \"b\"", "line 2")] {
            assert!(File::parse(bad).unwrap_err().starts_with(line), "{bad}");
        }
    }
}
