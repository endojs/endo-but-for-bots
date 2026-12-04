#![forbid(unsafe_code)]

use std::collections::HashMap;

use pigiron_intrinsic_manifest_v29 as previous;
use pigiron_intrinsic_manifest_v30 as current;

// check: INTRINSIC-OBJENUM-ID-1
#[test]
fn intrinsic_names_preserve_token_and_path_spelling() -> Result<(), &'static str> {
    let inventory: HashMap<_, _> = current::objects()
        .iter()
        .map(|&id| (id.name(), id))
        .collect();
    for &name in inventory.keys() {
        let mut spellings = vec![
            format!("Intrinsic[{name}]"),
            format!("{name} => undefined"),
            format!("{name}.bind"),
            format!("{name}/* comment */"),
            format!("globalThis?.{name}"),
        ];
        if let Some((owner, member)) = name.rsplit_once('.') {
            spellings.extend([
                format!("{owner}..{member}"),
                format!("{owner}%2E{member}"),
                format!("{owner} . {member}"),
                format!("{owner}/* */.{member}"),
                format!("{owner}./* comment */{member}"),
            ]);
        }
        for spelling in spellings {
            if current::intrinsic(&spelling) != inventory.get(spelling.as_str()).copied() {
                return Err("specgraph assertion");
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-QUERY-1
#[test]
fn own_string_does_not_unquote_key_spellings() -> Result<(), &'static str> {
    for &owner in current::objects() {
        let rows = current::object(owner).own;
        for row in rows {
            let current::Key::String(key) = row.key else {
                continue;
            };
            for delimiter in ['"', '\'', '`'] {
                let input = format!("{delimiter}{key}{delimiter}");
                let expected = rows
                    .iter()
                    .find(|row| matches!(row.key, current::Key::String(name) if name == input));
                let units: Vec<_> = input.encode_utf16().collect();
                if current::own_string(owner, &units) != expected {
                    return Err("specgraph assertion");
                }
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-PROTECT-1
#[test]
fn protection_preserves_quoted_name_spellings() -> Result<(), &'static str> {
    for name in previous::initial_globals()
        .iter()
        .map(|recipe| recipe.name)
        .chain(["eval", "Function", "Proxy"])
    {
        for delimiter in ['"', '\'', '`'] {
            let input: Vec<_> = format!("{delimiter}{name}{delimiter}")
                .encode_utf16()
                .collect();
            if current::is_protected(&input) != previous::is_protected(&input) {
                return Err("specgraph assertion");
            }
        }
    }
    Ok(())
}
