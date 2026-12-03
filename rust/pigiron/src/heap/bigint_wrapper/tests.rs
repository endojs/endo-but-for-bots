use super::*;
use crate::{
    compiler::ScriptProfile,
    heap::{decode_admitted_object, ObjectKind},
    store::StoreErrorKind,
};

#[test]
fn wrapper_header_is_fixed_width_and_profile_gated() {
    assert_eq!(
        decode_admitted_object(&[WRAPPER_TAG], ScriptProfile::BigIntObjects57)
            .unwrap()
            .kind(),
        ObjectKind::BigIntWrapper,
    );
    for (record, profile) in [
        (&[WRAPPER_TAG][..], ScriptProfile::StringFromCodePoint55),
        (&[WRAPPER_TAG][..], ScriptProfile::ArrayPrototypeToString56),
        (&[WRAPPER_TAG, 0][..], ScriptProfile::BigIntObjects57),
    ] {
        assert!(matches!(
            decode_admitted_object(record, profile),
            Err(error) if error.kind == StoreErrorKind::Corrupt,
        ));
    }
}

#[test]
fn companion_requires_one_canonical_payload_within_the_existing_limit() {
    let record = [BIGINT_TAG, 0];
    assert_eq!(&*decode_slot(&record).unwrap(), &[0]);
    let mut large = vec![0; MAX_SLOT_BYTES];
    large[0] = BIGINT_TAG;
    large[2] = 1;
    assert_eq!(&*decode_slot(&large).unwrap(), &large[1..]);
    large.push(0);
    for invalid in [
        vec![],
        vec![0],
        vec![BIGINT_TAG],
        vec![BIGINT_TAG, 1],
        vec![BIGINT_TAG, 0, 0],
        large,
    ] {
        assert_eq!(
            decode_slot(&invalid).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }
}

#[cfg(feature = "checkpoint-transfer")]
#[test]
fn transfer_rejects_each_unowned_or_incompatible_wrapper_record() {
    use crate::heap::object_key;
    use std::collections::BTreeMap;

    let owner = ObjectId::from_bytes(2_u64.to_be_bytes());
    let brand = object_key(owner, 1);
    let slot = wrapper_key(owner);
    let allocation = PointKey {
        space: Space::Allocation,
        key: b"object".to_vec(),
    };
    let points = BTreeMap::from([
        (brand.clone(), vec![WRAPPER_TAG]),
        (slot.clone(), vec![BIGINT_TAG, 1, 7]),
        (allocation.clone(), 2_u64.to_be_bytes().to_vec()),
    ]);
    let validate = |points: &BTreeMap<PointKey, Vec<u8>>, profile| {
        for (point, body) in points {
            validate_transfer_point(points, point, body, profile)?;
        }
        Ok::<_, StoreError>(())
    };
    let current = ScriptProfile::BigIntObjects57;
    validate(&points, current).unwrap();
    assert_eq!(
        validate(&points, ScriptProfile::ArrayPrototypeToString56)
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt
    );

    let mut wrong_namespace = slot.clone();
    wrong_namespace.space = Space::Root;
    let mut wrong_key = slot.clone();
    wrong_key.key.push(0);
    let zero_owner = wrapper_key(ObjectId::from_bytes([0; 8]));
    for (remove, replace) in [
        (Some(&brand), None),
        (Some(&slot), None),
        (Some(&allocation), None),
        (None, Some((&allocation, 1_u64.to_be_bytes().to_vec()))),
        (None, Some((&brand, vec![WRAPPER_TAG, 0]))),
        (None, Some((&slot, vec![BIGINT_TAG, 0, 0]))),
        (None, Some((&wrong_namespace, vec![BIGINT_TAG, 0]))),
        (None, Some((&wrong_key, vec![BIGINT_TAG, 0]))),
        (None, Some((&zero_owner, vec![BIGINT_TAG, 0]))),
    ] {
        let mut broken = points.clone();
        if let Some(key) = remove {
            broken.remove(key);
        }
        if let Some((key, body)) = replace {
            broken.insert(key.clone(), body);
        }
        assert_eq!(
            validate(&broken, current).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }
}
