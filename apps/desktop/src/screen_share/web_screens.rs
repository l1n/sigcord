//! The screen in a browser: not shared yet (core says so where the button
//! is, `DesktopOs::Web`), so nothing here is reached.

use super::{Grab, Shareable};
use guild_core::capture::ScreenTrouble;
use guild_core::desktop_os::{DesktopOs, Feature};

fn none<T>() -> Result<T, ScreenTrouble> {
    Err(ScreenTrouble::Failed(DesktopOs::Web.missing(Feature::ScreenShare).unwrap_or_default()))
}

pub fn list() -> Result<Vec<Shareable>, ScreenTrouble> {
    none()
}

pub fn open(_: &Shareable) -> Result<Box<dyn Grab>, ScreenTrouble> {
    none()
}
