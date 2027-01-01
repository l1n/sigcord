//! A language as it's packed into the app: its phrases by key, deflated.
//! build.rs makes one from each words/<language>.po, with this file; the
//! app unpacks the one that's chosen, once. No English is in it: that's in
//! the code already, and would double it.
//!
//! Before it's deflated: how many phrases (u32, little-endian, as all of
//! it is), the length of the plural rule (u32) and the rule, then the keys
//! in order (u64 each), where each one's words end (u32 each), and the
//! words, UTF-8. A phrase's forms (one, few, many) have a NUL in between.

use std::io::{Read, Write};

pub fn pack(plural_forms: &str, mut phrases: Vec<(u64, Vec<String>)>) -> Vec<u8> {
    phrases.sort_by_key(|p| p.0);
    let mut out = (phrases.len() as u32).to_le_bytes().to_vec();
    out.extend((plural_forms.len() as u32).to_le_bytes());
    out.extend(plural_forms.as_bytes());
    phrases.iter().for_each(|(key, _)| out.extend(key.to_le_bytes()));
    let mut text = String::new();
    for (_, forms) in &phrases {
        text.push_str(&forms.join("\0"));
        out.extend((text.len() as u32).to_le_bytes());
    }
    out.extend(text.as_bytes());
    let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::best());
    z.write_all(&out).expect("into memory");
    z.finish().expect("into memory")
}

/// One that's open. Kept for as long as the app runs: what `tr!` gives
/// points into it.
pub struct Packed {
    plural_forms: &'static str,
    keys: &'static [u8],
    ends: &'static [u8],
    text: &'static str,
}

impl Packed {
    pub fn open(packed: &[u8]) -> Option<Packed> {
        let mut raw = vec![];
        flate2::read::ZlibDecoder::new(packed).read_to_end(&mut raw).ok()?;
        let raw: &'static [u8] = raw.leak();
        let (count, rest) = raw.split_first_chunk::<4>()?;
        let (rule, rest) = rest.split_first_chunk::<4>()?;
        let count = u32::from_le_bytes(*count) as usize;
        let (rule, rest) = rest.split_at_checked(u32::from_le_bytes(*rule) as usize)?;
        let (keys, rest) = rest.split_at_checked(count.checked_mul(8)?)?;
        let (ends, text) = rest.split_at_checked(count.checked_mul(4)?)?;
        Some(Packed { plural_forms: std::str::from_utf8(rule).ok()?, keys, ends, text: std::str::from_utf8(text).ok()? })
    }

    pub fn plural_forms(&self) -> &'static str {
        self.plural_forms
    }

    fn key(&self, i: usize) -> u64 {
        u64::from_le_bytes(self.keys[i * 8..i * 8 + 8].try_into().expect("8 of them"))
    }

    fn end(&self, i: usize) -> usize {
        u32::from_le_bytes(self.ends[i * 4..i * 4 + 4].try_into().expect("4 of them")) as usize
    }

    /// The words for `key`, in the form numbered `form`: none if it isn't
    /// translated, or has no such form.
    pub fn get(&self, key: u64, form: usize) -> Option<&'static str> {
        let (mut low, mut high) = (0, self.keys.len() / 8);
        while low < high {
            let mid = low + (high - low) / 2;
            if self.key(mid) < key {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        if low * 8 >= self.keys.len() || self.key(low) != key {
            return None;
        }
        let from = if low == 0 { 0 } else { self.end(low - 1) };
        self.text.get(from..self.end(low))?.split('\0').nth(form).filter(|w| !w.is_empty())
    }
}
