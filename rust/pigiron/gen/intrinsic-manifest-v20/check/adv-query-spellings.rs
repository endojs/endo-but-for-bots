#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v20 as manifest;

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

// check: INTRINSIC-STRCCA-API-1
#[test]
fn canonical_names_do_not_ignore_boundary_spaces() -> Result<(), &'static str> {
    if [" String", "String ", "String.prototype.charCodeAt "]
        .iter()
        .any(|name| manifest::intrinsic(name).is_some())
    {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: INTRINSIC-STRCCA-API-1
#[test]
fn own_strings_reject_spaced_keys_and_symbol_spelling() -> Result<(), &'static str> {
    let owner = manifest::intrinsic("String.prototype").ok_or("missing String.prototype")?;
    if [
        "slice ",
        "charCodeAt ",
        "iterator",
        "@@iterator",
        "[Symbol.iterator]",
    ]
    .iter()
    .any(|name| manifest::own_string(owner, &units(name)).is_some())
    {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: INTRINSIC-STRCCA-ID-1
#[test]
fn protected_names_do_not_ignore_boundary_spaces() -> Result<(), &'static str> {
    if [" String", "String ", " RegExp", "RegExp "]
        .iter()
        .any(|name| manifest::is_protected(&units(name)))
    {
        return Err("specgraph assertion");
    }
    Ok(())
}
