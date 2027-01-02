//! A moderator's reason rides on the change (`ManifestDelta::reason`),
//! and people run older builds. These check both directions:
//!
//! - a change sent with a reason by this build verifies on an older one,
//!   decoded off the mock network with the older build's own type (below,
//!   copied from before reasons);
//! - changes from before reasons (`fixtures/moderation_before_reasons.json`,
//!   made by that build) still read, verify, apply and log here;
//! - the longest reason keeps a change a few short messages.

use guild_core::backend::*;
use guild_core::client::{Client, ClientOptions};
use guild_core::control::{self, ControlEvent};
use guild_core::ids::*;
use guild_core::manifest::*;
use guild_core::mock::MockNetwork;
use std::sync::Arc;
use std::time::Duration;

use crate::support::*;

/// What an app from before reasons has: `ManifestDelta` and the control
/// event that carries it, copied from crates/guild-core-base/src/delta.rs and
/// control.rs as they were (main at 9dc97a4), with the chain id it checks.
/// Like every type there, no `deny_unknown_fields`.
pub(crate) mod old {
    use guild_core::delta::Header;
    use guild_core::ids::*;
    use guild_core::manifest::*;
    use serde::{Deserialize, Serialize};
    use verified_garbage::hashes::sha256::Sha256;

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case", tag = "type")]
    pub enum ControlEvent {
        Delta { delta: ManifestDelta },
    }

    /// Without the list of channels it has since.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Bridge {
        pub id: String,
        pub name: String,
        pub host: Aci,
        pub created_by: Aci,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct ManifestDelta {
        pub server_id: ServerId,
        pub parent: ParentRef,
        /// Chain id of the resulting snapshot; receivers recompute and check it.
        #[serde(default)]
        pub id: String,
        pub version: u64,
        pub updated_by: Aci,
        pub updated_at: u64,
        pub header: Header,
        // Short lists are replaced whole when they change.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub categories: Option<Vec<Category>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub roles: Option<Vec<Role>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub emoji: Option<Vec<CustomEmoji>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub sticker_packs: Option<Vec<StickerPackEntry>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub events: Option<Vec<Event>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub automod: Option<AutoMod>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub rules: Option<(Vec<String>, u32)>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub invites: Option<InviteMode>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub invite_limits: Option<InviteLimits>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub invite_codes: Option<Vec<InviteCode>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub onboarding: Option<Vec<OnboardingQuestion>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub channel_follows: Option<Vec<ChannelFollow>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub webhooks: Option<Vec<Webhook>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub bridges: Option<Vec<Bridge>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub commands: Option<Vec<SlashCommand>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub vanity: Option<Option<Vanity>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub listing: Option<Option<Listing>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub directories: Option<std::collections::BTreeSet<ChannelId>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub stages: Option<std::collections::BTreeMap<ChannelId, std::collections::BTreeSet<Aci>>>,
        // Big collections change entry by entry.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub channels_set: Vec<Channel>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub channels_del: Vec<ChannelId>,
        /// Only when channels were reordered in a way upserts can't express.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub channel_order: Option<Vec<ChannelId>>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub members_set: Vec<(Aci, Member)>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub members_del: Vec<Aci>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub bans_add: Vec<Aci>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub bans_del: Vec<Aci>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub removed_add: Vec<Aci>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub removed_del: Vec<Aci>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub threads_set: Vec<Thread>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub threads_del: Vec<String>,
    }

    fn hash_hex(parts: &[&[u8]]) -> String {
        let mut h = Sha256::new();
        for p in parts {
            h.update(&(p.len() as u64).to_le_bytes());
            h.update(p);
        }
        hex::encode(&h.finalize()[..16])
    }

    impl ManifestDelta {
        /// The id this delta produces: H(parent id, delta without its own id).
        pub fn chain_id(&self) -> String {
            let mut bare = self.clone();
            bare.id = String::new();
            let json = serde_json::to_vec(&bare).expect("delta serialises");
            hash_hex(&[b"sg-delta", self.parent.id.as_bytes(), &json])
        }
    }

    /// A control message's bodies decoded as the older build does
    /// (control.rs's header, base64url and inflate are unchanged), into its
    /// own types.
    pub fn decode(bodies: &[String]) -> Result<ControlEvent, serde_json::Error> {
        use base64::Engine as _;
        use std::io::Read as _;
        let mut data = String::new();
        for b in bodies {
            let rest = b.strip_prefix(guild_core::control::PREFIX).expect("a control body");
            data.push_str(rest.splitn(3, ' ').nth(2).unwrap_or(""));
        }
        let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(data.trim()).expect("base64");
        let mut json = Vec::new();
        flate2::read::DeflateDecoder::new(&raw[..]).read_to_end(&mut json).expect("deflate");
        serde_json::from_slice(&json)
    }
}

fn opts() -> ClientOptions {
    ClientOptions { data_dir: None, admin_reconcile_delay: Duration::from_millis(50), ..Default::default() }
}

/// The control group's messages, as Signal carried them: each control
/// event's bodies, in order.
pub(crate) fn control_events(net: &MockNetwork, control: &GroupId, from: &Aci) -> Vec<Vec<String>> {
    let mut out: Vec<(String, Vec<String>)> = vec![];
    for (g, author, body) in net.log() {
        if &g != control || &author != from || !control::is_control_body(&body) {
            continue;
        }
        let id = body[control::PREFIX.len()..].split(' ').next().unwrap_or("").to_string();
        match out.iter_mut().find(|(k, _)| *k == id) {
            Some((_, bodies)) => bodies.push(body),
            None => out.push((id, vec![body])),
        }
    }
    out.into_iter().map(|(_, b)| b).collect()
}

/// A ban with a reason, sent by this build over the mock network, read
/// by an older build: it parses, its id checks out, and it says the same
/// as what this build sent, less the reason.
#[tokio::test]
async fn a_change_with_a_reason_verifies_on_an_older_app() {
    let net = MockNetwork::new();
    let (owner_b, ada_b, linus_b) = (net.account("Owner"), net.account("Ada"), net.account("Linus"));
    let owner = Client::start(Arc::new(owner_b.clone()), opts()).await;
    let ada = Client::start(Arc::new(ada_b), opts()).await;
    let sid = owner.create_server("Night Owls", None).await.unwrap();
    owner.invite(&sid, &ada.me(), true).await.unwrap();
    owner.invite(&sid, &linus_b.me(), false).await.unwrap();
    let v = owner.manifest(&sid).unwrap().version;
    until("Ada has the server", || ada.manifest(&sid).is_some_and(|m| m.version == v)).await;
    owner.timeout_with_reason(&sid, &ada.me(), Some(now_ms() + 60_000), "cool off").await.unwrap();
    owner.ban_with_reason(&sid, &linus_b.me(), "  spamming\ninvite links ").await.unwrap();
    let control_g = owner.manifest(&sid).unwrap().control_group.id;
    until("Ada has the ban", || ada.manifest(&sid).is_some_and(|m| m.bans.contains(&linus_b.me()))).await;

    let mut seen = vec![];
    for bodies in control_events(&net, &control_g, &owner.me()) {
        // This build's reading.
        let mut r = control::Reassembler::default();
        let new = bodies.iter().find_map(|b| r.push(&owner.me(), b, 0).unwrap());
        let Some(ControlEvent::Delta { delta: new }) = new else { continue };
        // The older build's.
        let old::ControlEvent::Delta { delta: old } = old::decode(&bodies).expect("an older app parses it");
        assert_eq!(old.id, old.chain_id(), "an older app verifies v{} (reason {:?})", new.version, new.reason);
        assert_eq!(new.id, new.chain_id());
        // Everything but the reason, alike.
        let mut want = serde_json::to_value(&new).unwrap();
        want.as_object_mut().unwrap().remove("reason");
        assert_eq!(serde_json::to_value(&old).unwrap(), want);
        seen.extend(new.reason);
    }
    assert_eq!(seen, ["cool off", "spamming invite links"], "both went out with their reasons");
    // And the audit log here has them.
    let log = ada.audit_log(sid.as_str());
    let ban = log.iter().find(|r| r.kind == "member_ban").unwrap();
    assert_eq!(ban.reason, "spamming invite links");
    assert!(ban.line.plain().ends_with(": spamming invite links"), "{:?}", ban.line);
}

/// Changes an app from before reasons made (a kick, a ban, a timeout)
/// read, verify and apply here as they did, and log with no reason; and
/// this build, writing them again, writes what that build wrote.
#[test]
fn changes_from_before_reasons_still_read_and_verify() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!("../fixtures/moderation_before_reasons.json")).unwrap();
    let mut cur: Manifest = serde_json::from_value(fixture["parent"].clone()).unwrap();
    assert_eq!(cur.id, guild_core::delta::genesis_id(&cur), "the snapshot's id, as that build made it");
    let mut kinds = vec![];
    for ev in fixture["events"].as_array().unwrap() {
        let parsed: ControlEvent = serde_json::from_value(ev.clone()).unwrap();
        let ControlEvent::Delta { delta } = parsed.clone() else { panic!("a delta") };
        assert_eq!(delta.reason, None);
        assert_eq!(delta.id, delta.chain_id(), "v{} verifies", delta.version);
        assert_eq!(serde_json::to_value(&parsed).unwrap(), *ev, "written back as that build wrote it");
        // Through the older build's type too: the same bytes.
        let old: old::ControlEvent = serde_json::from_value(ev.clone()).unwrap();
        assert_eq!(serde_json::to_vec(&old).unwrap(), serde_json::to_vec(&parsed).unwrap());
        let next = guild_core::delta::apply(&cur, &delta);
        cur.validate_update(&next, &delta.updated_by).unwrap();
        assert_eq!(next.reason.0, None);
        for r in guild_core::audit::describe(&cur, &next, &|a| a.0.clone()) {
            assert!(r.reason.is_empty());
            kinds.push(r.kind);
        }
        cur = next;
    }
    assert_eq!(kinds, ["member_kick", "member_ban", "member_timeout"]);
}

/// Respecting what fits in a Signal group: a control message is chunks of
/// at most 1500 characters, up to 16 inline. The longest reason, of
/// characters that pack worst, still makes a kick a couple of them.
#[test]
fn the_longest_reason_keeps_a_change_small() {
    let (owner, linus) = (Aci::new("owner"), Aci::new("linus"));
    let mut base = Manifest::new("S", owner.clone(), GroupRef { id: GroupId([1; 32]), master_key: None });
    base.members.insert(linus.clone(), Member::default());
    base.id = guild_core::delta::genesis_id(&base);
    // 600 different four-byte characters (more than the limit), in a
    // scrambled order, so deflate finds little to share.
    let worst: String = (0..600u32).map(|i| char::from_u32(0x1F300 + (i * 37) % 600).unwrap()).collect();
    let mut next = base.next_version(&owner);
    next.members.remove(&linus);
    next.removed.insert(linus.clone());
    next.reason = guild_core::mod_reason::ChangeReason(guild_core::mod_reason::clean(&worst));
    let d = guild_core::delta::diff(&base, &next);
    assert_eq!(d.reason.as_ref().map(|r| r.chars().count()), Some(guild_core::mod_reason::MAX_CHARS));
    let bodies = control::encode(&ControlEvent::Delta { delta: d.clone() });
    assert!(bodies.iter().all(|b| b.chars().count() <= control::PREFIX.chars().count() + 20 + control::CHUNK_CHARS));
    let plain = control::encode(&ControlEvent::Delta { delta: guild_core::delta::diff(&base, &Manifest { reason: Default::default(), ..next }) });
    assert!(bodies.len() <= plain.len() + 2 && bodies.len() < control::INLINE_MAX_CHUNKS, "{} chunks", bodies.len());
}
