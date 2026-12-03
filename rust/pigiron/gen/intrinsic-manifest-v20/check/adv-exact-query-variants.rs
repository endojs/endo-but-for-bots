#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v19 as previous;
use pigiron_intrinsic_manifest_v20 as current;

const OWNER: &str = "String.prototype";
const METHOD: &str = "String.prototype.charCodeAt";

fn spelling_variants(name: &str) -> impl Iterator<Item = String> + '_ {
    [
        name.to_ascii_lowercase(),
        name.to_ascii_uppercase(),
        format!("\u{feff}{name}"),
        format!("{name}\u{feff}"),
        format!("{name}\0"),
    ]
    .into_iter()
    .chain(name.char_indices().flat_map(move |(index, character)| {
        let end = index + character.len_utf8();
        [
            name[..index].to_owned(),
            name[end..].to_owned(),
            format!("{}\0{}", &name[..index], &name[end..]),
        ]
    }))
}

fn unit_variants(name: &str) -> impl Iterator<Item = Vec<u16>> + '_ {
    let exact: Vec<_> = name.encode_utf16().collect();
    spelling_variants(name)
        .map(|alias| alias.encode_utf16().collect())
        .chain((0..exact.len()).flat_map(move |index| {
            let exact = exact.clone();
            [0x0100, 0xd800, 0xdc00].into_iter().map(move |high| {
                let mut alias = exact.clone();
                alias[index] = high | (alias[index] & 0x00ff);
                alias
            })
        }))
}

// check: INTRINSIC-STRCCA-API-1
#[test]
fn canonical_and_symbol_spelling_variants_match_exact_lookup() -> Result<(), &'static str> {
    let method = current::intrinsic(METHOD).ok_or("missing charCodeAt intrinsic")?;
    for name in previous::objects()
        .iter()
        .map(|id| id.name())
        .chain([METHOD])
    {
        for alias in spelling_variants(name) {
            let expected = if alias == METHOD {
                Some(method)
            } else {
                previous::intrinsic(&alias).map(current::Id::from_v19)
            };
            if current::intrinsic(&alias) != expected {
                return Err("specgraph assertion");
            }
        }
    }
    for symbol in previous::symbols() {
        for alias in spelling_variants(symbol.name()) {
            if current::symbol(&alias) != previous::symbol(&alias) {
                return Err("specgraph assertion");
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-STRCCA-API-1
#[test]
fn own_string_variants_match_the_predecessor_and_exact_addition() -> Result<(), &'static str> {
    let method = current::intrinsic(METHOD).ok_or("missing charCodeAt intrinsic")?;
    let char_code_at: Vec<_> = "charCodeAt".encode_utf16().collect();
    for prior in previous::objects().iter().copied() {
        let id = current::Id::from_v19(prior);
        let before = previous::object(prior);
        let keys = before.own.iter().filter_map(|row| match row.key {
            previous::Key::String(name) => Some(name),
            previous::Key::Symbol(_) => None,
        });
        for key in keys.chain((prior.name() == OWNER).then_some("charCodeAt")) {
            for query in unit_variants(key) {
                let expected = if prior.name() == OWNER && query == char_code_at {
                    Some(current::Key::String("charCodeAt"))
                } else {
                    previous::own_string(prior, &query).map(|row| row.key)
                };
                if current::own_string(id, &query).map(|row| row.key) != expected {
                    return Err("specgraph assertion");
                }
            }
        }
    }
    let own = ["length", "name"];
    for key in own {
        for query in unit_variants(key) {
            let expected = own
                .iter()
                .find(|name| name.encode_utf16().eq(query.iter().copied()))
                .map(|name| current::Key::String(name));
            if current::own_string(method, &query).map(|row| row.key) != expected {
                return Err("specgraph assertion");
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-STRCCA-ID-1
#[test]
fn protected_name_variants_match_the_predecessor() -> Result<(), &'static str> {
    for name in previous::initial_globals()
        .iter()
        .map(|row| row.name)
        .chain(["eval", "Function", "charCodeAt"])
    {
        for query in unit_variants(name) {
            if current::is_protected(&query) != previous::is_protected(&query) {
                return Err("specgraph assertion");
            }
        }
    }
    Ok(())
}
