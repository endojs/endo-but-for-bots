#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v14 as manifest;

// check: INTRINSIC-V14-SHAPE-1
#[test]
fn preserve_exact_symbol_names_and_protected_global_membership() -> Result<(), &'static str> {
    manifest::symbol("species").ok_or("missing canonical species symbol")?;
    if manifest::symbol(" species").is_some() || manifest::symbol("Species").is_some() {
        return Err("specgraph assertion");
    }
    let legacy_prototype_key: Vec<_> = "__proto__".encode_utf16().collect();
    if manifest::is_protected(&legacy_prototype_key) {
        return Err("specgraph assertion");
    }
    Ok(())
}
