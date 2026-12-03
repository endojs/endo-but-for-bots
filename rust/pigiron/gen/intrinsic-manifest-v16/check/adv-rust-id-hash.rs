#![forbid(unsafe_code)]

use std::collections::HashSet;

use pigiron_intrinsic_manifest_v15 as previous;
use pigiron_intrinsic_manifest_v16 as manifest;

// check: INTRINSIC-V16-ID-1
#[test]
fn canonical_identities_work_as_hash_keys() -> Result<(), &'static str> {
    let identities: HashSet<_> = manifest::objects().iter().copied().collect();
    if identities.len() != manifest::objects().len() {
        return Err("specgraph assertion");
    }
    for &id in previous::objects() {
        if !identities.contains(&manifest::Id::from_v15(id)) {
            return Err("specgraph assertion");
        }
    }
    for name in ["Reflect.apply", "Reflect.construct"] {
        if !manifest::intrinsic(name).is_some_and(|id| identities.contains(&id)) {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
