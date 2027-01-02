//! Discord's many invite links, over Signal's one link per group.
//!
//! A Signal group link is `https://signal.group/#` and a base64url
//! `GroupInviteLink` protobuf. We add one field of our own to that protobuf:
//! an invite code and the account whose app made it. Signal's apps (Android,
//! iOS, Desktop) decode the link with protobuf libraries that skip fields
//! they don't know, so to them it's the server's ordinary link. Our apps
//! take the field off before using the link, and tell the code's maker which
//! code brought them, so that app can let them in (see `InviteCode` in the
//! manifest).

use crate::ids::Aci;
use base64::Engine as _;

/// Our field's number in `GroupInviteLink`: far above Signal's own (1 and
/// up), so it won't collide with a field Signal adds. 0x5347 is "SG".
const FIELD: u64 = 0x5347;
const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE_NO_PAD;
const B64_PAD: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE;
const B64_STD: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD_NO_PAD;
const B64_STD_PAD: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

/// An invite code: 8 letters and digits, case-sensitive, as Discord's.
pub fn valid_code(code: &str) -> bool {
    code.len() == 8 && code.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// A new random code.
pub fn new_code() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    let mut n = uuid::Uuid::new_v4().as_u128();
    (0..8)
        .map(|_| {
            let c = ALPHABET[(n % ALPHABET.len() as u128) as usize] as char;
            n /= ALPHABET.len() as u128;
            c
        })
        .collect()
}

/// What our app says to a code's maker, in a 1:1 message, after asking to
/// join through a link carrying it. Readable as it is in Signal's apps.
// Not translated: [`claimed_code`] reads it back, on its maker's side.
pub fn claim_text(code: &str) -> String {
    format!("🎟️ Asking to join with your invite {code}")
}

/// The code in a [`claim_text`] message.
pub fn claimed_code(body: &str) -> Option<String> {
    let rest = body.trim().strip_prefix("🎟")?.trim_start_matches('\u{fe0f}');
    let code = rest.trim().strip_prefix("Asking to join with your invite ")?.trim();
    valid_code(code).then(|| code.to_string())
}

/// The code and its maker carried by a link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Carried {
    pub code: String,
    pub by: Aci,
}

/// `url` (a Signal group link) carrying `code`, made by `by`. `None` if
/// `url` isn't a link we can read, or `by` isn't a UUID.
pub fn with_code(url: &str, code: &str, by: &Aci) -> Option<String> {
    if !valid_code(code) {
        return None;
    }
    let (base, bytes) = split_url(url)?;
    let mut fields = parse(&bytes)?;
    fields.retain(|f| f.number != FIELD);
    let uuid = uuid::Uuid::parse_str(&by.0).ok()?;
    let mut inner = vec![];
    put_len_field(&mut inner, 1, code.as_bytes());
    put_len_field(&mut inner, 2, uuid.as_bytes());
    let mut out: Vec<u8> = fields.iter().flat_map(|f| f.raw.iter().copied()).collect();
    put_len_field(&mut out, FIELD, &inner);
    Some(format!("{base}#{}", B64.encode(out)))
}

/// The plain Signal link, and the code it carries if any. A link without
/// our field comes back exactly as given.
pub fn split(url: &str) -> (String, Option<Carried>) {
    let plain = || (url.to_string(), None);
    let Some((base, bytes)) = split_url(url) else { return plain() };
    let Some(fields) = parse(&bytes) else { return plain() };
    let Some(ours) = fields.iter().find(|f| f.number == FIELD) else { return plain() };
    let rest: Vec<u8> = fields.iter().filter(|f| f.number != FIELD).flat_map(|f| f.raw.iter().copied()).collect();
    let url = format!("{base}#{}", B64.encode(rest));
    let carried = ours.value.as_deref().and_then(parse).and_then(|inner| {
        let get = |n: u64| inner.iter().find(|f| f.number == n).and_then(|f| f.value.clone());
        let code = String::from_utf8(get(1)?).ok().filter(|c| valid_code(c))?;
        let uuid = uuid::Uuid::from_slice(&get(2)?).ok()?;
        Some(Carried { code, by: Aci(uuid.to_string()) })
    });
    (url, carried)
}

fn split_url(url: &str) -> Option<(&str, Vec<u8>)> {
    let url = url.trim();
    let (base, frag) = url.split_once('#')?;
    if !base.contains("signal.group") || frag.is_empty() {
        return None;
    }
    let bytes = B64.decode(frag).or_else(|_| B64_PAD.decode(frag)).or_else(|_| B64_STD.decode(frag)).or_else(|_| B64_STD_PAD.decode(frag)).ok()?;
    Some((base, bytes))
}

struct Field {
    number: u64,
    /// The whole field as it was (key and value), to write back unchanged.
    raw: Vec<u8>,
    /// A length-delimited field's bytes.
    value: Option<Vec<u8>>,
}

/// A protobuf message's top-level fields, or `None` if it isn't one.
fn parse(mut b: &[u8]) -> Option<Vec<Field>> {
    let mut out = vec![];
    while !b.is_empty() {
        let start = b;
        let key = varint(&mut b)?;
        let (number, wire) = (key >> 3, key & 7);
        if number == 0 {
            return None;
        }
        let mut value = None;
        match wire {
            0 => {
                varint(&mut b)?;
            }
            1 => b = b.get(8..)?,
            2 => {
                let n = usize::try_from(varint(&mut b)?).ok()?;
                value = Some(b.get(..n)?.to_vec());
                b = &b[n..];
            }
            5 => b = b.get(4..)?,
            _ => return None,
        }
        let used = start.len() - b.len();
        out.push(Field { number, raw: start[..used].to_vec(), value });
    }
    Some(out)
}

fn varint(b: &mut &[u8]) -> Option<u64> {
    let mut v = 0u64;
    for i in 0..10 {
        let (&byte, rest) = b.split_first()?;
        *b = rest;
        v |= u64::from(byte & 0x7f) << (7 * i);
        if byte & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn put_len_field(out: &mut Vec<u8>, number: u64, bytes: &[u8]) {
    put_varint(out, (number << 3) | 2);
    put_varint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A link shaped like Signal's: GroupInviteLink { v1Contents (field 1)
    /// { groupMasterKey (1), inviteLinkPassword (2) } }.
    fn signal_link() -> String {
        let mut v1 = vec![];
        put_len_field(&mut v1, 1, &[7u8; 32]);
        put_len_field(&mut v1, 2, &[9u8; 16]);
        let mut link = vec![];
        put_len_field(&mut link, 1, &v1);
        format!("https://signal.group/#{}", B64.encode(link))
    }

    const BY: &str = "6f1d2b8e-3c4a-4e5f-9a0b-1c2d3e4f5a6b";

    #[test]
    fn round_trip() {
        let plain = signal_link();
        let by = Aci(BY.into());
        let url = with_code(&plain, "Ab3dEf7h", &by).unwrap();
        assert_ne!(url, plain);
        assert!(url.starts_with("https://signal.group/#"));
        let (back, carried) = split(&url);
        assert_eq!(back, plain, "the plain link comes back byte for byte");
        assert_eq!(carried, Some(Carried { code: "Ab3dEf7h".into(), by }));
        // Signal's own field is untouched: a reader that skips unknown
        // fields sees exactly the original message.
        let (_, bytes) = split_url(&url).unwrap();
        let fields = parse(&bytes).unwrap();
        assert_eq!(fields.iter().filter(|f| f.number != FIELD).count(), 1);
        assert_eq!(fields[0].raw, parse(&split_url(&plain).unwrap().1).unwrap()[0].raw);
    }

    #[test]
    fn plain_links_pass_through() {
        let plain = signal_link();
        assert_eq!(split(&plain), (plain.clone(), None));
        assert_eq!(split("https://example.org/#abc"), ("https://example.org/#abc".to_string(), None));
        assert_eq!(split("not a link"), ("not a link".to_string(), None));
        // Padded or standard base64 still reads.
        let (_, bytes) = split_url(&plain).unwrap();
        let padded = format!("https://signal.group/#{}", B64_STD_PAD.encode(&bytes));
        assert!(with_code(&padded, "Ab3dEf7h", &Aci(BY.into())).is_some());
    }

    #[test]
    fn replacing_a_code() {
        let by = Aci(BY.into());
        let one = with_code(&signal_link(), "AAAAAAAA", &by).unwrap();
        let two = with_code(&one, "BBBBBBBB", &by).unwrap();
        assert_eq!(split(&two).1.unwrap().code, "BBBBBBBB");
        assert_eq!(split(&two).0, signal_link());
    }

    #[test]
    fn claims() {
        assert_eq!(claimed_code(&claim_text("Ab3dEf7h")).as_deref(), Some("Ab3dEf7h"));
        assert_eq!(claimed_code("🎟 Asking to join with your invite Ab3dEf7h ").as_deref(), Some("Ab3dEf7h"));
        assert_eq!(claimed_code("Asking to join with your invite Ab3dEf7h"), None);
        assert_eq!(claimed_code("🎟️ Asking to join with your invite Ab3d"), None);
    }

    #[test]
    fn bad_input() {
        let by = Aci(BY.into());
        assert!(with_code(&signal_link(), "short", &by).is_none());
        assert!(with_code(&signal_link(), "Ab3dEf7h", &Aci("not-a-uuid".into())).is_none());
        assert!(with_code("https://signal.group/#!!!", "Ab3dEf7h", &by).is_none());
        let c = new_code();
        assert!(valid_code(&c), "{c}");
        assert_ne!(new_code(), new_code());
    }
}
