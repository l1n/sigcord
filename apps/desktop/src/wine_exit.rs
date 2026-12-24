//! Ending the Windows build under Wine, where ExitProcess can hang for half
//! a second and end in SIGKILL (docs/design/desktop-platforms.md, Ending
//! under Wine). Windows' own way out stays as it was.

use std::ffi::c_void;

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    fn GetCurrentProcess() -> *mut c_void;
    fn TerminateProcess(process: *mut c_void, code: u32) -> i32;
}

/// Wine's ntdll alone exports `wine_get_version` (as our GPUI's
/// `running_under_wine` asks).
pub fn under_wine() -> bool {
    let ntdll: Vec<u16> = "ntdll.dll".encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: NUL-terminated names; ntdll is loaded in every process, and
    // the handle is only asked, not kept.
    unsafe {
        let module = GetModuleHandleW(ntdll.as_ptr());
        !module.is_null() && !GetProcAddress(module, b"wine_get_version\0".as_ptr()).is_null()
    }
}

/// End the process now with `code`, once main's own cleanup is done:
/// Wine then calls `_exit`, so the Linux libraries' exit handlers, which
/// can wait forever on a lock a stopped thread held, never run.
pub fn now(code: u32) -> ! {
    use std::io::Write;
    // Returning from main would have flushed these.
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    // SAFETY: this process's pseudo-handle; ending ourselves doesn't return.
    unsafe { TerminateProcess(GetCurrentProcess(), code) };
    // Only if Wine refused: the usual way out.
    std::process::exit(code as i32)
}
