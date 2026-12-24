//! A received video, whole: its index, its H.264 or HEVC and its sound. It
//! plays, in part or not at all; it never panics, hangs or asks for more
//! memory than the limits allow.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|file: &[u8]| {
    let _ = guild_core::video_play::decode_all(file.to_vec(), (16, 9), |_, p| assert_eq!(p.bgra.len(), 16 * 9 * 4));
});
