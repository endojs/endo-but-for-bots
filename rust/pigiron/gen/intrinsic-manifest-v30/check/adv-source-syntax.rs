#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v29 as previous;
use pigiron_intrinsic_manifest_v30 as current;

// check: INTRINSIC-OBJENUM-ID-1
#[test]
fn intrinsic_lookup_rejects_source_escapes() -> Result<(), &'static str> {
    for &id in current::objects() {
        let name = id.name();
        for (offset, character) in name
            .char_indices()
            .filter(|(_, character)| character.is_ascii_alphabetic())
        {
            let prefix = &name[..offset];
            let suffix = &name[offset + character.len_utf8()..];
            for spelling in [
                format!("{prefix}\\u{:04x}{suffix}", u32::from(character)),
                format!("{prefix}\\u{{{:x}}}{suffix}", u32::from(character)),
            ] {
                if current::intrinsic(&spelling).is_some() {
                    return Err("specgraph assertion");
                }
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-PROTECT-1
#[test]
fn protection_preserves_comment_delimiters_and_contents() -> Result<(), &'static str> {
    for name in previous::initial_globals()
        .iter()
        .map(|recipe| recipe.name)
        .chain(["eval", "Function", "Proxy"])
    {
        for suffix in ["//", "// comment", "/**/", "/* comment */"] {
            let units: Vec<_> = name.encode_utf16().chain(suffix.encode_utf16()).collect();
            if current::is_protected(&units) != previous::is_protected(&units) {
                return Err("specgraph assertion");
            }
        }
    }

    Ok(())
}
