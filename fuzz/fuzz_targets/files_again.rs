//! Where a file is, as any member of a server may say it
//! (docs/design/files-again.md): an answer's JSON, once it's opened, and the
//! places in it. Junk must never panic; what's taken is no longer than it
//! may be, says a file once, and points at a file server and nothing else.
#![no_main]
use guild_core::files_again::{read, Place, LONGEST_PLACE, MOST_FILES};
use libfuzzer_sys::fuzz_target;
use std::collections::BTreeSet;

fn place(s: &str) {
    let Some(p) = Place::read(s) else { return };
    let said = p.to_string();
    assert_eq!(said.matches('/').count(), 2, "nothing that leads elsewhere in a URL");
    assert!(!said.contains(['.', '%', '?', '#', '\\', ' ']));
    assert_eq!(Place::read(&said), Some(p), "every app reads it the same");
}

fuzz_target!(|data: &[u8]| {
    if let Ok(found) = read(data) {
        assert!(found.len() <= MOST_FILES && found.iter().all(|f| (f.n as usize) < MOST_FILES && f.place.len() <= LONGEST_PLACE));
        assert_eq!(found.iter().map(|f| f.n).collect::<BTreeSet<_>>().len(), found.len());
        found.iter().for_each(|f| place(&f.place));
    }
    place(&String::from_utf8_lossy(data));
});
