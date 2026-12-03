#![forbid(unsafe_code)]
use pigiron_intrinsic_manifest_v17 as m;

#[test]
fn edge_queries_agree_with_direct_own_inventory() {
    let names = m::objects();
    assert!(
        names
            .windows(2)
            .all(|pair| pair[0].name().as_bytes() < pair[1].name().as_bytes())
    );
    for &id in names {
        let canonical = id.name();
        for (i, ch) in canonical
            .char_indices()
            .filter(|(_, ch)| ch.is_ascii_alphabetic())
        {
            let switched = if ch.is_ascii_uppercase() {
                ch.to_ascii_lowercase()
            } else {
                ch.to_ascii_uppercase()
            };
            let variant = format!("{}{switched}{}", &canonical[..i], &canonical[i + 1..]);
            let expected = names
                .iter()
                .copied()
                .find(|candidate| candidate.name() == variant);
            assert_eq!(m::intrinsic(&variant), expected, "{canonical} -> {variant}");
        }
        let shape = m::object(id);
        let mut cursor = Some(id);
        let mut depth = 0;
        while let Some(parent) = cursor {
            depth += 1;
            assert!(depth <= names.len(), "prototype cycle from {canonical}");
            for candidate in m::object(parent).own {
                match candidate.key {
                    m::Key::String(key) => {
                        for variant in [
                            key.to_owned(),
                            key.to_ascii_uppercase(),
                            format!("{key}\0"),
                            format!("\u{200B}{key}"),
                        ] {
                            let codes: Vec<_> = variant.encode_utf16().collect();
                            let expected = shape.own.iter().find(|candidate| matches!(candidate.key, m::Key::String(name) if name == variant));
                            assert_eq!(
                                m::own_string(id, &codes),
                                expected,
                                "{canonical}::{variant:?}"
                            );
                        }
                        let codes: Vec<_> = key.encode_utf16().chain([0xdc00]).collect();
                        assert_eq!(m::own_string(id, &codes), None);
                    }
                    m::Key::Symbol(symbol_id) => {
                        let expected = shape
                            .own
                            .iter()
                            .find(|candidate| candidate.key == m::Key::Symbol(symbol_id));
                        assert_eq!(m::own_symbol(id, symbol_id), expected);
                    }
                }
            }
            cursor = m::object(parent).prototype;
        }
        for &symbol_id in m::symbols() {
            let expected = shape
                .own
                .iter()
                .find(|candidate| candidate.key == m::Key::Symbol(symbol_id));
            assert_eq!(
                m::own_symbol(id, symbol_id),
                expected,
                "{canonical}::{symbol_id:?}"
            );
        }
    }
}
