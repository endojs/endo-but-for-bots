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
    match (key.space, key.key.first()) {
        (Space::Allocation, _) if key.key == b"finalization-cell" => {
            decode_cell_id(record)?;
        }
        (Space::Heap, Some(&OWNER_STATE)) => {
            decode_owner_state_key(&key.key)?;
            let (_, callback) = decode_owner_state(record)?;
            match weak::canonical_payload(profile, callback)? {
                Value::Object(id) if id.nonzero().is_some() => (),
                Value::Native(native) if native.is_callable(profile) => (),
                _ => return Err(corrupt("non-callable finalization registry callback")),
            }
        }
        (Space::Heap, Some(&ACTIVE_CELL)) => {
            decode_cell_key(&key.key, ACTIVE_CELL)?;
            let frame = CellFrame::decode(record)?;
            weak::decode_key(profile, frame.target)?;
            if let Some(token) = frame.token {
                weak::decode_key(profile, token)?;
            }
        }
        (Space::Heap, Some(&HELD)) => {
            decode_cell_key(&key.key, HELD)?;
            weak::canonical_payload(profile, record)?;
        }
        (Space::Heap, Some(&TOKEN_INDEX)) => {
            let (_, suffix) = weak::address(&key.key)?;
            let (&width, rest) = suffix
                .split_first()
                .ok_or_else(|| corrupt("short finalization token index"))?;
            let (token, ordinal) = rest
                .split_at_checked(usize::from(width))
                .ok_or_else(|| corrupt("short finalization token identity"))?;
            weak::decode_key(profile, token)?;
            decode_cell_id(ordinal)?;
            if record != TOKEN_INDEX_MARKER {
                return Err(corrupt("invalid finalization token marker"));
            }
        }
        _ => (),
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
