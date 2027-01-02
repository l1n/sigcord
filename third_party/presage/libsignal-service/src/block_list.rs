//! sigcord: a file of ours (see SIGCORD-PATCH.md). A block list we can't read
//! isn't an empty one.

use prost::Message;

use crate::proto::{content, sync_message, Content};

/// The way to a block list's own bytes, past what we know of it.
#[derive(Clone, PartialEq, Message)]
struct Outer {
    #[prost(message, optional, tag = "2")]
    sync_message: Option<Sync>,
}

#[derive(Clone, PartialEq, Message)]
struct Sync {
    #[prost(bytes = "vec", optional, tag = "6")]
    blocked: Option<Vec<u8>>,
}

/// Takes a block list out of `message` (which `data` holds) if it names no
/// one and has something in it that we don't know. Signal has moved the list
/// to new fields before, and will drop the old ones: read by those alone, the
/// next such list would say that nobody is blocked. One with nothing in it at
/// all does say so: it's what a phone sends after its last unblock.
pub(crate) fn leave_out_unread(message: &mut Content, data: &[u8]) {
    let Some(content::Content::SyncMessage(sync)) = &mut message.content
    else {
        return;
    };
    let Some(sync_message::Content::Blocked(list)) = &sync.content else {
        return;
    };
    if !(list.acis.is_empty()
        && list.acis_binary.is_empty()
        && list.blocked_acis.is_empty())
    {
        return;
    }
    let whole = Outer::decode(data)
        .ok()
        .and_then(|outer| outer.sync_message?.blocked)
        .is_some_and(|raw| raw.len() == list.encoded_len());
    if !whole {
        tracing::warn!("a block list in a format we don't know: left out");
        sync.content = None;
    }
}
