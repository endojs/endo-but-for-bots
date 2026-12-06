//! Validate local registration and cleanup record framing.
use super::*;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
use crate::store::finalization_eligibility::{
    collection_key,
    records::{decode_owner, decode_vat, ClearedFrame},
};

pub(in crate::heap) fn validate_point(
    profile: ScriptProfile,
    key: &PointKey,
    record: &[u8],
) -> Result<(), StoreError> {
    if !matches!(
        profile,
        ScriptProfile::FinalizationRegistry68 | ScriptProfile::FinalizationRegistry69
    ) {
        return Ok(());
    }
    #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
    if profile == ScriptProfile::FinalizationRegistry69 {
        // CLEANUP69-RECORDS-1, CLEANUP69-POSITION-1: these decoders check
        // framing only. Publication must still verify companions and history.
        if key.space == Space::Allocation && key == &collection_key() {
            decode_cell_id(record)?;
            return Ok(());
        }
        if key.space == Space::Heap {
            match key.key.first() {
                Some(&ACTIVE_CELL) if record.first() == Some(&0x02) => {
                    decode_cell_key(&key.key, ACTIVE_CELL)?;
                    ClearedFrame::decode(record)?;
                    return Ok(());
                }
                Some(0x23) => {
                    decode_vat(key, record)?;
                    return Ok(());
                }
                Some(0x24) => {
                    decode_owner(key, record)?;
                    return Ok(());
                }
                _ => (),
            }
        }
    }
    // Keep historical publication admission scoped to this record family.
    // The inventory uses the same decoder to extract strong and weak roles.
    if (key.space == Space::Allocation && key.key == ALLOCATION_KEY)
        || (key.space == Space::Heap
            && matches!(
                key.key.first(),
                Some(&OWNER_STATE | &ACTIVE_CELL | &HELD | &TOKEN_INDEX)
            ))
    {
        crate::heap::finalization_reachability::decode_point(key, record)?
            .ok_or_else(|| corrupt("unclassified finalization registration record"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
    use crate::store::finalization_eligibility::{
        records::{owner_record, vat_record},
        Cell, Order,
    };

    #[test]
    fn local_validation_is_scoped_and_rejects_cross_role_values() {
        let owner = ObjectId::from_bytes(1_u64.to_be_bytes());
        let cell = NonZeroU64::MIN;
        let identity = crate::heap::encode_value(&Value::Object(owner));
        let token = TokenRange::new(owner, &identity).unwrap();
        let active = CellFrame::encode(&identity, Some(&identity), 1).unwrap();
        let invalid_target = CellFrame::encode(&[0, 0, 0], Some(&identity), 1).unwrap();
        let records = [
            (
                owner_state_key(owner),
                encode_owner_state(0, &identity).unwrap(),
                encode_owner_state(0, &[0]).unwrap(),
            ),
            (cell_key(owner, cell), active, invalid_target),
            (held_key(owner, cell), vec![0], vec![0, 0]),
            (token.index_key(cell), vec![1], vec![0]),
            (allocation_key(), 1u64.to_be_bytes().to_vec(), vec![0; 8]),
        ];
        for (key, good, bad) in records {
            assert!(validate_point(ScriptProfile::FinalizationRegistry68, &key, &good).is_ok());
            assert!(validate_point(ScriptProfile::FinalizationRegistry68, &key, &bad).is_err());
            assert!(validate_point(ScriptProfile::FinalizationRegistry69, &key, &good).is_ok());
            assert!(validate_point(ScriptProfile::FinalizationRegistry69, &key, &bad).is_err());
            assert!(validate_point(ScriptProfile::WeakCollections67, &key, &bad).is_ok());
        }
    }

    #[test]
    #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
    fn cleanup_publication_frames_successor_points() {
        let profile = ScriptProfile::FinalizationRegistry69;
        let historical = ScriptProfile::FinalizationRegistry68;
        let cell = Cell {
            owner: NonZeroU64::MIN,
            order: Order {
                clearing_input: NonZeroU64::new(256).unwrap(),
                ordinal: NonZeroU64::new(255).unwrap(),
            },
        };
        let frame = ClearedFrame {
            collection: cell.order.clearing_input,
            token: Some(&crate::heap::encode_value(&Value::Object(
                cell.owner.into(),
            ))),
            held_width: 1,
        };
        let key = cell_key(cell.owner.into(), cell.order.ordinal);
        let bytes = frame.encode().unwrap();
        assert!(validate_point(profile, &key, &bytes).is_ok());
        assert!(validate_point(historical, &key, &bytes).is_err());
        let mut malformed_key = key.clone();
        malformed_key.key.pop();
        assert!(validate_point(profile, &malformed_key, &bytes).is_err());
        let mut malformed_token = bytes.clone();
        malformed_token[10] = 0;
        assert!(validate_point(profile, &key, &malformed_token).is_err());

        for (key, bytes) in [
            vat_record(cell),
            owner_record(cell),
            (collection_key(), 256u64.to_be_bytes().to_vec()),
        ] {
            assert!(validate_point(profile, &key, &bytes).is_ok());
            let mut surplus = bytes.clone();
            surplus.push(0);
            assert!(validate_point(profile, &key, &surplus).is_err());
            let zero = vec![0; bytes.len()];
            assert!(validate_point(profile, &key, &zero).is_err());
            assert!(validate_point(historical, &key, &surplus).is_ok());
            assert!(validate_point(historical, &key, &zero).is_ok());
            if key.space == Space::Heap {
                let mut malformed_key = key.clone();
                malformed_key.key.pop();
                assert!(validate_point(profile, &malformed_key, &bytes).is_err());
            }
        }
    }
}
