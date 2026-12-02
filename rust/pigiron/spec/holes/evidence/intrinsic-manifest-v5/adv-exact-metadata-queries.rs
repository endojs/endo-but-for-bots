#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v4 as v4;
use pigiron_intrinsic_manifest_v5 as v5;

fn check(condition: bool) -> Result<(), &'static str> {
    if condition {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn spellings(name: &str) -> Vec<String> {
    let mut spellings = Vec::new();
    for extra in [
        "\0", " ", "\t", "\n", "\r", "\u{a0}", "\u{feff}", "\u{200b}",
    ] {
        spellings.extend([format!("{extra}{name}"), format!("{name}{extra}")]);
    }
    for (index, letter) in name.char_indices() {
        if letter.is_ascii_alphabetic() {
            let mut changed = name.to_owned();
            let flipped = (letter as u8 ^ 0x20) as char;
            changed.replace_range(index..index + 1, &flipped.to_string());
            spellings.push(changed);
        }
        if letter.is_ascii_graphic() {
            let mut widened = name.to_owned();
            let wide = char::from_u32(u32::from(letter) + 0xfee0).unwrap();
            widened.replace_range(index..index + 1, &wide.to_string());
            spellings.push(widened);
        }
    }
    spellings
}

fn key_spellings(name: &str) -> Vec<Vec<u16>> {
    let key: Vec<_> = name.encode_utf16().collect();
    let mut spellings: Vec<_> = spellings(name)
        .iter()
        .map(|name| name.encode_utf16().collect())
        .collect();
    for extra in [
        &[0xd800][..],
        &[0xd801],
        &[0xdbff],
        &[0xdc00],
        &[0xdfff],
        &[0xd83d, 0xde00],
        &[10, 13],
    ] {
        spellings.extend([[extra, &key].concat(), [&key, extra].concat()]);
    }
    for index in 0..key.len() {
        let mut wide = key.clone();
        wide[index] = wide[index].wrapping_add(0x100);
        spellings.push(wide);
    }
    spellings
}

// check: INTRINSIC-V5-ID-1
#[test]
fn intrinsic_names_reject_byte_variants() -> Result<(), &'static str> {
    let mut names: Vec<_> = v4::objects().iter().map(|old| old.name()).collect();
    names.extend(["Promise.prototype.catch", "Promise.prototype.finally"]);
    for &name in &names {
        for variant in spellings(name) {
            if !names.contains(&variant.as_str()) {
                check(v5::intrinsic(&variant).is_none())?;
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V5-SHAPE-1
#[test]
fn own_string_lookup_rejects_non_exact_words_and_symbol_descriptions() -> Result<(), &'static str> {
    for &id in v5::objects() {
        let own = v5::object(id).own;
        let verify = |words: &[u16]| {
            let expected = own.iter().find(|row| {
                matches!(row.key, v5::Key::String(name) if name.encode_utf16().eq(words.iter().copied()))
            });
            check(v5::own_string(id, words) == expected)
        };
        for row in own {
            match row.key {
                v5::Key::String(name) => {
                    for variant in key_spellings(name) {
                        verify(&variant)?;
                    }
                }
                v5::Key::Symbol(symbol) => {
                    let words: Vec<_> = symbol.name().encode_utf16().collect();
                    verify(&words)?;
                }
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V5-GLOBALS-1
#[test]
fn protected_name_and_symbol_variants_match_v4() -> Result<(), &'static str> {
    for global in v4::initial_globals() {
        for variant in key_spellings(global.name) {
            check(v5::is_protected(&variant) == v4::is_protected(&variant))?;
        }
    }
    for &symbol in v4::symbols() {
        let name = symbol.name();
        for variant in spellings(name)
            .into_iter()
            .chain([format!("@@{name}"), format!("Symbol.{name}")])
        {
            check(v5::symbol(&variant) == v4::symbol(&variant))?;
        }
    }
    Ok(())
}
