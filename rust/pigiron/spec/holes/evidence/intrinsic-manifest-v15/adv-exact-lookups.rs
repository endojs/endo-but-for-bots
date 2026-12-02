#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v14 as previous;
use pigiron_intrinsic_manifest_v15 as manifest;

const ASSERTION: &str = "specgraph assertion";

fn units(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

// check: INTRINSIC-V15-ID-1
#[test]
fn native_ids_reject_noncanonical_spellings() -> Result<(), &'static str> {
    for id in manifest::objects() {
        let name = id.name();
        let (head, tail) = name.split_at(1);
        for spelling in [
            format!(" {name}"),
            format!("{name}\t"),
            format!("{name}\u{feff}"),
            format!("\0{name}"),
            format!("{head}\0{tail}"),
            format!("%{name}%"),
        ] {
            if manifest::intrinsic(&spelling).is_some() {
                return Err(ASSERTION);
            }
        }
    }
    if manifest::intrinsic("TypedArray.prototype.@@iterator").is_some() {
        return Err(ASSERTION);
    }
    Ok(())
}

// check: INTRINSIC-V15-SHAPE-1
#[test]
fn own_strings_reject_whitespace_case_folding_and_symbol_spellings() -> Result<(), &'static str> {
    let typed =
        manifest::intrinsic("TypedArray.prototype").ok_or("missing typed array prototype")?;
    for spelling in [" Entries", "entries\t", "Entries", "KEYS", "@@toStringTag"] {
        if manifest::own_string(typed, &units(spelling)).is_some() {
            return Err(ASSERTION);
        }
    }
    Ok(())
}

// check: INTRINSIC-V15-SHAPE-1
#[test]
fn registered_symbol_names_reject_rendered_property_spellings() -> Result<(), &'static str> {
    for symbol in previous::symbols() {
        let name = symbol.name();
        for spelling in [
            format!("Symbol.{name}"),
            format!("@@{name}"),
            format!("{name} "),
        ] {
            if manifest::symbol(&spelling) != previous::symbol(&spelling) {
                return Err(ASSERTION);
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V15-SHAPE-1
#[test]
fn protected_names_preserve_the_predecessor_comparison() -> Result<(), &'static str> {
    let mut probes = vec!["__proto__".to_owned()];
    for global in previous::initial_globals() {
        probes.extend([
            format!(" {}", global.name),
            format!("{}\t", global.name),
            format!("{}.prototype", global.name),
        ]);
    }
    for spelling in probes {
        let name = units(&spelling);
        if manifest::is_protected(&name) != previous::is_protected(&name) {
            return Err(ASSERTION);
        }
    }
    Ok(())
}
