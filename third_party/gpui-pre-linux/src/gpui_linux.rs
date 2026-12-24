#![cfg(any(target_os = "linux", target_os = "freebsd"))]
mod linux;

pub use linux::{current_platform, linux_platform};
// sigcord: see linux.rs.
pub use linux::set_activation_token;
