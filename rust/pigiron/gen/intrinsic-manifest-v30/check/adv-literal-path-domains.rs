#![forbid(unsafe_code)]

use std::collections::HashMap;

use pigiron_intrinsic_manifest_v29 as previous;
use pigiron_intrinsic_manifest_v30 as current;

// check: INTRINSIC-OBJENUM-ID-1
#[test]
fn intrinsic_lookup_compares_path_delimiters_literally() -> Result<(), &'static str> {
    let ids: HashMap<_, _> = current::objects()
        .iter()
        .map(|&id| (id.name(), id))
        .collect();
    for &name in ids.keys() {
        let segments: Vec<_> = name.split('.').collect();
        let quoted_segments = segments
            .iter()
            .map(|part| format!("\"{part}\""))
            .collect::<Vec<_>>()
            .join(".");
        for spelling in [segments.join("/"), segments.join("\\"), quoted_segments] {
            if current::intrinsic(&spelling) != ids.get(spelling.as_str()).copied() {
                return Err("specgraph assertion");
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-PROTECT-1
#[test]
fn protection_compares_quoted_source_escapes_literally() -> Result<(), &'static str> {
    for name in previous::initial_globals()
        .iter()
        .map(|recipe| recipe.name)
        .chain(["Proxy", "Function", "eval"])
    {
        if let Some((offset, character)) =
            name.char_indices().find(|(_, ch)| ch.is_ascii_alphabetic())
        {
            let prefix = &name[..offset];
            let suffix = &name[offset + character.len_utf8()..];
            for spelling in [
                format!("{prefix}\\u{:04x}{suffix}", u32::from(character)),
                format!("\"{prefix}\\u{:04x}{suffix}\"", u32::from(character)),
            ] {
                let input: Vec<_> = spelling.encode_utf16().collect();
                if current::is_protected(&input) != previous::is_protected(&input) {
                    return Err("specgraph assertion");
                }
            }
        }
    }
    Ok(())
}
