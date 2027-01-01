//! Which of a phrase's forms goes with a number: gettext's own rule, as it
//! stands at the top of each .po file ("nplurals=3; plural=(n%10==1 …)"),
//! so a new language brings its rule along and nothing here knows about
//! languages. Every translators' tool writes that line for them.

/// Read once as a language is chosen, and asked at each count.
#[derive(Debug)]
pub struct Rule {
    forms: usize,
    expr: Expr,
}

#[derive(Debug)]
enum Expr {
    N,
    Number(u64),
    Op(&'static str, Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
}

/// C's operators, the loosest first.
const OPS: &[&[&str]] = &[&["||"], &["&&"], &["==", "!="], &["<=", ">=", "<", ">"], &["+", "-"], &["*", "/", "%"]];
/// Deeper than any language's rule: a file can't make this run out of stack.
const DEEPEST: usize = 40;

impl Rule {
    /// None for what isn't such a rule.
    pub fn parse(s: &str) -> Option<Rule> {
        let field = |name: &str| s.split(';').find_map(|f| f.trim().strip_prefix(name)?.trim_start().strip_prefix('=').map(str::trim));
        let forms = field("nplurals")?.parse().ok().filter(|n| (1..=6).contains(n))?;
        let mut left = field("plural")?;
        let expr = choice(&mut left, 0)?;
        left.trim().is_empty().then_some(Rule { forms, expr })
    }

    pub fn forms(&self) -> usize {
        self.forms
    }

    /// The form for `n` things, from 0: the last when the rule names one
    /// there isn't.
    pub fn form(&self, n: u64) -> usize {
        (value(&self.expr, n) as usize).min(self.forms - 1)
    }
}

fn eat(s: &mut &str, what: &str) -> bool {
    *s = s.trim_start();
    match s.strip_prefix(what) {
        Some(rest) => (*s = rest, true).1,
        None => false,
    }
}

fn choice(s: &mut &str, deep: usize) -> Option<Expr> {
    if deep > DEEPEST {
        return None;
    }
    let test = binary(s, 0, deep)?;
    if !eat(s, "?") {
        return Some(test);
    }
    let yes = choice(s, deep + 1)?;
    if !eat(s, ":") {
        return None;
    }
    Some(Expr::If(test.into(), yes.into(), choice(s, deep + 1)?.into()))
}

fn binary(s: &mut &str, level: usize, deep: usize) -> Option<Expr> {
    let Some(ops) = OPS.get(level) else { return single(s, deep) };
    let mut left = binary(s, level + 1, deep)?;
    while let Some(op) = ops.iter().find(|op| eat(s, op)) {
        left = Expr::Op(op, left.into(), binary(s, level + 1, deep)?.into());
    }
    Some(left)
}

fn single(s: &mut &str, deep: usize) -> Option<Expr> {
    if deep > DEEPEST {
        return None;
    }
    if eat(s, "(") {
        let inside = choice(s, deep + 1)?;
        return eat(s, ")").then_some(inside);
    }
    if eat(s, "!") {
        return Some(Expr::Not(single(s, deep + 1)?.into()));
    }
    if eat(s, "n") {
        return Some(Expr::N);
    }
    let digits = s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let (number, rest) = s.split_at(digits);
    *s = rest;
    number.parse().ok().map(Expr::Number)
}

fn value(e: &Expr, n: u64) -> u64 {
    match e {
        Expr::N => n,
        Expr::Number(k) => *k,
        Expr::Not(a) => u64::from(value(a, n) == 0),
        Expr::If(test, yes, no) => value(if value(test, n) != 0 { yes } else { no }, n),
        Expr::Op(op, a, b) => {
            let a = value(a, n);
            // As C: the right side only when it decides.
            match (*op, a) {
                ("||", 1..) => return 1,
                ("&&", 0) => return 0,
                _ => {}
            }
            let b = value(b, n);
            match *op {
                "||" | "&&" => u64::from(b != 0),
                "==" => u64::from(a == b),
                "!=" => u64::from(a != b),
                "<=" => u64::from(a <= b),
                ">=" => u64::from(a >= b),
                "<" => u64::from(a < b),
                ">" => u64::from(a > b),
                "+" => a.wrapping_add(b),
                "-" => a.wrapping_sub(b),
                "*" => a.wrapping_mul(b),
                "/" => a.checked_div(b).unwrap_or(0),
                _ => a.checked_rem(b).unwrap_or(0),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Rule;

    fn forms(rule: &str, of: &[u64]) -> Vec<usize> {
        let r = Rule::parse(rule).unwrap_or_else(|| panic!("{rule}"));
        of.iter().map(|n| r.form(*n)).collect()
    }

    /// Gettext's own, by the language families that differ.
    #[test]
    fn languages_count_their_way() {
        let n = [0, 1, 2, 5, 11, 12, 21, 22, 25, 101, 111];
        assert_eq!(forms("nplurals=2; plural=(n != 1);", &n), [1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1], "German");
        assert_eq!(forms("nplurals=2; plural=(n > 1);", &n), [0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1], "French");
        assert_eq!(forms("nplurals=1; plural=0;", &n), [0; 11], "Japanese");
        assert_eq!(
            forms("nplurals=3; plural=(n%10==1 && n%100!=11 ? 0 : n%10>=2 && n%10<=4 && (n%100<12 || n%100>14) ? 1 : 2);", &n),
            [2, 0, 1, 2, 2, 2, 0, 1, 2, 0, 2],
            "Russian"
        );
        assert_eq!(
            forms("nplurals=6; plural=(n==0 ? 0 : n==1 ? 1 : n==2 ? 2 : n%100>=3 && n%100<=10 ? 3 : n%100>=11 ? 4 : 5);", &n),
            [0, 1, 2, 3, 4, 4, 4, 4, 4, 5, 4],
            "Arabic"
        );
    }

    #[test]
    fn what_isnt_a_rule() {
        for bad in ["", "nplurals=2;", "plural=0;", "nplurals=0; plural=0;", "nplurals=9; plural=0;", "nplurals=2; plural=n !;", "nplurals=2; plural=(n", "nplurals=2; plural=x;"] {
            assert!(Rule::parse(bad).is_none(), "{bad}");
        }
        assert!(Rule::parse(&format!("nplurals=2; plural={}n", "(".repeat(100_000))).is_none(), "no end of brackets");
        assert!(Rule::parse(&format!("nplurals=2; plural={}n", "!".repeat(100_000))).is_none());
        // Past its forms, or by nought: still a form.
        assert_eq!(forms("nplurals=2; plural=n;", &[7]), [1]);
        assert_eq!(forms("nplurals=2; plural=n%0;", &[7]), [0]);
    }
}
