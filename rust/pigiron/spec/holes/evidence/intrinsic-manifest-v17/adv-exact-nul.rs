#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v17::{Key, intrinsic, object, objects, own_string};

// check: INTRINSIC-V17-ID-1, INTRINSIC-V17-SHAPE-1
#[test]
fn trailing_nul_is_part_of_each_identity_and_own_string_query() -> Result<(), &'static str> {
    for &id in objects() {
        if intrinsic(&format!("{}\0", id.name())).is_some() {
            return Err("specgraph assertion");
        }
        for entry in object(id).own {
            if let Key::String(key) = entry.key {
                let terminated: Vec<_> = key.encode_utf16().chain([0]).collect();
                if own_string(id, &terminated).is_some() {
                    return Err("specgraph assertion");
                }
            }
        }
    }
    Ok(())
}
