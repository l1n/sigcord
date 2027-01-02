//! gpui-kit's icons, and those it hasn't got, in assets/icons/: a service's
//! own logo isn't among Lucide's.

use gpui_kit::{AssetSource, Result, SharedString};
use std::borrow::Cow;

/// Ours, then whatever `A` has.
pub struct WithOurs<A>(pub A);

impl<A: AssetSource> AssetSource for WithOurs<A> {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match path {
            "icons/discord.svg" => Ok(Some(Cow::Borrowed(include_bytes!("../../../assets/icons/discord.svg")))),
            _ => self.0.load(path),
        }
    }
    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        self.0.list(path)
    }
}
