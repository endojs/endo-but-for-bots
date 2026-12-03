#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v19 as manifest;

const ASSERTION: &str = "specgraph assertion";

fn require(condition: bool) -> Result<(), &'static str> {
    condition.then_some(()).ok_or(ASSERTION)
}

// check: INTRINSIC-STRING-ID-1
#[test]
fn canonical_lookup_keeps_all_boundary_bytes() -> Result<(), &'static str> {
    for name in [
        "String.fromCharCode",
        "String.prototype.slice",
        "String.prototype[@@iterator]",
        "Map.prototype.entries",
        "Set.prototype.values",
    ] {
        require(manifest::intrinsic(name).is_some())?;
        for boundary in [
            '\t', '\n', '\r', '\u{000b}', '\u{000c}', '\u{0085}', '\u{00a0}', '\u{2003}',
            '\u{2028}', '\u{2029}', '\u{3000}', '\u{feff}',
        ] {
            for query in [format!("{boundary}{name}"), format!("{name}{boundary}")] {
                require(manifest::intrinsic(&query).is_none())?;
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-STRING-ID-1
#[test]
fn retained_iterator_aliases_are_not_canonical() -> Result<(), &'static str> {
    for name in [
        "Array.prototype[@@iterator]",
        "Map.prototype[@@iterator]",
        "Set.prototype[@@iterator]",
        "String.prototype.[@@iterator]",
        "String.prototype[Symbol.iterator]",
        "String.prototype.iterator",
    ] {
        require(manifest::intrinsic(name).is_none())?;
    }
    Ok(())
}
