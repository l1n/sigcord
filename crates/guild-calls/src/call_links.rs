//! Call links on Signal's call server, through RingRTC: looking one up,
//! making, changing and deleting ours, and who's asking to join a call on
//! one. What may be done, and every word of it, is guild-core's
//! (`calls::links`, docs/design/calls.md, Call links).

use guild_core::calls::links::{clean_name, LinkChange, LinkFail, NOT_A_LINK};
use guild_core::calls::words;
use ringrtc::lite::call_links::{self as links, CallLinkRestrictions, CallLinkRootKey, CallLinkState};
use tokio::sync::oneshot;

use super::*;

/// How Signal's apps write call links.
pub const CALL_LINK_PREFIX: &str = "https://signal.link/call/#key=";

/// A call link's root key, from the link or the bare key.
pub(crate) fn root_key_of(link: &str) -> Result<CallLinkRootKey, String> {
    let key = link.split_once("key=").map(|(_, k)| k).unwrap_or(link);
    let key = key.split(['&', ' ', '\n']).next().unwrap_or("").trim();
    CallLinkRootKey::try_from(key).map_err(|_| NOT_A_LINK.to_string())
}

/// The id a call link's call goes by in our events: its room.
pub(crate) fn room_of(key: &CallLinkRootKey) -> GroupId {
    GroupId(key.derive_room_id().try_into().unwrap_or([0; 32]))
}

fn link_info(state: &CallLinkState) -> CallLinkInfo {
    CallLinkInfo {
        link: format!("{CALL_LINK_PREFIX}{}", state.root_key.to_formatted_string()),
        name: state.name.clone(),
        approval: matches!(state.restrictions, CallLinkRestrictions::AdminApproval),
        revoked: state.revoked,
        expires_at: state.expiration.duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0),
        room: room_of(&state.root_key),
    }
}

/// Wait for a call link answer from RingRTC.
async fn answer<T>(rx: oneshot::Receiver<Result<T, http::ResponseStatus>>) -> Result<T, LinkFail> {
    match tokio::time::timeout(Duration::from_secs(20), rx).await {
        Ok(Ok(r)) => r.map_err(|status| LinkFail::of_status(status.code)),
        _ => Err(LinkFail::Offline),
    }
}

impl Glue {
    async fn link_auth(&self, key: &CallLinkRootKey) -> Result<guild_core::backend::CallLinkAuth, LinkFail> {
        self.client.call_link_auth(key.as_slice()).await.map_err(|e| LinkFail::Other(e.to_string()))
    }

    pub(crate) async fn read_link(&self, link: &str) -> Result<CallLinkInfo, LinkFail> {
        let key = root_key_of(link).map_err(LinkFail::Other)?;
        let auth = self.link_auth(&key).await?;
        let (tx, rx) = oneshot::channel();
        self.actor.send(move |e| {
            let url = e.sfu_url.clone();
            links::read_call_link(e.cm.http_client(), &url, key, &auth.presentation, Box::new(move |r| drop(tx.send(r))));
        });
        Ok(link_info(&answer(rx).await?))
    }

    pub(crate) async fn change_link(&self, link: &str, passkey: &[u8], change: &LinkChange) -> Result<Option<CallLinkInfo>, LinkFail> {
        let key = root_key_of(link).map_err(LinkFail::Other)?;
        let auth = self.link_auth(&key).await?;
        let (passkey, change) = (passkey.to_vec(), change.clone());
        if change == LinkChange::Delete {
            let (tx, rx) = oneshot::channel();
            self.actor.send(move |e| {
                let url = e.sfu_url.clone();
                let ask = links::CallLinkDeleteRequest { admin_passkey: &passkey };
                links::delete_call_link(e.cm.http_client(), &url, key, &auth.presentation, &ask, Box::new(move |r| {
                    let _ = tx.send(r.map(|_| ()));
                }));
            });
            return answer(rx).await.map(|()| None);
        }
        let (tx, rx) = oneshot::channel();
        self.actor.send(move |e| {
            let url = e.sfu_url.clone();
            let name = match &change {
                // No bytes at all takes the name away, as Signal's apps do.
                LinkChange::Rename { name } if name.is_empty() => Some(vec![]),
                LinkChange::Rename { name } => Some(key.encrypt(name.as_bytes(), rand::rng())),
                _ => None,
            };
            let restrictions = match change {
                LinkChange::Approval { on: true } => Some(CallLinkRestrictions::AdminApproval),
                LinkChange::Approval { on: false } => Some(CallLinkRestrictions::None),
                _ => None,
            };
            let ask = links::CallLinkUpdateRequest { admin_passkey: &passkey, encrypted_name: name.as_deref(), restrictions, revoked: None };
            links::update_call_link(e.cm.http_client(), &url, key, &auth.presentation, &ask, Box::new(move |r| drop(tx.send(r))));
        });
        Ok(Some(link_info(&answer(rx).await?)))
    }

    pub(crate) async fn make_link(&self, name: &str) -> Result<CallLinkInfo, String> {
        let key = CallLinkRootKey::generate(rand::rng());
        let passkey = CallLinkRootKey::generate_admin_passkey(rand::rng());
        let room = key.derive_room_id();
        let create = self.client.call_link_create_auth(key.as_slice(), &room).await.map_err(|e| e.to_string())?;
        // Kept first: a link we couldn't change or delete isn't worth making.
        self.client.keep_link_passkey(&room_of(&key), &passkey).map_err(|e| {
            tracing::warn!("a new call link's passkey: {e}");
            words::LINK_NOT_KEPT.to_string()
        })?;
        let (tx, rx) = oneshot::channel();
        let pk = passkey.clone();
        self.actor.send(move |e| {
            let url = e.sfu_url.clone();
            let done = Box::new(move |r| drop(tx.send(r)));
            // Asked in one by one from the start, as Signal's apps make them.
            let restrictions = Some(CallLinkRestrictions::AdminApproval);
            links::create_call_link(e.cm.http_client(), &url, key, &create.presentation, &pk, &create.public_params, restrictions, done);
        });
        // The server may have given the key its epoch: the link is the new
        // one, and its room the same.
        let mut info = link_info(&answer(rx).await.map_err(|f| f.words())?);
        let name = clean_name(name);
        if !name.is_empty() {
            // It's made: if it can't be named, it's still ours to list.
            match self.change_link(&info.link, &passkey, &LinkChange::Rename { name }).await {
                Ok(Some(named)) => info = named,
                Ok(None) => {}
                Err(f) => tracing::warn!("a new call link wasn't named: {f}"),
            }
        }
        if let Err(e) = self.client.link_made(&info) {
            tracing::warn!("a new call link isn't in the list: {e}");
        }
        Ok(info)
    }

    /// Who's waiting to be let in (`now`, or as last heard), said to the
    /// link's admin alone.
    pub(crate) fn asking(&self, cid: group_call::ClientId, now: Option<Vec<Aci>>) {
        let (group, who) = {
            let mut g = self.groups.lock().unwrap();
            if g.admin_of != Some(cid) {
                return;
            }
            if let Some(now) = now {
                g.asking = now;
            }
            let Some(group) = g.by_client.get(&cid).cloned() else { return };
            (group, g.asking.clone())
        };
        let _ = self.events.send(CallEvent::JoinRequests { group, who });
    }

    pub(crate) fn answer_asking(&self, who: &Aci, let_in: bool) {
        let (Some(cid), Some(user)) = (self.groups.lock().unwrap().current, uuid_bytes(who)) else { return };
        self.with_client(cid, move |e| if let_in { e.cm.approve_user(cid, user) } else { e.cm.deny_user(cid, user) });
    }

    /// Everywhere they're in the call from.
    pub(crate) fn put_out(&self, who: &Aci, block: bool) {
        let (cid, devices) = {
            let g = self.groups.lock().unwrap();
            let Some(cid) = g.current else { return };
            (cid, g.devices.iter().filter(|(_, a)| *a == who).map(|(d, _)| *d).collect::<Vec<_>>())
        };
        self.with_client(cid, move |e| {
            for d in devices {
                if block {
                    e.cm.block_client(cid, d);
                } else {
                    e.cm.remove_client(cid, d);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use guild_core::calls::links::LinkKey;

    /// Core reads and writes keys as RingRTC does, and finds the same room:
    /// it has to list a link from its bare key.
    #[test]
    fn cores_keys_are_ringrtcs() {
        for i in 0..200u32 {
            let made = CallLinkRootKey::generate(rand::rng());
            // Old keys (16 bytes), and new ones with the server's epoch.
            let mut bytes = made.as_slice()[..16].to_vec();
            if i % 2 == 1 {
                bytes.push(1);
                bytes.extend(i.wrapping_mul(0x0101_0305).to_be_bytes());
            }
            let theirs = CallLinkRootKey::try_from(&bytes[..]).unwrap();
            let ours = LinkKey::from_bytes(&bytes).unwrap();
            assert_eq!(ours.link(), format!("{CALL_LINK_PREFIX}{}", theirs.to_formatted_string()));
            assert_eq!(ours.room(), room_of(&theirs));
            assert!(LinkKey::parse(&ours.link()) == Some(ours));
        }
        // What RingRTC won't take, core doesn't either.
        let mut bad = CallLinkRootKey::generate(rand::rng()).as_slice()[..16].to_vec();
        (bad[4], bad[5]) = (0x77, 0x77);
        assert!(CallLinkRootKey::try_from(&bad[..]).is_err() && LinkKey::from_bytes(&bad).is_none());
    }
}
