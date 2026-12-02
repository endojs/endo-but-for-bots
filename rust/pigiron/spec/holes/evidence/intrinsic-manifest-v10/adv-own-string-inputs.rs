#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v10::{intrinsic, own_string};

// check: INTRINSIC-V10-SHAPE-1
#[test]
fn own_string_lookup_rejects_noncanonical_code_units_and_aliases() -> Result<(), &'static str> {
    let id = intrinsic("Number").ok_or("canonical Number identity missing")?;
    let malformed = std::iter::once(0xdfff)
        .chain("MAX_VALUE".encode_utf16())
        .collect::<Vec<_>>();
    for input in [
        "MAX_VALUE\t".encode_utf16().collect::<Vec<_>>(),
        malformed,
        "MAX_DOUBLE".encode_utf16().collect(),
    ] {
        if own_string(id, &input).is_some() {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
