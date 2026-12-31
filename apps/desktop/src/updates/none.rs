//! A store build's updates: none (guild_core::flavour). The store updates
//! it and allows no other way, so the updater isn't in the build at all,
//! not even switched off: this stands where `updates/` does, with the names
//! the app uses, as Android's `src/play/.../Flavour.kt` stands for
//! `src/direct`'s. scripts/store_check.py looks for the updater in the
//! finished app.

use crate::app::GuildApp;
use crate::Rt;
use gpui_kit::*;
use guild_core::Client;

/// Never there to show.
pub enum Banner {}

impl Render for Banner {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

pub fn start(_: Entity<GuildApp>, _: AnyWindowHandle, _: Client, _: Rt, _: &mut App) {}
pub fn put_back(_: &Entity<GuildApp>, _: AnyWindowHandle, _: &mut App) {}
pub fn place_window(_: &mut WindowOptions) {}

/// No restart to hold up.
pub struct Saving;

impl Saving {
    pub fn start() -> Saving {
        Saving
    }
}

pub mod guard {
    #[cfg_attr(not(feature = "presage"), allow(dead_code))]
    pub fn start() {}
    pub fn on_quit() {}
    #[cfg_attr(not(feature = "presage"), allow(dead_code))]
    pub fn would_go_back() -> Option<String> {
        None
    }
}

pub mod relaunch {
    pub fn helper_main() {}
}

pub mod settings {
    use super::*;

    pub fn section(_: &Entity<GuildApp>, _: &mut App) -> Option<Div> {
        None
    }
}

#[cfg(feature = "screenshot")]
pub mod demo {
    pub fn setup(_: &tokio::runtime::Runtime, _: &guild_core::mock::MockNetwork, _: &guild_core::Client) {}
    pub fn active() -> bool {
        false
    }
}
