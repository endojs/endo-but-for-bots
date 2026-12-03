#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use pigiron_intrinsic_manifest_v15 as previous;
use pigiron_intrinsic_manifest_v16 as manifest;

fn alternative_spellings(name: &str) -> BTreeSet<String> {
    let mut spellings = BTreeSet::new();
    for (index, ch) in name.char_indices() {
        if ('!'..='~').contains(&ch) {
            let mut spelling = name.to_owned();
            spelling.replace_range(
                index..index + 1,
                &char::from_u32(u32::from(ch) + 0xfee0)
                    .expect("fullwidth ASCII")
                    .to_string(),
            );
            spellings.insert(spelling);
        }
    }
    for (ascii, alternative) in [
        ("K", "K"),
        ("ff", "ﬀ"),
        ("fi", "ﬁ"),
        ("fl", "ﬂ"),
        ("ffi", "ﬃ"),
        ("ffl", "ﬄ"),
        ("st", "ﬆ"),
    ] {
        for (index, _) in name.match_indices(ascii) {
            let mut spelling = name.to_owned();
            spelling.replace_range(index..index + ascii.len(), alternative);
            spellings.insert(spelling);
        }
    }
    spellings
}

// check: INTRINSIC-V16-ID-1, INTRINSIC-V16-SHAPE-1
#[test]
fn lookup_keeps_unicode_spellings_distinct() -> Result<(), &'static str> {
    let registries: BTreeSet<_> = manifest::objects()
        .iter()
        .map(|id| id.name())
        .chain(previous::symbols().iter().map(|id| id.name()))
        .chain(previous::initial_globals().iter().map(|global| global.name))
        .chain(["eval", "Function"])
        .collect();
    for name in registries {
        for alternative in alternative_spellings(name) {
            let key: Vec<_> = alternative.encode_utf16().collect();
            if manifest::intrinsic(&alternative).is_some()
                || manifest::symbol(&alternative).is_some()
                || manifest::is_protected(&key)
            {
                return Err("specgraph assertion");
            }
        }
    }
    for &owner in manifest::objects() {
        for entry in manifest::object(owner).own {
            let manifest::Key::String(name) = entry.key else {
                continue;
            };
            for alternative in alternative_spellings(name) {
                let key: Vec<_> = alternative.encode_utf16().collect();
                if manifest::own_string(owner, &key).is_some() {
                    return Err("specgraph assertion");
                }
            }
        }
    }
    Ok(())
}
