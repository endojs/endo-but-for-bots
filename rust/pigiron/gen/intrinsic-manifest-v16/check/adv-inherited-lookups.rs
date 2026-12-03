#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v15 as previous;
use pigiron_intrinsic_manifest_v16 as manifest;

const ASSERTION: &str = "specgraph assertion";

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

// check: INTRINSIC-V16-ID-1
#[test]
fn inherited_native_lookup_rejects_noncanonical_names() -> Result<(), &'static str> {
    for id in previous::objects() {
        let name = id.name();
        for spelling in [
            format!(" {name}"),
            format!("{name}\t"),
            format!("{name}\0"),
            format!("{name}\u{feff}"),
            format!("\0{name}"),
            name.to_ascii_lowercase(),
            name.to_ascii_uppercase(),
        ] {
            if manifest::intrinsic(&spelling).and_then(manifest::Id::as_v15)
                != previous::intrinsic(&spelling)
                || manifest::intrinsic(&spelling).is_some_and(|id| id.as_v15().is_none())
            {
                return Err(ASSERTION);
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V16-SHAPE-1
#[test]
fn inherited_own_strings_reject_abbreviated_and_altered_keys() -> Result<(), &'static str> {
    for &id in previous::objects() {
        let lifted = manifest::Id::from_v15(id);
        for entry in previous::object(id).own {
            let previous::Key::String(key) = entry.key else {
                continue;
            };
            let exact = units(key);
            let variants = [
                exact[..exact.len().saturating_sub(1)].to_vec(),
                units(&format!("{key}\0")),
                units(&format!(" {key}")),
                units(&format!("{key}\t")),
                units(&key.to_ascii_uppercase()),
            ];
            for spelling in variants {
                if id.name() == "Reflect"
                    && [units("apply"), units("construct")].contains(&spelling)
                {
                    continue;
                }
                if manifest::own_string(lifted, &spelling).map(|entry| entry.key)
                    != previous::own_string(id, &spelling).map(|entry| entry.key)
                {
                    return Err(ASSERTION);
                }
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V16-SHAPE-1
#[test]
fn inherited_protected_names_preserve_exact_membership() -> Result<(), &'static str> {
    for recipe in previous::initial_globals() {
        let name = recipe.name;
        for spelling in [
            format!(" {name}"),
            format!("{name} "),
            format!("{name}\t"),
            format!("{name}\u{feff}"),
        ] {
            let key = units(&spelling);
            if manifest::is_protected(&key) != previous::is_protected(&key) {
                return Err(ASSERTION);
            }
        }
    }
    Ok(())
}
