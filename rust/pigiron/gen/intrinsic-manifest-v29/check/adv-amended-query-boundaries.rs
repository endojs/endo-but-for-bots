#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v28 as before;
use pigiron_intrinsic_manifest_v29 as manifest;

const ASSERTION: &str = "specgraph assertion";

// check: INTRINSIC-PROXY-GLOBALS-1
#[test]
fn protection_matches_frozen_delta_on_near_misses() -> Result<(), &'static str> {
    for unit in 0..=u16::MAX {
        if manifest::is_protected(&[unit]) != before::is_protected(&[unit]) {
            return Err(ASSERTION);
        }
    }
    for input in [
        "Proxy\u{feff}",
        "\u{200b}Proxy",
        "Proxy\u{200b}",
        "\u{a0}Proxy",
        "Proxy\u{a0}",
        "\rProxy",
        "Proxy\r",
        "\tProxy",
        "Proxy\t",
        " Proxy",
        "Proxy ",
        "Object.assign",
        "Object.isSealed",
        "Object.seal",
        "__proto__",
        "revoke",
        "Reflect.set",
        "Prototype",
        "Proxy.prototype",
        "Pr\0oxy",
    ] {
        let units: Vec<_> = input.encode_utf16().collect();
        if manifest::is_protected(&units) != before::is_protected(&units) {
            return Err(ASSERTION);
        }
    }
    for units in [
        &[80, 114, 111, 120, 121, 0xd800][..],
        &[80, 114, 0xdfff, 111, 120, 121],
    ] {
        if manifest::is_protected(units) != before::is_protected(units) {
            return Err(ASSERTION);
        }
    }
    Ok(())
}

// check: INTRINSIC-PROXY-QUERY-1
#[test]
fn identity_lookup_rejects_partial_casing_and_suffix_bom() -> Result<(), &'static str> {
    for input in [
        "Proxy\u{feff}",
        "\tProxy",
        "object.issealed",
        "object.assign",
        "Object.issealed",
        "object.seal",
        "reflect.get",
        "Proxy.Revocable",
        "proxy.revocable",
        "Map\0",
    ] {
        if manifest::intrinsic(input) != before::intrinsic(input).map(manifest::Id::from_v28) {
            return Err(ASSERTION);
        }
    }
    Ok(())
}

// check: INTRINSIC-PROXY-QUERY-1
#[test]
fn descriptor_lookup_uses_exact_units_and_requested_owner() -> Result<(), &'static str> {
    for (owner, key) in [
        ("Object", "Assign"),
        ("Object", "isSealed\u{feff}"),
        ("Object", "\tseal"),
        ("Object", "seal\u{200b}"),
        ("Object", "assign\0junk"),
        ("Proxy", "Revocable"),
        ("Reflect", "getPrototypeof"),
        ("String.prototype", "toString\u{feff}"),
        ("Object.prototype", "\u{feff}constructor"),
        ("Proxy.revocable", "Name"),
        ("Number", "freeze"),
        ("Proxy", "bind"),
        ("String", "isArray"),
    ] {
        let id = manifest::intrinsic(owner).ok_or(ASSERTION)?;
        let units: Vec<_> = key.encode_utf16().collect();
        if manifest::own_string(id, &units).is_some() {
            return Err(ASSERTION);
        }
    }
    Ok(())
}
