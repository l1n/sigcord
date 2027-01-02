//! Every emoji we can show resolves to a Twemoji image. Needs the assets
//! (scripts/fetch-twemoji.sh); skipped with a note when they're absent.

#[test]
fn every_emoji_has_a_twemoji_image() {
    let dir = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../assets/twemoji/72x72");
    if !dir.exists() {
        eprintln!("skipping: run scripts/fetch-twemoji.sh first");
        return;
    }
    let mut missing = vec![];
    for e in emojis::iter() {
        let mut all = vec![e.as_str().to_string()];
        if let Some(t) = e.skin_tones() {
            all.extend(t.map(|x| x.as_str().to_string()));
        }
        for s in all {
            if guild_core::emoji::twemoji_files(&s).iter().all(|f| !dir.join(f).exists()) {
                missing.push(s);
            }
        }
    }
    assert!(missing.is_empty(), "no Twemoji image for {missing:?}");
}
