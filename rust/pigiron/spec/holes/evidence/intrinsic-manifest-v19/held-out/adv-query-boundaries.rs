#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v18 as previous;
use pigiron_intrinsic_manifest_v19 as manifest;

const ASSERTION: &str = "specgraph assertion";

fn require(condition: bool) -> Result<(), &'static str> {
    condition.then_some(()).ok_or(ASSERTION)
}

// check: INTRINSIC-STRING-SHAPE-1
#[test]
fn canonical_method_ids_are_not_protected_globals() -> Result<(), &'static str> {
    for name in [
        "String.fromCharCode",
        "String.prototype.slice",
        "String.prototype[@@iterator]",
        "Map.prototype.entries",
        "Set.prototype.values",
    ] {
        let units: Vec<_> = name.encode_utf16().collect();
        require(!previous::is_protected(&units))?;
        require(!manifest::is_protected(&units))?;
    }
    Ok(())
}

// check: INTRINSIC-STRING-SHAPE-1
#[test]
fn utf16_queries_consume_units_after_nul() -> Result<(), &'static str> {
    for (name, key) in [
        ("String", "fromCharCode"),
        ("String.prototype", "slice"),
        ("String.prototype", "toString"),
    ] {
        let id = manifest::intrinsic(name).ok_or(ASSERTION)?;
        let key_units: Vec<_> = key.encode_utf16().collect();
        require(manifest::own_string(id, &key_units).is_some())?;
        for suffix in [[0, u16::from(b'x')], [0, 0xd800]] {
            let query: Vec<_> = key_units.iter().copied().chain(suffix).collect();
            require(manifest::own_string(id, &query).is_none())?;
        }
    }
    for name in ["String", "RegExp", "eval"] {
        let units: Vec<_> = name.encode_utf16().collect();
        require(manifest::is_protected(&units))?;
        for suffix in [[0, u16::from(b'x')], [0, 0xd800]] {
            let query: Vec<_> = units.iter().copied().chain(suffix).collect();
            require(!manifest::is_protected(&query))?;
        }
    }
    Ok(())
}

// check: INTRINSIC-STRING-SHAPE-1
#[test]
fn utf16_queries_reject_trailing_bom() -> Result<(), &'static str> {
    for (name, key) in [("String", "fromCharCode"), ("String.prototype", "slice")] {
        let id = manifest::intrinsic(name).ok_or(ASSERTION)?;
        let query: Vec<_> = key.encode_utf16().chain([0xfeff]).collect();
        require(manifest::own_string(id, &query).is_none())?;
    }
    for name in ["String", "RegExp", "eval"] {
        let query: Vec<_> = name.encode_utf16().chain([0xfeff]).collect();
        require(!manifest::is_protected(&query))?;
    }
    Ok(())
}
