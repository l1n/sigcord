//! Groups in common: see `guild_core::engine::in_common` and DESIGN.md,
//! Groups in common. The profile sheets, a 1:1 chat and the friend map's
//! card ask for it when they open; it's read from what the core already
//! holds, so it's quick and sends nothing.
//!
//! ```text
//! groups_in_common {member, request?, query?} →
//!   {servers: [{id, name, icon_emoji?, nickname?,
//!               channels: [{id, group, name, kind}],
//!               few_channels, more_channels?: "+9 more"}],
//!    groups: [{group, name}],
//!    few_servers, few_groups, show_all?: "Show all 71" (what a card
//!    draws: that many of each, then the row),
//!    search?: {placeholder, empty},
//!    summary: "1 server and 1 group in common",
//!    member_of?: "Member of Night Owls and Book Club",
//!    caution?: "Review requests carefully."}
//!   (request: the chat it's shown for is a message request; caution
//!   then comes when there's nothing in common, InCommon::caution;
//!   query: only the servers and groups it finds, InCommon::matching)
//! ```

use super::{parse_aci, Req};
use guild_core::Client;
use serde_json::Value;

pub(crate) fn handle(c: &Client, req: Req) -> anyhow::Result<Value> {
    Ok(match req {
        Req::GroupsInCommon { member, request, query } => {
            let mut ic = c.groups_in_common(&parse_aci(&member)?);
            let caution = ic.caution(request);
            if let Some(q) = query {
                ic = ic.matching(&q);
            }
            let mut v = serde_json::to_value(&ic)?;
            if let Some(caution) = caution {
                v["caution"] = caution.into();
            }
            v
        }
        _ => unreachable!("not a groups-in-common request"),
    })
}

#[cfg(test)]
mod tests {
    use crate::{call, next_change, start_session};
    use serde_json::{json, Value};
    use std::time::Duration;

    fn ok(h: u64, req: Value) -> Value {
        let out: Value = serde_json::from_str(&call(h, &req.to_string())).unwrap();
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    /// The demo's Ada shares Night Owls (its channels she's in) and Book
    /// Club with us; we share nothing with ourselves.
    #[test]
    fn the_demo_shares_a_server_and_a_group_with_ada() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let servers = ok(h, json!({"method": "servers"}));
        let sid = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].clone();
        let members = ok(h, json!({"method": "members", "server": sid}));
        let aci = |name: &str| {
            members["sections"].as_array().unwrap().iter().flat_map(|s| s["members"].as_array().unwrap().clone()).find(|m| m["name"] == name).unwrap()["aci"].clone()
        };
        let ada = ok(h, json!({"method": "groups_in_common", "member": aci("Ada")}));
        assert_eq!(ada["summary"], "1 server and 1 group in common", "{ada}");
        assert_eq!(ada["member_of"], "Member of Night Owls and Book Club");
        assert_eq!(ada["servers"][0]["id"], sid);
        let chans: Vec<&str> = ada["servers"][0]["channels"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
        assert!(chans.contains(&"general") && chans.contains(&"mod-chat") && !chans.contains(&"night-shift"), "{chans:?}");
        assert!(ada["groups"][0]["group"].as_str().is_some_and(|g| !g.is_empty()));
        // The whole list's search.
        let found = ok(h, json!({"method": "groups_in_common", "member": aci("Ada"), "query": "book", "request": true}));
        assert_eq!((found["servers"].as_array().unwrap().len(), found["groups"].as_array().unwrap().len()), (0, 1), "{found}");
        let none = ok(h, json!({"method": "groups_in_common", "member": aci("Ada"), "query": "zz", "request": true}));
        assert!(none["groups"] == json!([]) && none.get("caution").is_none(), "a search that finds nothing isn't nothing in common: {none}");
        // A request's caution, only with nothing in common.
        assert!(ada.get("caution").is_none());
        let asked = ok(h, json!({"method": "groups_in_common", "member": aci("Ada"), "request": true}));
        assert!(asked.get("caution").is_none(), "Ada shares a server with us: {asked}");
        let me = ok(h, json!({"method": "groups_in_common", "member": aci("You")}));
        assert_eq!(me["servers"], json!([]));
        assert_eq!(me["groups"], json!([]));
        assert!(me.get("member_of").is_none());
        let stranger = ok(h, json!({"method": "groups_in_common", "member": aci("You"), "request": true}));
        assert_eq!(stranger["caution"], "Review requests carefully.");
        let bad: Value = serde_json::from_str(&call(h, &json!({"method": "groups_in_common", "member": "not an id"}).to_string())).unwrap();
        assert!(bad.get("err").is_some());
        crate::stop(h);
    }
}
