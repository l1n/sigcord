//! A picked file, whole, made ready to send: it comes out with nothing left
//! to take out, or it doesn't go; it never panics or hangs, grows by more
//! than a little, or comes out different the second time. Its best seeds
//! are the unit tests' files: `SG_SEEDS=$PWD/fuzz/corpus/clean_media
//! ./dev test --lib clean_media::tests::files::seeds -- --ignored`.
#![no_main]
use guild_core::clean_media::{clean, is_clean};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|file: &[u8]| {
    let Ok(out) = clean(file.to_vec()) else { return };
    assert!(out.len() <= file.len() + (16 << 10));
    assert!(is_clean(&out).unwrap());
    assert_eq!(clean(out.clone()).unwrap(), out);
});
