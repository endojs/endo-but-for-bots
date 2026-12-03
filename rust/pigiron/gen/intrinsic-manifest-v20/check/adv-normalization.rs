#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v19 as previous;
use pigiron_intrinsic_manifest_v20 as current;

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

// check: INTRINSIC-STRCCA-API-1
#[test]
fn canonical_names_reject_compatibility_width_and_member_syntax() -> Result<(), &'static str> {
    let aliases = [
        "Ｓtring.prototype.charCodeAt",
        "String．prototype.charCodeAt",
        "String..prototype.charCodeAt",
        "String[\"prototype\"].charCodeAt",
    ];
    if aliases
        .into_iter()
        .any(|name| current::intrinsic(name).is_some())
    {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: INTRINSIC-STRCCA-API-1
#[test]
fn own_strings_reject_compatibility_width_and_join_controls() -> Result<(), &'static str> {
    let owner = current::intrinsic("String.prototype").ok_or("missing String.prototype")?;
    let aliases = [
        "ｃharCodeAt",
        "char\u{200d}CodeAt",
        "ｓlice",
        "sli\u{200d}ce",
    ];
    if aliases
        .into_iter()
        .any(|key| current::own_string(owner, &units(key)).is_some())
    {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: INTRINSIC-STRCCA-ID-1
#[test]
fn protected_names_keep_width_and_predecessor_boundary() -> Result<(), &'static str> {
    for key in ["Ｓtring", "__proto__"] {
        let query = units(key);
        if current::is_protected(&query) != previous::is_protected(&query) {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
