#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v10::is_protected;

// check: INTRINSIC-V10-GLOBALS-1
#[test]
fn protection_rejects_noncanonical_constructor_names() -> Result<(), &'static str> {
    for input in ["Number ", "Number.parseInt"] {
        if is_protected(&input.encode_utf16().collect::<Vec<_>>()) {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
