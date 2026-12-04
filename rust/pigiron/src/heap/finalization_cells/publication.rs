//! Validate individual format-68 records before admitting a durable group.
use super::*;

pub(in crate::heap) fn validate_point(
    profile: ScriptProfile,
    key: &PointKey,
    record: &[u8],
) -> Result<(), StoreError> {
    if profile != ScriptProfile::FinalizationRegistry68 {
        return Ok(());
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
            assert!(validate_point(ScriptProfile::WeakCollections67, &key, &bad).is_ok());
        }
    }
}
