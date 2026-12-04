#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v29 as previous;
use pigiron_intrinsic_manifest_v30 as current;

fn widen(unit: u16) -> u16 {
    if (0x21..=0x7e).contains(&unit) {
        unit + 0xfee0
    } else {
        unit
    }
}

fn widen_prefix(name: &str) -> String {
    let mut units: Vec<_> = name.encode_utf16().collect();
    if let Some(first) = units.first_mut() {
        *first = widen(*first);
    }
    String::from_utf16(&units).expect("ASCII widening preserves valid UTF-16")
}

// check: INTRINSIC-OBJENUM-ID-1
#[test]
fn intrinsic_names_are_literals() -> Result<(), &'static str> {
    let ids = current::objects();
    for id in ids {
        let name = id.name();
        let leaf = name.rsplit('.').next().unwrap_or(name);
        for input in [
            leaf.to_owned(),
            name.replace('.', "?."),
            name.replace('.', "::"),
            name.replace(".prototype.", "#"),
            format!("%{name}%"),
            widen_prefix(name),
        ] {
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
fn own_string_compares_entire_utf16_units() -> Result<(), &'static str> {
    for &owner in current::objects() {
        let rows = current::object(owner).own;
        for row in rows {
            let current::Key::String(key) = row.key else {
                continue;
            };
            let original: Vec<_> = key.encode_utf16().collect();
            let Some(&first) = original.first() else {
                continue;
            };
            for units in [
                [first | 0x100]
                    .into_iter()
                    .chain(original[1..].iter().copied())
                    .collect::<Vec<_>>(),
                [0x200c]
                    .into_iter()
                    .chain(original.iter().copied())
                    .collect(),
            ] {
                let expected = rows.iter().find(|row| {
                    matches!(row.key, current::Key::String(name) if name.encode_utf16().eq(units.iter().copied()))
                });
                if current::own_string(owner, &units) != expected {
                    return Err("specgraph assertion");
                }
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-QUERY-1
#[test]
fn string_query_uses_only_the_given_owner() -> Result<(), &'static str> {
    for &owner in current::objects() {
        let original = current::object(owner);
        let mut prototype = original.prototype;
        for _ in current::objects() {
            let Some(id) = prototype else {
                break;
            };
            let ancestor = current::object(id);
            for row in ancestor.own {
                if let current::Key::String(name) = row.key {
                    let units: Vec<_> = name.encode_utf16().collect();
                    let expected = original
                        .own
                        .iter()
                        .find(|row| row.key == current::Key::String(name));
                    if current::own_string(owner, &units) != expected {
                        return Err("specgraph assertion");
                    }
                }
            }
            prototype = ancestor.prototype;
        }
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-PROTECT-1
#[test]
fn protection_preserves_literal_utf16_spelling() -> Result<(), &'static str> {
    for name in previous::initial_globals()
        .iter()
        .map(|recipe| recipe.name)
        .chain(["Proxy"])
    {
        let original: Vec<_> = name.encode_utf16().collect();
        let first = original[0];
        for units in [
            [first | 0x100]
                .into_iter()
                .chain(original[1..].iter().copied())
                .collect::<Vec<_>>(),
            [0x200c]
                .into_iter()
                .chain(original.iter().copied())
                .collect(),
            format!("%{name}%").encode_utf16().collect(),
        ] {
            if current::is_protected(&units) != previous::is_protected(&units) {
                return Err("specgraph assertion");
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-PROTECT-1
#[test]
fn protection_preserves_predecessor_non_recipe_names() -> Result<(), &'static str> {
    for name in ["eval", "Function"] {
        let units: Vec<_> = name.encode_utf16().collect();
        if current::is_protected(&units) != previous::is_protected(&units) {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
