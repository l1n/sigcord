//! Plain Signal chats under Home: Signal's own folders, pins, archive and
//! mutes (read from the phone's storage service, never written), and our
//! "Hide and mute plain Signal chats" setting.
//!
//! ```text
//! home {folder?: id ("" all), reveal?: bool, open?: group} → HomeView
//!   {folders: [{id, name, unread}], folder, chats: [ChannelView], archived: [ChannelView],
//!    archived_unread, hide_plain, hidden, hidden_count}
//!   (1:1 chats carry "peer", as in `channels`)
//! hide_plain_chats → bool
//! set_hide_plain_chats {on: bool}
//! ```
//!
//! A change to either sends `{"type": "channels", "server": "home"}` and
//! `{"type": "servers"}`.

use super::{to_value, Req};
use guild_core::client::group_id;
use guild_core::Client;
use serde_json::{json, Value};

pub(crate) fn handle(c: &Client, req: Req) -> anyhow::Result<Value> {
    Ok(match req {
        Req::Home { folder, reveal, open } => {
            let open = open.as_deref().and_then(|g| group_id(g).ok());
            let mut v = to_value(c.home(&folder, reveal, open.as_ref()))?;
            for list in ["chats", "archived"] {
                for ch in v[list].as_array_mut().into_iter().flatten() {
                    let peer = ch["group"].as_str().and_then(|g| group_id(g).ok()).and_then(|g| guild_core::ids::dm_peer(&g));
                    if let Some(p) = peer {
                        ch["peer"] = json!(p.0);
                    }
                }
            }
            v
        }
        Req::HidePlainChats => json!(c.hide_plain_chats()),
        Req::SetHidePlainChats { on } => {
            c.set_hide_plain_chats(on);
            Value::Null
        }
        _ => unreachable!("not a chats request"),
    })
}
