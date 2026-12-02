#![forbid(unsafe_code)]

use pigiron_object_descriptors::{
    Change, Descriptor, Integrity, Patch, PatchKind, Property, can_delete, define,
    has_ordinary_integrity, same_number, set_ordinary_integrity,
};

fn verdict(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn data(value: u8, writable: bool, configurable: bool) -> Descriptor<u8, u8> {
    Descriptor {
        enumerable: false,
        configurable,
        kind: Property::Data { value, writable },
    }
}

fn edit_value(value: u8) -> Patch<u8, u8> {
    Patch {
        enumerable: None,
        configurable: None,
        kind: PatchKind::Data {
            value: Some(value),
            writable: None,
        },
    }
}

// check: DESC-SAME-1
#[test]
fn distinct_subnormals_of_the_same_sign_are_not_same_value() -> Result<(), &'static str> {
    verdict(!same_number(f64::from_bits(1), f64::from_bits(2)))
}

// Upper bit is host representation metadata. The lower seven bits name the guest value.
fn same_handle(left: &u8, right: &u8) -> bool {
    left & 0x7f == right & 0x7f
}

// check: DESC-DATA-1, DESC-RESULT-1
#[test]
fn frozen_data_accepts_an_alternate_representation_of_the_same_handle() -> Result<(), &'static str> {
    verdict(
        define(
            Some(&data(1, false, false)),
            false,
            &edit_value(0x81),
            &0,
            same_handle,
        ) == Change::Unchanged,
    )
}

// check: DESC-DATA-1
#[test]
fn frozen_data_rejects_a_distinct_compact_handle() -> Result<(), &'static str> {
    verdict(
        define(
            Some(&data(1, false, false)),
            false,
            &edit_value(2),
            &0,
            same_handle,
        ) == Change::Rejected,
    )
}

// check: DESC-DELETE-1
#[test]
fn configurable_non_enumerable_data_is_deletable() -> Result<(), &'static str> {
    verdict(can_delete(Some(&data(1, false, true))))
}

// check: DESC-SEAL-1
#[test]
fn freezing_reaches_a_third_descriptor_and_is_idempotent() -> Result<(), &'static str> {
    let mut extensible = false;
    let mut own = [
        data(1, false, false),
        data(2, false, false),
        data(3, true, true),
    ];
    let changed = set_ordinary_integrity(&mut extensible, &mut own, Integrity::Frozen);
    let expected = [
        data(1, false, false),
        data(2, false, false),
        data(3, false, false),
    ];
    verdict(
        changed
            && !extensible
            && own == expected
            && !set_ordinary_integrity(&mut extensible, &mut own, Integrity::Frozen)
            && own == expected,
    )
}

// check: DESC-TEST-1
#[test]
fn third_descriptor_can_prevent_sealing_or_freezing() -> Result<(), &'static str> {
    let own = [
        data(1, false, false),
        data(2, false, false),
        data(3, false, true),
    ];
    verdict(
        !has_ordinary_integrity(false, &own, Integrity::Sealed)
            && !has_ordinary_integrity(false, &own, Integrity::Frozen),
    )
}
