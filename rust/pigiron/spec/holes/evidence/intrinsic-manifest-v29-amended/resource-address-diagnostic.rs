#![forbid(unsafe_code)]

use std::collections::HashSet;

use pigiron_intrinsic_manifest_v29 as manifest;

// check: INTRINSIC-PROXY-QUERY-1
#[test]
fn diagnostic_repeated_lookup_record_addresses() -> Result<(), &'static str> {
    let object_id = manifest::intrinsic("Object").ok_or("missing canonical Object")?;
    let baseline = manifest::object(object_id);
    let mut retained_addresses: HashSet<_> = [std::ptr::from_ref(baseline)].into();
    for _ in 0..1024 {
        let next = manifest::object(object_id);
        if next != baseline {
            return Err("diagnostic records differ in content");
        }
        retained_addresses.insert(std::ptr::from_ref(next));
    }
    if retained_addresses.len() == 1 {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}
