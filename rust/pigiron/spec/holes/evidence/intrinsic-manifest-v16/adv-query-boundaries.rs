#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use pigiron_intrinsic_manifest_v15 as old;
use pigiron_intrinsic_manifest_v16 as new;

const ASSERTION: &str = "specgraph assertion";

fn name_variants(name: &str) -> BTreeSet<String> {
    let mut result = BTreeSet::from([
        name.to_owned(),
        name.to_ascii_lowercase(),
        name.to_ascii_uppercase(),
    ]);
    for boundary in [
        ' ',
        '\t',
        '\r',
        '\n',
        '\0',
        '\u{feff}',
        '\u{a0}',
        '\u{1f600}',
    ] {
        result.insert(format!("{boundary}{name}"));
        result.insert(format!("{name}{boundary}"));
    }
    if let Some((index, _)) = name.char_indices().last() {
        result.insert(name[..index].to_owned());
        result.insert(name.chars().skip(1).collect());
    }
    result
}

fn units(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn key_variants(key: &str) -> BTreeSet<Vec<u16>> {
    let mut result: BTreeSet<_> = name_variants(key).iter().map(|name| units(name)).collect();
    let key = units(key);
    for index in 0..key.len() {
        for replacement in [key[index] ^ 0x100, 0xd800, 0xdc00, 0xfffd, 0] {
            let mut alternate = key.clone();
            alternate[index] = replacement;
            result.insert(alternate);
        }
    }
    for invalid in [0xd800, 0xdc00] {
        let mut prefix = vec![invalid];
        prefix.extend_from_slice(&key);
        result.insert(prefix);
        let mut suffix = key.clone();
        suffix.push(invalid);
        result.insert(suffix);
    }
    result
}

fn expected_intrinsic(name: &str) -> Option<new::Id> {
    match name {
        "Reflect.apply" | "Reflect.construct" => {
            new::objects().iter().find(|id| id.name() == name).copied()
        }
        _ => old::intrinsic(name).map(new::Id::from_v15),
    }
}

// check: INTRINSIC-V16-ID-1, INTRINSIC-V16-SHAPE-1
#[test]
fn name_queries_use_exact_registry_spellings() -> Result<(), &'static str> {
    let names: BTreeSet<_> = old::objects()
        .iter()
        .map(|id| id.name())
        .chain(old::symbols().iter().map(|id| id.name()))
        .chain(old::initial_globals().iter().map(|global| global.name))
        .chain(["", "Reflect.apply", "Reflect.construct", "eval", "Function"])
        .collect();
    for name in names {
        for alternate in name_variants(name) {
            if new::intrinsic(&alternate) != expected_intrinsic(&alternate)
                || new::symbol(&alternate) != old::symbol(&alternate)
            {
                return Err(ASSERTION);
            }
        }
        for alternate in key_variants(name) {
            if new::is_protected(&alternate) != old::is_protected(&alternate) {
                return Err(ASSERTION);
            }
        }
    }
    Ok(())
}

fn expected_own_string(owner: new::Id, key: &[u16]) -> Option<new::Key> {
    match owner.name() {
        "Reflect" if key == units("apply") => Some(new::Key::String("apply")),
        "Reflect" if key == units("construct") => Some(new::Key::String("construct")),
        "Reflect.apply" | "Reflect.construct" if key == units("length") => {
            Some(new::Key::String("length"))
        }
        "Reflect.apply" | "Reflect.construct" if key == units("name") => {
            Some(new::Key::String("name"))
        }
        _ => owner
            .as_v15()
            .and_then(|previous| old::own_string(previous, key))
            .map(|entry| entry.key),
    }
}

// check: INTRINSIC-V16-SHAPE-1
#[test]
fn own_queries_use_exact_keys_without_prototype_fallback() -> Result<(), &'static str> {
    let strings: BTreeSet<_> = old::objects()
        .iter()
        .flat_map(|&owner| old::object(owner).own)
        .filter_map(|entry| match entry.key {
            old::Key::String(key) => Some(key),
            old::Key::Symbol(_) => None,
        })
        .chain(["", "apply", "construct", "length", "name"])
        .collect();
    let all_keys: Vec<_> = strings.iter().map(|key| units(key)).collect();
    for &owner in new::objects() {
        for key in &all_keys {
            if new::own_string(owner, key).map(|entry| entry.key) != expected_own_string(owner, key)
            {
                return Err(ASSERTION);
            }
        }
        let owned = strings
            .iter()
            .filter(|key| expected_own_string(owner, &units(key)).is_some());
        for key in owned {
            for alternate in key_variants(key) {
                if new::own_string(owner, &alternate).map(|entry| entry.key)
                    != expected_own_string(owner, &alternate)
                {
                    return Err(ASSERTION);
                }
            }
        }
        for &symbol in old::symbols() {
            let expected = owner
                .as_v15()
                .and_then(|previous| old::own_symbol(previous, symbol))
                .map(|entry| entry.key);
            if new::own_symbol(owner, symbol).map(|entry| entry.key) != expected {
                return Err(ASSERTION);
            }
        }
    }
    Ok(())
}
