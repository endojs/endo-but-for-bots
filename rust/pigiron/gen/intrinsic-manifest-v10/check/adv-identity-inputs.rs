#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v10::intrinsic;

// check: INTRINSIC-V10-ID-1
#[test]
fn identity_lookup_rejects_noncanonical_names() -> Result<(), &'static str> {
    for input in [
        "Boolean ",
        "::Boolean",
        "Number.parseInt",
        "BOolean",
        "NUmber",
        "",
        "B",
    ] {
        if intrinsic(input).is_some() {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
