#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v30 as current;

// check: INTRINSIC-OBJENUM-ID-1
#[test]
fn profile_is_usable_as_a_rust_constant_pattern() -> Result<(), &'static str> {
    if !matches!("locked-realm-bootstrap-v30", current::PROFILE) {
        return Err("specgraph assertion");
    }
    Ok(())
}
