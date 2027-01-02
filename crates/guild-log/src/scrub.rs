//! What every line goes through before it's written. The log is shared with
//! other people, so anything that could say who someone is, or what they
//! wrote, is cut out. Our own code logs ids, counts and stages; this is the
//! net under it, for third-party crates, error texts and panics (see
//! docs/design/debug-log.md, Scrubbing).
//!
//! In order:
//! - URLs keep their scheme and host. The rest goes, except a signal.org
//!   path (which API failed), whose ids the rules below still cut. Invite
//!   links (signal.group), contact links (signal.me) and link previews keep
//!   nothing after the host.
//! - emails → `[email]`
//! - UUIDs (ACIs, PNIs, our ids) → `…a1b`: the last 3 characters, enough to
//!   tell lines about the same one apart.
//! - byte arrays as Rust prints them (`[12, 34, …]`, 8 or more) → `[… N bytes]`
//! - IPv4 and IPv6 addresses → `[ip]`
//! - phone numbers: `+` and 7 to 15 digits (spaces, dots, dashes and
//!   brackets allowed between), and the North American (555) 123-4567,
//!   555-123-4567, 555.123.4567 and 555 123 4567 → `[phone]`
//! - hex longer than 16 characters, and base64 (or base64url) longer than 20
//!   that's padded or looks random rather than like words → `…a1b`
//!
//! Not translated: in the log.

use std::borrow::Cow;

/// `text` with the rules above applied (borrowed when nothing matched).
/// Applied again until nothing changes (at most a few times), so what one
/// rule leaves (`…123` before `.4.5.6`) can't hide a match from another.
pub fn scrub(text: &str) -> Cow<'_, str> {
    let mut cur = Cow::Borrowed(text);
    for _ in 0..4 {
        match once(&cur) {
            Some(next) if next != *cur => cur = Cow::Owned(next),
            _ => break,
        }
    }
    cur
}

fn once(text: &str) -> Option<String> {
    const PASSES: [fn(&str) -> Option<String>; 8] = [urls, emails, uuids, byte_arrays, ipv4, ipv6, long_runs, phones];
    let mut cur: Option<String> = None;
    for pass in PASSES {
        if let Some(s) = pass(cur.as_deref().unwrap_or(text)) {
            cur = Some(s);
        }
    }
    cur
}

/// Calls `at` at each byte offset; where it matches (the end of the match
/// and its replacement), the match is replaced and the scan goes on after
/// it. Matches start and end on ASCII bytes, so on char boundaries.
fn replace_all(s: &str, mut at: impl FnMut(&[u8], usize) -> Option<(usize, String)>) -> Option<String> {
    let b = s.as_bytes();
    let mut out: Option<String> = None;
    let (mut last, mut i) = (0, 0);
    while i < b.len() {
        if let Some((end, rep)) = at(b, i) {
            let o = out.get_or_insert_with(|| String::with_capacity(s.len()));
            o.push_str(&s[last..i]);
            o.push_str(&rep);
            last = end;
            i = end.max(i + 1);
            continue;
        }
        i += 1;
    }
    out.map(|mut o| {
        o.push_str(&s[last..]);
        o
    })
}

fn alnum(c: u8) -> bool {
    c.is_ascii_alphanumeric()
}

fn digit(c: u8) -> bool {
    c.is_ascii_digit()
}

fn hex(c: u8) -> bool {
    c.is_ascii_hexdigit()
}

/// `…` and the last 3 characters of an ASCII id.
fn last3(id: &str) -> String {
    format!("…{}", &id[id.len().saturating_sub(3)..])
}

// ------------------------------------------------------------------ URLs

fn urls(s: &str) -> Option<String> {
    if !s.contains("://") {
        return None;
    }
    let scheme_char = |c: u8| alnum(c) || matches!(c, b'+' | b'.' | b'-');
    replace_all(s, |b, i| {
        if !b[i].is_ascii_alphabetic() || (i > 0 && scheme_char(b[i - 1])) {
            return None;
        }
        let mut j = i;
        while j < b.len() && scheme_char(b[j]) {
            j += 1;
        }
        if !b[j..].starts_with(b"://") {
            return None;
        }
        let scheme = &s[i..j];
        let start = j + 3;
        let mut end = start;
        while end < b.len() && !b[end].is_ascii_whitespace() && !matches!(b[end], b'"' | b'\'' | b'<' | b'>' | b'`' | b')' | b']' | b'}') {
            end += 1;
        }
        let url = &s[start..end];
        let auth_len = url.find(['/', '?', '#']).unwrap_or(url.len());
        // user:password@ goes too.
        let host = url[..auth_len].rsplit('@').next().unwrap_or("");
        let tail = &url[auth_len..];
        let mut out = format!("{scheme}://{host}");
        let name = host.split(':').next().unwrap_or("").to_ascii_lowercase();
        if name == "signal.org" || name.ends_with(".signal.org") {
            let path_len = tail.find(['?', '#']).unwrap_or(tail.len());
            out.push_str(&tail[..path_len]);
            if path_len < tail.len() {
                out.push_str("?…");
            }
        } else if tail.is_empty() || tail == "/" {
            out.push_str(tail);
        } else {
            out.push_str("/…");
        }
        Some((end, out))
    })
}

// ---------------------------------------------------------------- emails

fn emails(s: &str) -> Option<String> {
    if !s.contains('@') {
        return None;
    }
    let local = |c: u8| alnum(c) || matches!(c, b'.' | b'_' | b'%' | b'+' | b'-');
    replace_all(s, |b, i| {
        if !local(b[i]) || (i > 0 && local(b[i - 1])) {
            return None;
        }
        let mut j = i;
        while j < b.len() && local(b[j]) {
            j += 1;
        }
        if b.get(j) != Some(&b'@') {
            return None;
        }
        let d0 = j + 1;
        let mut k = d0;
        while k < b.len() && (alnum(b[k]) || matches!(b[k], b'-' | b'.')) {
            k += 1;
        }
        while k > d0 && matches!(b[k - 1], b'.' | b'-') {
            k -= 1;
        }
        let domain = &s[d0..k];
        let dot = domain.rfind('.')?;
        let tld = &domain[dot + 1..];
        (dot > 0 && tld.len() >= 2 && tld.bytes().all(|c| c.is_ascii_alphabetic())).then(|| (k, "[email]".to_string()))
    })
}

// ----------------------------------------------------------------- UUIDs

fn uuids(s: &str) -> Option<String> {
    if !s.contains('-') {
        return None;
    }
    replace_all(s, |b, i| {
        if i + 36 > b.len() || (i > 0 && alnum(b[i - 1])) || b.get(i + 36).is_some_and(|&c| alnum(c)) {
            return None;
        }
        let ok = b[i..i + 36].iter().enumerate().all(|(k, &c)| if matches!(k, 8 | 13 | 18 | 23) { c == b'-' } else { hex(c) });
        ok.then(|| (i + 36, last3(&s[i..i + 36])))
    })
}

// ----------------------------------------------------------- byte arrays

fn byte_arrays(s: &str) -> Option<String> {
    if !s.contains('[') {
        return None;
    }
    replace_all(s, |b, i| {
        if b[i] != b'[' {
            return None;
        }
        let (mut j, mut n) = (i + 1, 0);
        loop {
            let st = j;
            while j < b.len() && digit(b[j]) && j - st < 3 {
                j += 1;
            }
            if j == st || s[st..j].parse::<u32>().ok()? > 255 {
                return None;
            }
            n += 1;
            match b.get(j) {
                Some(b']') => break,
                Some(b',') => j += if b.get(j + 1) == Some(&b' ') { 2 } else { 1 },
                _ => return None,
            }
        }
        (n >= 8).then(|| (j + 1, format!("[… {n} bytes]")))
    })
}

// ------------------------------------------------------------------- IPs

fn ipv4(s: &str) -> Option<String> {
    if !s.contains('.') {
        return None;
    }
    replace_all(s, |b, i| {
        if !digit(b[i]) || (i > 0 && (alnum(b[i - 1]) || b[i - 1] == b'.')) {
            return None;
        }
        let mut j = i;
        for part in 0..4 {
            let st = j;
            while j < b.len() && digit(b[j]) && j - st < 3 {
                j += 1;
            }
            if j == st || b.get(j).is_some_and(|&c| digit(c)) || s[st..j].parse::<u32>().ok()? > 255 {
                return None;
            }
            if part < 3 {
                if b.get(j) != Some(&b'.') {
                    return None;
                }
                j += 1;
            }
        }
        match b.get(j) {
            Some(&c) if alnum(c) => None,
            Some(b'.') if b.get(j + 1).is_some_and(|&c| digit(c)) => None,
            _ => Some((j, "[ip]".to_string())),
        }
    })
}

fn ipv6(s: &str) -> Option<String> {
    if !s.contains("::") && s.matches(':').count() < 7 {
        return None;
    }
    replace_all(s, |b, i| {
        if !(hex(b[i]) || b[i] == b':') || (i > 0 && (alnum(b[i - 1]) || matches!(b[i - 1], b'_' | b':' | b'.'))) {
            return None;
        }
        let mut j = i;
        while j < b.len() && (hex(b[j]) || b[j] == b':') {
            j += 1;
        }
        if b.get(j).is_some_and(|&c| alnum(c) || c == b'_') {
            return None;
        }
        let tok = &s[i..j];
        let colons = tok.matches(':').count();
        let ok = colons >= 2
            && (tok.contains("::") || colons >= 7)
            && !tok.contains(":::")
            && tok.bytes().any(hex)
            && tok.split(':').all(|g| g.len() <= 4);
        ok.then(|| (j, "[ip]".to_string()))
    })
}

// ---------------------------------------------------------------- phones

fn phones(s: &str) -> Option<String> {
    if !s.bytes().any(digit) {
        return None;
    }
    replace_all(s, |b, i| {
        if i > 0 && (alnum(b[i - 1]) || b[i - 1] == b'+') {
            return None;
        }
        let end = match b[i] {
            b'+' => e164(b, i),
            b'0'..=b'9' | b'(' => nanp(b, i),
            _ => None,
        };
        end.map(|e| (e, "[phone]".to_string()))
    })
}

/// `+` and 7 to 15 digits, in groups split by up to two of ` -.()`. The
/// longest such run that ends where a word does.
fn e164(b: &[u8], i: usize) -> Option<usize> {
    let mut j = i + 1;
    if !b.get(j).is_some_and(|&c| digit(c)) {
        return None;
    }
    let (mut digits, mut best) = (0, None);
    loop {
        let st = j;
        while j < b.len() && digit(b[j]) {
            j += 1;
        }
        digits += j - st;
        if digits > 15 {
            break;
        }
        if digits >= 7 && !b.get(j).is_some_and(|&c| c.is_ascii_alphabetic() || c == b'_') {
            best = Some(j);
        }
        let sep = j;
        while j < b.len() && j - sep < 2 && matches!(b[j], b' ' | b'-' | b'.' | b'(' | b')') {
            j += 1;
        }
        if j == sep || !b.get(j).is_some_and(|&c| digit(c)) {
            break;
        }
    }
    best
}

/// (555) 123-4567, 555-123-4567, 555.123.4567, 555 123 4567, each with an
/// optional leading `1 `, `1-` or `1.`.
fn nanp(b: &[u8], i: usize) -> Option<usize> {
    // Not the tail of a longer dotted or dashed number.
    if i >= 2 && matches!(b[i - 1], b'.' | b'-') && digit(b[i - 2]) {
        return None;
    }
    if b[i] == b'1' && matches!(b.get(i + 1), Some(b' ' | b'-' | b'.')) {
        if let Some(e) = nanp_body(b, i + 2) {
            return Some(e);
        }
    }
    nanp_body(b, i)
}

fn nanp_body(b: &[u8], mut j: usize) -> Option<usize> {
    let digits = |j: &mut usize, n: usize| {
        for _ in 0..n {
            if !b.get(*j).is_some_and(|&c| digit(c)) {
                return false;
            }
            *j += 1;
        }
        true
    };
    let sep = |j: &mut usize| {
        let ok = matches!(b.get(*j), Some(b' ' | b'-' | b'.'));
        *j += ok as usize;
        ok
    };
    if b.get(j) == Some(&b'(') {
        j += 1;
        if !digits(&mut j, 3) || b.get(j) != Some(&b')') {
            return None;
        }
        j += 1;
        if b.get(j) == Some(&b' ') {
            j += 1;
        }
    } else if !digits(&mut j, 3) || !sep(&mut j) {
        return None;
    }
    if !digits(&mut j, 3) || !sep(&mut j) || !digits(&mut j, 4) {
        return None;
    }
    match b.get(j) {
        Some(&c) if alnum(c) => None,
        Some(b'.' | b'-') if b.get(j + 1).is_some_and(|&c| digit(c)) => None,
        _ => Some(j),
    }
}

// ------------------------------------------------------- hex and base64

fn run_char(c: u8) -> bool {
    alnum(c) || matches!(c, b'+' | b'/' | b'_' | b'-' | b'%')
}

fn long_runs(s: &str) -> Option<String> {
    replace_all(s, |b, i| {
        if !run_char(b[i]) || (i > 0 && run_char(b[i - 1])) {
            return None;
        }
        let mut j = i;
        while j < b.len() && run_char(b[j]) {
            j += 1;
        }
        if j - i <= 16 {
            return None;
        }
        let core = &s[i..j];
        // base64's padding goes with it.
        let mut k = j;
        while k < b.len() && k - j < 2 && b[k] == b'=' {
            k += 1;
        }
        let ends = !b.get(k).is_some_and(|&c| run_char(c) || c == b'=');
        if !(hex_id(core) || random(core) || (ends && padded(core, k - j))) {
            return None;
        }
        Some((k, last3(core)))
    })
}

/// Longer than 16, all hex, with letters and digits (a long number alone
/// is a count or a time).
fn hex_id(t: &str) -> bool {
    t.len() > 16 && t.bytes().all(hex) && t.bytes().any(digit) && t.bytes().any(|c| c.is_ascii_alphabetic())
}

/// Longer than 20 and base64 by its `pad` (`=`s), however much it looks like
/// words. A field's name before its `=` isn't: small letters and `_`, which
/// padded base64 (the standard alphabet) hasn't got.
fn padded(t: &str, pad: usize) -> bool {
    let name = t.contains('_') && t.bytes().all(|c| c == b'_' || c.is_ascii_lowercase());
    t.len() > 20 && pad > 0 && (t.len() + pad) % 4 == 0 && !name
}

/// Longer than 20 and not like words: letters and digits mixed, or both
/// cases with capitals at 1 letter in 5 or more (CamelCase names have
/// about 1 in 7, random base64 1 in 2), or both cases with two pairs of
/// letters that words don't have, or the character kind (digit, capital,
/// small letter) changing at 2 places in 5 or more.
fn random(t: &str) -> bool {
    if t.len() <= 20 {
        return false;
    }
    let kind = |c: u8| match c {
        b'0'..=b'9' => 0,
        b'A'..=b'Z' => 1,
        _ => 2,
    };
    let chars: Vec<u8> = t.bytes().filter(|&c| alnum(c)).collect();
    let count = |k| chars.iter().filter(|&&c| kind(c) == k).count();
    let (digits, upper, lower) = (count(0), count(1), count(2));
    if digits > 0 && upper + lower > 0 {
        return true;
    }
    if upper > 0 && lower > 0 && (upper * 5 >= (upper + lower) || unsaid(t) >= 2) {
        return true;
    }
    let changes = chars.windows(2).filter(|w| kind(w[0]) != kind(w[1])).count();
    changes * 5 >= chars.len() * 2
}

/// By the first letter of a pair, the second ones that words don't have
/// after it. Counted in the long CamelCase names of all we build with
/// (38,000 of them, 2,000 our own): a pair here is in fewer than 10, and no
/// name of ours has two. Where letters are random, 3 pairs in 10 are here.
const UNSAID: [&[u8]; 26] = [
    b"eo", b"hkqvwxz", b"gjvwxz", b"kz", b"", b"bdghjkpqwxz",
    b"cjkqvwxz", b"fghjkqx", b"hijwy", b"bcdfghjklmnpqrtvwxyz", b"chjkoqrvxyz", b"hjnqz",
    b"hjkqvxz", b"z", b"qz", b"jkqvz", b"abcdefghijklmnopqrstvwxyz", b"hjz",
    b"jz", b"jkqvz", b"hjkquvwyz", b"cdfhjnqruvwxyz", b"fgjkqtuvxyz", b"hjlnoqruvwxz",
    b"ghjkquvxyz", b"bcdfghjklmnpqrstuvxyz",
];

/// How many such pairs `t` has. A capital begins a word.
fn unsaid(t: &str) -> usize {
    let b = t.as_bytes();
    b.windows(2).filter(|w| w[0].is_ascii_alphabetic() && w[1].is_ascii_lowercase() && UNSAID[usize::from(w[0].to_ascii_lowercase() - b'a')].contains(&w[1])).count()
}

#[cfg(test)]
mod tests;
