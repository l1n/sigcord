//! Windows gives a program's first thread, the one that draws, 1 MB of stack
//! where the Mac and Linux give it 8. GPUI lays out and paints by recursion,
//! and a debug build of ours ran out in the settings: the program just ended.
//! So we ask the linker for as much there.

const STACK: usize = 8 << 20;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // The target's, not this program's own: Windows is built from Linux.
    let target = |what: &str| std::env::var(format!("CARGO_CFG_TARGET_{what}")).unwrap_or_default();
    if target("OS") == "windows" {
        match target("ENV").as_str() {
            "msvc" => println!("cargo:rustc-link-arg-bins=/STACK:{STACK}"),
            _ => println!("cargo:rustc-link-arg-bins=-Wl,--stack,{STACK}"),
        }
    }
}
