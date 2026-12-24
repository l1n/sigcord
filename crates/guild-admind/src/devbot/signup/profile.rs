//! The iPhone's side of a sign-up, in Apple's formats: the "Profile
//! Service" .mobileconfig we hand out, and the answer the iPhone posts back
//! after it's installed: a PKCS#7 SignedData whose content is an XML plist
//! of the attributes asked for and the challenge (Apple's "Over-the-Air
//! Profile Delivery and Configuration", phase 1).
//!
//! The answer's signature isn't checked: see docs/design/ios-signup.md,
//! The challenge, not the signature. We only take the plist out of it.

use std::collections::BTreeMap;

/// What the profile asks for. VERSION is the iOS build (e.g. 23C55), not
/// an id; Apple's own sample asks for it alongside UDID, so we do too.
pub const ATTRIBUTES: &[&str] = &["UDID", "PRODUCT", "VERSION"];

/// `application/x-apple-aspen-config`: Safari offers to install it.
pub const MIME: &str = "application/x-apple-aspen-config";

/// XML text, escaped.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// The profile: one Profile Service payload that asks for [`ATTRIBUTES`]
/// with `challenge`, to be posted to `post_url`. Unsigned (iOS calls it
/// "Not Verified"): signing needs a certificate's private key on the server.
pub fn mobileconfig(post_url: &str, challenge: &str, uuid: &str) -> String {
    let attrs: String = ATTRIBUTES.iter().map(|a| format!("\n      <string>{a}</string>")).collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>PayloadContent</key>
  <dict>
    <key>URL</key>
    <string>{url}</string>
    <key>DeviceAttributes</key>
    <array>{attrs}
    </array>
    <key>Challenge</key>
    <string>{challenge}</string>
  </dict>
  <key>PayloadOrganization</key>
  <string>sigcord</string>
  <key>PayloadDisplayName</key>
  <string>sigcord tester sign-up</string>
  <key>PayloadDescription</key>
  <string>Sends this iPhone's UDID and model, once, to the person who makes sigcord's test builds, so a build can be made that installs on it.</string>
  <key>PayloadVersion</key>
  <integer>1</integer>
  <key>PayloadUUID</key>
  <string>{uuid}</string>
  <key>PayloadIdentifier</key>
  <string>app.sigcord.signup</string>
  <key>PayloadType</key>
  <string>Profile Service</string>
</dict>
</plist>
"#,
        url = escape(post_url),
        challenge = escape(challenge),
        uuid = escape(uuid),
    )
}

// --- the answer ---------------------------------------------------------------

/// What an iPhone sent back.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub udid: String,
    pub product: String,
    pub version: String,
    pub challenge: String,
    /// The plist was found by scanning, not by reading the SignedData.
    pub scanned: bool,
}

/// The answer in a POST body: the plist inside the SignedData, or, if that
/// can't be read, the one XML plist in the bytes (it's there in the clear
/// either way). Every field checked.
pub fn answer(body: &[u8]) -> Result<Answer, String> {
    let (content, scanned) = match signed_content(body) {
        Ok(c) => (c, false),
        Err(e) => (scan_plist(body).ok_or(e)?.to_vec(), true),
    };
    let xml = std::str::from_utf8(&content).map_err(|_| "the plist isn't UTF-8".to_string())?;
    let Plist::Dict(entries) = parse_plist(xml)? else { return Err("the plist isn't a dict".into()) };
    let mut d: BTreeMap<String, String> = BTreeMap::new();
    for (k, v) in entries {
        if let Plist::Str(s) = v {
            d.insert(k.to_ascii_uppercase(), s);
        }
    }
    let get = |k: &str| d.get(k).map(|s| s.trim().to_string());
    let udid = udid(&get("UDID").ok_or("no UDID")?).ok_or("the UDID isn't one")?;
    let product = get("PRODUCT").ok_or("no PRODUCT")?;
    if !product_ok(&product) {
        return Err("PRODUCT isn't a model id".into());
    }
    let version = get("VERSION").unwrap_or_default();
    if version.len() > 16 || !version.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.') {
        return Err("VERSION isn't an iOS build".into());
    }
    let challenge = get("CHALLENGE").ok_or("no CHALLENGE")?;
    Ok(Answer { udid, product, version, challenge, scanned })
}

/// A UDID, upper case: 8 hex, a dash, 16 hex (iPhone XS and later), or 40
/// hex before that.
pub fn udid(s: &str) -> Option<String> {
    let u = s.trim().to_ascii_uppercase();
    let hex = |s: &str| s.bytes().all(|b| b.is_ascii_hexdigit());
    let ok = match u.split_once('-') {
        Some((a, b)) => a.len() == 8 && b.len() == 16 && hex(a) && hex(b),
        None => u.len() == 40 && hex(&u),
    };
    ok.then_some(u)
}

/// A model id such as iPhone17,1.
pub fn product_ok(p: &str) -> bool {
    let Some((name, nums)) = p.split_at_checked(p.find(|c: char| c.is_ascii_digit()).unwrap_or(p.len())) else { return false };
    let Some((a, b)) = nums.split_once(',') else { return false };
    p.len() <= 32
        && !name.is_empty()
        && name.bytes().all(|c| c.is_ascii_alphabetic())
        && !a.is_empty()
        && !b.is_empty()
        && a.bytes().chain(b.bytes()).all(|c| c.is_ascii_digit())
}

/// A short form of a UDID for logs and what we print: its last 4.
pub fn short_udid(u: &str) -> String {
    format!("…{}", &u[u.len().saturating_sub(4)..])
}

// --- PKCS#7 / CMS, just enough to reach the signed content ---------------------

const OID_SIGNED_DATA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x02];
const OID_DATA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x01];
const MAX_DEPTH: u32 = 24;

/// One BER element: its tag byte, its contents (for an indefinite length,
/// the children without the end marker), and what follows it.
fn tlv(buf: &[u8], depth: u32) -> Result<(u8, &[u8], &[u8]), String> {
    if depth > MAX_DEPTH {
        return Err("nested too deep".into());
    }
    let (&tag, rest) = buf.split_first().ok_or("cut short")?;
    if tag & 0x1f == 0x1f {
        return Err("a tag we don't read".into());
    }
    let (&l, rest) = rest.split_first().ok_or("cut short")?;
    if l == 0x80 {
        // Indefinite: children up to 00 00. Only for constructed ones.
        if tag & 0x20 == 0 {
            return Err("an indefinite length on a primitive".into());
        }
        let mut at = rest;
        loop {
            if at.len() >= 2 && at[0] == 0 && at[1] == 0 {
                let used = rest.len() - at.len();
                return Ok((tag, &rest[..used], &at[2..]));
            }
            let (_, _, next) = tlv(at, depth + 1)?;
            at = next;
        }
    }
    let (len, rest) = if l < 0x80 {
        (l as usize, rest)
    } else {
        let n = (l & 0x7f) as usize;
        if n == 0 || n > 4 || rest.len() < n {
            return Err("a length we don't read".into());
        }
        (rest[..n].iter().fold(0usize, |a, &b| (a << 8) | b as usize), &rest[n..])
    };
    if rest.len() < len {
        return Err("cut short".into());
    }
    Ok((tag, &rest[..len], &rest[len..]))
}

/// A constructed element's children.
fn children(body: &[u8], depth: u32) -> Result<Vec<(u8, &[u8])>, String> {
    let mut out = Vec::new();
    let mut at = body;
    while !at.is_empty() {
        let (tag, b, next) = tlv(at, depth + 1)?;
        out.push((tag, b));
        at = next;
    }
    Ok(out)
}

/// An OCTET STRING's bytes, primitive or constructed (pieces joined).
fn octets(tag: u8, body: &[u8], depth: u32) -> Result<Vec<u8>, String> {
    match tag {
        0x04 => Ok(body.to_vec()),
        0x24 => {
            let mut out = Vec::new();
            for (t, b) in children(body, depth)? {
                out.extend(octets(t, b, depth + 1)?);
            }
            Ok(out)
        }
        _ => Err("the content isn't an OCTET STRING".into()),
    }
}

/// The content a PKCS#7 SignedData carries (ContentInfo → [0] SignedData →
/// encapContentInfo → [0] eContent).
pub fn signed_content(der: &[u8]) -> Result<Vec<u8>, String> {
    let (tag, body, _) = tlv(der, 0)?;
    if tag != 0x30 {
        return Err("not a PKCS#7 ContentInfo".into());
    }
    let info = children(body, 0)?;
    match info.as_slice() {
        [(0x06, oid), (0xa0, inner), ..] if *oid == OID_SIGNED_DATA => {
            let (tag, sd, _) = tlv(inner, 1)?;
            if tag != 0x30 {
                return Err("SignedData isn't a SEQUENCE".into());
            }
            let parts = children(sd, 2)?;
            // version, digestAlgorithms, then encapContentInfo.
            let (tag, encap) = *parts.get(2).ok_or("no encapContentInfo")?;
            if tag != 0x30 {
                return Err("encapContentInfo isn't a SEQUENCE".into());
            }
            match children(encap, 3)?.as_slice() {
                [(0x06, oid), (0xa0, e), ..] if *oid == OID_DATA => {
                    let (t, b, _) = tlv(e, 4)?;
                    octets(t, b, 5)
                }
                [(0x06, _), (0xa0, _), ..] => Err("the content isn't data".into()),
                _ => Err("no content: a detached signature".into()),
            }
        }
        _ => Err("not a PKCS#7 SignedData".into()),
    }
}

/// The one XML plist in some bytes, by its start and end.
fn scan_plist(bytes: &[u8]) -> Option<&[u8]> {
    let find = |n: &[u8], from: usize| bytes[from..].windows(n.len()).position(|w| w == n).map(|i| i + from);
    let start = find(b"<?xml", 0)?;
    let end = find(b"</plist>", start)? + b"</plist>".len();
    // Only one.
    find(b"<?xml", start + 1).is_none_or(|next| next > end).then_some(&bytes[start..end])
}

// --- XML plists -----------------------------------------------------------------

/// A plist value, as far as we need one: strings, numbers as text, dicts in
/// their order and arrays; dates and data are skipped.
#[derive(Debug, Clone, PartialEq)]
pub enum Plist {
    Str(String),
    Num(String),
    Bool(bool),
    Dict(Vec<(String, Plist)>),
    Array(Vec<Plist>),
    Other,
}

impl Plist {
    pub fn get(&self, key: &str) -> Option<&Plist> {
        match self {
            Plist::Dict(d) => d.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn str(&self) -> Option<&str> {
        match self {
            Plist::Str(s) => Some(s),
            _ => None,
        }
    }
}

struct Xml<'a> {
    s: &'a str,
    i: usize,
}

impl Xml<'_> {
    /// Whitespace, comments, the XML declaration and the DOCTYPE.
    fn skip(&mut self) {
        loop {
            let rest = &self.s[self.i..];
            let t = rest.trim_start();
            self.i += rest.len() - t.len();
            let close = if t.starts_with("<!--") {
                "-->"
            } else if t.starts_with("<?") {
                "?>"
            } else if t.starts_with("<!DOCTYPE") {
                ">"
            } else {
                return;
            };
            match t.find(close) {
                Some(j) => self.i += j + close.len(),
                None => {
                    self.i = self.s.len();
                    return;
                }
            }
        }
    }

    /// The next tag: its name, whether it closes, whether it's empty (<x/>).
    fn tag(&mut self) -> Result<(&str, bool, bool), String> {
        self.skip();
        let rest = &self.s[self.i..];
        if !rest.starts_with('<') {
            return Err("text where a tag should be".into());
        }
        let end = rest.find('>').ok_or("a tag never closes")?;
        let inner = &rest[1..end];
        if inner.contains('<') {
            return Err("a broken tag".into());
        }
        self.i += end + 1;
        let closing = inner.starts_with('/');
        let empty = inner.ends_with('/');
        let name = inner.trim_start_matches('/').split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("");
        Ok((name, closing, empty))
    }

    /// The text up to `</name>`, entities decoded.
    fn text(&mut self, name: &str) -> Result<String, String> {
        let close = format!("</{name}>");
        let j = self.s[self.i..].find(&close).ok_or_else(|| format!("no {close}"))?;
        let raw = &self.s[self.i..self.i + j];
        self.i += j + close.len();
        decode(raw)
    }

    /// Whether the next tag is `</name>` (taken if so).
    fn closes(&mut self, name: &str) -> Result<bool, String> {
        let at = self.i;
        let (n, closing, _) = self.tag()?;
        if closing && n == name {
            return Ok(true);
        }
        self.i = at;
        Ok(false)
    }

    fn value(&mut self, depth: u32) -> Result<Plist, String> {
        if depth > MAX_DEPTH {
            return Err("nested too deep".into());
        }
        let (name, closing, empty) = self.tag()?;
        if closing {
            return Err(format!("an unexpected </{name}>"));
        }
        let name = name.to_string();
        Ok(match name.as_str() {
            "string" if empty => Plist::Str(String::new()),
            "string" => Plist::Str(self.text("string")?),
            "integer" | "real" => Plist::Num(self.text(&name)?.trim().to_string()),
            "true" | "false" if empty => Plist::Bool(name == "true"),
            "date" | "data" => {
                if !empty {
                    self.text(&name)?;
                }
                Plist::Other
            }
            "dict" if empty => Plist::Dict(Vec::new()),
            "dict" => {
                let mut d = Vec::new();
                while !self.closes("dict")? {
                    let (k, closing, empty) = self.tag()?;
                    if k != "key" || closing || empty {
                        return Err("a dict entry without a key".into());
                    }
                    let key = self.text("key")?;
                    d.push((key, self.value(depth + 1)?));
                }
                Plist::Dict(d)
            }
            "array" if empty => Plist::Array(Vec::new()),
            "array" => {
                let mut a = Vec::new();
                while !self.closes("array")? {
                    a.push(self.value(depth + 1)?);
                }
                Plist::Array(a)
            }
            other => return Err(format!("<{other}> isn't a plist value")),
        })
    }
}

/// XML's five entities and character references.
fn decode(raw: &str) -> Result<String, String> {
    if raw.contains("<![CDATA[") {
        return Err("CDATA isn't read here".into());
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let j = rest[i..].find(';').ok_or("an & without ;")? + i;
        let ent = &rest[i + 1..j];
        let c = match ent {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let n = if let Some(h) = ent.strip_prefix("#x").or_else(|| ent.strip_prefix("#X")) {
                    u32::from_str_radix(h, 16).ok()
                } else if let Some(d) = ent.strip_prefix('#') {
                    d.parse().ok()
                } else {
                    None
                };
                n.and_then(char::from_u32).ok_or_else(|| format!("&{ent}; isn't an entity we read"))?
            }
        };
        out.push(c);
        rest = &rest[j + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// An XML plist's top value.
pub fn parse_plist(xml: &str) -> Result<Plist, String> {
    let mut x = Xml { s: xml, i: 0 };
    let (name, closing, _) = x.tag()?;
    if name != "plist" || closing {
        return Err("not a plist".into());
    }
    let v = x.value(0)?;
    if !x.closes("plist")? {
        return Err("more after the plist's value".into());
    }
    Ok(v)
}
