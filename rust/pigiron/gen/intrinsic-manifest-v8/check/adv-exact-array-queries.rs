#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v8 as v8;

fn utf16(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

// check: INTRINSIC-V8-ID-1
#[test]
fn intrinsic_lookup_rejects_display_and_whitespace_aliases() -> Result<(), &'static str> {
    for name in [
        "Array.isArray",
        "Array.prototype.forEach",
        "Array.prototype.pop",
        "Array.prototype.push",
    ] {
        for variant in [
            format!("%{name}%"),
            format!(" {name}"),
            format!("{name}\u{a0}"),
        ] {
            if v8::intrinsic(&variant).is_some() {
                return Err("specgraph assertion");
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V8-SHAPE-1, INTRINSIC-V8-GRAPH-1
#[test]
fn own_lookup_keeps_full_exact_key_on_the_selected_object() -> Result<(), &'static str> {
    for (owner, wrong_keys) in [
        ("Array", ["isarray", " isArray", "isArray\0"]),
        ("Array.prototype", ["ForEach", " pop", "push\0"]),
    ] {
        let id = v8::intrinsic(owner).ok_or("specgraph assertion")?;
        for wrong in wrong_keys {
            if v8::own_string(id, &utf16(wrong)).is_some() {
                return Err("specgraph assertion");
            }
        }
    }
    let iterator = v8::symbol("iterator").ok_or("specgraph assertion")?;
    let base = v8::intrinsic("Iterator.prototype").ok_or("specgraph assertion")?;
    let child = v8::intrinsic("ArrayIteratorPrototype").ok_or("specgraph assertion")?;
    if v8::object(child).prototype != Some(base) || v8::own_symbol(base, iterator).is_none() {
        return Err("specgraph assertion");
    }
    if v8::own_symbol(child, iterator).is_some() {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: INTRINSIC-V8-GLOBALS-1
#[test]
fn exact_symbol_and_protected_name_lookup_preserve_whitespace() -> Result<(), &'static str> {
    for name in ["Iterator", "ITERATOR", " iterator", "iterator\u{a0}"] {
        if v8::symbol(name).is_some() {
            return Err("specgraph assertion");
        }
    }
    for name in [" Array", "Array\u{a0}", " Math", "\tFunction"] {
        if v8::is_protected(&utf16(name)) {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
