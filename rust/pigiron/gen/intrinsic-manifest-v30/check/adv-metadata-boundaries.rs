#![forbid(unsafe_code)]

use std::any::TypeId;

use pigiron_intrinsic_manifest_v29 as previous;
use pigiron_intrinsic_manifest_v30 as current;

// check: INTRINSIC-OBJENUM-ID-1
#[test]
fn intrinsic_names_are_not_expressions() -> Result<(), &'static str> {
    let ids = current::objects();
    for id in ids {
        let name = id.name();
        // These delimiters belong to expression, string or computed access
        // syntax. The manifest lookup accepts literal names from the inventory.
        let mut inputs = [
            ("(", ")"),
            ("", "()"),
            ("", "(0)"),
            ("", "?.()"),
            ("[", "]"),
            ("'", "'"),
            ("\"", "\""),
            ("`", "`"),
        ]
        .map(|(prefix, suffix)| format!("{prefix}{name}{suffix}"))
        .to_vec();
        if let Some((owner, member)) = name.rsplit_once('.') {
            inputs.extend([
                format!("{owner}['{member}']"),
                format!("{owner}[\"{member}\"]"),
            ]);
        }
        for input in inputs {
            let expected = ids.iter().copied().find(|id| id.name() == input);
            if current::intrinsic(&input) != expected {
                return Err("specgraph assertion");
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-QUERY-1
#[test]
fn own_string_preserves_leading_ascii_whitespace() -> Result<(), &'static str> {
    for &owner in current::objects() {
        let rows = current::object(owner).own;
        for row in rows {
            if let current::Key::String(name) = row.key {
                for space in [0x0009, 0x000a, 0x000b, 0x000c, 0x000d, 0x0020] {
                    let input: Vec<_> = [space].into_iter().chain(name.encode_utf16()).collect();
                    let expected = rows.iter().find(|row| {
                        matches!(row.key, current::Key::String(name) if name.encode_utf16().eq(input.iter().copied()))
                    });
                    if current::own_string(owner, &input) != expected {
                        return Err("specgraph assertion");
                    }
                }
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-PROTECT-1
#[test]
fn protection_preserves_ascii_whitespace() -> Result<(), &'static str> {
    for name in previous::initial_globals()
        .iter()
        .map(|recipe| recipe.name)
        .chain(["eval", "Function", "Proxy"])
    {
        let units: Vec<_> = name.encode_utf16().collect();
        for space in [0x0009, 0x000a, 0x000b, 0x000c, 0x000d, 0x0020] {
            for input in [
                [space]
                    .into_iter()
                    .chain(units.iter().copied())
                    .collect::<Vec<_>>(),
                units.iter().copied().chain([space]).collect(),
            ] {
                if current::is_protected(&input) != previous::is_protected(&input) {
                    return Err("specgraph assertion");
                }
            }
        }
    }
    Ok(())
}

fn item_type<T: 'static>(_: T) -> TypeId {
    TypeId::of::<T>()
}

// check: INTRINSIC-OBJENUM-QUERY-1
#[test]
fn symbol_functions_preserve_the_original_rust_item_identities() -> Result<(), &'static str> {
    if item_type(current::symbol) != item_type(previous::symbol)
        || item_type(current::symbols) != item_type(previous::symbols)
    {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-QUERY-1
#[test]
fn symbol_names_preserve_the_predecessor_grammar() -> Result<(), &'static str> {
    for symbol in previous::symbols() {
        let name = symbol.name();
        for input in [
            format!("Symbol.{name}"),
            format!("Symbol({name})"),
            format!("@@{name}"),
        ] {
            if current::symbol(&input) != previous::symbol(&input) {
                return Err("specgraph assertion");
            }
        }
    }
    Ok(())
}
