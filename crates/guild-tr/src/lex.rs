//! Strings, comments, names and marks of a Rust, Dart, Kotlin or Swift
//! file: as much of a language as finding its words takes.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Rust,
    Dart,
    Kotlin,
    Swift,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A name, a keyword or a number.
    Name,
    /// A string, with `{}` where a value is put into it. Its text is what it
    /// stands for; `exact` is false where an escape wasn't understood.
    Str,
    Mark(char),
    /// Its text is without the slashes.
    Comment,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub kind: Kind,
    pub text: String,
    pub line: usize,
}

impl Token {
    pub fn is(&self, c: char) -> bool {
        self.kind == Kind::Mark(c)
    }

    pub fn named(&self, name: &str) -> bool {
        self.kind == Kind::Name && self.text == name
    }
}

struct Lexer<'a> {
    s: &'a str,
    at: usize,
    line: usize,
    of: Language,
    out: Vec<Token>,
}

pub fn tokens(of: Language, s: &str) -> Vec<Token> {
    let mut l = Lexer { s, at: 0, line: 1, of, out: vec![] };
    l.run(false);
    l.out
}

impl Lexer<'_> {
    fn rest(&self) -> &str {
        &self.s[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += c.len_utf8();
        self.line += usize::from(c == '\n');
        Some(c)
    }

    fn eat(&mut self, what: &str) -> bool {
        let yes = self.rest().starts_with(what);
        if yes {
            (0..what.chars().count()).for_each(|_| _ = self.next());
        }
        yes
    }

    fn push(&mut self, kind: Kind, text: String, line: usize) {
        self.out.push(Token { kind, text, line });
    }

    /// To the end, or (inside a string's `${…}`) to the bracket that ends it.
    fn run(&mut self, inside: bool) {
        let mut open = 0;
        while let Some(c) = self.peek() {
            let line = self.line;
            if c.is_whitespace() {
                self.next();
            } else if self.rest().starts_with("//") {
                let text: String = self.rest().lines().next().unwrap_or_default().into();
                self.at += text.len();
                self.push(Kind::Comment, text.trim_start_matches('/').trim_start_matches('!').trim().into(), line);
            } else if self.eat("/*") {
                let (from, mut deep) = (self.at, 1);
                while deep > 0 && self.peek().is_some() {
                    if self.eat("*/") {
                        deep -= 1;
                    } else if self.of != Language::Dart && self.eat("/*") {
                        deep += 1;
                    } else {
                        self.next();
                    }
                }
                let text = self.s[from..self.at].trim_end_matches("*/").trim().trim_start_matches('*').trim().to_string();
                self.push(Kind::Comment, text, line);
            } else if self.string() {
            } else if c.is_alphanumeric() || c == '_' {
                let from = self.at;
                while self.peek().is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    self.next();
                }
                let text = self.s[from..self.at].to_string();
                self.push(Kind::Name, text, line);
            } else {
                self.next();
                if inside {
                    match c {
                        '{' | '(' => open += 1,
                        '}' | ')' if open == 0 => return,
                        '}' | ')' => open -= 1,
                        _ => {}
                    }
                }
                self.push(Kind::Mark(c), c.to_string(), line);
            }
        }
    }

    /// A string or character that starts here, if one does.
    fn string(&mut self) -> bool {
        let (rest, line) = (self.rest(), self.line);
        if self.of == Language::Rust {
            // A name can't be one of these: nothing else starts so.
            let prefix = ["br", "cr", "r", "b", "c", ""].into_iter().find(|p| {
                rest.strip_prefix(p).is_some_and(|r| if p.contains('r') { r.trim_start_matches('#').starts_with('"') } else { r.starts_with('"') })
            });
            if let Some(p) = prefix {
                self.at += p.len();
                let raw = p.contains('r');
                let hashes = self.rest().len() - self.rest().trim_start_matches('#').len();
                self.at += hashes + 1;
                let text = self.until(&format!("\"{}", "#".repeat(hashes)), raw);
                self.push(Kind::Str, text, line);
                return true;
            }
            let Some(after) = rest.strip_prefix('\'').or_else(|| rest.strip_prefix("b'")) else { return false };
            // 'a' is a character; 'a without its end, a lifetime.
            let mut c = after.chars();
            let (first, second) = (c.next(), c.next());
            if first != Some('\\') && second != Some('\'') {
                return false;
            }
            self.at = self.s.len() - after.len();
            self.until("'", false);
            return true;
        }
        let quotes: &[&str] = match self.of {
            Language::Dart => &["\"\"\"", "'''", "\"", "'"],
            _ => &["\"\"\"", "\""],
        };
        let raw = match self.of {
            Language::Dart => rest.strip_prefix('r').is_some_and(|r| r.starts_with(['"', '\''])),
            Language::Swift => rest.starts_with("#\""),
            _ => false,
        };
        if raw {
            self.next();
        }
        if let Some(q) = quotes.iter().find(|q| self.rest().starts_with(*q)) {
            self.at += q.len();
            let end = if raw && self.of == Language::Swift { format!("{q}#") } else { q.to_string() };
            let text = self.until(&end, raw);
            self.push(Kind::Str, text, line);
            return true;
        }
        if self.of == Language::Kotlin && self.rest().starts_with('\'') {
            self.next();
            self.until("'", false);
            return true;
        }
        false
    }

    /// A string's text, up to `end`, which goes too.
    fn until(&mut self, end: &str, raw: bool) -> String {
        let mut out = String::new();
        while let Some(c) = self.peek() {
            if self.eat(end) {
                break;
            }
            self.next();
            let put_in = match self.of {
                Language::Dart | Language::Kotlin if c == '$' && !raw => {
                    if self.eat("{") {
                        self.run(true);
                        true
                    } else {
                        let from = self.at;
                        while self.peek().is_some_and(|c| c.is_alphanumeric() || c == '_') {
                            self.next();
                        }
                        self.at > from
                    }
                }
                Language::Swift if c == '\\' && !raw && self.peek() == Some('(') => {
                    self.next();
                    self.run(true);
                    true
                }
                _ => false,
            };
            if put_in {
                out.push_str("{}");
            } else if c == '\\' && !raw {
                match self.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('r' | '0') => {}
                    Some('x') => {
                        let hex: String = (0..2).filter_map(|_| self.next()).collect();
                        out.extend(u8::from_str_radix(&hex, 16).ok().map(char::from));
                    }
                    Some('u') => {
                        let hex: String = if self.eat("{") {
                            let from = self.at;
                            while self.next().is_some_and(|c| c != '}') {}
                            self.s[from..self.at].trim_end_matches('}').into()
                        } else {
                            (0..4).filter_map(|_| self.next()).collect()
                        };
                        out.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
                    }
                    Some('\n') => while self.peek().is_some_and(char::is_whitespace) {
                        self.next();
                    },
                    Some(c) => out.push(c),
                    None => {}
                }
            } else {
                out.push(c);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(of: Language, s: &str) -> Vec<String> {
        tokens(of, s).into_iter().filter(|t| t.kind == Kind::Str).map(|t| t.text).collect()
    }

    #[test]
    fn strings_of_each_language() {
        let rust = r##"let a = "one \"two\" \u{2019}"; /* "no /* "no" */ */ let c = '"'; let b = r#"ra"w"#; // "no"
            fn f<'a>(x: &'a str) -> char { '\'' } b"bytes" "last""##;
        assert_eq!(strings(Language::Rust, rust), ["one \"two\" ’", "ra\"w", "bytes", "last"]);
        let dart = r#"'a $b c' "d ${e('f', {'g': 1})} h" r'$raw\n' '''three ' quotes''' 'it\'s'"#;
        assert_eq!(strings(Language::Dart, dart), ["a {} c", "f", "g", "d {} h", "$raw\\n", "three ' quotes", "it's"]);
        assert_eq!(strings(Language::Kotlin, r#"val a = "x ${if (b) "y" else "z"} $c"; '"'"#), ["y", "z", "x {} {}"]);
        assert_eq!(strings(Language::Swift, r##""a \(b("c")) d" #"raw \(x)"# "e""##), ["c", "a {} d", "raw \\(x)", "e"]);
    }

    #[test]
    fn lines_and_comments() {
        let t = tokens(Language::Rust, "a\n// one\n/// two\n\"x\ny\" z");
        let got: Vec<_> = t.iter().map(|t| (t.line, t.text.as_str())).collect();
        assert_eq!(got, [(1, "a"), (2, "one"), (3, "two"), (4, "x\ny"), (5, "z")]);
    }
}
