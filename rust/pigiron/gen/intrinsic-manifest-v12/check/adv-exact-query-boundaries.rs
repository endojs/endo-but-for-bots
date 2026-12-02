#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v12::{
    Key, intrinsic, is_protected, object, objects, own_string, own_symbol, symbol, symbols,
};

fn units(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

// check: INTRINSIC-V12-ID-1
#[test]
fn reject_unregistered_canonical_spellings() -> Result<(), &'static str> {
    for exact in ["Function.prototype", "Set.prototype.union"] {
        let mut embedded_nul = exact.to_owned();
        embedded_nul.insert(exact.find('.').ok_or("expected qualified name")?, '\0');
        if intrinsic(&embedded_nul).is_some() || intrinsic(&format!("{exact}\u{feff}")).is_some() {
            return Err("specgraph assertion");
        }
    }
    for alias in ["FunctionPrototype", "Set.prototype.@@iterator"] {
        if intrinsic(alias).is_some() {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// check: INTRINSIC-V12-SHAPE-1
#[test]
fn exact_own_string_code_units() -> Result<(), &'static str> {
    let set = intrinsic("Set.prototype").ok_or("missing Set.prototype")?;
    for (query, found) in [
        (units("union"), true),
        (units("\tunion"), false),
        (units("union\u{ffff}"), false),
        (units("\u{0175}nion"), false),
    ] {
        if own_string(set, &query).is_some() != found {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// check: INTRINSIC-V12-SHAPE-1
#[test]
fn lookups_do_not_walk_prototypes() -> Result<(), &'static str> {
    for &id in objects() {
        let own = object(id).own;
        if let Some(parent) = object(id).prototype {
            for inherited in object(parent).own {
                if own.iter().any(|entry| entry.key == inherited.key) {
                    continue;
                }
                let unexpected = match inherited.key {
                    Key::String(name) => own_string(id, &units(name)),
                    Key::Symbol(symbol) => own_symbol(id, symbol),
                };
                if unexpected.is_some() {
                    return Err("specgraph assertion");
                }
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V12-GLOBALS-1
#[test]
fn protected_lookup_excludes_non_global_intrinsic_names() -> Result<(), &'static str> {
    for name in [
        "Set.prototype",
        "Set.prototype.values",
        "Function.prototype",
    ] {
        if is_protected(&units(name)) {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// check: INTRINSIC-V12-SHAPE-1
#[test]
fn reject_symbol_spellings_with_trailing_bom() -> Result<(), &'static str> {
    for &id in symbols() {
        if symbol(&format!("{}\u{feff}", id.name())).is_some() {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
