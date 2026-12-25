//! The expression panel (see DESIGN.md, The expression panel): what's in
//! the stickers' scroll, what typing offers, and what the panel opens on.
//!
//! ```text
//! sticker_sections {server?} → [{key, kind: "recent" | "pack" | "emoji", title,
//!   pack?, cover?, stickers: [{pack, sticker_id, emoji}] | null}]
//!   (in order; null: not read yet, `sticker_pack` reads it. No network)
//! suggest_stickers {server?, text} → [{pack, sticker_id, emoji}]
//!   (for a box holding one emoji or ":word"; [] for anything else)
//! panel_prefs → {choice: "emoji" | "gifs" | "stickers", keyboard, keyboard_wide}
//! set_panel_prefs {prefs} → null
//! ```

use super::{Req, Session};
use guild_core::{Client, ServerId};
use serde_json::{to_value, Value};
use std::sync::Arc;

pub(crate) fn handle(s: &Arc<Session>, c: &Client, req: Req) -> anyhow::Result<Value> {
    let server = |s: Option<String>| s.filter(|s| !s.is_empty()).map(ServerId);
    Ok(match req {
        Req::StickerSections { server: sv } => to_value(s.rt.block_on(c.sticker_sections(server(sv).as_ref())))?,
        Req::SuggestStickers { server: sv, text } => to_value(s.rt.block_on(c.suggest_stickers(server(sv).as_ref(), &text)))?,
        Req::PanelPrefs => to_value(c.panel_prefs())?,
        Req::SetPanelPrefs { prefs } => {
            c.set_panel_prefs(prefs)?;
            Value::Null
        }
        _ => unreachable!("not a picker request"),
    })
}
