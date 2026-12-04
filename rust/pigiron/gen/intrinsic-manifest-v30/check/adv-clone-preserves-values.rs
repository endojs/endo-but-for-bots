#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v30 as current;

fn clones_as_copy<T: Clone + Copy + Eq>(value: T) -> bool {
    Clone::clone(&value) == value
}

// check: INTRINSIC-OBJENUM-ID-1, INTRINSIC-OBJENUM-LIFT-1, INTRINSIC-OBJENUM-GRAPH-1, INTRINSIC-OBJENUM-METHOD-1, INTRINSIC-OBJENUM-GLOBALS-1
#[test]
fn manifest_records_clone_without_changing_values() -> Result<(), &'static str> {
    for &id in current::objects() {
        if !clones_as_copy(id) {
            return Err("specgraph assertion");
        }
        let object = *current::object(id);
        if !clones_as_copy(object) {
            return Err("specgraph assertion");
        }
        for &row in object.own {
            if !clones_as_copy(row) || !clones_as_copy(row.property) {
                return Err("specgraph assertion");
            }
            if let current::Property::Data { value, .. } = row.property {
                if !clones_as_copy(value) {
                    return Err("specgraph assertion");
                }
            }
        }
    }
    for &recipe in current::initial_globals() {
        if !clones_as_copy(recipe) || !clones_as_copy(recipe.value) {
            return Err("specgraph assertion");
        }
        if let current::GlobalValue::Static(value) = recipe.value {
            if !clones_as_copy(value) {
                return Err("specgraph assertion");
            }
        }
    }
    Ok(())
}
