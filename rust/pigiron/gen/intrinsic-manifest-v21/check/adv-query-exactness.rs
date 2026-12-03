#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v21 as manifest;

fn verdict(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

// check: INTRINSIC-ARRCB-API-1
#[test]
fn canonical_lookup_rejects_compatibility_width_aliases() -> Result<(), &'static str> {
    let canonical = "Array.prototype.every";
    let replacement = "Ａrray.prototype.every";
    verdict(manifest::intrinsic(canonical).is_some())?;
    verdict(manifest::intrinsic(replacement).is_none())
}

// check: INTRINSIC-ARRCB-API-1
#[test]
fn own_string_rejects_units_with_matching_low_bytes() -> Result<(), &'static str> {
    let owner = manifest::intrinsic("Array.prototype").ok_or("specgraph assertion")?;
    let exact: Vec<_> = "filter".encode_utf16().collect();
    verdict(manifest::own_string(owner, &exact).is_some())?;
    for high_byte in [0x0100, 0xd800, 0xdc00, 0xff00] {
        for index in 0..exact.len() {
            let mut alias = exact.clone();
            alias[index] |= high_byte;
            verdict(manifest::own_string(owner, &alias).is_none())?;
        }
    }
    Ok(())
}

// check: INTRINSIC-ARRCB-ID-1
#[test]
fn protected_queries_reject_units_with_matching_low_bytes() -> Result<(), &'static str> {
    let exact: Vec<_> = "eval".encode_utf16().collect();
    verdict(manifest::is_protected(&exact))?;
    for high_byte in [0x0100, 0xd800, 0xdc00, 0xff00] {
        for index in 0..exact.len() {
            let mut alias = exact.clone();
            alias[index] |= high_byte;
            verdict(!manifest::is_protected(&alias))?;
        }
    }
    Ok(())
}
