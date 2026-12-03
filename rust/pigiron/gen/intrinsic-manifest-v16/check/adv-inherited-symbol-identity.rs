#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v15 as previous;
use pigiron_intrinsic_manifest_v16 as manifest;

const ASSERTION: &str = "specgraph assertion";

// check: INTRINSIC-V16-SHAPE-1
#[test]
fn inherited_symbol_names_are_exact() -> Result<(), &'static str> {
    for &id in previous::symbols() {
        let name = id.name();
        for spelling in [
            name.to_ascii_uppercase(),
            name.to_ascii_lowercase(),
            format!("Symbol.{name}"),
            format!(" {name} "),
        ] {
            if manifest::symbol(&spelling) != previous::symbol(&spelling) {
                return Err(ASSERTION);
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V16-SHAPE-1
#[test]
fn inherited_lookup_ignores_symbols_on_prototypes() -> Result<(), &'static str> {
    for &owner in previous::objects() {
        for &symbol in previous::symbols() {
            if manifest::own_symbol(manifest::Id::from_v15(owner), symbol).is_some()
                != previous::own_symbol(owner, symbol).is_some()
            {
                return Err(ASSERTION);
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V16-SHAPE-1
#[test]
fn protected_names_compare_all_utf16_bits() -> Result<(), &'static str> {
    for name in previous::initial_globals()
        .iter()
        .map(|recipe| recipe.name)
        .chain(["eval", "Function"])
    {
        let original: Vec<_> = name.encode_utf16().collect();
        for index in 0..original.len() {
            for high_bits in [0x0100, 0xd800, 0xdc00] {
                let mut altered = original.clone();
                altered[index] |= high_bits;
                if manifest::is_protected(&altered) != previous::is_protected(&altered) {
                    return Err(ASSERTION);
                }
            }
        }
    }
    Ok(())
}
