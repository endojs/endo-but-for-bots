#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v19 as previous;
use pigiron_intrinsic_manifest_v20 as current;

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

// check: INTRINSIC-STRCCA-API-1
#[test]
fn canonical_names_reject_whitespace_and_alternate_spellings() -> Result<(), &'static str> {
    for name in previous::objects()
        .iter()
        .map(|id| id.name())
        .chain(["String.prototype.charCodeAt"])
    {
        for alias in [
            format!(" {name}"),
            format!("{name}\t"),
            format!("\u{00a0}{name}"),
            format!("{name}."),
            format!("%{name}%"),
            format!("globalThis.{name}"),
        ] {
            if current::intrinsic(&alias).is_some() {
                return Err("specgraph assertion");
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-STRCCA-API-1
#[test]
fn retained_own_keys_reject_normalized_and_symbol_spellings() -> Result<(), &'static str> {
    for prior in previous::objects().iter().copied() {
        let id = current::Id::from_v19(prior);
        for row in previous::object(prior).own {
            match row.key {
                previous::Key::String(name) => {
                    let exact = units(name);
                    for alias in [
                        [exact.clone(), vec![0]].concat(),
                        [vec![0xd800], exact.clone()].concat(),
                        [exact.clone(), vec![0xdfff]].concat(),
                        units(&format!(" {name}")),
                        units(&format!("{name}\t")),
                        units(&name.to_ascii_lowercase()),
                        units(&name.to_ascii_uppercase()),
                    ] {
                        let expected = previous::own_string(prior, &alias).map(|row| row.key);
                        let actual = current::own_string(id, &alias).map(|row| row.key);
                        if actual != expected {
                            return Err("specgraph assertion");
                        }
                    }
                }
                previous::Key::Symbol(symbol) => {
                    for alias in [units(symbol.name()), units(&format!("@@{}", symbol.name()))] {
                        let expected = previous::own_string(prior, &alias).map(|row| row.key);
                        let actual = current::own_string(id, &alias).map(|row| row.key);
                        if actual != expected {
                            return Err("specgraph assertion");
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-STRCCA-ID-1, INTRINSIC-STRCCA-API-1
#[test]
fn protected_and_symbol_names_retain_exact_predecessor_queries() -> Result<(), &'static str> {
    for row in previous::initial_globals() {
        for alias in [
            units(&format!(" {}", row.name)),
            units(&format!("{}\0", row.name)),
            units(&format!("\u{feff}{}", row.name)),
        ] {
            if current::is_protected(&alias) != previous::is_protected(&alias) {
                return Err("specgraph assertion");
            }
        }
    }
    for symbol in previous::symbols() {
        let name = symbol.name();
        for alias in [
            format!(" {name}"),
            format!("{name}\t"),
            format!("{name}\0"),
            name.to_ascii_uppercase(),
        ] {
            if current::symbol(&alias) != previous::symbol(&alias) {
                return Err("specgraph assertion");
            }
        }
    }
    Ok(())
}
