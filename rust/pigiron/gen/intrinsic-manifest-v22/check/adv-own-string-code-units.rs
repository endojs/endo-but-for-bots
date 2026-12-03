#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v22 as v22;

// check: INTRINSIC-TA-SET-API-1
#[test]
fn own_string_lookup_compares_whole_utf16_units() -> Result<(), &'static str> {
    let owner = v22::intrinsic("TypedArray.prototype").ok_or("specgraph assertion")?;
    for key in [[0x0173, 0x0065, 0x0074], [0xd873, 0x0065, 0x0074]] {
        if v22::own_string(owner, &key).is_some() {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
