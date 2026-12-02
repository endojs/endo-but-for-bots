#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest::{self as manifest, Key, v2};

const ASSERTION: &str = "specgraph assertion";

// check: INTRINSIC-ID-1
#[test]
fn intrinsic_lookup_rejects_trailing_space_and_bom() -> Result<(), &'static str> {
    for (ids, lookup) in [
        (manifest::objects(), manifest::intrinsic as fn(&str) -> _),
        (v2::objects(), v2::intrinsic),
    ] {
        for id in ids {
            for suffix in [' ', '\u{feff}'] {
                if lookup(&format!("{}{suffix}", id.name())).is_some() {
                    return Err(ASSERTION);
                }
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-SYMBOL-1
#[test]
fn symbol_lookup_rejects_case_variants_proper_prefixes_and_padding() -> Result<(), &'static str> {
    for (ids, lookup) in [
        (manifest::symbols(), manifest::symbol as fn(&str) -> _),
        (v2::symbols(), v2::symbol),
    ] {
        if lookup("").is_some() {
            return Err(ASSERTION);
        }
        for id in ids {
            let name = id.name();
            let upper = name.to_ascii_uppercase();
            let padded = format!(" {name}");
            if lookup(&upper).is_some() || lookup(&padded).is_some() {
                return Err(ASSERTION);
            }
            for (end, _) in name.char_indices().skip(1) {
                let prefix = &name[..end];
                if !ids.iter().any(|candidate| candidate.name() == prefix)
                    && lookup(prefix).is_some()
                {
                    return Err(ASSERTION);
                }
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-SHAPE-1
#[test]
fn own_string_lookup_rejects_case_variants_and_bom() -> Result<(), &'static str> {
    for (ids, object, lookup) in [
        (
            manifest::objects(),
            manifest::object as fn(_) -> _,
            manifest::own_string as fn(_, &[u16]) -> _,
        ),
        (v2::objects(), v2::object, v2::own_string),
    ] {
        for &id in ids {
            let own = object(id).own;
            for descriptor in own {
                let Key::String(key) = descriptor.key else {
                    continue;
                };
                for variant in [
                    key.to_ascii_lowercase(),
                    key.to_ascii_uppercase(),
                    format!("{key}\u{feff}"),
                ] {
                    if !own.iter().any(
                        |descriptor| matches!(descriptor.key, Key::String(key) if key == variant),
                    ) && lookup(id, &variant.encode_utf16().collect::<Vec<_>>()).is_some()
                    {
                        return Err(ASSERTION);
                    }
                }
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-GLOBALS-1
#[test]
fn protection_rejects_unlisted_aliases_and_proper_prefixes() -> Result<(), &'static str> {
    for (globals, is_protected) in [
        (
            manifest::initial_globals(),
            manifest::is_protected as fn(&[u16]) -> bool,
        ),
        (v2::initial_globals(), v2::is_protected),
    ] {
        for absent in ["", "global", "constructor"] {
            if is_protected(&absent.encode_utf16().collect::<Vec<_>>()) {
                return Err(ASSERTION);
            }
        }
        for name in globals
            .iter()
            .map(|global| global.name)
            .chain(["eval", "Function"])
        {
            for (end, _) in name.char_indices().skip(1) {
                let prefix = &name[..end];
                if prefix != "eval"
                    && prefix != "Function"
                    && !globals.iter().any(|global| global.name == prefix)
                    && is_protected(&prefix.encode_utf16().collect::<Vec<_>>())
                {
                    return Err(ASSERTION);
                }
            }
        }
    }
    Ok(())
}
