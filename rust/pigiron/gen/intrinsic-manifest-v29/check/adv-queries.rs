#![forbid(unsafe_code)]

use std::collections::{BTreeSet, HashSet};

use pigiron_intrinsic_manifest_v28 as v28;
use pigiron_intrinsic_manifest_v29 as v29;
use v29::{Id, Key};

const FAILURE: &str = "specgraph assertion";

// check: INTRINSIC-PROXY-QUERY-1
#[test]
fn adversary_intrinsic_names_reject_inserted_bytes() -> Result<(), &'static str> {
    let names: BTreeSet<_> = v29::objects().iter().map(|id| id.name()).collect();
    for &name in &names {
        for (offset, _) in name.char_indices().chain([(name.len(), '\0')]) {
            for extra in ["\0", "\u{feff}", " ", "\u{a0}", "\t", "\n"] {
                let mut altered = name.to_owned();
                altered.insert_str(offset, extra);
                if !names.contains(altered.as_str()) && v29::intrinsic(&altered).is_some() {
                    return Err(FAILURE);
                }
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-PROXY-QUERY-1
#[test]
fn adversary_retained_own_descriptors_reject_lookalikes() -> Result<(), &'static str> {
    for &id in v29::objects() {
        let rows = v29::object(id).own;
        let names: BTreeSet<Vec<_>> = rows
            .iter()
            .filter_map(|row| match row.key {
                Key::String(name) => Some(name.encode_utf16().collect()),
                Key::Symbol(_) => None,
            })
            .collect();
        for key in &names {
            for offset in 0..=key.len() {
                for extra in [0, 0x20, 0xa0, 0xd800, 0xdfff, 0xfeff] {
                    let mut altered = key.clone();
                    altered.insert(offset, extra);
                    if !names.contains(&altered) && v29::own_string(id, &altered).is_some() {
                        return Err(FAILURE);
                    }
                }
            }
        }
        let mut visited = HashSet::from([id]);
        let mut ancestor = v29::object(id).prototype;
        while let Some(prototype) = ancestor {
            if !visited.insert(prototype) {
                return Err(FAILURE);
            }
            for row in v29::object(prototype).own {
                if let Key::String(name) = row.key {
                    let key: Vec<_> = name.encode_utf16().collect();
                    if !names.contains(&key) && v29::own_string(id, &key).is_some() {
                        return Err(FAILURE);
                    }
                }
            }
            ancestor = v29::object(prototype).prototype;
        }
    }
    Ok(())
}

// check: INTRINSIC-PROXY-GLOBALS-1, INTRINSIC-PROXY-QUERY-1
#[test]
fn adversary_protection_uses_global_names_and_exact_units() -> Result<(), &'static str> {
    for unit in 0..=u16::MAX {
        if v29::is_protected(&[unit]) != v28::is_protected(&[unit]) {
            return Err(FAILURE);
        }
    }
    let mut names: BTreeSet<_> = v29::initial_globals()
        .iter()
        .map(|recipe| recipe.name)
        .collect();
    for &id in v29::objects() {
        for row in v29::object(id).own {
            if let Key::String(name) = row.key {
                names.insert(name);
            }
        }
    }
    for name in names {
        let key: Vec<_> = name.encode_utf16().collect();
        if v29::is_protected(&key) != (name == "Proxy" || v28::is_protected(&key)) {
            return Err(FAILURE);
        }
        for offset in 0..=key.len() {
            for extra in [0, 0x20, 0xa0, 0xd800, 0xdfff, 0xfeff] {
                let mut altered = key.clone();
                altered.insert(offset, extra);
                if v29::is_protected(&altered)
                    != (altered == [0x50, 0x72, 0x6f, 0x78, 0x79] || v28::is_protected(&altered))
                {
                    return Err(FAILURE);
                }
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-PROXY-ID-1, INTRINSIC-PROXY-LIFT-1
#[test]
fn adversary_public_traits_and_reexport_identities() -> Result<(), &'static str> {
    fn copy_record<T: Clone + Copy + core::fmt::Debug + Eq + PartialEq>() {}
    fn hash_type<T: core::hash::Hash>() {}
    copy_record::<Id>();
    hash_type::<Id>();
    copy_record::<v29::Value>();
    copy_record::<v29::Property>();
    copy_record::<v29::OwnProperty>();
    copy_record::<v29::Object>();
    copy_record::<v29::GlobalValue>();
    copy_record::<v29::Global>();
    copy_record::<v29::Dispatch>();
    copy_record::<v29::Key>();
    copy_record::<v29::ScalarSlot>();
    copy_record::<v29::SymbolId>();
    hash_type::<v29::SymbolId>();
    let _: v28::Dispatch = v29::Dispatch::ThrowTypeError;
    let _: v28::Key = v29::Key::String("length");
    let _: v28::ScalarSlot = v29::ScalarSlot::BooleanData(false);
    let _: fn(&str) -> Option<v28::SymbolId> = v29::symbol;
    let _: fn() -> &'static [v28::SymbolId] = v29::symbols;
    Ok(())
}
