//! Packs words/<language>.po into the app (docs/design/languages.md), and
//! says whether this build has the made-up language: debug builds do, and
//! one made with SG_MADE_UP_WORDS=1, to see a phone's release library in it.

#[path = "src/lang/pack.rs"]
#[allow(dead_code)]
mod pack;
#[path = "../guild-tr/src/po.rs"]
#[allow(dead_code)]
mod po;
#[path = "../guild-tr/src/text.rs"]
mod text;

use std::path::Path;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(made_up)");
    println!("cargo:rerun-if-env-changed=SG_MADE_UP_WORDS");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/lang/pack.rs");
    println!("cargo:rerun-if-changed=../guild-tr/src/po.rs");
    println!("cargo:rerun-if-changed=../guild-tr/src/text.rs");
    if std::env::var("PROFILE").as_deref() == Ok("debug") || std::env::var("SG_MADE_UP_WORDS").as_deref() == Ok("1") {
        println!("cargo:rustc-cfg=made_up");
    }
    // Their files, and one that's added.
    let words = Path::new("../../words");
    println!("cargo:rerun-if-changed={}", words.display());
    let out = std::env::var("OUT_DIR").expect("cargo's");
    let mut files: Vec<_> = std::fs::read_dir(words).map(|d| d.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "po")).collect()).unwrap_or_default();
    files.sort();
    let mut list = String::from("/// (code, its own name, its words: lang/pack.rs)\nstatic PACKED: &[(&str, &str, &[u8])] = &[\n");
    for f in files {
        println!("cargo:rerun-if-changed={}", f.display());
        let code = f.file_stem().and_then(|s| s.to_str()).expect("a language's code").to_string();
        let file = std::fs::read_to_string(&f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        let file = po::File::parse(&file).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        let name = file.header("X-Language-Name").unwrap_or_else(|| panic!("{}: no X-Language-Name in its header: what the language calls itself", f.display()));
        let rule = file.header("Plural-Forms").unwrap_or_else(|| panic!("{}: no Plural-Forms in its header", f.display()));
        // What's wrong with a phrase is for guild-tr's test to say; here
        // it's left out, and shown in English.
        let phrases = file.phrases.iter().filter(|p| p.is_right()).map(|p| (text::key(&p.context, &p.one), p.forms.clone())).collect();
        let packed = Path::new(&out).join(format!("{code}.words"));
        std::fs::write(&packed, pack::pack(rule, phrases)).expect("OUT_DIR is ours");
        list += &format!("    ({code:?}, {name:?}, include_bytes!({packed:?})),\n");
    }
    list += "];\n";
    std::fs::write(Path::new(&out).join("languages.rs"), list).expect("OUT_DIR is ours");
}
