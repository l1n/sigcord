//! What a crash on Windows leaves in the log (guild_log::frames). Here and
//! not in guild-log, because `./dev windows test` runs these.

/// A few callers, each a place in this program, and none of them something
/// the log's scrubber would blank.
#[test]
fn a_crash_says_where_in_the_program() {
    #[inline(never)]
    fn asks() -> String {
        let places = guild_log::frames::places();
        std::hint::black_box(places)
    }
    let places = asks();
    let lines: Vec<&str> = places.lines().filter(|l| !l.is_empty()).collect();
    assert!(lines.len() >= 3, "{places}");
    for l in &lines {
        let at = l.strip_prefix("sigcord+0x").and_then(|h| usize::from_str_radix(h, 16).ok());
        assert!(at.is_some_and(|a| a > 0x1000), "{l}");
        assert_eq!(guild_log::scrub::scrub(l), *l);
    }
}
