//! Windows' switches in Settings › Privacy & security, a page for each
//! kind of access ("microphone", "location"), read where Windows keeps
//! them: "Deny" under the device's switch (HKLM), apps' (HKCU), or desktop
//! apps' (HKCU's NonPackaged), each a string named Value.
//!
//! Not translated: Windows' own names for them.

/// Whether any of `what`'s switches is off for us.
#[cfg(windows)]
pub fn off(what: &str) -> bool {
    let key = format!(r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\{what}");
    const LOCAL_MACHINE: isize = 0x8000_0002u32 as i32 as isize;
    const CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
    [(LOCAL_MACHINE, key.clone()), (CURRENT_USER, key.clone()), (CURRENT_USER, format!(r"{key}\NonPackaged"))]
        .iter()
        .any(|(root, key)| value(*root, key).is_some_and(|v| v.eq_ignore_ascii_case("Deny")))
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn off(_what: &str) -> bool {
    false
}

/// A string value named Value under `key`, if it's there.
#[cfg(windows)]
fn value(root: isize, key: &str) -> Option<String> {
    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(key: isize, sub: *const u16, value: *const u16, flags: u32, kind: *mut u32, data: *mut u16, bytes: *mut u32) -> i32;
    }
    const RRF_RT_REG_SZ: u32 = 0x2;
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (sub, name) = (wide(key), wide("Value"));
    let mut buf = [0u16; 64];
    let mut bytes = std::mem::size_of_val(&buf) as u32;
    // SAFETY: NUL-terminated wide strings that outlive the call, and a
    // buffer whose size in bytes is passed with it.
    let status = unsafe { RegGetValueW(root, sub.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr(), &mut bytes) };
    if status != 0 {
        return None;
    }
    let len = (bytes as usize / 2).min(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]).trim_end_matches('\0').to_string())
}
