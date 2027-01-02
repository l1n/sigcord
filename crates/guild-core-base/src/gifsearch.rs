//! GIF search (Discord's and Signal's GIF picker) through GIPHY, with the
//! user's own API key. Requests go straight to GIPHY, which sees the IP
//! address and the search; Signal's apps go through Signal's content proxy
//! instead. Off until a key is set. Only GIPHY's hosts are ever fetched.

use crate::tr;
use serde::{Deserialize, Serialize};

/// Results per page.
pub const LIMIT: u32 = 24;
/// The biggest GIF we fetch to send or save.
pub const MAX_BYTES: usize = 25 * 1024 * 1024;

const HOSTS: &[&str] = &["api.giphy.com", "i.giphy.com", "media.giphy.com", "media0.giphy.com", "media1.giphy.com", "media2.giphy.com", "media3.giphy.com", "media4.giphy.com"];

/// One search result.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FoundGif {
    pub id: String,
    pub title: String,
    /// A small animated GIF to show in the picker.
    pub preview_url: String,
    /// The GIF to send (about 200 px wide).
    pub url: String,
    pub width: u32,
    pub height: u32,
    /// Its size in bytes, if GIPHY says.
    pub size: u64,
}

/// Whether `url` is one of GIPHY's (https only).
pub fn allowed(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    HOSTS.contains(&host)
}

/// A key as GIPHY issues them: letters and digits.
pub fn valid_key(key: &str) -> bool {
    (16..=64).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The request: trending GIFs for an empty query, else a search. Rated
/// PG-13 at most, as Signal's picker.
pub fn search_url(key: &str, query: &str, offset: u32) -> String {
    let q = query.trim();
    if q.is_empty() {
        format!("https://api.giphy.com/v1/gifs/trending?api_key={}&limit={LIMIT}&offset={offset}&rating=pg-13", enc(key))
    } else {
        format!("https://api.giphy.com/v1/gifs/search?api_key={}&q={}&limit={LIMIT}&offset={offset}&rating=pg-13", enc(key), enc(q))
    }
}

/// GIPHY's answer, as results (only those on GIPHY's hosts).
pub fn parse(body: &[u8]) -> Result<Vec<FoundGif>, String> {
    let v: serde_json::Value = serde_json::from_slice(body).map_err(|e| tr!("GIPHY's answer didn't parse: {why}", why = e))?;
    if let Some(status) = v["meta"]["status"].as_u64().filter(|s| *s != 200) {
        return Err(tr!("GIPHY said {status}: {words}", in "an error of GIPHY's: its number, and its own words", words = v["meta"]["msg"].as_str().unwrap_or("error")));
    }
    let num = |x: &serde_json::Value| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok())).unwrap_or(0);
    let found = v["data"]
        .as_array()
        .ok_or_else(|| tr!("GIPHY's answer had no results").to_string())?
        .iter()
        .filter_map(|g| {
            let images = &g["images"];
            let send = if images["fixed_width"]["url"].is_string() { &images["fixed_width"] } else { &images["original"] };
            let preview = images["fixed_width_small"]["url"].as_str().or(send["url"].as_str())?;
            let url = send["url"].as_str()?;
            (allowed(url) && allowed(preview)).then(|| FoundGif {
                id: g["id"].as_str().unwrap_or("").to_string(),
                title: g["title"].as_str().unwrap_or("").trim().to_string(),
                preview_url: preview.to_string(),
                url: url.to_string(),
                width: num(&send["width"]) as u32,
                height: num(&send["height"]) as u32,
                size: num(&send["size"]),
            })
        })
        .collect();
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_and_answers() {
        assert!(allowed("https://media2.giphy.com/media/x/200w.gif"));
        assert!(!allowed("http://media.giphy.com/x.gif"));
        assert!(!allowed("https://media.giphy.com.evil.example/x.gif"));
        assert!(!allowed("https://evil.example/?https://media.giphy.com/"));
        assert_eq!(
            search_url("abcDEF1234567890", "owl & moon", 24),
            "https://api.giphy.com/v1/gifs/search?api_key=abcDEF1234567890&q=owl%20%26%20moon&limit=24&offset=24&rating=pg-13"
        );
        assert!(search_url("k", " ", 0).contains("/trending?"));
        let body = br#"{"data":[
            {"id":"a","title":"Owl ","images":{"fixed_width":{"url":"https://media.giphy.com/media/a/200w.gif","width":"200","height":"150","size":"12345"},
                                                "fixed_width_small":{"url":"https://media.giphy.com/media/a/100w.gif"}}},
            {"id":"b","title":"elsewhere","images":{"fixed_width":{"url":"https://evil.example/b.gif"}}}],
            "meta":{"status":200,"msg":"OK"}}"#;
        let found = parse(body).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].title.as_str(), found[0].width, found[0].height, found[0].size), ("Owl", 200, 150, 12345));
        assert!(parse(br#"{"data":[],"meta":{"status":401,"msg":"Unauthorized"}}"#).unwrap_err().contains("401"));
        assert!(valid_key("abcDEF1234567890") && !valid_key("short") && !valid_key("has space 1234567890"));
    }
}
