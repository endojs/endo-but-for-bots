#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v3 as v3;
use v3::Key;

const ASSERTION: &str = "specgraph assertion";

fn padded(name: &str) -> [String; 4] {
    [
        format!("{name} "),
        format!(" {name}"),
        format!("{name}\u{feff}"),
        format!("\u{feff}{name}"),
    ]
}

fn proper_prefixes(name: &str) -> impl Iterator<Item = &str> {
    name.char_indices().skip(1).map(|(end, _)| &name[..end])
}

fn utf16(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

// check: INTRINSIC-V3-ID-1
#[test]
fn intrinsic_lookup_rejects_padding_and_unlisted_prefixes() -> Result<(), &'static str> {
    for id in v3::objects() {
        let name = id.name();
        if padded(name)
            .iter()
            .any(|query| v3::intrinsic(query).is_some())
        {
            return Err(ASSERTION);
        }
        for prefix in proper_prefixes(name) {
            if !v3::objects()
                .iter()
                .any(|candidate| candidate.name() == prefix)
                && v3::intrinsic(prefix).is_some()
            {
                return Err(ASSERTION);
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V3-SHAPE-1
#[test]
fn own_lookup_keeps_string_and_symbol_namespaces_distinct() -> Result<(), &'static str> {
    for &owner in v3::objects() {
        let own = v3::object(owner).own;
        for descriptor in own {
            match descriptor.key {
                Key::String(name) => {
                    for query in padded(name)
                        .iter()
                        .map(String::as_str)
                        .chain(proper_prefixes(name))
                    {
                        let expected = own
                            .iter()
                            .find(|entry| matches!(entry.key, Key::String(key) if key == query));
                        if v3::own_string(owner, &utf16(query)) != expected {
                            return Err(ASSERTION);
                        }
                    }
                }
                Key::Symbol(symbol) => {
                    let name = symbol.name();
                    let expected = own.iter().find(|entry| entry.key == Key::String(name));
                    if v3::own_string(owner, &utf16(name)) != expected {
                        return Err(ASSERTION);
                    }
                }
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V3-GLOBALS-1
#[test]
fn well_known_symbol_lookup_rejects_unlisted_spellings() -> Result<(), &'static str> {
    if v3::symbol("").is_some() {
        return Err(ASSERTION);
    }
    for &symbol in v3::symbols() {
        let name = symbol.name();
        for query in padded(name).into_iter().chain([format!("Symbol.{name}")]) {
            if v3::symbol(&query).is_some() {
                return Err(ASSERTION);
            }
        }
        for prefix in proper_prefixes(name) {
            let expected = v3::symbols().iter().copied().find(|id| id.name() == prefix);
            if v3::symbol(prefix) != expected {
                return Err(ASSERTION);
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V3-GLOBALS-1
#[test]
fn protection_rejects_padding_and_legacy_aliases() -> Result<(), &'static str> {
    let names: Vec<_> = v3::initial_globals()
        .iter()
        .map(|global| global.name)
        .chain(["eval", "Function"])
        .collect();
    for query in ["constructor", "global", "globalObject"] {
        if v3::is_protected(&utf16(query)) {
            return Err(ASSERTION);
        }
    }
    for name in &names {
        for query in padded(name)
            .iter()
            .map(String::as_str)
            .chain(proper_prefixes(name))
        {
            if v3::is_protected(&utf16(query)) != names.contains(&query) {
                return Err(ASSERTION);
            }
        }
    }
    Ok(())
}
