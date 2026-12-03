#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v22 as v22;

// check: INTRINSIC-TA-SET-API-1
#[test]
fn own_string_lookup_does_not_trim_whitespace() -> Result<(), &'static str> {
    let method = v22::intrinsic("TypedArray.prototype.set").ok_or("specgraph assertion")?;
    for key in [" length", "name\u{a0}"] {
        let key: Vec<_> = key.encode_utf16().collect();
        if v22::own_string(method, &key).is_some() {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
