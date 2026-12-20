//! A received snapshot judged against a base: `[base, next, author]` as JSON.
//! Whatever `validate_update` accepts must be well formed, must not change
//! ownership unless the owner sent it, and must not give a non-owner author
//! permissions they didn't hold. Planning must never panic.
#![no_main]
use guild_core::ids::Aci;
use guild_core::manifest::Manifest;
use guild_core::planner;
use libfuzzer_sys::fuzz_target;
use std::collections::HashMap;

fuzz_target!(|data: &[u8]| {
    let Ok((base, next, author)) = serde_json::from_slice::<(Manifest, Manifest, Aci)>(data) else { return };
    let _ = guild_core::delta::genesis_id(&base);
    assert!(!(base.supersedes(&next) && next.supersedes(&base)), "supersedes must be antisymmetric");
    if base.check_well_formed().is_err() {
        return;
    }
    if base.validate_update(&next, &author).is_ok() {
        next.check_well_formed().expect("accepted snapshot is well formed");
        if author != base.owner {
            assert_eq!(next.owner, base.owner, "non-owner changed ownership");
            let before = base.permissions_of(&author);
            let after = next.permissions_of(&author);
            assert!(before.contains(after), "{author:?} escalated from {before:?} to {after:?}");
        }
        let _ = planner::plan(&next, &HashMap::new(), &author);
    }
    let _ = planner::plan(&base, &HashMap::new(), &base.owner);
});
