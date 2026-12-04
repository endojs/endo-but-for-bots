use super::*;
use crate::{
    heap::spread::{
        spread_header_change, spread_key, SPREAD_CALLEE_PREFIX, SPREAD_ENTRY_PREFIX,
        SPREAD_RECEIVER_PREFIX,
    },
    store::Change,
};

const OWNER: Activation = Activation::Async(8);
const ARRAY: SpreadHeader = SpreadHeader {
    begin: 15,
    kind: SpreadKind::Array,
    owner: SpreadOwner::Suspended { frame: 8, slot: 1 },
    next: 12,
    entries: 2,
    bytes: 2,
};

fn image(header: SpreadHeader) -> Result<Image, StoreError> {
    let mut image = Image::default();
    let Change::Put(key, value) = spread_header_change(4, header) else {
        unreachable!()
    };
    image.observe(&key, &value)?;
    image.observe(
        &PointKey {
            space: Space::Allocation,
            key: SPREAD_COUNTER_KEY.to_vec(),
        },
        &4u64.to_be_bytes(),
    )?;
    Ok(image)
}

fn entry(image: &mut Image, dense: u32, logical: u32) -> Result<(), StoreError> {
    let mut record = logical.to_be_bytes().to_vec();
    record.push(0); // undefined
    image.observe(&spread_key(SPREAD_ENTRY_PREFIX, 4, Some(dense)), &record)
}

#[test]
fn arrays_allow_logical_holes_but_require_dense_storage_and_unique_verified_ownership() {
    let mut built = image(ARRAY).unwrap();
    entry(&mut built, 0, 2).unwrap();
    entry(&mut built, 1, 11).unwrap();
    assert!(built.verify(4).is_err());
    built.accept(OWNER, 1, 4, 15, SpreadKind::Array).unwrap();
    built.verify(4).unwrap();
    assert!(built.accept(OWNER, 1, 4, 15, SpreadKind::Array).is_err());
    assert!(entry(&mut image(ARRAY).unwrap(), 1, 3).is_err());
    let mut repeated = image(ARRAY).unwrap();
    entry(&mut repeated, 0, 8).unwrap();
    assert!(entry(&mut repeated, 1, 8).is_err());
    assert!(image(SpreadHeader {
        owner: SpreadOwner::Active,
        ..ARRAY
    })
    .is_err());
}

#[test]
fn crossed_frame_site_dimensions_and_issuance_cannot_certify_a_builder() {
    for header in [
        SpreadHeader { begin: 16, ..ARRAY },
        SpreadHeader {
            owner: SpreadOwner::Generator { frame: 8, slot: 1 },
            ..ARRAY
        },
        SpreadHeader {
            entries: 1,
            ..ARRAY
        },
        SpreadHeader { bytes: 3, ..ARRAY },
        SpreadHeader { next: 11, ..ARRAY },
    ] {
        let mut built = image(header).unwrap();
        entry(&mut built, 0, 2).unwrap();
        entry(&mut built, 1, 11).unwrap();
        built.accept(OWNER, 1, 4, 15, SpreadKind::Array).unwrap();
        assert!(built.verify(4).is_err());
    }
    let mut built = image(ARRAY).unwrap();
    entry(&mut built, 0, 2).unwrap();
    entry(&mut built, 1, 11).unwrap();
    built.accept(OWNER, 1, 4, 15, SpreadKind::Array).unwrap();
    built.floor = Some(3);
    assert!(built.verify(4).is_err());
}

#[test]
fn saved_call_requires_both_fixed_operands_and_agreement_with_code() {
    for kind in [SpreadKind::Call, SpreadKind::Construct] {
        let header = SpreadHeader {
            kind: SpreadKind::Call,
            next: 0,
            entries: 0,
            ..ARRAY
        };
        let mut built = image(header).unwrap();
        for prefix in [SPREAD_CALLEE_PREFIX, SPREAD_RECEIVER_PREFIX] {
            built.observe(&spread_key(prefix, 4, None), &[0]).unwrap();
        }
        built.accept(OWNER, 1, 4, 15, kind).unwrap();
        assert_eq!(built.verify(4).is_ok(), kind == SpreadKind::Call);
        for missing in [SPREAD_CALLEE_PREFIX, SPREAD_RECEIVER_PREFIX] {
            let mut partial = image(header).unwrap();
            let present = if missing == SPREAD_CALLEE_PREFIX {
                SPREAD_RECEIVER_PREFIX
            } else {
                SPREAD_CALLEE_PREFIX
            };
            partial
                .observe(&spread_key(present, 4, None), &[0])
                .unwrap();
            partial.accept(OWNER, 1, 4, 15, kind).unwrap();
            assert!(partial.verify(4).is_err());
        }
    }
}
