#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v20 as manifest;

// check: INTRINSIC-STRCCA-ID-1
#[test]
fn reserved_names_without_initial_recipes_are_still_protected() -> Result<(), &'static str> {
    for name in ["eval", "Function"] {
        let units: Vec<_> = name.encode_utf16().collect();
        if manifest::initial_globals().iter().any(|row| row.name == name) {
            return Err("unexpected initial recipe for reserved name");
        }
        if !manifest::is_protected(&units) {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
