#![forbid(unsafe_code)]

use std::collections::HashMap;

use pigiron_intrinsic_manifest_v29 as previous;
use pigiron_intrinsic_manifest_v30 as current;

// Exhaust single edits over ASCII and selected UTF-16 code-unit boundaries.
// Intrinsic lookup checks only spellings that can reach its Rust &str API.
fn exact_neighbors(name: &str, mut satisfies: impl FnMut(&[u16]) -> bool) -> bool {
    let alphabet = (0..=0x7f).chain([
        0x0080, 0x00a0, 0x0100, 0x200c, 0x2028, 0xd7ff, 0xd800, 0xdbff, 0xdc00, 0xdfff, 0xe000,
        0xfffd, 0xfeff, 0xffff,
    ]);
    let units: Vec<_> = name.encode_utf16().collect();
    let mut edited = units.clone();
    for (index, &unit) in units.iter().enumerate() {
        edited.remove(index);
        if !satisfies(&edited) {
            return false;
        }
        edited.insert(index, unit);
        for replacement in alphabet.clone() {
            edited[index] = replacement;
            if !satisfies(&edited) {
                return false;
            }
        }
        edited[index] = unit;
    }
    for index in 0..=units.len() {
        edited.insert(index, 0);
        for insertion in alphabet.clone() {
            edited[index] = insertion;
            if !satisfies(&edited) {
                return false;
            }
        }
        edited.remove(index);
    }
    true
}

// check: INTRINSIC-OBJENUM-ID-1
#[test]
fn intrinsic_lookup_matches_inventory_among_single_edits() -> Result<(), &'static str> {
    let inventory: HashMap<_, _> = current::objects()
        .iter()
        .map(|&id| (id.name(), id))
        .collect();
    for &name in inventory.keys() {
        if !exact_neighbors(name, |edited| {
            let Ok(spelling) = String::from_utf16(edited) else {
                return true;
            };
            current::intrinsic(&spelling) == inventory.get(spelling.as_str()).copied()
        }) {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-QUERY-1
#[test]
fn own_string_matches_own_rows_among_single_edits() -> Result<(), &'static str> {
    for &owner in current::objects() {
        let names: Vec<_> = current::object(owner)
            .own
            .iter()
            .filter_map(|row| match row.key {
                current::Key::String(name) => Some((name, row)),
                current::Key::Symbol(_) => None,
            })
            .collect();
        let rows: HashMap<Vec<_>, _> = names
            .iter()
            .map(|&(name, row)| (name.encode_utf16().collect(), row))
            .collect();
        for (name, _) in names {
            if !exact_neighbors(name, |edited| {
                current::own_string(owner, edited) == rows.get(edited).copied()
            }) {
                return Err("specgraph assertion");
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-PROTECT-1
#[test]
fn protection_matches_predecessor_among_single_edits() -> Result<(), &'static str> {
    for name in previous::initial_globals()
        .iter()
        .map(|recipe| recipe.name)
        .chain([
            "Function",
            "Proxy",
            "eval",
            "Object.entries",
            "Object.values",
            "entries",
            "values",
        ])
    {
        if !exact_neighbors(name, |edited| {
            current::is_protected(edited) == previous::is_protected(edited)
        }) {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
