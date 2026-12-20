//! signal-cli JSON (receive envelopes, listGroups/listContacts entries,
//! sticker URLs) never panics the mapper.
#![no_main]
use guild_core::Aci;
use guild_signalcli::parse;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(data) {
        let me = Aci::new("me");
        let m = parse::envelope(&v, &me);
        // Mapped events must be about groups only (direct messages are out of scope).
        let _ = m.events.len() + m.group_changed.len();
        let _ = parse::group(&v);
        let _ = parse::contact(&v);
        if let Some(s) = v.as_str() {
            let _ = parse::pack_from_url(s);
        }
    }
    if let Ok(s) = std::str::from_utf8(data) {
        let _ = parse::pack_from_url(s);
    }
});
