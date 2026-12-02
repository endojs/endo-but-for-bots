#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v10::symbol;

// check: INTRINSIC-V10-GLOBALS-1
#[test]
fn symbol_lookup_rejects_noncanonical_names() -> Result<(), &'static str> {
    for input in ["iterator.", "Symbol.iterator", "@@iterator"] {
        if symbol(input).is_some() {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
