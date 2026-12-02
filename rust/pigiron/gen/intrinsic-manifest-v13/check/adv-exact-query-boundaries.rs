#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v13 as manifest;

fn code_units(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn fullwidth(name: &str) -> String {
    name.chars()
        .map(|c| {
            if ('!'..='~').contains(&c) {
                char::from_u32(u32::from(c) + 0xfee0).expect("fullwidth ASCII counterpart")
            } else {
                c
            }
        })
        .collect()
}

fn exact(condition: bool) -> Result<(), &'static str> {
    if condition {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

// check: INTRINSIC-V13-ID-1
#[test]
fn identity_queries_do_not_normalize_unicode() -> Result<(), &'static str> {
    exact(manifest::intrinsic("Generator.prototype").is_some())?;
    exact(manifest::intrinsic("Gene\u{200d}rator.prototype").is_none())?;
    exact(manifest::intrinsic(&fullwidth("Generator.prototype")).is_none())
}

// check: INTRINSIC-V13-SHAPE-1
#[test]
fn own_string_queries_do_not_normalize_unicode() -> Result<(), &'static str> {
    let id = manifest::intrinsic("Generator.prototype").ok_or("specgraph assertion")?;
    exact(manifest::own_string(id, &code_units("next")).is_some())?;
    exact(manifest::own_string(id, &code_units("ne\u{200d}xt")).is_none())?;
    exact(manifest::own_string(id, &code_units(&fullwidth("next"))).is_none())
}

// check: INTRINSIC-V13-SHAPE-1
#[test]
fn symbol_queries_require_exact_registered_spelling() -> Result<(), &'static str> {
    exact(manifest::symbol("toStringTag").is_some())?;
    exact(manifest::symbol("Symbol.toStringTag").is_none())?;
    exact(manifest::symbol("toString\u{200d}Tag").is_none())
}

// check: INTRINSIC-V13-SHAPE-1
#[test]
fn protected_names_do_not_normalize_unicode() -> Result<(), &'static str> {
    exact(manifest::is_protected(&code_units("undefined")))?;
    let noncanonical = code_units(&fullwidth("undefined"));
    exact(!manifest::is_protected(&noncanonical))
}
