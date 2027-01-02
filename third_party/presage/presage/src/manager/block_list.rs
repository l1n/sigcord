//! sigcord: a file of ours (see SIGCORD-PATCH.md), with upstream's
//! `blocked_sync_message`. What we answer another device of the account that
//! asks for the block list.

use std::fmt::Display;

use libsignal_service::proto::sync_message::{
    blocked::{BlockedAci, BlockedGroup},
    Blocked,
};
use libsignal_service::protocol::{DeviceId, ServiceId};
use libsignal_service::push_service::DEFAULT_DEVICE_ID;
use libsignal_service::zkgroup::groups::{GroupMasterKey, GroupSecretParams};
use tracing::warn;

use crate::store::Thread;

/// The answer, if it's ours to give. Whoever gets a list takes it for the
/// whole of it: so only the primary device answers, as in Signal's apps, and
/// one we couldn't read isn't sent as an empty one.
pub fn block_list_answer<E: Display>(
    device: DeviceId,
    blocked: Result<Vec<Thread>, E>,
) -> Option<Blocked> {
    if device != *DEFAULT_DEVICE_ID {
        return None;
    }
    match blocked {
        Ok(blocked) => Some(blocked_sync_message(&blocked)),
        Err(error) => {
            warn!(%error, "failed to load blocked contacts and groups");
            None
        }
    }
}

/// Both in the old fields and in those that replace them, as Signal's apps
/// write it. (We don't know since when, so no timestamps.)
fn blocked_sync_message(blocked: &[Thread]) -> Blocked {
    let mut message = Blocked::default();
    for thread in blocked {
        match thread {
            Thread::Contact(service_id) => {
                message.acis.push(service_id.service_id_string());
                let aci = service_id.raw_uuid().into_bytes().to_vec();
                message.acis_binary.push(aci.clone());
                if matches!(service_id, ServiceId::Aci(_)) {
                    message.blocked_acis.push(BlockedAci {
                        aci_binary: Some(aci),
                        timestamp: None,
                    });
                }
            }
            Thread::Group(master_key) => {
                let params =
                    GroupSecretParams::derive_from_master_key(GroupMasterKey::new(*master_key));
                let id = params.get_group_identifier().to_vec();
                message.group_ids.push(id.clone());
                message.blocked_groups.push(BlockedGroup {
                    group_id: Some(id),
                    timestamp: None,
                });
            }
        }
    }
    message
}
