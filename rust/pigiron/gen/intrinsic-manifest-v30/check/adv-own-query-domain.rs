#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use pigiron_intrinsic_manifest_v30 as current;

fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn expect_string(owner: current::Id, input: &[u16]) -> Result<(), &'static str> {
    let expected = current::object(owner).own.iter().find(|row| {
        matches!(row.key, current::Key::String(name) if name.encode_utf16().eq(input.iter().copied()))
    });
    if current::own_string(owner, input) != expected {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-QUERY-1
#[test]
fn own_string_compares_each_known_spelling_on_each_owner() -> Result<(), &'static str> {
    let mut spellings = BTreeSet::from([""]);
    for &owner in current::objects() {
        spellings.extend(current::object(owner).own.iter().map(|row| match row.key {
            current::Key::String(name) => name,
            current::Key::Symbol(symbol) => symbol.name(),
        }));
    }
    for spelling in spellings {
        let input = utf16(spelling);
        // Adjacent queries use the same borrowed slice and independent owners.
        for &owner in current::objects() {
            expect_string(owner, &input)?;
        }
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-QUERY-1
#[test]
fn own_string_compares_property_paths_and_source_escapes_literally() -> Result<(), &'static str> {
    for &owner in current::objects() {
        for row in current::object(owner).own {
            let current::Key::String(name) = row.key else {
                continue;
            };
            for spelling in [
                format!("[{name}]"),
                format!("{}.{name}", owner.name()),
                format!("{}.prototype.{name}", owner.name()),
            ] {
                expect_string(owner, &utf16(&spelling))?;
            }
            if let Some((offset, character)) =
                name.char_indices().find(|(_, ch)| ch.is_ascii_alphabetic())
            {
                let prefix = &name[..offset];
                let suffix = &name[offset + character.len_utf8()..];
                for spelling in [
                    format!("{prefix}\\u{:04x}{suffix}", u32::from(character)),
                    format!("{prefix}\\u{{{:x}}}{suffix}", u32::from(character)),
                ] {
                    expect_string(owner, &utf16(&spelling))?;
                }
            }
        }
    }
    Ok(())
}
