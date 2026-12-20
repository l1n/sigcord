//! Control-message bodies from the network: each input line is one message.
//! Junk must never panic, and anything that decodes must re-encode to an
//! identical event (so every client agrees on what was said).
#![no_main]
use guild_core::control::{encode, is_control_body, Reassembler};
use guild_core::Aci;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let mut r = Reassembler::default();
    let senders = [Aci::new("a"), Aci::new("b")];
    for (i, body) in text.split('\n').enumerate() {
        let from = &senders[i % 2 * (body.len() % 2)];
        if let Ok(Some(ev)) = r.push(from, body, i as u64 * 1000) {
            let mut again = Reassembler::default();
            let mut out = None;
            for b in encode(&ev) {
                assert!(is_control_body(&b));
                if let Some(e) = again.push(from, &b, 0).expect("our own encoding decodes") {
                    out = Some(e);
                }
            }
            assert_eq!(out.as_ref(), Some(&ev));
        }
    }
});
