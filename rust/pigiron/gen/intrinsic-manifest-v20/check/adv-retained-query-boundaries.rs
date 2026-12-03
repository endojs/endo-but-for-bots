#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use pigiron_intrinsic_manifest_v19 as previous;
use pigiron_intrinsic_manifest_v20 as current;

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

// check: INTRINSIC-STRCCA-API-1
#[test]
fn retained_own_lookup_matches_predecessor_across_owners() -> Result<(), &'static str> {
    let method = "String.prototype.charCodeAt";
    let mut strings: BTreeSet<_> = previous::objects()
        .iter()
        .map(|id| id.name())
        .chain(previous::symbols().iter().map(|symbol| symbol.name()))
        .chain([method, "charCodeAt"])
        .collect();
    for prior in previous::objects().iter().copied() {
        strings.extend(
            previous::object(prior)
                .own
                .iter()
                .filter_map(|row| match row.key {
                    previous::Key::String(name) => Some(name),
                    previous::Key::Symbol(_) => None,
                }),
        );
    }
    let queries: Vec<_> = strings
        .into_iter()
        .map(|name| (name, units(name)))
        .collect();
    for prior in previous::objects().iter().copied() {
        let id = current::Id::from_v19(prior);
        for (name, query) in &queries {
            if prior.name() == "String.prototype" && *name == "charCodeAt" {
                continue;
            }
            if current::own_string(id, query).map(|row| row.key)
                != previous::own_string(prior, query).map(|row| row.key)
            {
                return Err("specgraph assertion");
            }
        }
        for &symbol in previous::symbols() {
            if current::own_symbol(id, symbol).map(|row| row.key)
                != previous::own_symbol(prior, symbol).map(|row| row.key)
            {
                return Err("specgraph assertion");
            }
        }
    }
    let new_id = current::intrinsic(method).ok_or("missing charCodeAt intrinsic")?;
    for (name, query) in &queries {
        let expected = match *name {
            "length" => Some(current::Key::String("length")),
            "name" => Some(current::Key::String("name")),
            _ => None,
        };
        if current::own_string(new_id, query).map(|row| row.key) != expected {
            return Err("specgraph assertion");
        }
    }
    if previous::symbols()
        .iter()
        .any(|&symbol| current::own_symbol(new_id, symbol).is_some())
    {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: INTRINSIC-STRCCA-ID-1
#[test]
fn canonical_intrinsic_names_do_not_add_protected_globals() -> Result<(), &'static str> {
    for name in previous::objects()
        .iter()
        .map(|id| id.name())
        .chain(previous::symbols().iter().map(|symbol| symbol.name()))
        .chain(["String.prototype.charCodeAt", "charCodeAt"])
    {
        let name = units(name);
        if current::is_protected(&name) != previous::is_protected(&name) {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// check: INTRINSIC-STRCCA-API-1
#[test]
fn symbol_lookup_rejects_javascript_qualified_names() -> Result<(), &'static str> {
    for symbol in previous::symbols() {
        if current::symbol(&format!("Symbol.{}", symbol.name())).is_some() {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// check: INTRINSIC-STRCCA-API-1
#[test]
fn retained_property_queries_keep_leading_bom_significant() -> Result<(), &'static str> {
    for prior in previous::objects().iter().copied() {
        for row in previous::object(prior).own {
            if let previous::Key::String(name) = row.key {
                let query = units(&format!("\u{feff}{name}"));
                let id = current::Id::from_v19(prior);
                if current::own_string(id, &query).map(|row| row.key)
                    != previous::own_string(prior, &query).map(|row| row.key)
                {
                    return Err("specgraph assertion");
                }
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-STRCCA-API-1
#[test]
fn retained_canonical_names_reject_trailing_nul() -> Result<(), &'static str> {
    for id in previous::objects().iter().copied() {
        if current::intrinsic(&format!("{}\0", id.name())).is_some() {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
