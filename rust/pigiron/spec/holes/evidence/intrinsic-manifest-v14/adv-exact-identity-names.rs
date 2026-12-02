#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v14 as manifest;

// check: INTRINSIC-V14-ID-1
#[test]
fn canonical_intrinsic_names_admit_no_alternate_spelling() -> Result<(), &'static str> {
    for (exact, alternate) in [
        ("Promise.allSettled", " Promise.allSettled"),
        ("Promise.any", "Promise.any()"),
        ("Promise.get [@@species]", "Promise.get [Symbol.species]"),
        ("Promise.any", "Promise\u{ff0e}any"),
    ] {
        manifest::intrinsic(exact).ok_or("missing canonical manifest identity")?;
        if manifest::intrinsic(alternate).is_some() {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
