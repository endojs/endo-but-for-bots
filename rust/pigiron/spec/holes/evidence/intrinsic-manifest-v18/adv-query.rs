#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v18 as v18;
use v18::Id;

const FUNCTIONS: &[(&str, f64, &str)] = &[
    ("RegExp", 2.0, "RegExp"),
    ("RegExp.get [@@species]", 0.0, "get [Symbol.species]"),
    ("RegExp.prototype.exec", 1.0, "exec"),
    ("RegExp.prototype.get dotAll", 0.0, "get dotAll"),
    ("RegExp.prototype.get flags", 0.0, "get flags"),
    ("RegExp.prototype.get global", 0.0, "get global"),
    ("RegExp.prototype.get hasIndices", 0.0, "get hasIndices"),
    ("RegExp.prototype.get ignoreCase", 0.0, "get ignoreCase"),
    ("RegExp.prototype.get multiline", 0.0, "get multiline"),
    ("RegExp.prototype.get source", 0.0, "get source"),
    ("RegExp.prototype.get sticky", 0.0, "get sticky"),
    ("RegExp.prototype.get unicode", 0.0, "get unicode"),
    ("RegExp.prototype.get unicodeSets", 0.0, "get unicodeSets"),
    ("RegExp.prototype.test", 1.0, "test"),
    ("RegExp.prototype.toString", 0.0, "toString"),
];

const PROTOTYPE_EDGES: &[(&str, &str, bool)] = &[
    ("constructor", "RegExp", false),
    ("exec", "RegExp.prototype.exec", false),
    ("dotAll", "RegExp.prototype.get dotAll", true),
    ("flags", "RegExp.prototype.get flags", true),
    ("global", "RegExp.prototype.get global", true),
    ("hasIndices", "RegExp.prototype.get hasIndices", true),
    ("ignoreCase", "RegExp.prototype.get ignoreCase", true),
    ("multiline", "RegExp.prototype.get multiline", true),
    ("source", "RegExp.prototype.get source", true),
    ("sticky", "RegExp.prototype.get sticky", true),
    ("test", "RegExp.prototype.test", false),
    ("toString", "RegExp.prototype.toString", false),
    ("unicode", "RegExp.prototype.get unicode", true),
    ("unicodeSets", "RegExp.prototype.get unicodeSets", true),
];

fn require(verdict: bool) -> Result<(), &'static str> {
    if verdict {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn intrinsic(name: &str) -> Result<Id, &'static str> {
    v18::intrinsic(name).ok_or("specgraph assertion")
}

fn u16s(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

// check: INTRINSIC-V18-ID-1
#[test]
fn exact_spacing_inside_canonical_ids() -> Result<(), &'static str> {
    for &(name, _, _) in FUNCTIONS {
        if name.contains(' ') {
            require(v18::intrinsic(&name.replacen(' ', "  ", 1)).is_none())?;
            require(v18::intrinsic(&name.replacen(' ', "\t", 1)).is_none())?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V18-SHAPE-1
#[test]
fn own_queries_compare_full_utf16_units() -> Result<(), &'static str> {
    let prototype = intrinsic("RegExp.prototype")?;
    for &(name, _, _) in PROTOTYPE_EDGES {
        let units = u16s(name);
        let mut high_byte = units.clone();
        high_byte[0] |= 0x0100;
        let mut embedded_nul = units.clone();
        embedded_nul.insert(1, 0);
        let mut suffix_space = units;
        suffix_space.push(0x20);
        for query in [high_byte, embedded_nul, suffix_space] {
            require(v18::own_string(prototype, &query).is_none())?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V18-GLOBALS-1
#[test]
fn protection_compares_full_utf16_units() -> Result<(), &'static str> {
    let mut lookalike = u16s("RegExp");
    lookalike[0] |= 0x0100;
    require(!v18::is_protected(&lookalike))?;
    require(!v18::is_protected(&u16s("RegExp ")))
}
