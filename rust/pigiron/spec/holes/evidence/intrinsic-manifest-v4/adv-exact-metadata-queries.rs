#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v3 as v3;
use pigiron_intrinsic_manifest_v4::{self as v4, Key};

const ADDED: [&str; 3] = [
    "String.prototype[@@iterator]",
    "StringIteratorPrototype",
    "StringIteratorPrototype.next",
];

fn verdict(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn key_variants(name: &str) -> Vec<Vec<u16>> {
    let units: Vec<_> = name.encode_utf16().collect();
    let mut variants = vec![vec![], vec![0xdc00], vec![0xd800]];
    for unit in [0, 0xfeff, 0xd800, 0xdc00, u16::from(b' '), u16::from(b'\t')] {
        let mut prefixed = vec![unit];
        prefixed.extend(&units);
        let mut suffixed = units.clone();
        suffixed.push(unit);
        variants.extend([prefixed, suffixed]);
    }
    let mut high_byte = units.clone();
    high_byte[0] |= 0x100;
    variants.push(high_byte);
    let mut alternate_case = units;
    if (b'A'..=b'Z').contains(&(alternate_case[0] as u8))
        || (b'a'..=b'z').contains(&(alternate_case[0] as u8))
    {
        alternate_case[0] ^= 0x20;
        variants.push(alternate_case);
    }
    variants
}

// check: INTRINSIC-V4-ID-1
#[test]
fn intrinsic_metadata_rejects_noncanonical_utf8_names() -> Result<(), &'static str> {
    for name in ADDED {
        verdict(v3::intrinsic(name).is_none())?;
    }
    for id in v4::objects() {
        let name = id.name();
        let lower = name.to_ascii_lowercase();
        for alternate in [
            format!("{name}\t"),
            format!("{name}\u{feff}"),
            format!("{name}\u{a0}"),
            format!("\u{2003}{name}"),
            name.replace('.', "．"),
            lower,
        ] {
            let expected = v4::objects()
                .iter()
                .copied()
                .find(|id| id.name() == alternate);
            verdict(v4::intrinsic(&alternate) == expected)?;
        }
    }
    verdict(v4::intrinsic("stringIteratorPrototype").is_none())
}

// check: INTRINSIC-V4-SHAPE-1
#[test]
fn string_metadata_queries_use_exact_own_keys() -> Result<(), &'static str> {
    for id in v4::objects().iter().copied() {
        let mut names = vec!["missing-own-property"];
        let mut row = v4::object(id);
        loop {
            names.extend(row.own.iter().map(|descriptor| match descriptor.key {
                Key::String(name) => name,
                Key::Symbol(symbol) => symbol.name(),
            }));
            match row.prototype {
                Some(parent) => row = v4::object(parent),
                None => break,
            }
        }
        for name in names {
            for query in std::iter::once(name.encode_utf16().collect()).chain(key_variants(name)) {
                let expected = v4::object(id)
                    .own
                    .iter()
                    .find(|descriptor| match descriptor.key {
                        Key::String(name) => name.encode_utf16().eq(query.iter().copied()),
                        Key::Symbol(_) => false,
                    });
                verdict(v4::own_string(id, &query) == expected)?;
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V4-SHAPE-1
#[test]
fn symbol_metadata_queries_use_exact_own_keys() -> Result<(), &'static str> {
    for id in v4::objects().iter().copied() {
        for key in v3::symbols().iter().copied() {
            let expected = v4::object(id)
                .own
                .iter()
                .find(|descriptor| descriptor.key == Key::Symbol(key));
            verdict(v4::own_symbol(id, key) == expected)?;
        }
    }
    Ok(())
}

// check: INTRINSIC-V4-GLOBALS-1
#[test]
fn exact_protection_and_symbol_names_match_v3() -> Result<(), &'static str> {
    let ordinary_name: Vec<_> = "StringIterator".encode_utf16().collect();
    verdict(!v4::is_protected(&ordinary_name) && !v3::is_protected(&ordinary_name))?;
    for name in v3::initial_globals()
        .iter()
        .map(|entry| entry.name)
        .chain(["eval", "Function"])
    {
        for query in key_variants(name) {
            verdict(v4::is_protected(&query) == v3::is_protected(&query))?;
        }
    }

    for key in v3::symbols() {
        let name = key.name();
        for alternate in [
            format!("@@{name}"),
            format!(" {name}"),
            format!("{name} "),
            format!("{name}\t"),
            format!("{name}\u{feff}"),
        ] {
            verdict(v4::symbol(&alternate) == v3::symbol(&alternate))?;
        }
    }
    Ok(())
}
