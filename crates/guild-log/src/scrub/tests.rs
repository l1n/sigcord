use super::scrub;
use proptest::prelude::*;

fn s(t: &str) -> String {
    scrub(t).into_owned()
}

#[test]
fn plain_lines_are_untouched() {
    for line in [
        "2026-12-15T10:20:30.123456Z  INFO guild_core::client: event loop finished",
        "DEBUG guild_presage: read Signal's chat organisation folders=3 pinned=2 marked=0",
        "WARN guild_presage::lib: still reconnecting to Signal: timed out down_for_s=95",
        "history transfer: 12034 messages; left out: Skipped { unreadable: 0, calls: 3 }",
        "applied disappearing timers to 17 messages stored before they were honoured",
        "sent at 1765800000000, edited at 1765800012345",
        "a count of 123456789012345678901234 is a number, not an id",
        "presage::manager::registered: failed to refresh profile, using the stored one",
        "/data/user/0/org.signalguilds.signal_guilds/no_backup/logs",
        "/data/user/0/com.noblejury.sigcord/no_backup/logs",
        "PresageBackendCommandQueue ReconcileManifestGroups",
        "version 1.0.0+1 (1001) on Android 14 (API 34)",
        "connected in 12:34:56 at 10:20:30.5",
        "sizes [1, 2, 3] and [300, 400, 500, 600, 700, 800, 900, 1000]",
        "naïve café — ünïcödé stays as it is ✓",
        // guild-presage's send and restore lines: short group tags (4 bytes
        // in hex), kinds, counts and times read as they are.
        "INFO guild_presage::group_send: group send: starting group=1a2b3c4d what=\"text\" members=4 sealed=3 filled=1 revision=12",
        "INFO guild_presage::group_send: group send: done group=90817263 what=\"reaction\" ms=231",
        "WARN guild_presage::group_send: group send failed: rate limited group=deadbeef what=\"text\" members=4 ms=15000 kind=\"rate_limit\"",
        "WARN guild_presage::group_send: group send failed: no answer in time group=0f0e0d0c what=\"edit\" members=2 ms=30000 limit_s=30",
        "INFO guild_presage::restore: restore: storage service read contacts=412 with_profile_key=389 groups=27 ms=2840",
        "INFO guild_presage::transfer: history transfer: downloaded; reading bytes=48213772",
        // A long field's name isn't base64 for the `=` after it.
        "messages_left_behind_by=\"a move\" PresageBackendCommandQueue=3",
        // Names with few vowels, or a pair of letters that's rare in words.
        "MarkdownBlockParserFn AttachmentContentChild SqlcipherCryptoProvider ExpectedEncryptedObject DirectCallStatsSnapshotConsumer",
        "",
    ] {
        assert_eq!(s(line), line, "changed: {line}");
    }
}

/// The price of erring towards cutting: long names that mix letters and
/// digits, or have many capitals, look like keys.
#[test]
fn some_names_go_too() {
    assert_eq!(s("x86_64-unknown-linux-gnu"), "…gnu");
    assert_eq!(s("sigcord-debug-2026-12-15.txt"), "…-15.txt");
    assert_eq!(s("HTTPSConnectionPoolError"), "…ror");
}

#[test]
fn phone_numbers() {
    assert_eq!(s("number +15551234567 linked"), "number [phone] linked");
    assert_eq!(s("+44 20 7946 0958"), "[phone]");
    assert_eq!(s("call +1 (555) 123-4567."), "call [phone].");
    assert_eq!(s("+49-30-1234567,"), "[phone],");
    assert_eq!(s("e164=+33612345678"), "e164=[phone]");
    assert_eq!(s("(555) 123-4567"), "[phone]");
    assert_eq!(s("555-123-4567 and 555.123.4567"), "[phone] and [phone]");
    assert_eq!(s("ring 1-555-123-4567 now"), "ring [phone] now");
    assert_eq!(s("555 123 4567"), "[phone]");
    assert_eq!(s("\"+15551234567\""), "\"[phone]\"");
    // Too short or too long for E.164, or part of something else.
    assert_eq!(s("+123456 and +1234567890123456789"), "+123456 and +1234567890123456789");
    assert_eq!(s("abc+15551234567def"), "abc+15551234567def");
    assert_eq!(s("2026-12-15 and 10.0.12.1234"), "2026-12-15 and 10.0.12.1234");
}

#[test]
fn emails() {
    assert_eq!(s("from alice.smith+tag@example.co.uk, ok"), "from [email], ok");
    assert_eq!(s("<bob@mail.example.org>"), "<[email]>");
    assert_eq!(s("no domain: user@localhost"), "no domain: user@localhost");
}

#[test]
fn uuids_keep_three() {
    assert_eq!(s("sender Aci(1b9e4a2c-3d4f-4a5b-8c6d-7e8f9a0b1c2d)"), "sender Aci(…c2d)");
    assert_eq!(s("PNI:1B9E4A2C-3D4F-4A5B-8C6D-7E8F9A0B1A1B left"), "PNI:…A1B left");
    assert_eq!(s("history-1b9e4a2c-3d4f-4a5b-8c6d-7e8f9a0b1c2d.bin"), "history-…c2d.bin");
    // Not quite a UUID: the hex rule may still catch it, never in full.
    assert!(!s("1b9e4a2c3d4f4a5b8c6d7e8f9a0b1c2d").contains("9a0b1c"));
}

#[test]
fn keys_and_ids() {
    // A 32-byte key as base64, base64url and hex.
    let b64 = "q7Rk2mWx9TzPa4Lc8NvB3sYdE1fG6hJ0kLmN5oPq+/s=";
    assert_eq!(s(&format!("key {b64} end")), "key …+/s end");
    assert_eq!(s("master_key=Hq7Rk2mWx9TzPa4Lc8NvB3sYdE1fG6hJ0kLmN5oPq-_"), "master_key=…q-_");
    assert_eq!(s("digest 9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08."), "digest …a08.");
    assert_eq!(s("id deadbeef0123456789"), "id …789");
    // 16 hex is fine (a u64 id), 17 is not.
    assert_eq!(s("0123456789abcdef"), "0123456789abcdef");
    assert_eq!(s("0123456789abcdef0"), "…ef0");
    // Random letters with no digits still go.
    assert_eq!(s("token qRkWxTzPaLcNvBsYdEfGhJkLmNoPq"), "token …oPq");
    // So does what its padding says is base64, though it's like words: no
    // digit, and few capitals.
    assert_eq!(s("key IcaaigCaagaaaNcangdaOg== end"), "key …aOg end");
    assert_eq!(s("(\"IcaaigCaagaaaNcangdaOgh=\")"), "(\"…Ogh\")");
    // URL-encoded base64 (a link code's pub_key).
    assert!(!s("pub_key=BQ%2Bq7Rk2mWx9TzPa4Lc8NvB3sYdE1f%2FG6hJ0kLmN5oPq").contains("mWx9"));
}

#[test]
fn byte_arrays() {
    assert_eq!(s("ProfileKey { bytes: [12, 200, 3, 4, 5, 6, 7, 8, 9, 10] }"), "ProfileKey { bytes: [… 10 bytes] }");
    assert_eq!(s("[1,2,3,4,5,6,7,8]"), "[… 8 bytes]");
}

#[test]
fn ip_addresses() {
    assert_eq!(s("candidate 192.168.1.20:5000 typ host"), "candidate [ip]:5000 typ host");
    assert_eq!(s("from 2001:db8:85a3::8a2e:370:7334 port"), "from [ip] port");
    assert_eq!(s("fe80:0000:0000:0000:0202:b3ff:fe1e:8329"), "[ip]");
    assert_eq!(s("loopback ::1"), "loopback [ip]");
    assert_eq!(s("version 1.2.3 and 999.1.1.1"), "version 1.2.3 and 999.1.1.1");
}

#[test]
fn urls() {
    // reqwest puts the URL in its errors: a link preview's, the weather's
    // (where you are), GIPHY's (the search and key).
    assert_eq!(
        s("error sending request for url (https://example.com/private/page?x=1)"),
        "error sending request for url (https://example.com/…)"
    );
    assert_eq!(s("https://api.open-meteo.com/v1/forecast?latitude=52.5&longitude=13.4"), "https://api.open-meteo.com/…");
    assert_eq!(s("https://signal.group/#CjQKIHq7Rk2mWx9TzPa4Lc8NvB3sYdE1f"), "https://signal.group/…");
    assert_eq!(s("https://signal.me/#p/+15551234567"), "https://signal.me/…");
    assert_eq!(s("sgnl://linkdevice?uuid=abc&pub_key=BQabc"), "sgnl://linkdevice/…");
    assert_eq!(s("https://user:secret@example.com/"), "https://example.com/");
    assert_eq!(s("https://example.com"), "https://example.com");
    // Signal's own paths say which API failed; their ids still go.
    assert_eq!(
        s("https://chat.signal.org/v1/profile/1b9e4a2c-3d4f-4a5b-8c6d-7e8f9a0b1c2d?credential=abc"),
        "https://chat.signal.org/v1/profile/…c2d?…"
    );
    assert_eq!(s("wss://chat.signal.org/v1/websocket/"), "wss://chat.signal.org/v1/websocket/");
}

#[test]
fn a_whole_event() {
    let line = "2026-12-15T10:20:30.123456Z  WARN guild_core::client: command failed: send to Aci(1b9e4a2c-3d4f-4a5b-8c6d-7e8f9a0b1c2d) \
                (+15551234567, bob@example.com) via https://cdn.example.com/a/b?k=v with key q7Rk2mWx9TzPa4Lc8NvB3sYdE1fG6hJ0kLmN5oPq";
    assert_eq!(
        s(line),
        "2026-12-15T10:20:30.123456Z  WARN guild_core::client: command failed: send to Aci(…c2d) \
         ([phone], [email]) via https://cdn.example.com/… with key …oPq"
    );
}

#[test]
fn multi_line() {
    assert_eq!(s("line one +15551234567\nline two bob@example.com\n"), "line one [phone]\nline two [email]\n");
}

// --------------------------------------------------------------- properties

fn e164() -> impl Strategy<Value = String> {
    (1u8..=9, proptest::collection::vec(0u8..=9, 6..=14)).prop_map(|(first, rest)| {
        let mut n = format!("+{first}");
        n.extend(rest.iter().map(|d| char::from(b'0' + d)));
        n
    })
}

fn email() -> impl Strategy<Value = String> {
    ("[a-z][a-z0-9._+-]{0,12}[a-z0-9]", "[a-z][a-z0-9-]{0,10}[a-z0-9]", "[a-z]{2,6}").prop_map(|(l, d, t)| format!("{l}@{d}.{t}"))
}

fn uuid() -> impl Strategy<Value = String> {
    proptest::collection::vec(any::<u8>(), 16).prop_map(|b| {
        let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
        format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
    })
}

/// `bytes` as standard base64, padded, or URL-safe and not.
fn base64(bytes: &[u8], url: bool) -> String {
    let abc: &[u8] = if url {
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"
    } else {
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
    };
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, &b)| n | (b as u32) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(abc[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    if !url {
        while out.len() % 4 != 0 {
            out.push('=');
        }
    }
    out
}

/// 16 to 64 random bytes as base64 with padding, which a key of most sizes
/// has (16 and 32 bytes among them).
fn padded_key() -> impl Strategy<Value = String> {
    proptest::collection::vec(any::<u8>(), 16..=64).prop_map(|mut bytes| {
        if bytes.len() % 3 == 0 {
            bytes.pop();
        }
        base64(&bytes, false)
    })
}

/// Words, numbers, punctuation and the like around what must go.
fn filler() -> impl Strategy<Value = String> {
    "[ a-zA-Z0-9.,:;()=_/-]{0,30}"
}

proptest! {
    #[test]
    fn never_panics_and_settles(text in "\\PC{0,200}") {
        let once = s(&text);
        prop_assert_eq!(s(&once), once.clone(), "not idempotent on {:?}", text);
    }

    #[test]
    fn ascii_soup_settles(text in "[ -~]{0,200}") {
        let once = s(&text);
        prop_assert_eq!(s(&once), once);
    }

    #[test]
    fn phone_numbers_never_survive(a in filler(), n in e164(), b in filler()) {
        let line = format!("{a} {n} {b}");
        let out = s(&line);
        // The number's last 7 digits never appear together.
        prop_assert!(!out.contains(&n[n.len() - 7..]), "{line:?} -> {out:?}");
    }

    #[test]
    fn emails_never_survive(a in filler(), e in email(), b in filler()) {
        let line = format!("{a} {e} {b}");
        let out = s(&line);
        prop_assert!(!out.contains(&e), "{line:?} -> {out:?}");
        prop_assert!(!out.contains('@') || line.matches('@').count() > 1, "{line:?} -> {out:?}");
    }

    #[test]
    fn uuids_keep_only_three(a in filler(), u in uuid(), b in filler()) {
        let line = format!("{a} {u} {b}");
        let out = s(&line);
        prop_assert!(!out.contains(&u[u.len() - 6..]), "{line:?} -> {out:?}");
        prop_assert!(!out.contains(&u[..8]), "{line:?} -> {out:?}");
    }

    #[test]
    fn padded_keys_never_survive(a in filler(), k in padded_key(), b in filler()) {
        let line = format!("{a} {k} {b}");
        let out = s(&line);
        // No 8 characters in a row of the key survive (16 bytes is 22).
        let core = k.trim_end_matches('=');
        for w in core.as_bytes().windows(8) {
            let w = std::str::from_utf8(w).unwrap();
            prop_assert!(!out.contains(w) || a.contains(w) || b.contains(w), "{w:?} of {line:?} -> {out:?}");
        }
    }
}

/// How many of `n` random keys of `len` bytes stay as they are, without
/// padding: then only its looks tell a key from a name. The same keys each
/// time.
fn kept(len: usize, url: bool, n: usize) -> usize {
    let mut x: u64 = 0x9E3779B97F4A7C15;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    (0..n)
        .filter(|_| {
            let bytes: Vec<u8> = (0..len).map(|_| (next() >> 32) as u8).collect();
            let k = base64(&bytes, url);
            let k = k.trim_end_matches('=');
            s(k) == k
        })
        .count()
}

/// The rate in docs/design/debug-log.md, which `miss_rate` counts in more.
/// By capitals and digits alone it was 8 in 100,000.
#[test]
fn unpadded_keys_seldom_survive() {
    for url in [false, true] {
        let n = kept(16, url, 100_000);
        assert!(n <= 1, "url={url}: {n} of 100,000 kept");
    }
}

#[test]
#[ignore]
fn miss_rate() {
    for (len, url) in [(16, false), (16, true), (24, false), (32, false), (32, true), (64, false)] {
        println!("{len} bytes url={url}: {} of 1000000 kept", kept(len, url, 1_000_000));
    }
}
