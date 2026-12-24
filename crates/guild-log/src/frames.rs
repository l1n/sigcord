//! Where a panic came from, on Windows. A program there has no function
//! names in it: they're in a file of 105 MB beside it (the PDB), too big to
//! send people, and without it Rust's backtrace is `<unknown>` on every
//! line. So the log also gets each caller's place in the program, and
//! `./dev windows names` turns those into names with the PDB kept from the
//! build (docs/design/windows-calls.md, Crash logs).

/// The callers' places in the program, nearest first: `sigcord+0x1a2b3c`,
/// one a line. Calls inside Windows' own libraries are left out.
#[cfg(windows)]
pub fn places() -> String {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
        fn RtlCaptureStackBackTrace(skip: u32, count: u32, frames: *mut *mut c_void, hash: *mut u32) -> u16;
        fn RtlPcToFileHeader(pc: *mut c_void, base: *mut *mut c_void) -> *mut c_void;
    }
    let mut frames = [std::ptr::null_mut(); 62];
    // SAFETY: it writes at most the 62 it's told of; the others only look
    // up which program an address is in.
    unsafe {
        let ours = GetModuleHandleW(std::ptr::null());
        let n = RtlCaptureStackBackTrace(0, frames.len() as u32, frames.as_mut_ptr(), std::ptr::null_mut());
        let mut out = String::new();
        for pc in &frames[..usize::from(n).min(frames.len())] {
            let mut base = std::ptr::null_mut();
            if RtlPcToFileHeader(*pc, &mut base) == ours {
                // The call itself: a frame is where it returns to, which
                // may be the next line.
                out += &format!("\nsigcord+{:#x}", *pc as usize - ours as usize - 1);
            }
        }
        out
    }
}

/// Elsewhere the program's own names are in Rust's backtrace.
#[cfg(not(windows))]
pub fn places() -> String {
    String::new()
}
